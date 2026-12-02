//! 电量回包解码，支持三种电池功能：
//! 0x1000 Battery Status、0x1001 Battery Voltage、0x1004 Unified Battery。

pub const FEATURE_BATTERY_STATUS: u16 = 0x1000;
pub const FEATURE_BATTERY_VOLTAGE: u16 = 0x1001;
pub const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;
/// G 系列耳机的 ADC 电压测量（HeadsetControl）。
pub const FEATURE_ADC_MEASUREMENT: u16 = 0x1F20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum ChargeState {
    Discharging,
    Charging,
    Full,
    Error,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Level {
    Critical,
    Low,
    Good,
    Full,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Battery {
    pub percent: Option<u8>,
    /// 设备只给粗略档位时用这个。
    pub level: Option<Level>,
    pub state: ChargeState,
    pub millivolts: Option<u16>,
}

/// 0x1000 和 0x1004 共用的状态字节。
fn status_byte(b: u8) -> ChargeState {
    match b {
        0x00 => ChargeState::Discharging,
        0x01 | 0x02 | 0x04 => ChargeState::Charging, // 充电、快充满、慢充
        0x03 => ChargeState::Full,
        0x05 | 0x06 => ChargeState::Error, // 电池无效、温度异常
        _ => ChargeState::Unknown,
    }
}

/// 0x1004 Unified Battery，getStatus（函数 1）的回包。
pub fn decode_unified(p: &[u8]) -> Battery {
    let level = match p[1] {
        x if x & 0x08 != 0 => Some(Level::Full),
        x if x & 0x04 != 0 => Some(Level::Good),
        x if x & 0x02 != 0 => Some(Level::Low),
        x if x & 0x01 != 0 => Some(Level::Critical),
        _ => None,
    };
    Battery {
        percent: (p[0] != 0).then_some(p[0]),
        level,
        state: status_byte(p[2]),
        millivolts: None,
    }
}

/// 0x1000 Battery Status，函数 0 的回包。
pub fn decode_status(p: &[u8]) -> Battery {
    Battery {
        percent: (p[0] != 0).then_some(p[0]),
        level: None,
        state: status_byte(p[2]),
        millivolts: None,
    }
}

/// 0x1001 Battery Voltage，函数 0 的回包：电压（mV，大端）+ 标志位。
pub fn decode_voltage(p: &[u8]) -> Battery {
    let mv = u16::from_be_bytes([p[0], p[1]]);
    let flags = p[2];
    let state = if flags & 0x80 != 0 {
        match flags & 0x03 {
            0x01 => ChargeState::Full,
            0x00 => ChargeState::Charging,
            _ => ChargeState::Unknown,
        }
    } else {
        ChargeState::Discharging
    };
    Battery { percent: Some(voltage_to_percent(mv)), level: None, state, millivolts: Some(mv) }
}

/// 0x1F20 ADC Measurement，函数 0 的回包：电压（mV，大端）+ 标志位。
/// 标志位 bit0 = 耳机已连接，bit1 = 充电中。耳机没连接时返回 None。
pub fn decode_adc(p: &[u8]) -> Option<Battery> {
    let mv = u16::from_be_bytes([p[0], p[1]]);
    if p[2] & 0x01 == 0 || mv < 2500 {
        return None;
    }
    let state = if p[2] & 0x02 != 0 { ChargeState::Charging } else { ChargeState::Discharging };
    Some(Battery { percent: Some(voltage_to_percent(mv)), level: None, state, millivolts: Some(mv) })
}

/// 锂电池电压到百分比的近似换算（对照表来自 Solaar）。
const VOLTAGE_TABLE: [(u16, u8); 13] = [
    (4186, 100),
    (4067, 90),
    (3989, 80),
    (3922, 70),
    (3859, 60),
    (3811, 50),
    (3778, 40),
    (3751, 30),
    (3717, 20),
    (3671, 10),
    (3646, 5),
    (3579, 2),
    (3500, 0),
];

pub fn voltage_to_percent(mv: u16) -> u8 {
    let (top_v, top_p) = VOLTAGE_TABLE[0];
    let (bot_v, bot_p) = VOLTAGE_TABLE[VOLTAGE_TABLE.len() - 1];
    if mv >= top_v {
        return top_p;
    }
    if mv <= bot_v {
        return bot_p;
    }
    for w in VOLTAGE_TABLE.windows(2) {
        let ((vh, ph), (vl, pl)) = (w[0], w[1]);
        if (vl..=vh).contains(&mv) {
            let t = f64::from(mv - vl) / f64::from(vh - vl);
            return (f64::from(pl) + f64::from(ph - pl) * t).round() as u8;
        }
    }
    0
}
