//! 系统自己知道的电量：很多蓝牙设备（妙控鼠标/键盘、带电池服务的蓝牙键鼠、部分手柄）
//! 会把电量报给系统，不需要逐个品牌写协议。只用来补漏：HID 驱动读到的同一设备不会重复显示。
//!
//! * macOS：`ioreg -r -l -k BatteryPercent` 列出所有带 BatteryPercent 属性的设备。
//! * Windows：已配对、已连接的蓝牙 LE 设备的标准电池服务（WinRT GATT），见 `system_windows.rs`。

use hidpp::battery::{Battery, ChargeState};

use super::{Ctx, Driver};
use crate::model::{DeviceInfo, Kind};

#[cfg(windows)]
#[path = "system_windows.rs"]
mod windows_ble;

#[derive(Default)]
pub struct SystemBattery {
    #[cfg(windows)]
    ble: windows_ble::WinBle,
}

impl Driver for SystemBattery {
    fn id(&self) -> &'static str {
        "system"
    }

    fn poll(&mut self, _ctx: &Ctx) -> Vec<DeviceInfo> {
        #[cfg(target_os = "macos")]
        {
            let Ok(out) = std::process::Command::new("/usr/sbin/ioreg").args(["-r", "-l", "-k", "BatteryPercent"]).output()
            else {
                return Vec::new();
            };
            parse_ioreg(&String::from_utf8_lossy(&out.stdout))
        }
        #[cfg(windows)]
        {
            self.ble.poll()
        }
        #[cfg(not(any(target_os = "macos", windows)))]
        Vec::new()
    }
}

/// 只有名字时按名字猜设备类型。
fn kind_from_name(name: &str) -> Kind {
    let lower = name.to_lowercase();
    if lower.contains("mouse") || lower.contains("trackpad") || name.contains("鼠标") {
        Kind::Mouse
    } else if lower.contains("keyboard") || name.contains("键盘") {
        Kind::Keyboard
    } else if lower.contains("controller") || lower.contains("gamepad") || name.contains("手柄") {
        Kind::Gamepad
    } else if lower.contains("headphone") || lower.contains("airpods") || lower.contains("headset") || name.contains("耳机") {
        Kind::Headset
    } else {
        Kind::Other
    }
}

/// 一个 ioreg 对象里我们关心的属性。
#[derive(Default)]
struct Entry {
    product: Option<String>,
    percent: Option<u8>,
    vid: Option<u16>,
    pid: Option<u16>,
    serial: Option<String>,
    address: Option<String>,
    charging: Option<bool>,
}

/// 解析 `ioreg -r -l -k BatteryPercent` 的文本输出。每个对象以 `+-o` 开头。
pub fn parse_ioreg(text: &str) -> Vec<DeviceInfo> {
    let mut entries: Vec<Entry> = Vec::new();
    for line in text.lines() {
        let t = line.trim_start_matches([' ', '|']).trim();
        if t.starts_with("+-o ") {
            entries.push(Entry::default());
            continue;
        }
        let Some(e) = entries.last_mut() else { continue };
        let Some((k, v)) = t.split_once(" = ") else { continue };
        let k = k.trim_matches('"');
        let s = v.trim().trim_matches('"').to_string();
        let num = || v.trim().parse::<i64>().ok();
        match k {
            "Product" if e.product.is_none() => e.product = Some(s),
            "BatteryPercent" => e.percent = num().and_then(|n| u8::try_from(n).ok()).filter(|n| *n <= 100),
            "VendorID" => e.vid = num().and_then(|n| u16::try_from(n).ok()),
            "ProductID" => e.pid = num().and_then(|n| u16::try_from(n).ok()),
            "SerialNumber" if !s.is_empty() => e.serial = Some(s),
            "DeviceAddress" if !s.is_empty() => e.address = Some(s),
            // BatteryStatusFlags：bit1 = 正在充电（Apple 外设）
            "BatteryStatusFlags" => e.charging = num().map(|n| n & 0x02 != 0),
            _ => {}
        }
    }

    let mut out: Vec<DeviceInfo> = Vec::new();
    for e in entries {
        let (Some(name), Some(percent)) = (e.product, e.percent) else { continue };
        let id = e.address.or(e.serial).unwrap_or_else(|| format!("{:04x}{:04x}{name}", e.vid.unwrap_or(0), e.pid.unwrap_or(0)));
        let key = format!("system:{}", crate::model::short_hash(&id));
        if out.iter().any(|d| d.key == key) {
            continue; // 同一设备在 ioreg 里常出现好几层
        }
        let kind = kind_from_name(&name);
        let state = match e.charging {
            Some(true) => ChargeState::Charging,
            Some(false) => ChargeState::Discharging,
            None => ChargeState::Unknown,
        };
        let mut d = DeviceInfo::basic("system", key, name.clone(), kind);
        d.model = format!("system:{:04x}:{:04x}", e.vid.unwrap_or(0), e.pid.unwrap_or(0));
        d.brand = if e.vid == Some(0x004C) || e.vid == Some(0x05AC) { "Apple".into() } else { String::new() };
        d.conn = "蓝牙".into();
        d.source = "系统提供".into();
        d.vid = e.vid;
        d.pid = e.pid;
        d.battery = Some(Battery { percent: Some(percent), level: None, state, millivolts: None });
        out.push(d);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ioreg_objects() {
        let text = r#"+-o AppleDeviceManagementHIDEventService  <class AppleDeviceManagementHIDEventService, id 0x100000abc>
  | {
  |   "Product" = "Magic Mouse"
  |   "VendorID" = 76
  |   "ProductID" = 617
  |   "BatteryPercent" = 63
  |   "BatteryStatusFlags" = 0
  |   "DeviceAddress" = "aa-bb-cc-dd-ee-ff"
  | }
  |
+-o AppleDeviceManagementHIDEventService  <class AppleDeviceManagementHIDEventService, id 0x100000abd>
  | {
  |   "Product" = "Magic Keyboard"
  |   "BatteryPercent" = 88
  |   "BatteryStatusFlags" = 3
  |   "VendorID" = 76
  | }
"#;
        let d = parse_ioreg(text);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].name, "Magic Mouse");
        assert_eq!(d[0].kind, Kind::Mouse);
        assert_eq!(d[0].battery.as_ref().unwrap().percent, Some(63));
        assert_eq!(d[0].vid, Some(76));
        assert_eq!(d[1].kind, Kind::Keyboard);
        assert_eq!(d[1].battery.as_ref().unwrap().state, ChargeState::Charging);
    }
}
