//! 0x8070 Color LED Effects 的编解码。

pub const FEATURE_COLOR_LED_EFFECTS: u16 = 0x8070;

pub const EFFECT_OFF: u16 = 0x0000;
pub const EFFECT_STATIC: u16 = 0x0001;
pub const EFFECT_CYCLE: u16 = 0x0003;
pub const EFFECT_BREATHE: u16 = 0x000A;

/// 区域支持的一种效果：index 是设备里的下标，id 是效果类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ZoneEffect {
    pub index: u8,
    pub id: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Effect {
    Off,
    Static {
        rgb: [u8; 3],
    },
    /// period_ms 是一次呼吸的时长；intensity 1..=100，0 表示 100。
    Breathe {
        rgb: [u8; 3],
        period_ms: u16,
        intensity: u8,
    },
    Cycle {
        period_ms: u16,
        intensity: u8,
    },
}

impl Effect {
    pub fn id(&self) -> u16 {
        match self {
            Effect::Off => EFFECT_OFF,
            Effect::Static { .. } => EFFECT_STATIC,
            Effect::Breathe { .. } => EFFECT_BREATHE,
            Effect::Cycle { .. } => EFFECT_CYCLE,
        }
    }

    /// 10 字节的效果参数。
    fn param_bytes(&self) -> [u8; 10] {
        let mut b = [0u8; 10];
        match *self {
            Effect::Off => {}
            Effect::Static { rgb } => b[0..3].copy_from_slice(&rgb),
            Effect::Breathe { rgb, period_ms, intensity } => {
                b[0..3].copy_from_slice(&rgb);
                b[3..5].copy_from_slice(&period_ms.to_be_bytes());
                b[6] = intensity;
            }
            Effect::Cycle { period_ms, intensity } => {
                b[5..7].copy_from_slice(&period_ms.to_be_bytes());
                b[7] = intensity;
            }
        }
        b
    }
}

/// getInfo（函数 0）的回包：几个灯区、能不能读当前灯效。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedInfo {
    pub zones: u8,
    /// 扩展能力最低位：设备支持函数 0x0E（读某个灯区当前的灯效），做法同 Solaar 的 LEDEffectsInfo
    pub readable: bool,
}

/// getInfo 回包：灯区数、非易失能力（2 字节）、扩展能力（2 字节）。回包短的老设备当成读不了。
pub fn decode_led_info(p: &[u8]) -> LedInfo {
    let ext = p.get(3..5).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
    LedInfo { zones: p.first().copied().unwrap_or(0), readable: ext & 0x0001 != 0 }
}

/// 函数 0x0E（读灯区当前灯效）的回包 → 灯效。回包和 setZoneEffect 的参数同一个布局：
/// 区域、效果下标、10 字节参数。不是这个区、下标不认识、回包太短时返回 None。
pub fn decode_zone_effect(zone: u8, supported: &[ZoneEffect], p: &[u8]) -> Option<Effect> {
    if p.len() < 12 || p[0] != zone {
        return None;
    }
    let id = supported.iter().find(|z| z.index == p[1])?.id;
    let b = &p[2..12];
    let rgb = [b[0], b[1], b[2]];
    match id {
        EFFECT_OFF => Some(Effect::Off),
        EFFECT_STATIC => Some(Effect::Static { rgb }),
        EFFECT_BREATHE => Some(Effect::Breathe { rgb, period_ms: u16::from_be_bytes([b[3], b[4]]), intensity: b[6] }),
        EFFECT_CYCLE => Some(Effect::Cycle { period_ms: u16::from_be_bytes([b[5], b[6]]), intensity: b[7] }),
        _ => None,
    }
}

/// getZoneEffectInfo（函数 2）的回包。
pub fn decode_zone_effect_info(p: &[u8]) -> ZoneEffect {
    ZoneEffect { index: p[1], id: u16::from_be_bytes([p[2], p[3]]) }
}

/// setZoneEffect（函数 3）的参数。区域不支持这个效果时返回 None。
pub fn set_zone_effect_params(zone: u8, supported: &[ZoneEffect], effect: &Effect) -> Option<Vec<u8>> {
    let ze = supported.iter().find(|z| z.id == effect.id())?;
    let mut v = vec![zone, ze.index];
    v.extend_from_slice(&effect.param_bytes());
    Some(v)
}
