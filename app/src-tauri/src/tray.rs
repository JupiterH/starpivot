//! 托盘条目：通知区里每台设备一个电量图标，这里决定显示哪几台、图标上写什么、用哪种样式。
//! 只有数据，不画图标；画图标和托盘卡片在 tray_win.rs。

use std::collections::BTreeMap;

use hidpp::battery::{ChargeState, Level};
use periph::DeviceInfo;

/// 托盘上一台设备的图标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayEntry {
    pub key: String,
    /// 图标上画的字，例如 "80"。
    pub text: String,
    pub status: TrayStatus,
}

/// 图标的样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    Normal,
    /// 在充电，或已充满但还插着线。
    Charging,
    /// 没在充电，电量不高于低电量提醒的阈值。
    Low,
    /// 这一轮没回应（睡眠或关机），显示的是上次的读数。
    Offline,
    /// 没有电池读数的有线设备（用户手动选了才显示）。
    Wired,
}

/// 用户对托盘的设置。
pub struct TrayPrefs<'a> {
    /// 用户手动选过的设备：key → 显示 / 不显示。没选过的设备按默认规则。
    pub chosen: &'a BTreeMap<String, bool>,
    /// 电量不高于这个百分比算低电量。
    pub low_at: u8,
}

/// 托盘上显示哪些设备，按设备列表的顺序。
///
/// 默认显示所有有电量读数的设备（离线的也显示，用离线样式）；没有电池的有线设备默认不显示。
/// 用户手动选过的设备按用户的选择。
pub fn entries(devs: &[DeviceInfo], prefs: &TrayPrefs) -> Vec<TrayEntry> {
    devs.iter()
        .filter(|d| prefs.chosen.get(&d.key).copied().unwrap_or(d.battery.is_some()))
        .filter_map(|d| {
            let Some(b) = d.battery.as_ref() else {
                let status = if d.online { TrayStatus::Wired } else { TrayStatus::Offline };
                return Some(TrayEntry { key: d.key.clone(), text: "线".into(), status });
            };
            // 只报档位的设备：图标上写一个字；「低」「很低」都算低电量
            let (text, low) = match (b.percent, b.level) {
                (Some(pct), _) => (pct.to_string(), pct <= prefs.low_at),
                (None, Some(Level::Full)) => ("高".into(), false),
                (None, Some(Level::Good)) => ("中".into(), false),
                (None, Some(Level::Low | Level::Critical)) => ("低".into(), true),
                (None, None) => return None,
            };
            let status = match b.state {
                _ if !d.online => TrayStatus::Offline,
                ChargeState::Charging | ChargeState::Full => TrayStatus::Charging,
                _ if low => TrayStatus::Low,
                _ => TrayStatus::Normal,
            };
            Some(TrayEntry { key: d.key.clone(), text, status })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hidpp::battery::Battery;
    use periph::model::Kind;

    fn mouse(key: &str, pct: u8, state: ChargeState) -> DeviceInfo {
        let mut d = DeviceInfo::basic("test", key.into(), format!("鼠标 {key}"), Kind::Mouse);
        d.battery = Some(Battery { percent: Some(pct), level: None, state, millivolts: None });
        d
    }

    fn entries_of(devs: &[DeviceInfo]) -> Vec<TrayEntry> {
        entries(devs, &TrayPrefs { chosen: &BTreeMap::new(), low_at: 20 })
    }

    fn entry(key: &str, text: &str, status: TrayStatus) -> TrayEntry {
        TrayEntry { key: key.into(), text: text.into(), status }
    }

    #[test]
    fn a_discharging_device_shows_its_percent() {
        assert_eq!(entries_of(&[mouse("a", 80, ChargeState::Discharging)]), [entry("a", "80", TrayStatus::Normal)]);
    }

    #[test]
    fn charging_and_full_on_cable_use_the_charging_style() {
        let devs = [mouse("a", 40, ChargeState::Charging), mouse("b", 100, ChargeState::Full)];
        assert_eq!(entries_of(&devs), [entry("a", "40", TrayStatus::Charging), entry("b", "100", TrayStatus::Charging)]);
    }

    #[test]
    fn at_or_below_the_alert_threshold_is_low_unless_charging() {
        let devs = [
            mouse("a", 20, ChargeState::Discharging),
            mouse("b", 21, ChargeState::Discharging),
            mouse("c", 5, ChargeState::Charging),
        ];
        let got = entries(&devs, &TrayPrefs { chosen: &BTreeMap::new(), low_at: 20 });
        assert_eq!(
            got,
            [entry("a", "20", TrayStatus::Low), entry("b", "21", TrayStatus::Normal), entry("c", "5", TrayStatus::Charging)]
        );
    }

    #[test]
    fn an_offline_device_keeps_its_last_reading_in_the_offline_style() {
        let mut low = mouse("a", 10, ChargeState::Discharging);
        low.online = false;
        let mut charging = mouse("b", 60, ChargeState::Charging);
        charging.online = false;
        assert_eq!(entries_of(&[low, charging]), [entry("a", "10", TrayStatus::Offline), entry("b", "60", TrayStatus::Offline)]);
    }

    #[test]
    fn a_device_reporting_only_a_level_shows_it_in_one_character() {
        let with_level = |key: &str, level| {
            let mut d = mouse(key, 0, ChargeState::Discharging);
            d.battery = Some(Battery { percent: None, level: Some(level), state: ChargeState::Discharging, millivolts: None });
            d
        };
        let devs = [
            with_level("a", Level::Full),
            with_level("b", Level::Good),
            with_level("c", Level::Low),
            with_level("d", Level::Critical),
        ];
        assert_eq!(
            entries_of(&devs),
            [
                entry("a", "高", TrayStatus::Normal),
                entry("b", "中", TrayStatus::Normal),
                entry("c", "低", TrayStatus::Low),
                entry("d", "低", TrayStatus::Low)
            ]
        );
    }

    #[test]
    fn a_device_the_user_turned_off_is_not_shown() {
        let devs = [mouse("a", 80, ChargeState::Discharging), mouse("b", 70, ChargeState::Discharging)];
        let chosen = BTreeMap::from([("a".to_string(), false), ("b".to_string(), true)]);
        assert_eq!(entries(&devs, &TrayPrefs { chosen: &chosen, low_at: 20 }), [entry("b", "70", TrayStatus::Normal)]);
    }

    #[test]
    fn a_wired_device_without_battery_shows_only_when_the_user_picked_it() {
        let wired = |key: &str, online| {
            let mut d = DeviceInfo::basic("test", key.into(), "有线键盘".into(), Kind::Keyboard);
            d.online = online;
            d
        };
        let devs = [wired("a", true), wired("b", true), wired("c", false)];
        assert_eq!(entries_of(&devs), []);
        let chosen = BTreeMap::from([("a".to_string(), true), ("c".to_string(), true)]);
        assert_eq!(
            entries(&devs, &TrayPrefs { chosen: &chosen, low_at: 20 }),
            [entry("a", "线", TrayStatus::Wired), entry("c", "线", TrayStatus::Offline)]
        );
    }
}
