//! 0x2201 Adjustable DPI 的编解码。

pub const FEATURE_ADJUSTABLE_DPI: u16 = 0x2201;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub enum DpiChoices {
    Range { min: u16, max: u16, step: u16 },
    List(Vec<u16>),
}

/// getSensorDpiList（函数 1）的回包：传感器号 + 一串大端 u16，0 结尾。
/// 大于 0xE000 的值表示步进（值 - 0xE000）。
pub fn decode_dpi_list(p: &[u8]) -> DpiChoices {
    let mut values = Vec::new();
    let mut step = None;
    for pair in p[1..].chunks_exact(2) {
        let v = u16::from_be_bytes([pair[0], pair[1]]);
        if v == 0 {
            break;
        }
        if v > 0xE000 {
            step = Some(v - 0xE000);
        } else {
            values.push(v);
        }
    }
    match step {
        Some(step) if !values.is_empty() => DpiChoices::Range {
            min: *values.iter().min().unwrap(),
            max: *values.iter().max().unwrap(),
            step,
        },
        _ => DpiChoices::List(values),
    }
}

/// getSensorDpi（函数 2）的回包：(当前 DPI, 默认 DPI)。
pub fn decode_current_dpi(p: &[u8]) -> (u16, u16) {
    (u16::from_be_bytes([p[1], p[2]]), u16::from_be_bytes([p[3], p[4]]))
}

/// setSensorDpi（函数 3）的参数。
pub fn set_dpi_params(sensor: u8, dpi: u16) -> Vec<u8> {
    let [hi, lo] = dpi.to_be_bytes();
    vec![sensor, hi, lo]
}
