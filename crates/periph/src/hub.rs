//! Hub：持有共享的 HID 设备列表和驱动链，合并各驱动的结果。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::time::{Duration, Instant};

use hidapi::HidApi;

use crate::drivers::{self, ApplyError, Ctx, Driver};
use crate::history::{History, Point};
use crate::model::{DeviceInfo, KeyColor, Setting, now};

/// 设备列表最长复用多久就重新枚举一次。枚举要打开系统里所有 HID 设备，
/// 所以平时读电量和改设置都复用上一次的列表（BatteryHub device.rs 的 RESCAN_AFTER）。
const RESCAN_AFTER: Duration = Duration::from_secs(10 * 60);
/// 一台设备这一轮没出现时，最多保留多久（灰色显示上次的读数）。
const KEEP_MISSING: u64 = 10 * 60;
/// 只补漏的驱动：前面的驱动已经读到或认领的同一设备（VID/PID 相同），它们就不再显示。
/// families 也算：它按 VID/PID 读的接收器，可能已经由专用驱动（如 rongyuan）认出并接管。
const GAP_FILLERS: [&str; 3] = ["families", "system", "usb"];
/// 通用驱动：只显示名字（usb）或系统给的电量（system），不算真正支持了这台设备。
const GENERIC: [&str; 2] = ["system", "usb"];

/// 诊断信息里的一个 HID 设备（同一 VID/PID 的各个接口合在一起）。
struct HidGroup {
    product: String,
    maker: String,
    bus: &'static str,
    /// 通用驱动把它显示出来了
    shown: bool,
    /// 接口号和用途页
    collections: Vec<String>,
}

/// 诊断信息排成文字。
fn format_report(
    app_version: &str,
    system: &str,
    devices: &[DeviceInfo],
    probes: &[String],
    hid: &BTreeMap<(u16, u16), HidGroup>,
) -> String {
    let id = |vid: Option<u16>, pid: Option<u16>| match vid.zip(pid) {
        Some((v, p)) => format!("{v:04X}:{p:04X}"),
        None => "无 VID/PID".into(),
    };
    let mut out = format!(
        "星枢诊断信息（不含序列号和系统路径）
星枢 {app_version} · {system}
"
    );
    out += &format!(
        "
已显示的设备（{}）
",
        devices.len()
    );
    for d in devices {
        let mut has = Vec::new();
        if d.battery.is_some() {
            has.push("电量");
        }
        if d.dpi.is_some() {
            has.push("DPI");
        }
        if d.rate.is_some() {
            has.push("回报率");
        }
        if !d.zones.is_empty() {
            has.push("灯光");
        }
        if d.key_lighting.is_some() {
            has.push("单键灯色");
        }
        let mut has = if has.is_empty() { "无".to_string() } else { has.join("、") };
        if !d.unverified.is_empty() {
            has += &format!(" · 这种连接下没验证过、暂不开放修改：{}", d.unverified.join("、"));
        }
        let offline = if d.online { "" } else { "（离线）" };
        // 有的设备名自己就带品牌（例如「HyperX Cloud Alpha S」），不重复写
        let name =
            if d.brand.is_empty() || d.name.starts_with(&d.brand) { d.name.clone() } else { format!("{} {}", d.brand, d.name) };
        out += &format!(
            "- {name}{offline} · {} · {} · 驱动 {} · {} · 型号 {} · 读到：{has}
",
            d.conn,
            id(d.vid, d.pid),
            d.driver,
            d.source,
            d.model
        );
    }
    out += "
驱动的只读查询
";
    if probes.is_empty() {
        out += "- 没有可以查询的设备
";
    }
    for p in probes {
        out += &format!(
            "- {p}
"
        );
    }
    out += &format!(
        "
没有专用驱动的 HID 设备（{}）
",
        hid.len()
    );
    for ((vid, pid), g) in hid {
        let shown = if g.shown { "，星枢只显示了名字或系统电量" } else { "" };
        out += &format!(
            "{vid:04X}:{pid:04X}  {}  （{}，{}{shown}）
",
            g.product, g.maker, g.bus
        );
        for c in &g.collections {
            out += &format!(
                "  - {c}
"
            );
        }
    }
    out
}

pub struct Hub {
    api: HidApi,
    enumerated_at: Instant,
    drivers: Vec<Box<dyn Driver>>,
    /// key → (驱动下标, 上一次的读数)。
    known: HashMap<String, (usize, DeviceInfo)>,
    /// 设备第一次出现的顺序，让列表顺序保持稳定。
    order: Vec<String>,
    history: History,
    /// 上一轮各驱动认领、但没作为设备显示的 VID/PID（例如键盘插着线时它的接收器）
    claimed: HashSet<(u16, u16)>,
}

impl Hub {
    /// `user_devices_dir`：用户自己放设备数据（JSON）的文件夹，可以没有。
    ///
    /// 注意：macOS 上 hidapi 把设备管理器挂在「第一次初始化它的线程」的 run loop 上。
    /// 要在一直存在的线程（比如主线程）上创建第一个 Hub；如果在一个会结束的线程上创建，
    /// 那个线程退出后，别的线程再枚举设备会崩溃。桌面端在 setup 里（主线程）创建，没有问题。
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
            claimed: HashSet::new(),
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

    /// 灯光正由 Windows 动态光效管着的在线设备（key）。只看系统的设备列表和注册表，不读设备。
    pub fn dynamic_lighting(&self) -> Vec<String> {
        let lit: Vec<DeviceInfo> =
            self.devices().into_iter().filter(|d| d.online && (!d.zones.is_empty() || d.key_lighting.is_some())).collect();
        crate::dynamic_lighting::controlled_devices(&self.api, &lit)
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

    /// 诊断信息（文字），用户复制后贴到 GitHub Issue 里申请支持新设备。`app_version` 是星枢的版本。
    /// 包括系统版本、已显示的设备、各驱动对还不认识的设备做的只读查询、没有专用驱动的 HID 设备。
    /// 不含序列号和系统路径。会向设备发只读查询，耗时约一两秒。
    pub fn diagnostics(&mut self, app_version: &str) -> String {
        let ctx = Ctx { api: &self.api, rescanned: false };
        let probes: Vec<String> = self.drivers.iter_mut().flat_map(|d| d.diagnose(&ctx)).collect();
        let devices = self.devices();
        // 只由通用驱动显示的设备（只有名字或系统电量）也算没有专用驱动
        // 被驱动认领的（例如键盘插着线时它的接收器）也算有专用驱动
        let mut handled: HashSet<(u16, u16)> =
            devices.iter().filter(|d| !GENERIC.contains(&d.driver)).filter_map(|d| d.vid.zip(d.pid)).collect();
        handled.extend(&self.claimed);
        let generic: HashSet<(u16, u16)> =
            devices.iter().filter(|d| GENERIC.contains(&d.driver)).filter_map(|d| d.vid.zip(d.pid)).collect();
        let mut hid: BTreeMap<(u16, u16), HidGroup> = BTreeMap::new();
        for info in self.api.device_list() {
            let id = (info.vendor_id(), info.product_id());
            let bus = match info.bus_type() {
                hidapi::BusType::Usb => "USB",
                hidapi::BusType::Bluetooth => "蓝牙",
                _ => continue,
            };
            if id.0 == 0 || handled.contains(&id) {
                continue;
            }
            let g = hid.entry(id).or_insert_with(|| HidGroup {
                product: info.product_string().unwrap_or("").to_string(),
                maker: info.manufacturer_string().unwrap_or("").to_string(),
                bus,
                shown: generic.contains(&id),
                collections: Vec::new(),
            });
            let c = format!("接口 {} 用途页 {:04X}:{:04X}", info.interface_number(), info.usage_page(), info.usage());
            if !g.collections.contains(&c) {
                g.collections.push(c);
            }
        }
        let system = format!("{} · {}", crate::sysinfo::os_version(), std::env::consts::ARCH);
        format_report(app_version, &system, &devices, &probes, &hid)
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
        self.claimed.clear();
        let mut notices = HashMap::new();
        for (i, d) in self.drivers.iter_mut().enumerate() {
            let found = d.poll(&ctx);
            let claimed = d.claimed_ids();
            notices.extend(d.notices());
            // 这个驱动读到的 VID/PID 等它这一轮全部处理完才算进去：只补漏的驱动只和**前面的**驱动比，
            // 不和自己比。否则它读到的第二台同型号设备（两个 Xbox 手柄、两只同款有线鼠标）会被当成重复藏掉
            let mut own_ids: Vec<(u16, u16)> = Vec::new();
            for mut info in found {
                // 只补漏的驱动：前面的驱动已经读到或认领的同一设备不再重复显示
                if GAP_FILLERS.contains(&info.driver) && info.vid.zip(info.pid).is_some_and(|id| hid_ids.contains(&id)) {
                    continue;
                }
                own_ids.extend(info.vid.zip(info.pid));
                // 两个驱动给出同一个 key 时，后来的加个后缀，不互相覆盖
                while fresh.iter().any(|(_, f)| f.key == info.key) {
                    info.key.push('+');
                }
                fresh.push((i, info));
            }
            hid_ids.extend(own_ids);
            self.claimed.extend(&claimed);
            hid_ids.extend(claimed);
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
            // 每轮重新填：保留下来的离线设备也要更新，问题解决后提示就消失
            d.notice = d.vid.zip(d.pid).and_then(|id| notices.get(&id).cloned());
        }

        // 新设备按驱动链和驱动返回的顺序排在后面（不能按 HashMap 的遍历顺序，那是随机的）
        for (_, d) in &fresh {
            if !self.order.contains(&d.key) {
                self.order.push(d.key.clone());
            }
        }
        self.known = fresh.into_iter().map(|(i, d)| (d.key.clone(), (i, d))).collect();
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

    /// 读一台键盘第 `slot` 套自定义灯色。句柄失效时和改设置一样重新枚举后再试一次。
    pub fn key_colors(&mut self, key: &str, slot: u8) -> Result<Vec<KeyColor>, String> {
        let Some(&(i, ref info)) = self.known.get(key) else { return Err("设备已断开".into()) };
        if !info.online {
            return Err("设备在睡眠或已关机，唤醒后再试".into());
        }
        let ctx = Ctx { api: &self.api, rescanned: false };
        match self.drivers[i].key_colors(&ctx, key, slot) {
            Err(ApplyError::Stale(e)) => {
                if !self.rescan() {
                    return Err(e);
                }
                let ctx = Ctx { api: &self.api, rescanned: true };
                self.drivers[i].poll(&ctx);
                self.drivers[i].key_colors(&ctx, key, slot).map_err(ApplyError::message)
            }
            other => other.map_err(ApplyError::message),
        }
    }

    /// 设备数据文件的问题（格式错误等），给界面显示。
    pub fn problems(&self) -> Vec<String> {
        self.drivers.iter().flat_map(|d| d.problems()).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::drivers::IdNotice;
    use crate::model::{Kind, Notice, Rate};

    /// 假驱动：每轮返回 `out` 里的设备；改设置时依次返回 `results` 里的结果。
    #[derive(Clone, Default)]
    struct FakeDriver {
        out: Arc<Mutex<Vec<DeviceInfo>>>,
        claims: Arc<Mutex<Vec<(u16, u16)>>>,
        notices: Arc<Mutex<Vec<IdNotice>>>,
        results: Arc<Mutex<VecDeque<Result<(), ApplyError>>>>,
        polls: Arc<AtomicUsize>,
        applies: Arc<AtomicUsize>,
    }

    impl Driver for FakeDriver {
        fn id(&self) -> &'static str {
            "fake"
        }
        fn poll(&mut self, _ctx: &Ctx) -> Vec<DeviceInfo> {
            self.polls.fetch_add(1, Ordering::SeqCst);
            self.out.lock().unwrap().clone()
        }
        fn claimed_ids(&self) -> Vec<(u16, u16)> {
            self.claims.lock().unwrap().clone()
        }
        fn notices(&self) -> Vec<IdNotice> {
            self.notices.lock().unwrap().clone()
        }
        fn apply(&mut self, _ctx: &Ctx, _key: &str, _s: &Setting) -> Result<(), ApplyError> {
            self.applies.fetch_add(1, Ordering::SeqCst);
            self.results.lock().unwrap().pop_front().unwrap_or(Ok(()))
        }
    }

    fn dev(driver: &'static str, key: &str, id: Option<(u16, u16)>) -> DeviceInfo {
        let mut d = DeviceInfo::basic(driver, key.into(), key.into(), Kind::Mouse);
        d.vid = id.map(|i| i.0);
        d.pid = id.map(|i| i.1);
        d
    }

    /// Hub 会创建真实的 hidapi 上下文。macOS 上 hidapi 绑在第一次初始化它的线程上，
    /// 而测试框架每个测试跑在一个用完就结束的线程里：先在一个永不退出的线程上初始化一次，
    /// 让它一直保持着；测试之间再排队，避免同时枚举。
    static HIDAPI: Mutex<()> = Mutex::new(());

    fn keep_hidapi_alive() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _api = HidApi::new();
                tx.send(()).ok();
                loop {
                    std::thread::park();
                }
            });
            rx.recv().ok();
        });
    }

    struct TestHub {
        hub: Hub,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    fn hub(drivers: &[&FakeDriver]) -> TestHub {
        keep_hidapi_alive();
        let lock = HIDAPI.lock().unwrap_or_else(|e| e.into_inner());
        let hub = Hub::with_drivers(drivers.iter().map(|d| Box::new((*d).clone()) as Box<dyn Driver>).collect()).unwrap();
        TestHub { hub, _lock: lock }
    }

    #[test]
    fn same_key_from_two_drivers_does_not_overwrite() {
        let (a, b) = (FakeDriver::default(), FakeDriver::default());
        *a.out.lock().unwrap() = vec![dev("logitech", "k", None)];
        *b.out.lock().unwrap() = vec![dev("families", "k", None)];
        let keys: Vec<String> = hub(&[&a, &b]).hub.poll(false).into_iter().map(|d| d.key).collect();
        assert_eq!(keys, vec!["k", "k+"]);
    }

    #[test]
    fn system_battery_only_fills_gaps() {
        let (hid, sys) = (FakeDriver::default(), FakeDriver::default());
        *hid.out.lock().unwrap() = vec![dev("logitech", "logi", Some((0x046D, 0xB023)))];
        *sys.out.lock().unwrap() =
            vec![dev("system", "sys-same", Some((0x046D, 0xB023))), dev("system", "sys-other", Some((0x004C, 0x0269)))];
        let keys: Vec<String> = hub(&[&hid, &sys]).hub.poll(false).into_iter().map(|d| d.key).collect();
        assert_eq!(keys, vec!["logi", "sys-other"]);
    }

    #[test]
    fn usb_wired_devices_only_fill_gaps() {
        // 有线 NJ98 已由 rongyuan 读到，USB 有线外设驱动看到的同一台不再显示；别的有线设备照常显示
        let (ry, usb) = (FakeDriver::default(), FakeDriver::default());
        *ry.out.lock().unwrap() = vec![dev("rongyuan", "nj98", Some((0x3151, 0x4015)))];
        *usb.out.lock().unwrap() =
            vec![dev("usb", "usb-nj98", Some((0x3151, 0x4015))), dev("usb", "usb-hyperx", Some((0x03F0, 0x0C91)))];
        let keys: Vec<String> = hub(&[&ry, &usb]).hub.poll(false).into_iter().map(|d| d.key).collect();
        assert_eq!(keys, vec!["nj98", "usb-hyperx"]);
    }

    #[test]
    fn same_model_twice_from_one_gap_filler_both_show() {
        // 两个 Xbox 手柄（系统蓝牙）、两只同款有线鼠标（usb）、两套同款 2.4G 键盘（families）：
        // 只补漏的驱动不和自己读到的去重，每台都显示；和前面的驱动重复的照样跳过
        let (logi, fam, sys, usb) = (FakeDriver::default(), FakeDriver::default(), FakeDriver::default(), FakeDriver::default());
        *logi.out.lock().unwrap() = vec![dev("logitech", "logi", Some((0x046D, 0xC08B)))];
        *fam.out.lock().unwrap() =
            vec![dev("families", "kb-1", Some((0x3151, 0x4011))), dev("families", "kb-2", Some((0x3151, 0x4011)))];
        *sys.out.lock().unwrap() =
            vec![dev("system", "xbox-1", Some((0x045E, 0x0B13))), dev("system", "xbox-2", Some((0x045E, 0x0B13)))];
        *usb.out.lock().unwrap() = vec![
            dev("usb", "usb-logi", Some((0x046D, 0xC08B))),
            dev("usb", "usb-kb", Some((0x3151, 0x4011))),
            dev("usb", "mouse-1", Some((0x1234, 0x5678))),
            dev("usb", "mouse-2", Some((0x1234, 0x5678))),
        ];
        let keys: Vec<String> = hub(&[&logi, &fam, &sys, &usb]).hub.poll(false).into_iter().map(|d| d.key).collect();
        assert_eq!(keys, vec!["logi", "kb-1", "kb-2", "xbox-1", "xbox-2", "mouse-1", "mouse-2"]);
    }

    #[test]
    fn claimed_receiver_is_not_shown_again() {
        // NJ98 插着线：rongyuan 读到有线的 NJ98，并认领它的 2.4G 接收器；families 读到的接收器不再显示
        let (ry, fam) = (FakeDriver::default(), FakeDriver::default());
        *ry.out.lock().unwrap() = vec![dev("rongyuan", "rongyuan:1021", Some((0x3151, 0x4015)))];
        *ry.claims.lock().unwrap() = vec![(0x3151, 0x4011)];
        *fam.out.lock().unwrap() =
            vec![dev("families", "fam-dongle", Some((0x3151, 0x4011))), dev("families", "fam-other", Some((0x05AC, 0x024F)))];
        let keys: Vec<String> = hub(&[&ry, &fam]).hub.poll(false).into_iter().map(|d| d.key).collect();
        assert_eq!(keys, vec!["rongyuan:1021", "fam-other"]);
    }

    #[test]
    fn notice_goes_to_every_card_of_that_receiver_and_clears_afterwards() {
        // 接收器卡住：rongyuan 这一轮读不到 NJ98，families 显示通用卡片；两张卡片（一张是保留的离线读数）都带提示
        let (ry, fam) = (FakeDriver::default(), FakeDriver::default());
        *ry.out.lock().unwrap() = vec![dev("rongyuan", "rongyuan:1021", Some((0x3151, 0x4011)))];
        let mut t = hub(&[&ry, &fam]);
        let h = &mut t.hub;
        assert!(h.poll(false).iter().all(|d| d.notice.is_none()));
        ry.out.lock().unwrap().clear();
        let notice = Notice { short: None, text: "重新插拔接收器".into() };
        *ry.notices.lock().unwrap() = vec![((0x3151, 0x4011), notice.clone())];
        *fam.out.lock().unwrap() =
            vec![dev("families", "fam-dongle", Some((0x3151, 0x4011))), dev("families", "fam-other", Some((0x05AC, 0x024F)))];
        let got: Vec<_> = h.poll(false).into_iter().map(|d| (d.key, d.online, d.notice)).collect();
        assert_eq!(
            got,
            vec![
                ("rongyuan:1021".into(), false, Some(notice.clone())),
                ("fam-dongle".into(), true, Some(notice)),
                ("fam-other".into(), true, None),
            ]
        );
        // 恢复以后提示消失
        ry.notices.lock().unwrap().clear();
        assert!(h.poll(false).iter().all(|d| d.notice.is_none()));
    }

    #[test]
    fn missing_device_is_kept_offline_for_a_while() {
        let a = FakeDriver::default();
        *a.out.lock().unwrap() = vec![dev("logitech", "recent", None), {
            let mut old = dev("logitech", "old", None);
            old.seen_at = now() - KEEP_MISSING - 1;
            old
        }];
        let mut t = hub(&[&a]);
        let h = &mut t.hub;
        h.poll(false);
        a.out.lock().unwrap().clear(); // 这一轮两台都没出现
        let devs = h.poll(false);
        assert_eq!(devs.len(), 1, "超过保留时间的设备应该消失");
        assert_eq!(devs[0].key, "recent");
        assert!(!devs[0].online);
    }

    #[test]
    fn stale_handle_is_retried_once_after_rescan() {
        let a = FakeDriver::default();
        *a.out.lock().unwrap() = vec![dev("logitech", "k", None)];
        let mut t = hub(&[&a]);
        let h = &mut t.hub;
        h.poll(false);
        a.results.lock().unwrap().extend([Err(ApplyError::Stale("拔插过".into())), Ok(())]);
        let polls = a.polls.load(Ordering::SeqCst);
        assert!(h.apply("k", &Setting::Dpi(800)).is_ok());
        assert_eq!(a.applies.load(Ordering::SeqCst), 2);
        assert_eq!(a.polls.load(Ordering::SeqCst), polls + 1, "重试前要让驱动重新找一次设备");
    }

    #[test]
    fn other_failures_are_not_retried() {
        let a = FakeDriver::default();
        *a.out.lock().unwrap() = vec![dev("logitech", "k", None)];
        let mut t = hub(&[&a]);
        let h = &mut t.hub;
        h.poll(false);
        a.results.lock().unwrap().push_back(Err(ApplyError::Failed("不支持".into())));
        assert_eq!(h.apply("k", &Setting::Dpi(800)).unwrap_err(), "不支持");
        assert_eq!(a.applies.load(Ordering::SeqCst), 1);
        // 不认识的设备、离线的设备直接拒绝
        assert!(h.apply("nope", &Setting::Dpi(800)).is_err());
    }

    #[test]
    fn diagnostics_report_lists_devices_probes_and_unsupported_hid() {
        let mut kb = dev("rongyuan", "rongyuan:1021", Some((0x3151, 0x4011)));
        (kb.brand, kb.name, kb.conn, kb.source, kb.model) =
            ("Keydous".into(), "NJ98".into(), "2.4G 接收器".into(), "容源协议".into(), "keydous:nj98".into());
        kb.rate = Some(Rate { current: 1000, choices: vec![1000], writable: true });
        let mut mouse = dev("usb", "usb:1", Some((0x1234, 0x0001)));
        (mouse.brand, mouse.name) = ("Maker".into(), "Maker Mouse".into());
        mouse.online = false;
        let mut hid = BTreeMap::new();
        hid.insert(
            (0x1234, 0x0001),
            HidGroup {
                product: "Mouse".into(),
                maker: "Maker".into(),
                bus: "USB",
                shown: true,
                collections: vec!["接口 0 用途页 0001:0002".into()],
            },
        );
        let probes = vec!["容源 yc500 3151:4011：接收器，设备 ID 1021（Keydous NJ98，已支持）".to_string()];
        let r = format_report("0.2.0", "Windows 11 26H2（26300.9974） · x86_64", &[kb, mouse], &probes, &hid);
        assert!(r.contains("星枢 0.2.0 · Windows 11 26H2（26300.9974） · x86_64"), "{r}");
        assert!(
            r.contains("- Keydous NJ98 · 2.4G 接收器 · 3151:4011 · 驱动 rongyuan · 容源协议 · 型号 keydous:nj98 · 读到：回报率"),
            "{r}"
        );
        assert!(r.contains("- Maker Mouse（离线） · "), "{r}");
        assert!(r.contains("- 容源 yc500 3151:4011：接收器，设备 ID 1021"), "{r}");
        assert!(
            r.contains(
                "1234:0001  Mouse  （Maker，USB，星枢只显示了名字或系统电量）
  - 接口 0 用途页 0001:0002"
            ),
            "{r}"
        );
        // 没有查询结果时也说清楚
        assert!(format_report("0.2.0", "x", &[], &[], &BTreeMap::new()).contains("没有可以查询的设备"));
    }
}
