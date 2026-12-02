//! Windows 的系统电量：已配对蓝牙 LE 设备的标准电池服务（GATT 0x180F，电量特征 0x2A19）。
//!
//! * 只读**已连接**的设备：不为了读电量去连接睡着或关机的设备（会唤醒它、费电，还要等超时）。
//!   没连接的设备这一轮不返回，Hub 按离线规则把上次的读数变灰。
//! * VID/PID 取自设备信息服务的 PnP ID（0x180A / 0x2A50），每台设备只读一次。用途是
//!   和 HID 驱动去重（例如蓝牙连接的罗技鼠标已经由罗技驱动读到），以及认出品牌和型号。
//! * 没有电池服务的设备记下来，以后不再问。
//! * 每个 WinRT 异步操作最多等 [`TIMEOUT`]，超时就取消，不让一台设备拖住整轮读取。

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use hidpp::battery::{Battery, ChargeState};
use windows::Devices::Bluetooth::GenericAttributeProfile::GattCommunicationStatus;
use windows::Devices::Bluetooth::{BluetoothCacheMode, BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Storage::Streams::DataReader;
use windows::core::{GUID, RuntimeType};
use windows_future::{AsyncStatus, IAsyncOperation};

use crate::model::{DeviceInfo, Kind, short_hash};

const BATTERY_SERVICE: GUID = GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
const BATTERY_LEVEL: GUID = GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);
const DEVICE_INFO_SERVICE: GUID = GUID::from_u128(0x0000180a_0000_1000_8000_00805f9b34fb);
const PNP_ID: GUID = GUID::from_u128(0x00002a50_0000_1000_8000_00805f9b34fb);

const TIMEOUT: Duration = Duration::from_secs(3);

/// 设备信息服务里的 PnP ID。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PnpId {
    /// 1 = 蓝牙 SIG 分配的公司 ID，2 = USB-IF 分配的厂商 ID（和 HID 驱动看到的 VID 一致）
    source: u8,
    vid: u16,
    pid: u16,
}

/// PnP ID 特征：来源（1 字节）、VID、PID、版本（各 2 字节，小端）。
fn parse_pnp(b: &[u8]) -> Option<PnpId> {
    (b.len() >= 5).then(|| PnpId { source: b[0], vid: u16::from_le_bytes([b[1], b[2]]), pid: u16::from_le_bytes([b[3], b[4]]) })
}

#[derive(Default)]
pub struct WinBle {
    /// 蓝牙地址 -> PnP ID（读到过才记）
    pnp: HashMap<u64, PnpId>,
    /// 确认没有电池服务的设备
    no_battery: HashSet<u64>,
}

impl WinBle {
    pub fn poll(&mut self) -> Vec<DeviceInfo> {
        let Ok(selector) = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true) else { return Vec::new() };
        let Some(list) = wait(DeviceInformation::FindAllAsyncAqsFilter(&selector)) else { return Vec::new() };
        list.into_iter().filter_map(|di| self.read(&di)).collect()
    }

    fn read(&mut self, di: &DeviceInformation) -> Option<DeviceInfo> {
        let dev = wait(BluetoothLEDevice::FromIdAsync(&di.Id().ok()?))?;
        let out = self.read_device(&dev, di);
        let _ = dev.Close();
        out
    }

    fn read_device(&mut self, dev: &BluetoothLEDevice, di: &DeviceInformation) -> Option<DeviceInfo> {
        if dev.ConnectionStatus().ok()? != BluetoothConnectionStatus::Connected {
            return None;
        }
        let addr = dev.BluetoothAddress().ok()?;
        if self.no_battery.contains(&addr) {
            return None;
        }
        let percent = match read_char(dev, BATTERY_SERVICE, BATTERY_LEVEL) {
            Gatt::Value(v) => *v.first().filter(|p| **p <= 100)?,
            Gatt::Absent => {
                self.no_battery.insert(addr);
                return None;
            }
            Gatt::Failed => return None,
        };
        if !self.pnp.contains_key(&addr)
            && let Gatt::Value(v) = read_char(dev, DEVICE_INFO_SERVICE, PNP_ID)
            && let Some(p) = parse_pnp(&v)
        {
            self.pnp.insert(addr, p);
        }
        let name =
            [dev.Name().ok(), di.Name().ok()].into_iter().flatten().map(|s| s.to_string()).find(|s| !s.trim().is_empty())?;
        let appearance = dev.Appearance().ok().and_then(|a| Some((a.Category().ok()?, a.SubCategory().ok()?)));
        Some(describe(addr, &name, percent, self.pnp.get(&addr).copied(), appearance))
    }
}

/// 把读到的东西整理成设备模型（不碰系统接口，方便测试）。
fn describe(addr: u64, name: &str, percent: u8, pnp: Option<PnpId>, appearance: Option<(u16, u16)>) -> DeviceInfo {
    // 外观：类别 0x0F 是人机接口设备，子类别 1 键盘、2 鼠标、3 摇杆、4 手柄
    let kind = match appearance {
        Some((0x0F, 1)) => Kind::Keyboard,
        Some((0x0F, 2)) => Kind::Mouse,
        Some((0x0F, 3 | 4)) => Kind::Gamepad,
        _ => super::kind_from_name(name),
    };
    // 只有 USB-IF 来源的 VID/PID 才和 HID 驱动看到的一致
    let usb = pnp.filter(|p| p.source == 2);
    let (vid, pid) = (usb.map(|p| p.vid), usb.map(|p| p.pid));
    let brand = match (pnp.map(|p| p.source), pnp.map(|p| p.vid)) {
        (Some(2), Some(0x045E)) => "Microsoft",
        (Some(2), Some(0x046D)) => "Logitech",
        (Some(2), Some(0x054C)) => "Sony",
        (Some(2), Some(0x057E)) => "Nintendo",
        (Some(2), Some(0x05AC)) | (Some(1), Some(0x004C)) => "Apple",
        _ => "",
    };

    let mut d = DeviceInfo::basic("system", format!("system:{}", short_hash(&format!("{addr:012x}"))), name.to_string(), kind);
    d.model = if vid == Some(0x045E) && kind == Kind::Gamepad {
        "microsoft:xbox-wireless".into()
    } else {
        format!("system:{:04x}:{:04x}", vid.unwrap_or(0), pid.unwrap_or(0))
    };
    d.brand = brand.into();
    d.conn = "蓝牙".into();
    d.source = "系统蓝牙（电池服务）".into();
    d.vid = vid;
    d.pid = pid;
    // 标准电池服务只给电量，不说是否在充电
    d.battery = Some(Battery { percent: Some(percent), level: None, state: ChargeState::Unknown, millivolts: None });
    d
}

enum Gatt {
    Value(Vec<u8>),
    /// 设备没有这个服务或特征
    Absent,
    /// 这次没读成（超时、断开、被拒绝），下次再试
    Failed,
}

/// 读一个特征的当前值。服务和特征用缓存（不必每次重新发现），值不用缓存。
fn read_char(dev: &BluetoothLEDevice, service: GUID, characteristic: GUID) -> Gatt {
    let Some(sr) = wait(dev.GetGattServicesForUuidWithCacheModeAsync(service, BluetoothCacheMode::Cached)) else {
        return Gatt::Failed;
    };
    if sr.Status() != Ok(GattCommunicationStatus::Success) {
        return Gatt::Failed;
    }
    let Some(svc) = sr.Services().ok().and_then(|s| s.into_iter().next()) else { return Gatt::Absent };
    let out = (|| {
        let Some(cr) = wait(svc.GetCharacteristicsForUuidWithCacheModeAsync(characteristic, BluetoothCacheMode::Cached)) else {
            return Gatt::Failed;
        };
        if cr.Status() != Ok(GattCommunicationStatus::Success) {
            return Gatt::Failed;
        }
        let Some(c) = cr.Characteristics().ok().and_then(|c| c.into_iter().next()) else { return Gatt::Absent };
        let Some(vr) = wait(c.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)) else { return Gatt::Failed };
        if vr.Status() != Ok(GattCommunicationStatus::Success) {
            return Gatt::Failed;
        }
        let bytes = (|| {
            let buf = vr.Value().ok()?;
            let mut v = vec![0u8; buf.Length().ok()? as usize];
            DataReader::FromBuffer(&buf).ok()?.ReadBytes(&mut v).ok()?;
            Some(v)
        })();
        bytes.map_or(Gatt::Failed, Gatt::Value)
    })();
    let _ = svc.Close();
    out
}

/// 等一个 WinRT 异步操作完成，最多等 [`TIMEOUT`]，超时就取消。
fn wait<T: RuntimeType + 'static>(op: windows::core::Result<IAsyncOperation<T>>) -> Option<T> {
    let op = op.ok()?;
    let deadline = Instant::now() + TIMEOUT;
    loop {
        match op.Status().ok()? {
            AsyncStatus::Completed => return op.GetResults().ok(),
            AsyncStatus::Started if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(15)),
            AsyncStatus::Started => {
                let _ = op.Cancel();
                return None;
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pnp_id_layout() {
        // Xbox 无线控制器：USB-IF 来源，045E:0B13，版本 0x0509
        assert_eq!(parse_pnp(&[0x02, 0x5E, 0x04, 0x13, 0x0B, 0x09, 0x05]), Some(PnpId { source: 2, vid: 0x045E, pid: 0x0B13 }));
        assert_eq!(parse_pnp(&[0x02, 0x5E]), None);
    }

    #[test]
    fn xbox_controller_is_recognized() {
        let pnp = Some(PnpId { source: 2, vid: 0x045E, pid: 0x0B13 });
        let d = describe(0x7886_2EA6_3F63, "Xbox Wireless Controller", 84, pnp, Some((0x0F, 4)));
        assert_eq!((d.kind, d.brand.as_str(), d.model.as_str()), (Kind::Gamepad, "Microsoft", "microsoft:xbox-wireless"));
        assert_eq!((d.vid, d.pid), (Some(0x045E), Some(0x0B13)));
        assert_eq!(d.battery.unwrap().percent, Some(84));
        assert!(d.key.starts_with("system:"));
    }

    #[test]
    fn falls_back_to_name_without_appearance_or_usb_ids() {
        // 蓝牙 SIG 来源的 ID 和 HID 驱动看到的 VID 不是一回事，不拿来去重
        let d = describe(1, "BT Keyboard K380", 50, Some(PnpId { source: 1, vid: 0x01DA, pid: 1 }), None);
        assert_eq!((d.kind, d.vid, d.brand.as_str()), (Kind::Keyboard, None, ""));
        assert_eq!(d.model, "system:0000:0000");
    }
}
