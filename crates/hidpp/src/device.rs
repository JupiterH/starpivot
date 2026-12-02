//! 对一个 HID++ 2.0 设备的高层操作：查功能、读电量、DPI、灯光。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::battery::{self, Battery};
use crate::codec::{next_sw_id, parse_register_reply, parse_reply, register_request, Reply, Request};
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
        let p = self.request_timeout(0, 1, &[0, 0, 0x5A], PING_TIMEOUT_FIRST)?;
        Ok((p[0], p[1]))
    }

    /// ping 一次并按回应分类：在线、睡着、关机、空槽位、老协议。
    pub fn probe(&self, timeout: Duration) -> Result<Presence> {
        match self.request_timeout(0, 1, &[0, 0, 0x5A], timeout) {
            Ok(p) => Ok(Presence::Online(p[0], p[1])),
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
        let p = self.request(fi, 0, &[])?;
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
        let p = self.request(0, 0, &id.to_be_bytes())?;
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
        let len = self.request(fi, 0, &[])?[0] as usize;
        let mut name = Vec::with_capacity(len);
        while name.len() < len {
            let chunk = self.request(fi, 1, &[name.len() as u8])?;
            let take = (len - name.len()).min(chunk.len());
            name.extend_from_slice(&chunk[..take]);
        }
        Ok(String::from_utf8_lossy(&name).trim_end_matches('\0').to_string())
    }

    /// 设备类型（DEVICE_NAME 函数 2）：0 键盘、3 鼠标、4 触控板、5 轨迹球……
    pub fn kind(&mut self) -> Result<DeviceKind> {
        let fi = self.feature(FEATURE_DEVICE_NAME)?;
        Ok(match self.request(fi, 2, &[])?[0] {
            0x00 | 0x02 => DeviceKind::Keyboard,
            0x03 | 0x04 | 0x05 => DeviceKind::Mouse,
            0x08 => DeviceKind::Headset,
            _ => DeviceKind::Other,
        })
    }

    /// 回报率（0x8060）：(支持的 Hz 列表, 当前 Hz)。
    /// 列表是位图：第 i 位为 1 表示支持 (i+1) ms 的间隔。
    pub fn report_rate(&mut self) -> Result<(Vec<u16>, u16)> {
        let fi = self.feature(FEATURE_REPORT_RATE)?;
        let flags = self.request(fi, 0, &[])?[0];
        let list = (0..8).rev().filter(|i| flags & (1 << i) != 0).map(|i| 1000 / (i as u16 + 1)).collect();
        let ms = self.request(fi, 1, &[0])?[0].max(1);
        Ok((list, 1000 / ms as u16))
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
            return Ok(battery::decode_unified(&self.request(fi, 1, &[])?));
        }
        if self.has(battery::FEATURE_BATTERY_STATUS) {
            let fi = self.feature(battery::FEATURE_BATTERY_STATUS)?;
            return Ok(battery::decode_status(&self.request(fi, 0, &[])?));
        }
        if self.has(battery::FEATURE_BATTERY_VOLTAGE) {
            let fi = self.feature(battery::FEATURE_BATTERY_VOLTAGE)?;
            return Ok(battery::decode_voltage(&self.request(fi, 0, &[])?));
        }
        let fi = self.feature(battery::FEATURE_ADC_MEASUREMENT)?;
        battery::decode_adc(&self.request(fi, 0, &[])?).ok_or(Error::Unsupported(battery::FEATURE_ADC_MEASUREMENT))
    }

    /// (可选值, 当前 DPI, 默认 DPI)，只看第一个传感器。
    pub fn dpi(&mut self) -> Result<(DpiChoices, u16, u16)> {
        let fi = self.feature(dpi::FEATURE_ADJUSTABLE_DPI)?;
        let choices = dpi::decode_dpi_list(&self.request(fi, 1, &[0])?);
        let (cur, def) = dpi::decode_current_dpi(&self.request(fi, 2, &[0])?);
        Ok((choices, cur, def))
    }

    pub fn set_dpi(&mut self, value: u16) -> Result<()> {
        let fi = self.feature(dpi::FEATURE_ADJUSTABLE_DPI)?;
        self.request(fi, 3, &dpi::set_dpi_params(0, value))?;
        Ok(())
    }

    pub fn led_zones(&mut self) -> Result<Vec<LedZone>> {
        let fi = self.feature(led::FEATURE_COLOR_LED_EFFECTS)?;
        let count = self.request(fi, 0, &[])?[0];
        let mut zones = Vec::new();
        for z in 0..count {
            let info = self.request(fi, 1, &[z, 0xFF, 0x00])?;
            let location = u16::from_be_bytes([info[1], info[2]]);
            let n = info[3];
            let mut effects = Vec::new();
            for e in 0..n {
                effects.push(led::decode_zone_effect_info(&self.request(fi, 2, &[z, e, 0x00])?));
            }
            zones.push(LedZone { zone: z, location, effects });
        }
        Ok(zones)
    }

    /// 设置灯效。会先把灯光切到"软件控制"，否则板载配置会覆盖。
    pub fn set_effect(&mut self, zone: &LedZone, effect: &Effect) -> Result<()> {
        let fi = self.feature(led::FEATURE_COLOR_LED_EFFECTS)?;
        let params =
            led::set_zone_effect_params(zone.zone, &zone.effects, effect).ok_or(Error::EffectUnsupported(zone.zone))?;
        self.request(fi, 8, &[0x01])?;
        self.request(fi, 3, &params)?;
        Ok(())
    }

    /// 给全部灯区设同一个灯效：先检查每个区都支持，再切到软件控制，最后逐区设置。
    /// 有任何一个区不支持就一条都不发，不会只改一半。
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
