//! DPI（0x2201）和灯光（0x8070）的编解码测试。
//! DPI 格式来自 libratbag hidpp20_adjustable_dpi_*；
//! 灯光参数布局来自 Solaar 的 LEDEffects 表和 LEDZoneInfo.to_command。

use hidpp::dpi::*;
use hidpp::led::*;

#[test]
fn dpi_range_list() {
    // 传感器 0：100 起、步进 50（0xE000+50）、最大 25600
    let p = [0x00, 0x00, 0x64, 0xE0, 0x32, 0x64, 0x00, 0x00, 0x00];
    assert_eq!(decode_dpi_list(&p), DpiChoices::Range { min: 100, max: 25600, step: 50 });
}

#[test]
fn dpi_discrete_list() {
    let p = [0x00, 0x01, 0x90, 0x03, 0x20, 0x06, 0x40, 0x00, 0x00];
    assert_eq!(decode_dpi_list(&p), DpiChoices::List(vec![400, 800, 1600]));
}

#[test]
fn dpi_current_and_default() {
    // getSensorDpi：当前 1600，默认 800
    assert_eq!(decode_current_dpi(&[0x00, 0x06, 0x40, 0x03, 0x20]), (1600, 800));
}

#[test]
fn set_dpi_request_params() {
    assert_eq!(set_dpi_params(0, 3200), vec![0x00, 0x0C, 0x80]);
}

fn gpw_like_zone() -> Vec<ZoneEffect> {
    // 假设区域 0 支持：0 关、1 常亮、2 循环、3 呼吸（设备自己报的顺序）
    vec![
        ZoneEffect { index: 0, id: EFFECT_OFF },
        ZoneEffect { index: 1, id: EFFECT_STATIC },
        ZoneEffect { index: 2, id: EFFECT_CYCLE },
        ZoneEffect { index: 3, id: EFFECT_BREATHE },
    ]
}

#[test]
fn static_color_command() {
    let cmd = set_zone_effect_params(0, &gpw_like_zone(), &Effect::Static { rgb: [0xFF, 0x00, 0x00] }).unwrap();
    // 区域 0、效果下标 1、颜色 FF0000、其余补零（共 12 字节）
    assert_eq!(cmd, vec![0x00, 0x01, 0xFF, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn breathe_command_uses_period_and_intensity() {
    let e = Effect::Breathe { rgb: [0x00, 0xFF, 0x00], period_ms: 5000, intensity: 100 };
    let cmd = set_zone_effect_params(0, &gpw_like_zone(), &e).unwrap();
    // 颜色@0、周期@3-4（大端）、波形@5、亮度@6
    assert_eq!(cmd, vec![0x00, 0x03, 0x00, 0xFF, 0x00, 0x13, 0x88, 0x00, 100, 0, 0, 0]);
}

#[test]
fn cycle_command() {
    let e = Effect::Cycle { period_ms: 10000, intensity: 50 };
    let cmd = set_zone_effect_params(0, &gpw_like_zone(), &e).unwrap();
    // 周期@5-6、亮度@7
    assert_eq!(cmd, vec![0x00, 0x02, 0, 0, 0, 0, 0, 0x27, 0x10, 50, 0, 0]);
}

#[test]
fn unsupported_effect_is_rejected() {
    let zone = vec![ZoneEffect { index: 0, id: EFFECT_OFF }];
    assert!(set_zone_effect_params(0, &zone, &Effect::Static { rgb: [1, 2, 3] }).is_none());
}

#[test]
fn decode_effect_info() {
    // getZoneEffectInfo 回包：区域 0、下标 3、效果 ID 0x000A、能力、周期
    let p = [0x00, 0x03, 0x00, 0x0A, 0x00, 0x00, 0x00, 0x00];
    assert_eq!(decode_zone_effect_info(&p), ZoneEffect { index: 3, id: EFFECT_BREATHE });
}

#[test]
fn info_says_whether_zone_effects_can_be_read() {
    // getInfo 回包：灯区数、非易失能力（2 字节）、扩展能力（2 字节，最低位 = 能读当前灯效，同 Solaar）
    assert_eq!(decode_led_info(&[0x02, 0x00, 0x00, 0x00, 0x01]), LedInfo { zones: 2, readable: true });
    assert_eq!(decode_led_info(&[0x01, 0x00, 0x07, 0x00, 0x00]), LedInfo { zones: 1, readable: false });
    // 老设备回包只有灯区数：当成读不了
    assert_eq!(decode_led_info(&[0x01]), LedInfo { zones: 1, readable: false });
}

#[test]
fn current_zone_effect_decodes_back_to_what_was_written() {
    // 函数 0x0E 的回包和 setZoneEffect 的参数同一个布局：区域、效果下标、10 字节参数
    for e in [
        Effect::Off,
        Effect::Static { rgb: [0xDB, 0x70, 0x9D] },
        Effect::Breathe { rgb: [0x00, 0xFF, 0x00], period_ms: 5000, intensity: 100 },
        Effect::Cycle { period_ms: 10000, intensity: 50 },
    ] {
        let reply = set_zone_effect_params(0, &gpw_like_zone(), &e).unwrap();
        assert_eq!(decode_zone_effect(0, &gpw_like_zone(), &reply), Some(e));
    }
    // 回的不是这个区、下标不认识、回包太短：都算读不出来
    let reply = set_zone_effect_params(1, &gpw_like_zone(), &Effect::Off).unwrap();
    assert_eq!(decode_zone_effect(0, &gpw_like_zone(), &reply), None);
    assert_eq!(decode_zone_effect(0, &gpw_like_zone(), &[0x00, 0x09, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), None);
    assert_eq!(decode_zone_effect(0, &gpw_like_zone(), &[0x00, 0x01, 0xFF]), None);
}
