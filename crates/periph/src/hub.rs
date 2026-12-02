//! Hub：持有共享的 HID 设备列表和驱动链，合并各驱动的结果。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::time::{Duration, Instant};

use hidapi::HidApi;

use crate::drivers::{self, ApplyError, Ctx, Driver};
use crate::history::{History, Point};
use crate::model::{now, DeviceInfo, Setting};

/// 设备列表最长复用多久就重新枚举一次。枚举要打开系统里所有 HID 设备，
/// 所以平时读电量和改设置都复用上一次的列表（BatteryHub device.rs 的 RESCAN_AFTER）。
const RESCAN_AFTER: Duration = Duration::from_secs(10 * 60);
/// 一台设备这一轮没出现时，最多保留多久（灰色显示上次的读数）。
const KEEP_MISSING: u64 = 10 * 60;

pub struct Hub {
    api: HidApi,
    enumerated_at: Instant,
    drivers: Vec<Box<dyn Driver>>,
    /// key → (驱动下标, 上一次的读数)。
    known: HashMap<String, (usize, DeviceInfo)>,
    /// 设备第一次出现的顺序，让列表顺序保持稳定。
    order: Vec<String>,
    history: History,
}

impl Hub {
    /// `user_devices_dir`：用户自己放设备数据（JSON）的文件夹，可以没有。
    pub fn new(user_devices_dir: Option<&Path>) -> Result<Self, String> {
        Self::with_drivers(drivers::builtin(user_devices_dir))
    }

    pub fn with_drivers(drivers: Vec<Box<dyn Driver>>) -> Result<Self, String> {
        let api = HidApi::new().map_err(|e| e.to_string())?;
        Ok(Self {
            api,
            enumerated_at: Instant::now(),
            drivers,
            known: HashMap::new(),
            order: Vec::new(),
            history: History::in_memory(),
        })
    }

    /// 把电量历史存到这个文件（启动时加载已有的）。
    pub fn with_history_file(mut self, path: &Path) -> Self {
        self.history = History::load(path);
        self
    }

    /// 上一轮的结果（不读设备）。
    pub fn devices(&self) -> Vec<DeviceInfo> {
        self.order.iter().filter_map(|k| self.known.get(k)).map(|(_, d)| d.clone()).collect()
    }

    /// 某台设备最近 `hours` 小时的电量历史。
    pub fn history(&self, key: &str, hours: u64) -> Vec<Point> {
        self.history.points(key, now().saturating_sub(hours * 3600))
    }

    /// 重新枚举 HID 设备，返回设备列表的指纹（路径集合的哈希）。
    /// 指纹变了说明有设备插拔，调用方可以马上读一轮。
    pub fn hid_fingerprint(&mut self) -> u64 {
        self.rescan();
        let mut paths: Vec<String> = self.api.device_list().map(|d| d.path().to_string_lossy().into_owned()).collect();
        paths.sort();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        paths.hash(&mut h);
        h.finish()
    }

    /// 没被任何驱动认出来的 USB / 蓝牙 HID 设备，整理成一段文字，方便用户申请支持。
    /// 只含厂商 ID、产品 ID、产品名、接口号和用途页，不含序列号和系统路径。
    pub fn unrecognized_report(&self) -> String {
        let known: HashSet<(u16, u16)> = self.known.values().filter_map(|(_, d)| d.vid.zip(d.pid)).collect();
        // (vid, pid) → (产品名, 厂商名, 总线, 接口号和用途页)
        let mut groups: BTreeMap<(u16, u16), (String, String, &'static str, Vec<String>)> = BTreeMap::new();
        for info in self.api.device_list() {
            let id = (info.vendor_id(), info.product_id());
            let bus = match info.bus_type() {
                hidapi::BusType::Usb => "USB",
                hidapi::BusType::Bluetooth => "蓝牙",
                _ => continue,
            };
            if id.0 == 0 || known.contains(&id) {
                continue;
            }
            let g = groups.entry(id).or_insert_with(|| {
                (
                    info.product_string().unwrap_or("").to_string(),
                    info.manufacturer_string().unwrap_or("").to_string(),
                    bus,
                    Vec::new(),
                )
            });
            let coll = format!("接口 {} 用途页 {:04X}:{:04X}", info.interface_number(), info.usage_page(), info.usage());
            if !g.3.contains(&coll) {
                g.3.push(coll);
            }
        }
        let mut out = format!(
            "星枢 {} · {} · 没有识别的 HID 设备 {} 个\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            groups.len()
        );
        for ((vid, pid), (product, maker, bus, colls)) in groups {
            out += &format!("\n{vid:04X}:{pid:04X}  {product}  （{maker}，{bus}）\n");
            for c in colls {
                out += &format!("  - {c}\n");
            }
        }
        out
    }

    /// 重新枚举 HID 设备（插拔之后、手动刷新时）。
    fn rescan(&mut self) -> bool {
        match self.api.refresh_devices() {
            Ok(()) => {
                self.enumerated_at = Instant::now();
                true
            }
            Err(e) => {
                eprintln!("重新枚举 HID 设备失败：{e}");
                false
            }
        }
    }

    /// 读一轮全部设备。`rescan` 为 true 时先重新枚举。
    pub fn poll(&mut self, rescan: bool) -> Vec<DeviceInfo> {
        let rescanned = (rescan || self.enumerated_at.elapsed() > RESCAN_AFTER) && self.rescan();
        let ctx = Ctx { api: &self.api, rescanned };
        let mut fresh: Vec<(usize, DeviceInfo)> = Vec::new();
        let mut hid_ids: HashSet<(u16, u16)> = HashSet::new();
        for (i, d) in self.drivers.iter_mut().enumerate() {
            for mut info in d.poll(&ctx) {
                // 系统电量只补漏：HID 驱动已经读到的同一设备不再重复显示
                if info.driver == "system" && info.vid.zip(info.pid).is_some_and(|id| hid_ids.contains(&id)) {
                    continue;
                }
                if info.driver != "system"
                    && let Some(id) = info.vid.zip(info.pid)
                {
                    hid_ids.insert(id);
                }
                // 两个驱动给出同一个 key 时，后来的加个后缀，不互相覆盖
                while fresh.iter().any(|(_, f)| f.key == info.key) {
                    info.key.push('+');
                }
                fresh.push((i, info));
            }
        }

        let now = now();
        let seen: HashSet<String> = fresh.iter().map(|(_, f)| f.key.clone()).collect();
        // 这一轮没出现、但不久前还在的设备：保留，标成离线
        let mut kept: Vec<(usize, DeviceInfo)> = self
            .known
            .iter()
            .filter(|(k, (_, d))| !seen.contains(*k) && now.saturating_sub(d.seen_at) < KEEP_MISSING)
            .map(|(_, (i, d))| (*i, DeviceInfo { online: false, ..d.clone() }))
            .collect();
        fresh.append(&mut kept);

        // 记电量历史，给在线设备填上剩余时间估算
        let online: Vec<DeviceInfo> = fresh.iter().filter(|(_, d)| d.online).map(|(_, d)| d.clone()).collect();
        self.history.record(&online);
        self.history.save();
        for (_, d) in fresh.iter_mut() {
            d.eta = if d.online { self.history.estimate(&d.key) } else { None };
        }

        self.known = fresh.into_iter().map(|(i, d)| (d.key.clone(), (i, d))).collect();
        for k in self.known.keys() {
            if !self.order.contains(k) {
                self.order.push(k.clone());
            }
        }
        self.order.retain(|k| self.known.contains_key(k));
        self.order.iter().map(|k| self.known[k].1.clone()).collect()
    }

    /// 修改一台设备的设置。
    pub fn apply(&mut self, key: &str, setting: &Setting) -> Result<(), String> {
        let Some(&(i, ref info)) = self.known.get(key) else { return Err("设备已断开".into()) };
        if !info.online {
            return Err("设备在睡眠或已关机，唤醒后再试".into());
        }
        let ctx = Ctx { api: &self.api, rescanned: false };
        match self.drivers[i].apply(&ctx, key, setting) {
            Ok(()) => Ok(()),
            // 句柄失效了（拔插过）：重新枚举、让驱动重新找到设备，再试一次
            Err(ApplyError::Stale(e)) => {
                if !self.rescan() {
                    return Err(e);
                }
                let ctx = Ctx { api: &self.api, rescanned: true };
                self.drivers[i].poll(&ctx);
                self.drivers[i].apply(&ctx, key, setting).map_err(ApplyError::message)
            }
            Err(e) => Err(e.message()),
        }
    }

    /// 设备数据文件的问题（格式错误等），给界面显示。
    pub fn problems(&self) -> Vec<String> {
        self.drivers.iter().flat_map(|d| d.problems()).collect()
    }
}
