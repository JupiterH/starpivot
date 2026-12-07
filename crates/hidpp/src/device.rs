//! 对一个 HID++ 2.0 设备的高层操作：查功能、读电量、DPI、灯光。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::battery::{self, Battery};
use crate::codec::{Reply, Request, next_sw_id, parse_register_reply, parse_reply, register_request};
use crate::dpi::{self, DpiChoices};
use crate::led::{self, Effect, ZoneEffect};

pub const FEATURE_ROOT: u16 = 0x0000;
pub const FEATURE_DEVICE_INFO: u16 = 0x0003;
pub const FEATURE_DEVICE_NAME: u16 = 0x0005;

// HID++ 错误码（Solaar hidpp10_constants.py ErrorCode）
/// 这个槽位没有配对设备。
pub const ERR_UNKNOWN_DEVICE: u8 = 0x08;
/// 已配对，但设备关机或不在范围内。
pub const ERR_RESOURCE: u8 = 0x09;
pub const ERR_CONNECT_FAIL: u8 = 0x04;
/// "invalid sub id"：对方只会 HID++ 1.0。
pub const ERR_INVALID_SUBID: u8 = 0x01;

/// 第一次 ping 一个槽位时等多久。睡着的无线设备第一次回应要 0.5 秒以上，
/// Solaar 最多等 4 秒；这里取 2 秒（myfinder 同值）。
pub const PING_TIMEOUT_FIRST: Duration = Duration::from_millis(2000);
/// 已知在睡觉的槽位只短试一下，避免每轮都白等 2 秒。
pub const PING_TIMEOUT_ASLEEP: Duration = Duration::from_millis(500);

/// 一次 ping 的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    /// 在线，支持 HID++ 2.0，带协议版本。
    Online(u8, u8),
    /// 没有回应：已配对但在睡觉（睡着的设备完全不回包）。
    Silent,
    /// 接收器回报：已配对，但关机或不在范围内。
    Unreachable,
    /// 槽位是空的。
    Empty,
    /// 只会 HID++ 1.0 的老设备。
    Legacy,
    /// 其他错误码。
    Other(u8),
}
pub const FEATURE_REPORT_RATE: u16 = 0x8060;
/// 板载配置文件。设备处在「板载模式」时，回报率等设置由存在鼠标里的配置文件决定，
/// 主机写回报率会被拒绝（G Pro Wireless 实测回 0x02）。Solaar 写之前会先切到主机模式；
/// 星枢不替用户切模式（会让鼠标里存的配置失效），只把回报率标成不能改。
pub const FEATURE_ONBOARD_PROFILES: u16 = 0x8100;
/// 0x8100 的模式：1 = 板载（配置文件说了算），2 = 主机（软件说了算）。
pub const ONBOARD_MODE_ONBOARD: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Headset,
    Other,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("HID 读写失败：{0}")]
    Io(String),
    #[error("设备没有响应")]
    Timeout,
    #[error("设备返回错误码 0x{0:02X}")]
    Device(u8),
    #[error("设备不支持功能 0x{0:04X}")]
    Unsupported(u16),
    #[error("区域 {0} 不支持这个灯效")]
    EffectUnsupported(u8),
    /// 回包比这个功能需要的短（设备行为不同或报文被截断）。不当成崩溃，返回错误。
    #[error("回包太短：需要 {need} 字节，只收到 {got} 字节")]
    Truncated { need: usize, got: usize },
}

pub type Result<T> = std::result::Result<T, Error>;

/// 底层 HID 通道。真实实现见 transport.rs。
pub trait Transport {
    fn write(&self, data: &[u8]) -> Result<()>;
    /// 读一份报文，超时返回 Ok(None)。
    fn read(&self, timeout: Duration) -> Result<Option<Vec<u8>>>;
    /// 蓝牙连接只认长报文。
    fn long_only(&self) -> bool;
}

pub struct Device<'t, T: Transport> {
    transport: &'t T,
    pub index: u8,
    features: HashMap<u16, u8>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LedZone {
    pub zone: u8,
    pub location: u16,
    pub effects: Vec<ZoneEffect>,
}

impl<'t, T: Transport> Device<'t, T> {
    pub fn new(transport: &'t T, index: u8) -> Self {
        Self { transport, index, features: HashMap::new() }
    }

    /// 带上之前查到的功能索引表，省掉重复查询。设备换了（unit id 变了）时调用方要丢弃缓存。
    pub fn with_features(transport: &'t T, index: u8, features: HashMap<u16, u8>) -> Self {
        Self { transport, index, features }
    }

    /// 已查到的功能索引表，留给下次 [`Device::with_features`] 用。
    pub fn into_features(self) -> HashMap<u16, u8> {
        self.features
    }

    pub fn request(&self, feature_index: u8, function: u8, params: &[u8]) -> Result<Vec<u8>> {
        self.request_timeout(feature_index, function, params, Duration::from_millis(1500))
    }

    /// 发请求，并要求回包参数至少 `min` 字节；不够就返回 [`Error::Truncated`]，
    /// 后面按下标取数的解码函数就不会越界崩溃。
    pub fn request_min(&self, feature_index: u8, function: u8, params: &[u8], min: usize) -> Result<Vec<u8>> {
        need(self.request(feature_index, function, params)?, min)
    }

    fn request_timeout(&self, feature_index: u8, function: u8, params: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        let req = Request::new(self.index, feature_index, function, params);
        let sw_id = next_sw_id();
        let bytes = if self.transport.long_only() { req.to_bytes_long(sw_id) } else { req.to_bytes(sw_id) };
        self.transport.write(&bytes)?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            if let Some(raw) = self.transport.read(left)? {
                match parse_reply(&req, sw_id, &raw) {
                    Reply::Ok(p) => return Ok(p),
                    Reply::Error(e) => return Err(Error::Device(e)),
                    Reply::Unrelated => {}
                }
            }
        }
    }

    /// 根功能 ping：设备在线并支持 HID++ 2.0 时返回 (主版本, 次版本)。
    pub fn ping(&self) -> Result<(u8, u8)> {
        let p = need(self.request_timeout(0, 1, &[0, 0, 0x5A], PING_TIMEOUT_FIRST)?, 2)?;
        Ok((p[0], p[1]))
    }

    /// ping 一次并按回应分类：在线、睡着、关机、空槽位、老协议。
    pub fn probe(&self, timeout: Duration) -> Result<Presence> {
        match self.request_timeout(0, 1, &[0, 0, 0x5A], timeout) {
            Ok(p) if p.len() >= 2 => Ok(Presence::Online(p[0], p[1])),
            Ok(p) => Err(Error::Truncated { need: 2, got: p.len() }),
            Err(Error::Timeout) => Ok(Presence::Silent),
            Err(Error::Device(ERR_UNKNOWN_DEVICE)) => Ok(Presence::Empty),
            Err(Error::Device(ERR_RESOURCE | ERR_CONNECT_FAIL)) => Ok(Presence::Unreachable),
            Err(Error::Device(ERR_INVALID_SUBID)) => Ok(Presence::Legacy),
            Err(Error::Device(e)) => Ok(Presence::Other(e)),
            Err(e) => Err(e),
        }
    }

    /// 读 HID++ 1.0 长寄存器（只用于接收器自己，设备索引 0xFF）。
    pub fn read_long_register(&self, register: u8, params: [u8; 3]) -> Result<Vec<u8>> {
        use crate::codec::SUB_GET_LONG_REGISTER as SUB;
        self.transport.write(&register_request(self.index, SUB, register, params))?;
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            if let Some(raw) = self.transport.read(left)? {
                match parse_register_reply(self.index, SUB, register, &raw) {
                    Reply::Ok(p) => return Ok(p),
                    Reply::Error(e) => return Err(Error::Device(e)),
                    Reply::Unrelated => {}
                }
            }
        }
    }

    /// 设备的 unit id（0x0003 函数 0 的第 1..5 字节）。同一只设备换接收器、换线连都不变，
    /// 用来区分两只同型号设备。读不到或全 0 时返回 None。
    pub fn unit_id(&mut self) -> Result<Option<u32>> {
        let fi = self.feature(FEATURE_DEVICE_INFO)?;
        let p = self.request_min(fi, 0, &[], 5)?;
        let unit = u32::from_be_bytes([p[1], p[2], p[3], p[4]]);
        Ok((unit != 0 && unit != u32::MAX).then_some(unit))
    }

    /// 查功能号在这台设备上的索引，结果会缓存。
    pub fn feature(&mut self, id: u16) -> Result<u8> {
        if id == FEATURE_ROOT {
            return Ok(0);
        }
        // 缓存里的 0 表示查过、设备没有这个功能，不再重复查询
        match self.features.get(&id) {
            Some(0) => return Err(Error::Unsupported(id)),
            Some(&i) => return Ok(i),
            None => {}
        }
        let p = self.request_min(0, 0, &id.to_be_bytes(), 1)?;
        if p[0] == 0 {
            self.features.insert(id, 0);
            return Err(Error::Unsupported(id));
        }
        self.features.insert(id, p[0]);
        Ok(p[0])
    }

    fn has(&mut self, id: u16) -> bool {
        self.feature(id).is_ok()
    }

    pub fn name(&mut self) -> Result<String> {
        let fi = self.feature(FEATURE_DEVICE_NAME)?;
        let len = self.request_min(fi, 0, &[], 1)?[0] as usize;
        let mut name = Vec::with_capacity(len);
        while name.len() < len {
            // 至少 1 字节，否则下面的循环永远读不完
            let chunk = self.request_min(fi, 1, &[name.len() as u8], 1)?;
            let take = (len - name.len()).min(chunk.len());
            name.extend_from_slice(&chunk[..take]);
        }
        Ok(String::from_utf8_lossy(&name).trim_end_matches('\0').to_string())
    }

    /// 设备类型（DEVICE_NAME 函数 2）：0 键盘、3 鼠标、4 触控板、5 轨迹球……
    pub fn kind(&mut self) -> Result<DeviceKind> {
        let fi = self.feature(FEATURE_DEVICE_NAME)?;
        Ok(match self.request_min(fi, 2, &[], 1)?[0] {
            0x00 | 0x02 => DeviceKind::Keyboard,
            0x03..=0x05 => DeviceKind::Mouse,
            0x08 => DeviceKind::Headset,
            _ => DeviceKind::Other,
        })
    }

    /// 回报率（0x8060）：(支持的 Hz 列表, 当前 Hz)。
    /// 列表是位图：第 i 位为 1 表示支持 (i+1) ms 的间隔。
    pub fn report_rate(&mut self) -> Result<(Vec<u16>, u16)> {
        let fi = self.feature(FEATURE_REPORT_RATE)?;
        let flags = self.request_min(fi, 0, &[], 1)?[0];
        let list = (0..8).rev().filter(|i| flags & (1 << i) != 0).map(|i| 1000 / (i as u16 + 1)).collect();
        let ms = self.request_min(fi, 1, &[0], 1)?[0].max(1);
        Ok((list, 1000 / ms as u16))
    }

    /// 板载配置文件的当前模式（0x8100 函数 2）。设备没有这个功能时返回 None。
    pub fn onboard_mode(&mut self) -> Result<Option<u8>> {
        let fi = match self.feature(FEATURE_ONBOARD_PROFILES) {
            Ok(fi) => fi,
            Err(Error::Unsupported(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(Some(self.request_min(fi, 2, &[], 1)?[0]))
    }

    /// 回报率能不能从主机改：有 0x8060，且不在板载模式（不认识的模式也按能改处理，写失败时界面会提示）。
    pub fn report_rate_writable(&mut self) -> bool {
        self.has(FEATURE_REPORT_RATE) && !matches!(self.onboard_mode(), Ok(Some(ONBOARD_MODE_ONBOARD)))
    }

    pub fn set_report_rate(&mut self, hz: u16) -> Result<()> {
        let fi = self.feature(FEATURE_REPORT_RATE)?;
        let ms = (1000 / hz.max(1)).clamp(1, 8) as u8;
        self.request(fi, 2, &[ms])?;
        Ok(())
    }

    /// 依次尝试 0x1004、0x1000、0x1001、0x1F20（耳机）四种电池功能。
    pub fn battery(&mut self) -> Result<Battery> {
        if self.has(battery::FEATURE_UNIFIED_BATTERY) {
            let fi = self.feature(battery::FEATURE_UNIFIED_BATTERY)?;
            return Ok(battery::decode_unified(&self.request_min(fi, 1, &[], 3)?));
        }
        if self.has(battery::FEATURE_BATTERY_STATUS) {
            let fi = self.feature(battery::FEATURE_BATTERY_STATUS)?;
            return Ok(battery::decode_status(&self.request_min(fi, 0, &[], 3)?));
        }
        if self.has(battery::FEATURE_BATTERY_VOLTAGE) {
            let fi = self.feature(battery::FEATURE_BATTERY_VOLTAGE)?;
            return Ok(battery::decode_voltage(&self.request_min(fi, 0, &[], 3)?));
        }
        let fi = self.feature(battery::FEATURE_ADC_MEASUREMENT)?;
        battery::decode_adc(&self.request_min(fi, 0, &[], 3)?).ok_or(Error::Unsupported(battery::FEATURE_ADC_MEASUREMENT))
    }

    /// (可选值, 当前 DPI, 默认 DPI)，只看第一个传感器。
    pub fn dpi(&mut self) -> Result<(DpiChoices, u16, u16)> {
        let fi = self.feature(dpi::FEATURE_ADJUSTABLE_DPI)?;
        let choices = dpi::decode_dpi_list(&self.request_min(fi, 1, &[0], 1)?);
        let (cur, def) = dpi::decode_current_dpi(&self.request_min(fi, 2, &[0], 5)?);
        Ok((choices, cur, def))
    }

    pub fn set_dpi(&mut self, value: u16) -> Result<()> {
        let fi = self.feature(dpi::FEATURE_ADJUSTABLE_DPI)?;
        self.request(fi, 3, &dpi::set_dpi_params(0, value))?;
        Ok(())
    }

    pub fn led_zones(&mut self) -> Result<Vec<LedZone>> {
        let fi = self.feature(led::FEATURE_COLOR_LED_EFFECTS)?;
        let count = self.request_min(fi, 0, &[], 1)?[0];
        let mut zones = Vec::new();
        for z in 0..count {
            let info = self.request_min(fi, 1, &[z, 0xFF, 0x00], 4)?;
            let location = u16::from_be_bytes([info[1], info[2]]);
            let n = info[3];
            let mut effects = Vec::new();
            for e in 0..n {
                effects.push(led::decode_zone_effect_info(&self.request_min(fi, 2, &[z, e, 0x00], 4)?));
            }
            zones.push(LedZone { zone: z, location, effects });
        }
        Ok(zones)
    }

    /// 0x8070 的 getInfo：几个灯区、能不能读当前灯效。
    pub fn led_info(&mut self) -> Result<led::LedInfo> {
        let fi = self.feature(led::FEATURE_COLOR_LED_EFFECTS)?;
        Ok(led::decode_led_info(&self.request_min(fi, 0, &[], 1)?))
    }

    /// 读一个灯区当前的灯效（函数 0x0E）。只在 [`Device::led_info`] 说能读时调用；回包认不出时是 None。
    pub fn zone_effect(&mut self, zone: &LedZone) -> Result<Option<Effect>> {
        let fi = self.feature(led::FEATURE_COLOR_LED_EFFECTS)?;
        let p = self.request_min(fi, 0x0E, &[zone.zone], 2)?;
        Ok(led::decode_zone_effect(zone.zone, &zone.effects, &p))
    }

    /// 设置灯效。会先把灯光切到"软件控制"，否则板载配置会覆盖。
    pub fn set_effect(&mut self, zone: &LedZone, effect: &Effect) -> Result<()> {
        let fi = self.feature(led::FEATURE_COLOR_LED_EFFECTS)?;
        let params = led::set_zone_effect_params(zone.zone, &zone.effects, effect).ok_or(Error::EffectUnsupported(zone.zone))?;
        self.request(fi, 8, &[0x01])?;
        self.request(fi, 3, &params)?;
        Ok(())
    }

    /// 给全部灯区设同一个灯效：先检查每个区都支持，再切到软件控制，最后逐区设置。
    /// 有任何一个区不支持就一条都不发。
    ///
    /// 已知限制：逐区下发时如果中途某一区写失败（设备掉线、超时），前面的区已经改了、后面的没改，
    /// 也不会恢复，因为程序读不回设备原来的灯效（0x8070 没用到读当前灯效的函数）。
    /// 写的都是临时值，设备断电或重新设置一次就一致了。
    pub fn set_effect_all(&mut self, zones: &[LedZone], effect: &Effect) -> Result<()> {
        let fi = self.feature(led::FEATURE_COLOR_LED_EFFECTS)?;
        let params = zones
            .iter()
            .map(|z| led::set_zone_effect_params(z.zone, &z.effects, effect).ok_or(Error::EffectUnsupported(z.zone)))
            .collect::<Result<Vec<_>>>()?;
        self.request(fi, 8, &[0x01])?;
        for p in params {
            self.request(fi, 3, &p)?;
        }
        Ok(())
    }
}

/// 回包参数不足 `min` 字节时返回错误。
fn need(p: Vec<u8>, min: usize) -> Result<Vec<u8>> {
    if p.len() < min { Err(Error::Truncated { need: min, got: p.len() }) } else { Ok(p) }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    use super::*;
    use crate::codec::{REPORT_LONG, REPORT_SHORT};

    /// 假设备：按「功能索引 + 函数」回预设的参数，查功能号时按 `features` 表回答。
    /// 没有预设的请求回 HID++ 2.0 错误码 0x05。
    #[derive(Default)]
    struct Fake {
        features: HashMap<u16, u8>,
        replies: HashMap<(u8, u8), Vec<u8>>,
        written: RefCell<Vec<Vec<u8>>>,
        queue: RefCell<VecDeque<Vec<u8>>>,
        lookups: Cell<usize>,
    }

    impl Fake {
        fn feature(mut self, id: u16, index: u8) -> Self {
            self.features.insert(id, index);
            self
        }
        fn reply(mut self, index: u8, function: u8, params: &[u8]) -> Self {
            self.replies.insert((index, function), params.to_vec());
            self
        }
        /// 发给某个功能索引的请求（不含查功能号）。
        fn sent_to(&self, index: u8) -> Vec<u8> {
            self.written.borrow().iter().filter(|w| w[2] == index).map(|w| w[3] >> 4).collect()
        }
    }

    /// 16 字节的长回包参数，前几个字节是给定值。
    fn long(head: &[u8]) -> Vec<u8> {
        let mut v = head.to_vec();
        v.resize(16, 0);
        v
    }

    impl Transport for Fake {
        fn write(&self, d: &[u8]) -> Result<()> {
            self.written.borrow_mut().push(d.to_vec());
            let (dev, fi, fb) = (d[1], d[2], d[3]);
            let payload = if fi == 0 && fb >> 4 == 0 {
                self.lookups.set(self.lookups.get() + 1);
                let id = u16::from_be_bytes([d[4], d[5]]);
                Some(long(&[*self.features.get(&id).unwrap_or(&0)]))
            } else {
                self.replies.get(&(fi, fb >> 4)).cloned()
            };
            let raw = match payload {
                Some(p) => [vec![REPORT_LONG, dev, fi, fb], p].concat(),
                None => vec![REPORT_SHORT, dev, 0xFF, fi, fb, 0x05, 0],
            };
            self.queue.borrow_mut().push_back(raw);
            Ok(())
        }
        fn read(&self, _timeout: Duration) -> Result<Option<Vec<u8>>> {
            Ok(self.queue.borrow_mut().pop_front())
        }
        fn long_only(&self) -> bool {
            true
        }
    }

    #[test]
    fn short_reply_is_an_error_not_a_panic() {
        // unit id 需要 5 字节，只给 3 字节
        let t = Fake::default().feature(FEATURE_DEVICE_INFO, 1).reply(1, 0, &[1, 0xAA, 0xBB]);
        let mut d = Device::new(&t, 1);
        assert!(matches!(d.unit_id(), Err(Error::Truncated { need: 5, got: 3 })));
        // 当前 DPI 需要 5 字节
        let t = Fake::default().feature(dpi::FEATURE_ADJUSTABLE_DPI, 2).reply(2, 1, &long(&[0, 0x03, 0x20])).reply(
            2,
            2,
            &[0, 3, 0x20],
        );
        assert!(matches!(Device::new(&t, 1).dpi(), Err(Error::Truncated { need: 5, .. })));
        // 灯区信息需要 4 字节
        let t = Fake::default().feature(led::FEATURE_COLOR_LED_EFFECTS, 3).reply(3, 0, &long(&[1])).reply(3, 1, &[0, 0, 1]);
        assert!(matches!(Device::new(&t, 1).led_zones(), Err(Error::Truncated { need: 4, .. })));
    }

    #[test]
    fn long_replies_still_decode() {
        let t = Fake::default().feature(FEATURE_DEVICE_INFO, 1).reply(1, 0, &long(&[1, 0x12, 0x34, 0x56, 0x78]));
        assert_eq!(Device::new(&t, 1).unit_id().unwrap(), Some(0x1234_5678));
        let t = Fake::default().feature(dpi::FEATURE_ADJUSTABLE_DPI, 2).reply(2, 1, &long(&[0, 0x03, 0x20, 0x06, 0x40])).reply(
            2,
            2,
            &long(&[0, 0x03, 0x20, 0x06, 0x40]),
        );
        let (_, cur, def) = Device::new(&t, 1).dpi().unwrap();
        assert_eq!((cur, def), (800, 1600));
    }

    #[test]
    fn feature_index_is_cached_including_unsupported() {
        let t = Fake::default().feature(FEATURE_DEVICE_NAME, 4);
        let mut d = Device::new(&t, 1);
        assert_eq!(d.feature(FEATURE_DEVICE_NAME).unwrap(), 4);
        assert_eq!(d.feature(FEATURE_DEVICE_NAME).unwrap(), 4);
        // 设备没有的功能：查一次，记成 0，以后不再问
        assert!(matches!(d.feature(FEATURE_REPORT_RATE), Err(Error::Unsupported(FEATURE_REPORT_RATE))));
        assert!(matches!(d.feature(FEATURE_REPORT_RATE), Err(Error::Unsupported(_))));
        assert_eq!(t.lookups.get(), 2);
        // 根功能永远是 0，不用查
        assert_eq!(d.feature(FEATURE_ROOT).unwrap(), 0);
        assert_eq!(t.lookups.get(), 2);
        // 换个 Device 带上缓存，同样不用再查
        let mut d2 = Device::with_features(&t, 1, d.into_features());
        assert_eq!(d2.feature(FEATURE_DEVICE_NAME).unwrap(), 4);
        assert_eq!(t.lookups.get(), 2);
    }

    #[test]
    fn battery_falls_back_through_the_four_features() {
        use crate::battery::*;
        // 0x1004：55%
        let t = Fake::default().feature(FEATURE_UNIFIED_BATTERY, 5).reply(5, 1, &long(&[55, 0x04, 0]));
        assert_eq!(Device::new(&t, 1).battery().unwrap().percent, Some(55));
        // 没有 0x1004 → 0x1000：50%，充电
        let t = Fake::default().feature(FEATURE_BATTERY_STATUS, 6).reply(6, 0, &long(&[50, 20, 1]));
        let b = Device::new(&t, 1).battery().unwrap();
        assert_eq!((b.percent, b.state), (Some(50), ChargeState::Charging));
        // → 0x1001：3827 mV，按电压换算 53%
        let t = Fake::default().feature(FEATURE_BATTERY_VOLTAGE, 7).reply(7, 0, &long(&[0x0E, 0xF3, 0]));
        assert_eq!(Device::new(&t, 1).battery().unwrap().millivolts, Some(3827));
        // → 0x1F20（耳机）：3900 mV，已连接
        let t = Fake::default().feature(FEATURE_ADC_MEASUREMENT, 8).reply(8, 0, &long(&[0x0F, 0x3C, 0x01]));
        assert_eq!(Device::new(&t, 1).battery().unwrap().millivolts, Some(3900));
        // 四种都没有
        let t = Fake::default();
        assert!(matches!(Device::new(&t, 1).battery(), Err(Error::Unsupported(FEATURE_ADC_MEASUREMENT))));
    }

    #[test]
    fn set_effect_all_sends_nothing_when_a_zone_lacks_the_effect() {
        let t = Fake::default().feature(led::FEATURE_COLOR_LED_EFFECTS, 9).reply(9, 8, &long(&[])).reply(9, 3, &long(&[]));
        let static_only = vec![ZoneEffect { index: 0, id: led::EFFECT_STATIC }];
        let both = vec![ZoneEffect { index: 0, id: led::EFFECT_STATIC }, ZoneEffect { index: 1, id: led::EFFECT_BREATHE }];
        let zones =
            vec![LedZone { zone: 0, location: 1, effects: both.clone() }, LedZone { zone: 1, location: 2, effects: static_only }];
        let breathe = Effect::Breathe { rgb: [1, 2, 3], period_ms: 4000, intensity: 100 };
        let mut d = Device::new(&t, 1);
        assert!(matches!(d.set_effect_all(&zones, &breathe), Err(Error::EffectUnsupported(1))));
        assert!(t.sent_to(9).is_empty(), "有一个区不支持时一条都不该发");
        // 都支持：先切软件控制（函数 8）一次，再逐区设置（函数 3）
        let zones =
            vec![LedZone { zone: 0, location: 1, effects: both.clone() }, LedZone { zone: 1, location: 2, effects: both }];
        d.set_effect_all(&zones, &breathe).unwrap();
        assert_eq!(t.sent_to(9), vec![8, 3, 3]);
    }
}
