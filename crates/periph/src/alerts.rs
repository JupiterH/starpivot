//! 低电量提醒：每台设备每轮放电只提醒一次（myfinder 和 BatteryHub 都是这个规则）。
//! 充上电、或电量回升到阈值以上 10 个百分点后重新计数。

use std::collections::HashSet;

use hidpp::battery::ChargeState;

use crate::model::DeviceInfo;

pub struct LowBattery {
    /// 提醒阈值（百分比）；None 表示关闭。
    pub threshold: Option<u8>,
    notified: HashSet<String>,
}

impl LowBattery {
    pub fn new(threshold: Option<u8>) -> Self {
        Self { threshold, notified: HashSet::new() }
    }

    /// 看这一轮的读数，返回需要提醒的设备（设备 key、电量）。
    pub fn check(&mut self, devs: &[DeviceInfo]) -> Vec<(String, u8)> {
        let Some(limit) = self.threshold else { return Vec::new() };
        let mut out = Vec::new();
        for d in devs {
            // 离线设备的读数是旧的，不据此提醒
            let (true, Some(b)) = (d.online, d.battery.as_ref()) else { continue };
            let Some(pct) = b.percent else { continue };
            let charging = matches!(b.state, ChargeState::Charging | ChargeState::Full);
            if charging || pct >= limit.saturating_add(10) {
                self.notified.remove(&d.key);
            } else if pct <= limit && self.notified.insert(d.key.clone()) {
                out.push((d.key.clone(), pct));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Kind;
    use hidpp::battery::Battery;

    fn dev(pct: u8, state: ChargeState) -> DeviceInfo {
        let mut d = DeviceInfo::basic("test", "k".into(), "鼠标".into(), Kind::Mouse);
        d.battery = Some(Battery { percent: Some(pct), level: None, state, millivolts: None });
        d
    }

    #[test]
    fn once_per_discharge() {
        let mut a = LowBattery::new(Some(20));
        assert_eq!(a.check(&[dev(25, ChargeState::Discharging)]).len(), 0);
        assert_eq!(a.check(&[dev(20, ChargeState::Discharging)]), vec![("k".to_string(), 20)]);
        assert_eq!(a.check(&[dev(15, ChargeState::Discharging)]).len(), 0);
        // 充电后重新计数
        assert_eq!(a.check(&[dev(16, ChargeState::Charging)]).len(), 0);
        assert_eq!(a.check(&[dev(14, ChargeState::Discharging)]).len(), 1);
    }

    #[test]
    fn off_and_offline_never_notify() {
        assert!(LowBattery::new(None).check(&[dev(5, ChargeState::Discharging)]).is_empty());
        let mut d = dev(5, ChargeState::Discharging);
        d.online = false;
        assert!(LowBattery::new(Some(20)).check(&[d]).is_empty());
    }
}
