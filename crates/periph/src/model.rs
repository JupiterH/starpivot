//! 所有驱动共用的设备模型，也是发给前端的 JSON 结构。

use hidpp::battery::Battery;
use hidpp::device::LedZone;
use hidpp::dpi::DpiChoices;
use hidpp::led::Effect;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Mouse,
    Keyboard,
    Headset,
    Gamepad,
    Other,
}

impl Kind {
    pub fn parse(s: &str) -> Kind {
        match s {
            "mouse" => Kind::Mouse,
            "keyboard" => Kind::Keyboard,
            "headset" => Kind::Headset,
            "gamepad" => Kind::Gamepad,
            _ => Kind::Other,
        }
    }

    /// 中文类型名，用来拼「2.4G 键盘」这类不含品牌的名字。
    pub fn label(self) -> &'static str {
        match self {
            Kind::Mouse => "鼠标",
            Kind::Keyboard => "键盘",
            Kind::Headset => "耳机",
            Kind::Gamepad => "手柄",
            Kind::Other => "设备",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Dpi {
    pub current: u16,
    pub default: u16,
    pub choices: DpiChoices,
}

#[derive(Debug, Clone, Serialize)]
pub struct Rate {
    pub current: u16,
    pub choices: Vec<u16>,
    /// 能不能从主机改。罗技鼠标处在板载配置模式时为 false：只显示当前值，不给选项。
    pub writable: bool,
}

/// 一台设备的一次读数。
#[derive(Debug, Clone, Serialize)]
pub struct DeviceInfo {
    /// 设备的稳定标识，前端用它指定设备、记昵称。换接收器、换线连时尽量不变。
    pub key: String,
    /// 读这台设备的驱动，例如 "logitech"、"playstation"、"families"、"system"。
    pub driver: &'static str,
    /// 型号 id，例如 "logitech:pro-wireless"，前端用来找设备图。
    pub model: String,
    pub kind: Kind,
    pub brand: String,
    pub name: String,
    /// 连接方式，例如 "LIGHTSPEED 接收器"、"蓝牙"、"USB"。
    pub conn: String,
    /// 这一轮有没有回应。false 表示已配对但在睡觉或关机，界面显示成灰色，读数是上次的。
    pub online: bool,
    /// 最后一次读到数据的时间（Unix 秒）。
    pub seen_at: u64,
    /// 读数从哪来、可信度如何，例如 "HID++"、"系统蓝牙"、"社区数据（未实机验证）"。
    pub source: String,
    /// USB / 蓝牙的厂商 ID 和产品 ID（知道时）。
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub battery: Option<Battery>,
    pub dpi: Option<Dpi>,
    pub rate: Option<Rate>,
    pub zones: Vec<LedZone>,
    /// 剩余时间（或充满时间）估算，由 Hub 按电量历史填写；数据不够时为空。
    pub eta: Option<crate::history::Estimate>,
}

impl DeviceInfo {
    /// 只有电量的设备（大部分驱动都是这样）。
    pub fn basic(driver: &'static str, key: String, name: String, kind: Kind) -> Self {
        Self {
            key,
            driver,
            model: String::new(),
            kind,
            brand: String::new(),
            name,
            conn: String::new(),
            online: true,
            seen_at: now(),
            source: String::new(),
            vid: None,
            pid: None,
            battery: None,
            dpi: None,
            rate: None,
            zones: Vec::new(),
            eta: None,
        }
    }
}

/// 前端能改的设置。
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Setting {
    Dpi(u16),
    ReportRate(u16),
    Effect(Effect),
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 把任意字符串压成短的十六进制摘要，用在 key 里区分物理接口（不暴露原始路径）。
pub fn short_hash(s: &str) -> String {
    // FNV-1a，够用来区分同一台电脑上的几个接口
    let mut h: u32 = 0x811C_9DC5;
    for b in s.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}
