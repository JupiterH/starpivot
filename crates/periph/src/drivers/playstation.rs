//! 索尼 DualSense / DualShock 4 手柄：只听手柄自己不停发来的输入报告，不向手柄发任何东西。
//!
//! 报告布局来自 Linux 内核 drivers/hid/hid-playstation.c（dualsense_parse_report、
//! dualshock4_parse_report）。myfinder 的 sony_gamepad 也是同样的零发送读法。
//!
//! * DualSense：USB 报告 0x01，状态字节在第 53 字节；蓝牙报告 0x31，第 54 字节。
//!   低 4 位是电量档（0..=10），高 4 位是充电状态（0 放电、1 充电、2 充满、0xA/0xB 异常）。
//! * DualShock 4：USB 报告 0x01，状态字节在第 30 字节；蓝牙报告 0x11，第 32 字节。
//!   低 4 位是电量档，bit4 表示插着线。
//!
//! 蓝牙连接刚配对时手柄只发简化报告（不带电量），这时显示「读不到电量」。

use std::time::{Duration, Instant};

use hidpp::battery::{Battery, ChargeState};

use super::{Ctx, Driver};
use crate::model::{DeviceInfo, Kind, short_hash};

const SONY_VID: u16 = 0x054C;
const DUALSENSE: [u16; 2] = [0x0CE6, 0x0DF2];
const DUALSHOCK4: [u16; 3] = [0x05C4, 0x09CC, 0x0BA0];
/// 每台手柄最多听多久。手柄每秒发几百个报告，一般几毫秒就够。
const LISTEN: Duration = Duration::from_millis(150);

pub struct PlayStation;

impl Driver for PlayStation {
    fn id(&self) -> &'static str {
        "playstation"
    }

    fn poll(&mut self, ctx: &Ctx) -> Vec<DeviceInfo> {
        let mut out: Vec<DeviceInfo> = Vec::new();
        let mut seen_paths = Vec::new();
        for info in ctx.api.device_list() {
            let pid = info.product_id();
            if info.vendor_id() != SONY_VID || !(DUALSENSE.contains(&pid) || DUALSHOCK4.contains(&pid)) {
                continue;
            }
            // 手柄的输入报告在通用桌面 / 游戏手柄集合上（用途页 0x01）
            if info.usage_page() != 0x01 || seen_paths.contains(&info.path().to_owned()) {
                continue;
            }
            seen_paths.push(info.path().to_owned());
            let Ok(dev) = ctx.api.open_path(info.path()) else { continue };
            let bluetooth = matches!(info.bus_type(), hidapi::BusType::Bluetooth);
            let ds5 = DUALSENSE.contains(&pid);
            let battery = listen(&dev, ds5);
            let (name, model) = if ds5 {
                (if pid == 0x0DF2 { "DualSense Edge 无线控制器" } else { "DualSense 无线控制器" }, "sony:dualsense")
            } else {
                ("DUALSHOCK 4 无线控制器", "sony:dualshock4")
            };
            let serial = info.serial_number().filter(|s| !s.is_empty()).map(str::to_owned);
            let id = serial.unwrap_or_else(|| short_hash(&info.path().to_string_lossy()));
            let mut d = DeviceInfo::basic("playstation", format!("sony:{id}"), name.into(), Kind::Gamepad);
            d.model = model.into();
            d.brand = "Sony".into();
            d.conn = if bluetooth {
                "蓝牙"
            } else if pid == 0x0BA0 {
                "无线适配器"
            } else {
                "USB"
            }
            .into();
            d.source = "手柄输入报告".into();
            d.vid = Some(SONY_VID);
            d.pid = Some(pid);
            d.battery = battery;
            out.push(d);
        }
        out
    }
}

/// 听一小会儿，从第一份带电量的报告里取电量。
fn listen(dev: &hidapi::HidDevice, ds5: bool) -> Option<Battery> {
    let mut buf = [0u8; 128];
    let end = Instant::now() + LISTEN;
    while Instant::now() < end {
        let n = dev.read_timeout(&mut buf, 50).ok()?;
        if n == 0 {
            continue;
        }
        let r = &buf[..n];
        let parsed = if ds5 { dualsense_battery(r) } else { dualshock4_battery(r) };
        if parsed.is_some() {
            return parsed;
        }
    }
    None
}

/// DualSense 输入报告 → 电量。
pub fn dualsense_battery(r: &[u8]) -> Option<Battery> {
    let at = match r.first()? {
        0x01 if r.len() >= 64 => 53,
        0x31 if r.len() >= 78 => 54,
        _ => return None,
    };
    let status = r[at];
    let data = status & 0x0F;
    let percent = (data * 10 + 5).min(100);
    let (percent, state) = match status >> 4 {
        0x0 => (Some(percent), ChargeState::Discharging),
        0x1 => (Some(percent), ChargeState::Charging),
        0x2 => (Some(100), ChargeState::Full),
        0xA | 0xB => (None, ChargeState::Error),
        _ => (None, ChargeState::Unknown),
    };
    Some(Battery { percent, level: None, state, millivolts: None })
}

/// DualShock 4 输入报告 → 电量。
pub fn dualshock4_battery(r: &[u8]) -> Option<Battery> {
    let at = match r.first()? {
        0x01 if r.len() >= 64 => 30,
        0x11 if r.len() >= 78 => 32,
        _ => return None,
    };
    let status = r[at];
    let data = status & 0x0F;
    let cable = status & 0x10 != 0;
    let (percent, state) = match (cable, data) {
        (true, 0..=9) => (Some(data * 10 + 5), ChargeState::Charging),
        (true, 10) => (Some(100), ChargeState::Charging),
        (true, 11) => (Some(100), ChargeState::Full),
        (true, _) => (None, ChargeState::Unknown),
        (false, 0..=9) => (Some(data * 10 + 5), ChargeState::Discharging),
        (false, _) => (Some(100), ChargeState::Discharging),
    };
    Some(Battery { percent, level: None, state, millivolts: None })
}
