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

/// 设备出了问题、需要用户动手时的提示。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notice {
    /// 主页卡片上的一句短话；没把握的提示不占卡片，留空
    pub short: Option<String>,
    /// 设备详情里的完整说明
    pub text: String,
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
    /// 无线产品 ID（罗技接收器配对寄存器里的 wpid，知道时）。接在接收器后面的设备，`pid` 是接收器的。
    pub wpid: Option<u16>,
    pub battery: Option<Battery>,
    pub dpi: Option<Dpi>,
    pub rate: Option<Rate>,
    pub zones: Vec<LedZone>,
    /// 设备当前的灯效（读得回来时）。读不回的设备是 None，界面显示星枢上次设的灯效，并注明「上次由星枢设置」。
    pub effect: Option<Effect>,
    /// 剩余时间（或充满时间）估算，由 Hub 按电量历史填写；数据不够时为空。
    pub eta: Option<crate::history::Estimate>,
    /// 需要用户动手时的提示，由 Hub 按驱动的 [`crate::drivers::Driver::notices`] 填写。
    pub notice: Option<Notice>,
    /// 键盘的单键灯光（自定义灯色）；不支持的设备为空。
    pub key_lighting: Option<KeyLighting>,
    /// 这个型号有、但当前连接下还没实机验证过写入的功能（例如「单键灯色」）。
    /// 这些功能不给修改控件，界面说明原因。
    pub unverified: Vec<String>,
}

/// 键盘的单键灯光：键盘里能存几套自定义灯色、当前在不在用、用的是哪一套。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyLighting {
    /// 界面用的键位数据名，例如 "nj98"
    pub layout: String,
    /// 键盘里能存几套
    pub slots: u8,
    /// 当前灯效是不是自定义灯色
    pub active: bool,
    /// 当前用的是第几套（从 0 起）；没在用自定义灯色时是 0
    pub slot: u8,
    /// 自定义灯色的亮度，0–4
    pub brightness: u8,
    /// 矩阵顺序的键码（写法和界面键位数据一样，0 是空位）。界面没有这把键盘的键位数据时，按它画成方格
    pub matrix: Vec<u32>,
    /// 矩阵按列排时每列几个位置（容源 NJ98 是 6，正好是键盘的 6 行）；0 表示不知道，界面按每行 16 个排
    pub grid_rows: u8,
}

/// 一个键的颜色。`code` 和界面键位数据里的键码一样：普通键是 HID 键码，特殊键（Fn、旋钮等）是 4 字节编码。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyColor {
    pub code: u32,
    pub rgb: [u8; 3],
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
            wpid: None,
            battery: None,
            dpi: None,
            rate: None,
            zones: Vec::new(),
            effect: None,
            eta: None,
            notice: None,
            key_lighting: None,
            unverified: Vec::new(),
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
    /// 切到自定义灯色的第 `slot` 套（从 0 起），亮度 0–4。
    CustomLight {
        slot: u8,
        brightness: u8,
    },
    /// 改第 `slot` 套里一些键的颜色（黑色就是不亮）。
    KeyColors {
        slot: u8,
        colors: Vec<KeyColor>,
    },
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
