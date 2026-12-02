//! 基于 hidapi 的真实 HID 通道和设备发现（Mac、Windows 通用）。

use std::time::{Duration, Instant};

use hidapi::{DeviceInfo, HidApi, HidDevice};

use crate::codec::{DEVICE_DIRECT, REPORT_LONG, REPORT_SHORT};
use crate::device::{Device, Error, Presence, Result, Transport};

pub const LOGITECH_VID: u16 = 0x046D;
/// 接收器和 USB 线连接时 HID++ 所在的厂商用途页。
const PAGE_HIDPP: u16 = 0xFF00;
/// 蓝牙设备、耳机和直通接收器用的用途页。
const PAGE_HIDPP_BLE: u16 = 0xFF43;
/// 蓝牙连接的罗技设备：FF43:0202（Solaar base_usb.py）。耳机也多在这里。
const USAGE_BLE_LONG: u16 = 0x0202;
/// 只讲 HID++ 2.0 的 LIGHTSPEED 直通接收器（Solaar PR #3352）：短、长报文集合在
/// FF43:0301 / FF43:0302，唯一的配对设备在 1 号槽位，接收器自己回应 0xFF。
const PASSTHROUGH_RECEIVERS: [u16; 1] = [0xC54F];
const USAGE_PASSTHROUGH_SHORT: u16 = 0x0301;
const USAGE_PASSTHROUGH_LONG: u16 = 0x0302;
/// G 系列耳机里 HID++ 不在 FF43:0202 的特例（HeadsetControl）：G535 用消费类集合。
const HEADSET_COLLECTIONS: [(u16, u16, u16); 1] = [(0x0AC4, 0x000C, 0x0001)];
/// 已知接收器的产品 ID（Solaar base_usb.py）：Bolt、Unifying、Nano、LIGHTSPEED。
/// 产品名里带 "Receiver" 的也算接收器。
pub const RECEIVERS: [u16; 24] = [
    0xC548, // Bolt
    0xC52B, 0xC532, // Unifying
    0xC52F, 0xC518, 0xC51A, 0xC51B, 0xC521, 0xC525, 0xC526, 0xC52E, 0xC531, 0xC534, 0xC535, 0xC537, // Nano
    0xC539, 0xC53A, 0xC53D, 0xC53F, 0xC541, 0xC545, 0xC547, 0xC54D, 0xC54F, // LIGHTSPEED
];
/// 用 HID++ 0x1F20 报电量的 G 系列耳机接收器（HeadsetControl 的设备表）。
pub const HEADSETS: [u16; 14] =
    [0x0A66, 0x0AC4, 0x0A5C, 0x0A89, 0x0A5B, 0x0A87, 0x0AB5, 0x0AFE, 0x0B1F, 0x0AA7, 0x0AAA, 0x0ABA, 0x0AFB, 0x0AFC];
/// Logi Bolt 接收器：配对信息在别的子寄存器（Solaar receiver.py BoltReceiver）。
pub const BOLT_RECEIVERS: [u16; 1] = [0xC548];

/// 报文集合的种类。Windows 会把一个接口的短报文和长报文拆成两个集合。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Coll {
    Short,
    Long,
    Other,
}

struct Handle {
    dev: HidDevice,
    coll: Coll,
}

/// 一个物理接口上的 HID++ 通道。写入时按报文类型挑集合，读取时轮询全部集合。
pub struct HidTransport {
    handles: Vec<Handle>,
    long_only: bool,
    pub product: String,
    pub product_id: u16,
}

impl Transport for HidTransport {
    fn write(&self, data: &[u8]) -> Result<()> {
        let want = match data.first() {
            Some(&REPORT_SHORT) => Coll::Short,
            Some(&REPORT_LONG) => Coll::Long,
            _ => Coll::Other,
        };
        // 找不到对应集合就用第一个（macOS 上一个接口只有一个句柄，什么报文都能写）
        let h = self.handles.iter().find(|h| h.coll == want).unwrap_or(&self.handles[0]);
        h.dev.write(data).map_err(|e| Error::Io(e.to_string()))?;
        Ok(())
    }

    fn read(&self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        let mut buf = [0u8; 64];
        if self.handles.len() == 1 {
            let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
            let n = self.handles[0].dev.read_timeout(&mut buf, ms).map_err(|e| Error::Io(e.to_string()))?;
            return Ok((n > 0).then(|| buf[..n].to_vec()));
        }
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            for h in &self.handles {
                let n = h.dev.read_timeout(&mut buf, 0).map_err(|e| Error::Io(e.to_string()))?;
                if n > 0 {
                    return Ok(Some(buf[..n].to_vec()));
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(None)
    }

    fn long_only(&self) -> bool {
        self.long_only
    }
}

/// 接口的种类，决定去哪些槽位找设备。
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndpointKind {
    /// Unifying / Bolt / LIGHTSPEED / Nano 接收器：1..=6 号槽位。
    Receiver,
    /// 直通接收器（0xC54F）：只有 1 号槽位。
    Passthrough,
    /// USB 线直连的设备：0xFF。
    Wired,
    /// 蓝牙直连的设备：0xFF，只认长报文。
    Bluetooth,
    /// G 系列耳机的接收器：0xFF，只认长报文。
    Headset,
}

/// 接收器配对寄存器里的一个槽位。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedSlot {
    pub index: u8,
    /// 无线产品 ID。
    pub wpid: u16,
    /// 设备序列号，就是设备的 unit id。设备睡着时也能拿到，用来保持 key 不变。
    pub serial: Option<u32>,
}

/// 找到的一个罗技 HID++ 接口：接收器或直连设备。
pub struct Endpoint {
    pub transport: HidTransport,
    pub kind: EndpointKind,
    /// 物理接口的标识。两个同型号接收器（例如都是 0xC52B 的 Unifying）靠它区分。
    pub instance: String,
}

impl Endpoint {
    pub fn is_receiver(&self) -> bool {
        matches!(self.kind, EndpointKind::Receiver | EndpointKind::Passthrough)
    }

    /// 可能有设备的槽位。
    pub fn candidate_slots(&self) -> Vec<u8> {
        match self.kind {
            EndpointKind::Receiver => (1..=6).collect(),
            EndpointKind::Passthrough => vec![1],
            EndpointKind::Wired | EndpointKind::Bluetooth | EndpointKind::Headset => vec![DEVICE_DIRECT],
        }
    }

    /// 从接收器的配对寄存器（0xB5）读出已配对的槽位，不用逐个 ping 空槽位。
    /// 不是普通接收器、或读不出寄存器时返回 None，调用方改为逐个 ping。
    ///
    /// 寄存器布局来自 Solaar receiver.py（BatteryHub logitech.rs 也照此实现）：
    /// * Unifying / LIGHTSPEED：0x20+n-1 = [子寄存器][目的][报告间隔][wpid 高][wpid 低]..，
    ///   0x30+n-1 = [子寄存器][序列号 x4]..
    /// * Bolt：0x50+n = [子寄存器][类型][wpid 低][wpid 高][序列号 x4]
    pub fn paired_slots(&self) -> Option<Vec<PairedSlot>> {
        if self.kind != EndpointKind::Receiver {
            return None;
        }
        let rx = Device::new(&self.transport, DEVICE_DIRECT);
        let bolt = BOLT_RECEIVERS.contains(&self.transport.product_id);
        let mut out = Vec::new();
        let mut answered = false;
        for n in 1..=6u8 {
            let sub = if bolt { 0x50 + n } else { 0x20 + n - 1 };
            match rx.read_long_register(0xB5, [sub, 0, 0]) {
                Ok(p) => {
                    answered = true;
                    let parsed = if bolt { parse_bolt_pairing(sub, &p) } else { parse_pairing(sub, &p) };
                    let Some((wpid, mut serial)) = parsed else { continue };
                    if !bolt {
                        let ext = 0x30 + n - 1;
                        serial = rx.read_long_register(0xB5, [ext, 0, 0]).ok().and_then(|p| parse_ext_pairing(ext, &p));
                    }
                    out.push(PairedSlot { index: n, wpid, serial });
                }
                // 错误回包表示这个槽位是空的
                Err(Error::Device(_)) => answered = true,
                Err(Error::Timeout) => {}
                Err(_) => return None,
            }
        }
        answered.then_some(out)
    }

    /// ping 一个槽位。
    pub fn probe(&self, index: u8, timeout: Duration) -> Result<Presence> {
        Device::new(&self.transport, index).probe(timeout)
    }

    /// 这个接口后面在线的设备索引（只做一轮简单 ping，命令行工具用）。
    pub fn online_devices(&self) -> Vec<u8> {
        self.candidate_slots()
            .into_iter()
            .filter(|&i| matches!(self.probe(i, crate::device::PING_TIMEOUT_FIRST), Ok(Presence::Online(..))))
            .collect()
    }
}

/// 0xB5 0x20+n-1 的回包 → (wpid, 序列号=None)。槽位为空时返回 None。
pub fn parse_pairing(sub: u8, p: &[u8]) -> Option<(u16, Option<u32>)> {
    if p.len() < 8 || p[0] != sub {
        return None;
    }
    let wpid = u16::from_be_bytes([p[3], p[4]]);
    (wpid != 0 && wpid != 0xFFFF).then_some((wpid, None))
}

/// Bolt 0xB5 0x50+n 的回包 → (wpid, 序列号)。
pub fn parse_bolt_pairing(sub: u8, p: &[u8]) -> Option<(u16, Option<u32>)> {
    if p.len() < 4 || p[0] != sub {
        return None;
    }
    let wpid = u16::from_le_bytes([p[2], p[3]]);
    if wpid == 0 || wpid == 0xFFFF {
        return None;
    }
    let serial = (p.len() >= 8).then(|| u32::from_be_bytes([p[4], p[5], p[6], p[7]])).filter(|&v| v != 0 && v != u32::MAX);
    Some((wpid, serial))
}

/// 0xB5 0x30+n-1 的回包 → 序列号。
pub fn parse_ext_pairing(sub: u8, p: &[u8]) -> Option<u32> {
    if p.len() < 5 || p[0] != sub {
        return None;
    }
    Some(u32::from_be_bytes([p[1], p[2], p[3], p[4]])).filter(|&v| v != 0 && v != u32::MAX)
}

/// HID 路径 → 物理接口标识。
///
/// Windows 的路径形如 `\\?\HID#VID_046D&PID_C52B&MI_02&Col01#7&1234abcd&0&0000#{...}`：
/// 第三段是设备实例，最后一个 `&` 后面是集合编号（Col01 是 0000、Col02 是 0001），
/// 去掉它，同一接口的长短报文集合就归到一组，两个同型号接收器仍然不同（myfinder logitech.py _instance）。
/// 其他系统上一个接口只有一个路径，直接用路径。
pub fn physical_id(path: &str) -> String {
    let parts: Vec<&str> = path.split('#').collect();
    if parts.len() > 2 && path.starts_with(r"\\?\") {
        let inst = parts[2].to_lowercase();
        return match inst.rsplit_once('&') {
            Some((head, _)) => head.to_string(),
            None => inst,
        };
    }
    path.to_string()
}

fn coll_of(info: &DeviceInfo) -> Option<Coll> {
    let (pid, page, usage) = (info.product_id(), info.usage_page(), info.usage());
    if page == PAGE_HIDPP {
        return Some(match usage {
            0x0001 => Coll::Short,
            0x0002 => Coll::Long,
            _ => Coll::Other,
        });
    }
    if page == PAGE_HIDPP_BLE {
        return match usage {
            USAGE_PASSTHROUGH_SHORT if PASSTHROUGH_RECEIVERS.contains(&pid) => Some(Coll::Short),
            USAGE_PASSTHROUGH_LONG if PASSTHROUGH_RECEIVERS.contains(&pid) => Some(Coll::Long),
            USAGE_BLE_LONG => Some(Coll::Long),
            _ => None,
        };
    }
    HEADSET_COLLECTIONS.iter().any(|&(p, pg, u)| p == pid && pg == page && u == usage).then_some(Coll::Long)
}

/// 枚举所有罗技 HID++ 接口。
pub fn discover() -> Result<Vec<Endpoint>> {
    let api = HidApi::new().map_err(|e| Error::Io(e.to_string()))?;
    discover_in(&api)
}

/// 同一物理接口的一组集合：(产品 ID, 物理接口) → 它的各个集合。
type Group<'a> = ((u16, String), Vec<(&'a DeviceInfo, Coll)>);

/// 在已经枚举好的设备列表里找罗技 HID++ 接口。
pub fn discover_in(api: &HidApi) -> Result<Vec<Endpoint>> {
    // 按 (产品 ID, 物理接口) 把同一接口的多个集合归到一组
    let mut groups: Vec<Group> = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != LOGITECH_VID {
            continue;
        }
        let Some(coll) = coll_of(info) else { continue };
        let key = (info.product_id(), physical_id(&info.path().to_string_lossy()));
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push((info, coll)),
            None => groups.push((key, vec![(info, coll)])),
        }
    }

    let mut out = Vec::new();
    for ((pid, instance), infos) in groups {
        let mut handles = Vec::new();
        let mut seen_paths = Vec::new();
        for (info, coll) in &infos {
            if seen_paths.contains(&info.path()) {
                continue;
            }
            seen_paths.push(info.path());
            match api.open_path(info.path()) {
                Ok(dev) => handles.push(Handle { dev, coll: *coll }),
                Err(e) => eprintln!("打不开 {:04x}:{:04x} {:?}：{e}", LOGITECH_VID, pid, info.path()),
            }
        }
        if handles.is_empty() {
            continue;
        }
        let product = infos[0].0.product_string().unwrap_or("Logitech").to_string();
        let on_ff43 = infos.iter().any(|(i, _)| i.usage_page() == PAGE_HIDPP_BLE);
        let has_short = handles.iter().any(|h| h.coll == Coll::Short);
        let kind = if PASSTHROUGH_RECEIVERS.contains(&pid) {
            EndpointKind::Passthrough
        } else if HEADSETS.contains(&pid) {
            EndpointKind::Headset
        } else if !on_ff43 && (RECEIVERS.contains(&pid) || product.to_lowercase().contains("receiver")) {
            EndpointKind::Receiver
        } else if on_ff43 || !has_short {
            EndpointKind::Bluetooth
        } else {
            EndpointKind::Wired
        };
        let long_only = matches!(kind, EndpointKind::Bluetooth | EndpointKind::Headset);
        out.push(Endpoint { kind, instance, transport: HidTransport { handles, long_only, product, product_id: pid } });
    }
    Ok(out)
}
