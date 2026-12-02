//! Hub：持有共享的 HID 设备列表和驱动链，合并各驱动的结果。

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use hidapi::HidApi;

use crate::drivers::{self, ApplyError, Ctx, Driver};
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
}

impl Hub {
    /// `user_devices_dir`：用户自己放设备数据（JSON）的文件夹，可以没有。
    pub fn new(user_devices_dir: Option<&Path>) -> Result<Self, String> {
        Self::with_drivers(drivers::builtin(user_devices_dir))
    }

    pub fn with_drivers(drivers: Vec<Box<dyn Driver>>) -> Result<Self, String> {
        let api = HidApi::new().map_err(|e| e.to_string())?;
        Ok(Self { api, enumerated_at: Instant::now(), drivers, known: HashMap::new(), order: Vec::new() })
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
