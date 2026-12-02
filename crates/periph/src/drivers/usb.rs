//! USB 有线外设：没有电池、也没有专用驱动的有线鼠标、键盘、耳机、手柄，也列出来，
//! 让「我的设备」是完整的。只看系统枚举出来的 HID 信息，**不打开设备、不发任何命令**。
//!
//! * 同一台设备的多个 HID 接口按 VID/PID（和序列号）合并成一台；
//! * 类型按标准用途判断：通用桌面页的鼠标（0x01/0x02）、键盘（0x01/0x06）、摇杆和手柄（0x01/0x04、0x05）。
//!   键盘常带一个鼠标集合（鼠标键），游戏鼠标也常带键盘集合（宏），两样都有时看编号最小的接口；
//! * 只有媒体键（0x0C/0x01）的设备多半是耳机或声卡：名字像耳机就当耳机，否则当「外设」；
//! * 跳过：无线接收器（名字里有 Receiver、Wireless、2.4G 等，它连的设备由别的驱动显示）、
//!   只有厂商自定义用途的设备（灯光控制器之类）、不是 USB 总线的设备（系统虚拟设备、蓝牙）；
//! * 和系统电量一样只补漏：前面的驱动已经读到的同一设备（VID/PID 相同）不会重复显示（见 Hub）。

use std::collections::BTreeMap;

use hidapi::BusType;

use super::{Ctx, Driver};
use crate::model::{DeviceInfo, Kind, short_hash};

pub struct Usb;

impl Driver for Usb {
    fn id(&self) -> &'static str {
        "usb"
    }

    fn poll(&mut self, ctx: &Ctx) -> Vec<DeviceInfo> {
        let mut groups: BTreeMap<(u16, u16, String), Group> = BTreeMap::new();
        for info in ctx.api.device_list() {
            if !matches!(info.bus_type(), BusType::Usb) {
                continue;
            }
            let serial = info.serial_number().unwrap_or("").trim().to_string();
            let g = groups.entry((info.vendor_id(), info.product_id(), serial)).or_default();
            g.collections.push(Collection { interface: info.interface_number(), page: info.usage_page(), usage: info.usage() });
            if g.product.is_empty() {
                g.product = info.product_string().unwrap_or("").trim().to_string();
            }
            if g.manufacturer.is_empty() {
                g.manufacturer = info.manufacturer_string().unwrap_or("").trim().to_string();
            }
        }
        groups.into_iter().filter_map(|((vid, pid, serial), g)| describe(vid, pid, &serial, &g)).collect()
    }
}

#[derive(Debug, Clone, Copy)]
struct Collection {
    interface: i32,
    page: u16,
    usage: u16,
}

#[derive(Default)]
struct Group {
    collections: Vec<Collection>,
    product: String,
    manufacturer: String,
}

const RECEIVER_WORDS: [&str; 8] = ["receiver", "dongle", "wireless", "2.4g", "unifying", "lightspeed", "bolt", "接收器"];
const HEADSET_WORDS: [&str; 10] =
    ["headset", "headphone", "earphone", "耳机", "cloud", "arctis", "kraken", "blackshark", "barracuda", "virtuoso"];

/// 按 HID 集合和名字判断类型；判断不出来（不是外设）返回 None。
fn classify(collections: &[Collection], product: &str) -> Option<Kind> {
    let lower = product.to_lowercase();
    let standard = |c: &&Collection| c.page == 0x01 && matches!(c.usage, 0x02 | 0x04 | 0x05 | 0x06);
    // 编号最小的接口上的标准集合决定类型
    let first = collections.iter().filter(standard).min_by_key(|c| (c.interface, c.usage != 0x06 && c.usage != 0x02));
    if let Some(c) = first {
        return Some(match c.usage {
            0x02 => Kind::Mouse,
            0x06 => Kind::Keyboard,
            _ => Kind::Gamepad,
        });
    }
    // 只有媒体键：耳机、声卡之类
    if collections.iter().any(|c| c.page == 0x0C && c.usage == 0x01) {
        return Some(if HEADSET_WORDS.iter().any(|w| lower.contains(w)) { Kind::Headset } else { Kind::Other });
    }
    None
}

fn describe(vid: u16, pid: u16, serial: &str, g: &Group) -> Option<DeviceInfo> {
    let lower = g.product.to_lowercase();
    if RECEIVER_WORDS.iter().any(|w| lower.contains(w)) {
        return None;
    }
    let kind = classify(&g.collections, &g.product)?;
    let name = if g.product.is_empty() { format!("USB {}（{vid:04X}:{pid:04X}）", kind.label()) } else { g.product.clone() };
    let id = format!("{vid:04x}:{pid:04x}:{serial}");
    let mut d = DeviceInfo::basic("usb", format!("usb:{}", short_hash(&id)), name, kind);
    d.model = format!("usb:{vid:04x}:{pid:04x}");
    d.brand = brand(&g.product, &g.manufacturer);
    d.conn = "USB 有线".into();
    d.source = "USB 有线连接，不用电池".into();
    d.vid = Some(vid);
    d.pid = Some(pid);
    Some(d)
}

/// 品牌：产品名以知名品牌开头就用它（HyperX 的厂商名是「HP, Inc」），否则用厂商名去掉公司后缀。
fn brand(product: &str, manufacturer: &str) -> String {
    const KNOWN: [&str; 12] = [
        "HyperX",
        "Logitech",
        "Razer",
        "SteelSeries",
        "Corsair",
        "Keydous",
        "ASUS",
        "ROG",
        "Microsoft",
        "Sony",
        "Zowie",
        "Glorious",
    ];
    if let Some(b) = KNOWN.iter().find(|b| product.to_lowercase().starts_with(&b.to_lowercase())) {
        return (*b).into();
    }
    let m = manufacturer.split([',', '.']).next().unwrap_or("").trim();
    let generic = m.is_empty() || ["generic", "usb", "hid", "default"].iter().any(|g| m.eq_ignore_ascii_case(g));
    if generic || m.chars().count() > 24 { String::new() } else { m.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(interface: i32, page: u16, usage: u16) -> Collection {
        Collection { interface, page, usage }
    }

    fn group(product: &str, manufacturer: &str, collections: Vec<Collection>) -> Group {
        Group { collections, product: product.into(), manufacturer: manufacturer.into() }
    }

    #[test]
    fn devices_seen_on_the_windows_pc() {
        // 2026-12-02 这台电脑上实际枚举到的接口
        let hyperx = group("HyperX Cloud Alpha S", "HP, Inc", vec![c(5, 0x0C, 0x01), c(5, 0xFF13, 0x01)]);
        let d = describe(0x03F0, 0x0C91, "SN", &hyperx).unwrap();
        assert_eq!((d.kind, d.brand.as_str(), d.conn.as_str()), (Kind::Headset, "HyperX", "USB 有线"));
        assert!(d.battery.is_none());

        // NJ98 有线：键盘接口在 0 号，1 号接口还有鼠标集合 → 键盘
        let nj98 =
            group("Keydous NJ98", "ROYUAN", vec![c(1, 0x01, 0x02), c(0, 0x01, 0x06), c(1, 0x0C, 0x01), c(2, 0xFFFF, 0x02)]);
        assert_eq!(describe(0x3151, 0x4015, "", &nj98).unwrap().kind, Kind::Keyboard);

        // 接收器、灯光控制器都跳过
        let rx = group("USB Receiver", "Logitech", vec![c(0, 0x01, 0x06), c(1, 0x01, 0x02)]);
        assert!(describe(0x046D, 0xC539, "", &rx).is_none());
        let dongle = group("2.4G Wireless Keyboard", "ROYUAN", vec![c(0, 0x01, 0x06)]);
        assert!(describe(0x3151, 0x4011, "", &dongle).is_none());
        let aura = group("AURA LED Controller", "AsusTek Computer Inc.", vec![c(2, 0xFF72, 0xA1)]);
        assert!(describe(0x0B05, 0x19AF, "SN", &aura).is_none());
    }

    #[test]
    fn gaming_mouse_with_macro_keyboard_is_a_mouse() {
        let g = group("G502 HERO", "Logitech", vec![c(1, 0x01, 0x06), c(0, 0x01, 0x02)]);
        let d = describe(0x046D, 0xC08B, "", &g).unwrap();
        assert_eq!((d.kind, d.brand.as_str()), (Kind::Mouse, "Logitech"));
    }

    #[test]
    fn consumer_only_devices_and_names() {
        // 只有媒体键、名字不像耳机：当「外设」
        let dac = group("USB Audio DAC", "Generic", vec![c(3, 0x0C, 0x01)]);
        let d = describe(0x1234, 0x5678, "", &dac).unwrap();
        assert_eq!((d.kind, d.brand.as_str()), (Kind::Other, ""));
        // 没有产品名：用类型和 ID 拼一个
        let pad = group("", "", vec![c(0, 0x01, 0x05)]);
        assert_eq!(describe(0x2DC8, 0x3106, "", &pad).unwrap().name, "USB 手柄（2DC8:3106）");
    }
}
