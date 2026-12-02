//! 对一个 HID++ 2.0 设备的高层操作：查功能、读电量、DPI、灯光。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::battery::{self, Battery};
use crate::codec::{parse_reply, Reply, Request, SW_ID};
use crate::dpi::{self, DpiChoices};
use crate::led::{self, Effect, ZoneEffect};

pub const FEATURE_ROOT: u16 = 0x0000;
pub const FEATURE_DEVICE_NAME: u16 = 0x0005;
pub const FEATURE_REPORT_RATE: u16 = 0x8060;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceKind {
    Mouse,
    Keyboard,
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

    pub fn request(&self, feature_index: u8, function: u8, params: &[u8]) -> Result<Vec<u8>> {
        self.request_timeout(feature_index, function, params, Duration::from_millis(1500))
    }

    fn request_timeout(&self, feature_index: u8, function: u8, params: &[u8], timeout: Duration) -> Result<Vec<u8>> {
        let req = Request::new(self.index, feature_index, function, params);
        let bytes = if self.transport.long_only() { req.to_bytes_long(SW_ID) } else { req.to_bytes(SW_ID) };
        self.transport.write(&bytes)?;
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            if let Some(raw) = self.transport.read(left)? {
                match parse_reply(&req, SW_ID, &raw) {
                    Reply::Ok(p) => return Ok(p),
                    Reply::Error(e) => return Err(Error::Device(e)),
                    Reply::Unrelated => {}
                }
            }
        }
    }

    /// 根功能 ping：设备在线并支持 HID++ 2.0 时返回 (主版本, 次版本)。
    pub fn ping(&self) -> Result<(u8, u8)> {
        let p = self.request_timeout(0, 1, &[0, 0, 0x5A], Duration::from_millis(600))?;
        Ok((p[0], p[1]))
    }

    /// 查功能号在这台设备上的索引，结果会缓存。
    pub fn feature(&mut self, id: u16) -> Result<u8> {
        if id == FEATURE_ROOT {
            return Ok(0);
        }
        if let Some(&i) = self.features.get(&id) {
            return Ok(i);
        }
        let p = self.request(0, 0, &id.to_be_bytes())?;
        if p[0] == 0 {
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

    /// 依次尝试 0x1004、0x1000、0x1001 三种电池功能。
    pub fn battery(&mut self) -> Result<Battery> {
        if self.has(battery::FEATURE_UNIFIED_BATTERY) {
            let fi = self.feature(battery::FEATURE_UNIFIED_BATTERY)?;
            return Ok(battery::decode_unified(&self.request(fi, 1, &[])?));
        }
        if self.has(battery::FEATURE_BATTERY_STATUS) {
            let fi = self.feature(battery::FEATURE_BATTERY_STATUS)?;
            return Ok(battery::decode_status(&self.request(fi, 0, &[])?));
        }
        let fi = self.feature(battery::FEATURE_BATTERY_VOLTAGE)?;
        Ok(battery::decode_voltage(&self.request(fi, 0, &[])?))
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
}
