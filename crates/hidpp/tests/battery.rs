//! 电量解码测试。期望值来自 Solaar hidpp20.py 的 decipher_battery_* 和
//! estimate_battery_level_percentage 的电压对照表。

use hidpp::battery::*;

#[test]
fn unified_battery_reports_percent() {
    // 0x1004 getStatus：55%，等级位 GOOD(0x04)，状态 0=放电
    let b = decode_unified(&[0x37, 0x04, 0x00, 0x00]);
    assert_eq!(b.percent, Some(55));
    assert_eq!(b.state, ChargeState::Discharging);
}

#[test]
fn unified_battery_without_percent_falls_back_to_level() {
    // 有些设备百分比填 0，只给等级位：0x02 = LOW
    let b = decode_unified(&[0x00, 0x02, 0x00, 0x00]);
    assert_eq!(b.percent, None);
    assert_eq!(b.level, Some(Level::Low));
}

#[test]
fn battery_status_charging() {
    // 0x1000：50%，下一档 20%，状态 1=充电
    let b = decode_status(&[0x32, 0x14, 0x01]);
    assert_eq!(b.percent, Some(50));
    assert_eq!(b.state, ChargeState::Charging);
}

#[test]
fn battery_voltage_interpolates_percent() {
    // 0x1001：3827 mV，放电。对照表 3811→50%、3859→60%，插值得 53%
    let b = decode_voltage(&[0x0E, 0xF3, 0x00]);
    assert_eq!(b.millivolts, Some(3827));
    assert_eq!(b.percent, Some(53));
    assert_eq!(b.state, ChargeState::Discharging);
}

#[test]
fn battery_voltage_full_while_plugged() {
    // 标志位 bit7=外接电源，低 2 位 1=充满
    let b = decode_voltage(&[0x10, 0x68, 0x81]); // 4200 mV
    assert_eq!(b.percent, Some(100));
    assert_eq!(b.state, ChargeState::Full);
}

#[test]
fn voltage_table_edges() {
    assert_eq!(voltage_to_percent(3500), 0);
    assert_eq!(voltage_to_percent(3400), 0);
    assert_eq!(voltage_to_percent(4186), 100);
    assert_eq!(voltage_to_percent(3717), 20);
}
