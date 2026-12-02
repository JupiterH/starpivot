//! 基于 hidapi 的真实 HID 通道和设备发现（Mac、Windows 通用）。

use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use crate::codec::{DEVICE_DIRECT, REPORT_LONG, REPORT_SHORT};
use crate::device::{Device, Error, Result, Transport};

pub const LOGITECH_VID: u16 = 0x046D;
/// 接收器和 USB 线连接时 HID++ 所在的厂商用途页。
const PAGE_HIDPP: u16 = 0xFF00;
/// 蓝牙连接时 HID++ 所在的用途页。
const PAGE_HIDPP_BLE: u16 = 0xFF43;

struct Handle {
    dev: HidDevice,
    usage: u16,
}

/// 一个物理接口上的 HID++ 通道。Windows 会把短报文和长报文拆成两个集合，
/// 这里把它们合在一起，写入时按报文类型挑集合，读取时轮询全部集合。
pub struct HidTransport {
    handles: Vec<Handle>,
    long_only: bool,
    pub product: String,
    pub product_id: u16,
}

impl Transport for HidTransport {
    fn write(&self, data: &[u8]) -> Result<()> {
        // 短报文走 usage 1 的集合，长报文走 usage 2 的集合；找不到就用第一个
        let want = match data[0] {
            REPORT_SHORT => 0x0001,
            REPORT_LONG => 0x0002,
            _ => 0,
        };
        let h = self.handles.iter().find(|h| h.usage == want).unwrap_or(&self.handles[0]);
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

/// 找到的一个罗技 HID++ 接口：接收器或直连设备。
pub struct Endpoint {
    pub transport: HidTransport,
    pub is_receiver: bool,
}

impl Endpoint {
    /// 这个接口后面在线的设备索引。接收器探测 1..=6 号槽位，直连设备是 0xFF。
    pub fn online_devices(&self) -> Vec<u8> {
        let candidates: Vec<u8> = if self.is_receiver { (1..=6).collect() } else { vec![DEVICE_DIRECT] };
        candidates.into_iter().filter(|&i| Device::new(&self.transport, i).ping().is_ok()).collect()
    }
}

/// 枚举所有罗技 HID++ 接口。
pub fn discover() -> Result<Vec<Endpoint>> {
    let api = HidApi::new().map_err(|e| Error::Io(e.to_string()))?;
    // 按 (产品 ID, 接口号, 序列号) 把同一接口的多个集合归到一组
    let mut groups: Vec<((u16, i32, String), Vec<&hidapi::DeviceInfo>)> = Vec::new();
    for info in api.device_list() {
        if info.vendor_id() != LOGITECH_VID || !matches!(info.usage_page(), PAGE_HIDPP | PAGE_HIDPP_BLE) {
            continue;
        }
        let key = (info.product_id(), info.interface_number(), info.serial_number().unwrap_or("").to_string());
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, v)) => v.push(info),
            None => groups.push((key, vec![info])),
        }
    }

    let mut out = Vec::new();
    for ((pid, _, _), infos) in groups {
        let mut handles = Vec::new();
        let mut seen_paths = Vec::new();
        for info in &infos {
            if seen_paths.contains(&info.path()) {
                continue;
            }
            seen_paths.push(info.path());
            match api.open_path(info.path()) {
                Ok(dev) => handles.push(Handle { dev, usage: info.usage() }),
                Err(e) => eprintln!("打不开 {:04x}:{:04x} {:?}：{e}", LOGITECH_VID, pid, info.path()),
            }
        }
        if handles.is_empty() {
            continue;
        }
        let ble = infos.iter().any(|i| i.usage_page() == PAGE_HIDPP_BLE);
        let has_short = handles.iter().any(|h| h.usage == 0x0001);
        let product = infos[0].product_string().unwrap_or("Logitech").to_string();
        out.push(Endpoint {
            // 蓝牙设备的产品名里不会有 Receiver；接收器的 HID++ 接口有短报文集合
            is_receiver: !ble && product.to_lowercase().contains("receiver"),
            transport: HidTransport { handles, long_only: ble || !has_short, product, product_id: pid },
        });
    }
    Ok(out)
}
