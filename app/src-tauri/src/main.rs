// Windows 正式版不弹控制台窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod images;
// 托盘条目只有 Windows 用（每台设备一个通知区图标）；测试在所有平台都跑
#[cfg(any(windows, test))]
mod tray;
#[cfg(windows)]
mod tray_icon;
#[cfg(windows)]
mod tray_win;
mod update;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use hidpp::battery::ChargeState;
use hidpp::led::Effect;
use periph::alerts::LowBattery;
use periph::history::Point;
use periph::{DeviceInfo, Hub, KeyColor, Setting};
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;

const TRAY_ID: &str = "main-tray";
/// 后台刷新电量的间隔。
const REFRESH_EVERY: Duration = Duration::from_secs(300);
/// 多久看一次有没有设备插拔（只比较 HID 设备列表，不读设备）。
const HOTPLUG_EVERY: Duration = Duration::from_secs(3);

/// 用户设置，存在数据目录的 settings.json。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Settings {
    /// 低电量提醒阈值（百分比），null 表示关闭。
    low_battery_alert: Option<u8>,
    /// 用户给设备改的名字：设备 key → 名字。没改过的设备用设备自己的名字。
    #[serde(default)]
    names: BTreeMap<String, String>,
    /// Windows 通知区每台设备一个电量图标：用户手动选过的设备 key → 显示 / 不显示。
    /// 没选过的设备按默认规则（有电量读数的显示），见 tray.rs。
    #[serde(default)]
    tray: BTreeMap<String, bool>,
    /// 检查更新时要不要提示预发布版本。
    #[serde(default)]
    prerelease_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { low_battery_alert: Some(20), names: BTreeMap::new(), tray: BTreeMap::new(), prerelease_updates: false }
    }
}

/// 用户改过的设备名，托盘和通知用（前端自己从 get_settings 拿）。
struct Names(Mutex<BTreeMap<String, String>>);

/// 菜单栏和通知里显示的名字：改过名就用改的名字，否则用设备名。
fn display_name(app: &AppHandle, d: &DeviceInfo, short: bool) -> String {
    let custom = app.state::<Names>().0.lock().unwrap_or_else(|e| e.into_inner()).get(&d.key).cloned();
    match custom {
        Some(n) => n,
        None if short => short_name(&d.name).to_string(),
        None => d.name.clone(),
    }
}

fn load_settings(app: &AppHandle) -> Settings {
    data_file(app, "settings.json")
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_settings(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let path = data_file(app, "settings.json").ok_or("找不到数据目录")?;
    std::fs::write(path, serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn data_file(app: &AppHandle, name: &str) -> Option<PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join(name))
}

struct AlertState(Mutex<LowBattery>);

/// 设备层。HID 访问一次只允许一个，避免两个请求的回包串在一起，所以整个 Hub 放在锁里。
#[derive(Clone)]
struct HubState(Arc<Mutex<Hub>>);

impl HubState {
    fn with<R>(&self, f: impl FnOnce(&mut Hub) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// 托盘上用的短名：去掉品牌前缀，取第一个带数字的词（M650、G502），没有就取第一个词（PRO）。
/// 和前端 model.js 的默认昵称规则一致。
fn short_name(name: &str) -> &str {
    let words: Vec<&str> = name.split_whitespace().collect();
    let words = match words.first() {
        Some(w) if w.eq_ignore_ascii_case("logitech") || w.eq_ignore_ascii_case("logi") => &words[1..],
        _ => &words[..],
    };
    words.iter().find(|w| w.chars().any(|c| c.is_ascii_digit())).or(words.first()).copied().unwrap_or(name)
}

/// 托盘上显示的电量文字，例如 "PRO 80% · M650 55%"。只列在线的设备。
/// `name` 给出每台设备显示的名字（改过名的用改的名字）。
fn tray_text(devs: &[DeviceInfo], name: impl Fn(&DeviceInfo) -> String) -> String {
    devs.iter()
        .filter(|d| d.online)
        .filter_map(|d| {
            let b = d.battery.as_ref()?;
            let charging = matches!(b.state, ChargeState::Charging);
            // 由电压估算的电量也直接写数值（「按电压估算」只在详情里注明）
            let pct = b.percent.map(|p| format!("{p}%")).unwrap_or_else(|| "?".into());
            Some(format!("{} {pct}{}", name(d), if charging { "⚡" } else { "" }))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 电量不高于多少算低电量（托盘图标的低电量样式）：跟低电量提醒的阈值一致，提醒关掉时按 20%。
#[cfg(windows)]
fn low_at(app: &AppHandle) -> u8 {
    app.state::<AlertState>().0.lock().unwrap_or_else(|e| e.into_inner()).threshold.unwrap_or(20)
}

/// 总托盘图标的菜单。Windows 上多一个子菜单，选哪些设备在通知区单独显示电量图标；有新版本时最上面多一项。
fn tray_menu(app: &AppHandle, #[allow(unused)] devs: &[DeviceInfo]) -> tauri::Result<Menu<tauri::Wry>> {
    let open = MenuItem::with_id(app, "open", "打开星枢", true, None::<&str>)?;
    let refresh_item = MenuItem::with_id(app, "refresh", "刷新电量", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    #[cfg(windows)]
    let menu = {
        let choices = tray_win::choices_submenu(app, devs)?;
        Menu::with_items(app, &[&open, &refresh_item, &choices, &quit])?
    };
    #[cfg(not(windows))]
    let menu = Menu::with_items(app, &[&open, &refresh_item, &quit])?;
    if let Some(version) = update::available(app) {
        menu.prepend(&MenuItem::with_id(app, "update", format!("有新版本 {version}…"), true, None::<&str>)?)?;
    }
    Ok(menu)
}

/// 换一份新的托盘菜单。只在后台线程调用：设备变化和发现新版本可能同时触发，用锁排队，免得旧菜单盖掉新的。
fn rebuild_tray_menu(app: &AppHandle, devs: &[DeviceInfo]) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY_ID), tray_menu(app, devs)) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// 在后台线程按现在的设备重建托盘菜单（发现新版本时用）。
fn rebuild_tray_menu_soon(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let devs = app.state::<HubState>().with(|h| h.devices());
        rebuild_tray_menu(&app, &devs);
    });
}

fn update_tray(app: &AppHandle, devs: &[DeviceInfo]) {
    #[cfg(windows)]
    tray_win::sync(app, devs.to_vec(), low_at(app), rebuild_tray_menu);
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let text = tray_text(devs, |d| display_name(app, d, true));
        let tip = if text.is_empty() { "星枢：没有在线设备".to_string() } else { text.clone() };
        let _ = tray.set_tooltip(Some(&tip));
        // 只有 macOS 菜单栏能显示文字
        #[cfg(target_os = "macos")]
        let _ = tray.set_title(Some(&text));
    }
}

/// 读一轮设备并更新托盘。`rescan` 为 true 时先重新枚举 HID 设备。
async fn scan(app: &AppHandle, rescan: bool) -> Result<Vec<DeviceInfo>, String> {
    let hub = app.state::<HubState>().inner().clone();
    let devs = tauri::async_runtime::spawn_blocking(move || hub.with(|h| h.poll(rescan))).await.map_err(|e| e.to_string())?;
    update_tray(app, &devs);
    notify_low_battery(app, &devs);
    Ok(devs)
}

/// 低电量时发系统通知（每台设备每轮放电一次）。
fn notify_low_battery(app: &AppHandle, devs: &[DeviceInfo]) {
    let due = app.state::<AlertState>().0.lock().unwrap_or_else(|e| e.into_inner()).check(devs);
    for (key, pct) in due {
        let Some(d) = devs.iter().find(|d| d.key == key) else { continue };
        let name = display_name(app, d, false);
        let _ = app.notification().builder().title("星枢：电量低").body(format!("{name} 只剩 {pct}%，记得充电")).show();
    }
}

/// 前端主动刷新：直接返回结果，不再另外推送事件（否则同一份数据会渲染两次）。
#[tauri::command]
async fn list_devices(app: AppHandle) -> Result<Vec<DeviceInfo>, String> {
    scan(&app, true).await
}

async fn apply(hub: State<'_, HubState>, key: String, setting: Setting) -> Result<(), String> {
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || hub.with(|h| h.apply(&key, &setting))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_dpi(hub: State<'_, HubState>, key: String, value: u16) -> Result<(), String> {
    apply(hub, key, Setting::Dpi(value)).await
}

#[tauri::command]
async fn set_report_rate(hub: State<'_, HubState>, key: String, hz: u16) -> Result<(), String> {
    apply(hub, key, Setting::ReportRate(hz)).await
}

#[tauri::command]
async fn set_effect(hub: State<'_, HubState>, key: String, effect: Effect) -> Result<(), String> {
    apply(hub, key, Setting::Effect(effect)).await
}

/// 切到自定义灯色第 slot 套（从 0 起），亮度 0–4。
#[tauri::command]
async fn set_custom_light(hub: State<'_, HubState>, key: String, slot: u8, brightness: u8) -> Result<(), String> {
    apply(hub, key, Setting::CustomLight { slot, brightness }).await
}

/// 自定义灯色的备份：每台键盘每一套一份，第一次读或改那一套时写下，之后不再覆盖，
/// 所以留下的总是星枢第一次碰它之前的颜色。
fn key_backup_path(app: &AppHandle, key: &str, slot: u8) -> Result<PathBuf, String> {
    let safe: String = key.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    Ok(data_dir(app, "key-color-backups")?.join(format!("{safe}-slot{}.json", u16::from(slot) + 1)))
}

fn backup_once(path: &PathBuf, colors: &[KeyColor]) -> Result<(), String> {
    if path.exists() {
        return Ok(());
    }
    std::fs::write(path, serde_json::to_vec_pretty(colors).map_err(|e| e.to_string())?)
        .map_err(|e| format!("备份原来的颜色失败：{e}"))
}

/// 读键盘第 slot 套自定义灯色（键盘当前要正在用这一套）。第一次读到时顺便备份。
#[tauri::command]
async fn key_colors(app: AppHandle, hub: State<'_, HubState>, key: String, slot: u8) -> Result<Vec<KeyColor>, String> {
    let path = key_backup_path(&app, &key, slot)?;
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let colors = hub.with(|h| h.key_colors(&key, slot))?;
        backup_once(&path, &colors)?;
        Ok(colors)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 改第 slot 套里一些键的颜色。这一套还没备份过的话，先读出原来的颜色存好再改。
#[tauri::command]
async fn set_key_colors(
    app: AppHandle,
    hub: State<'_, HubState>,
    key: String,
    slot: u8,
    colors: Vec<KeyColor>,
) -> Result<(), String> {
    let path = key_backup_path(&app, &key, slot)?;
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        hub.with(|h| {
            if !path.exists() {
                backup_once(&path, &h.key_colors(&key, slot)?)?;
            }
            h.apply(&key, &Setting::KeyColors { slot, colors })
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 用备份把第 slot 套恢复成星枢第一次碰它之前的颜色，返回恢复后的颜色。
#[tauri::command]
async fn restore_key_colors(app: AppHandle, hub: State<'_, HubState>, key: String, slot: u8) -> Result<Vec<KeyColor>, String> {
    let path = key_backup_path(&app, &key, slot)?;
    let bytes = std::fs::read(&path).map_err(|_| "这一套还没有备份（星枢还没改过它）".to_string())?;
    let colors: Vec<KeyColor> = serde_json::from_slice(&bytes).map_err(|e| format!("备份文件损坏：{e}"))?;
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        hub.with(|h| h.apply(&key, &Setting::KeyColors { slot, colors: colors.clone() }))?;
        Ok(colors)
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------- 灯光方案和套名（periph::schemes，存在数据目录的 light-schemes.json）----------

/// 方案库每次改动都是「读文件 → 改 → 写回」：同一时间只让一个命令做，免得两次改动互相覆盖。
static SCHEMES: Mutex<()> = Mutex::new(());

fn with_schemes<R>(app: &AppHandle, f: impl FnOnce(&mut periph::schemes::Library) -> Result<R, String>) -> Result<R, String> {
    let _guard = SCHEMES.lock().unwrap_or_else(|e| e.into_inner());
    let path = data_file(app, "light-schemes.json").ok_or("找不到数据目录")?;
    f(&mut periph::schemes::Library::open(&path)?)
}

#[tauri::command]
fn list_schemes(app: AppHandle) -> Result<Vec<periph::schemes::Scheme>, String> {
    with_schemes(&app, |lib| Ok(lib.list().to_vec()))
}

/// 存一个新方案。layout：单键方案的键位数据名；body：方案内容（界面定的结构）。
#[tauri::command]
fn create_scheme(
    app: AppHandle,
    name: String,
    layout: Option<String>,
    body: serde_json::Value,
) -> Result<periph::schemes::Scheme, String> {
    with_schemes(&app, |lib| lib.create(&name, layout, body, periph::model::now()))
}

#[tauri::command]
fn rename_scheme(app: AppHandle, id: String, name: String) -> Result<(), String> {
    with_schemes(&app, |lib| lib.rename(&id, &name))
}

#[tauri::command]
fn update_scheme(app: AppHandle, id: String, body: serde_json::Value) -> Result<(), String> {
    with_schemes(&app, |lib| lib.update(&id, body))
}

#[tauri::command]
fn delete_scheme(app: AppHandle, id: String) -> Result<(), String> {
    with_schemes(&app, |lib| lib.delete(&id))
}

/// 把全部方案导出成一个文件，放进系统的「下载」文件夹，并在资源管理器 / 访达里选中它。返回文件的路径。
#[tauri::command]
fn export_schemes(app: AppHandle) -> Result<String, String> {
    let text = with_schemes(&app, |lib| lib.export())?;
    let dir = app.path().download_dir().map_err(|e| format!("找不到「下载」文件夹：{e}"))?;
    let path = write_new(&dir, "星枢灯光方案", "json", text.as_bytes()).map_err(|e| format!("文件没写成：{e}"))?;
    let _ = reveal_file(&path);
    Ok(path.to_string_lossy().into_owned())
}

/// 导入一个导出文件（text 是文件内容）。文件有问题时报错，方案库不动。
#[tauri::command]
fn import_schemes(app: AppHandle, text: String) -> Result<periph::schemes::Imported, String> {
    with_schemes(&app, |lib| lib.import(&text, periph::model::now()))
}

/// 在 dir 里新建一个文件写进去，同名的文件已经有了就在名字后面加编号，不覆盖。
fn write_new(dir: &std::path::Path, stem: &str, ext: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::{ErrorKind, Write};
    for k in 1.. {
        let name = if k == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({k}).{ext}") };
        let path = dir.join(name);
        match std::fs::File::create_new(&path) {
            Ok(mut f) => return f.write_all(bytes).map(|()| path),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!("编号用不完")
}

/// 一台键盘各套自定义灯色的名字（没起名的是 null）。
#[tauri::command]
fn slot_names(app: AppHandle, key: String) -> Result<Vec<Option<String>>, String> {
    with_schemes(&app, |lib| Ok(lib.slot_names(&key)))
}

/// 给第 slot 套起名；空名字表示去掉名字。
#[tauri::command]
fn set_slot_name(app: AppHandle, key: String, slot: u8, name: String) -> Result<(), String> {
    with_schemes(&app, |lib| lib.set_slot_name(&key, slot, &name))
}

/// 某台设备最近 hours 小时的电量历史。
#[tauri::command]
fn device_history(hub: State<'_, HubState>, key: String, hours: u64) -> Vec<Point> {
    hub.with(|h| h.history(&key, hours.min(7 * 24)))
}

/// 诊断信息（文字），用户复制后贴到 GitHub Issue 申请支持新设备。会向设备发只读查询，放到后台线程。
#[tauri::command]
async fn diagnostics(app: AppHandle, hub: State<'_, HubState>) -> Result<String, String> {
    let version = app.package_info().version.to_string();
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || hub.with(|h| h.diagnostics(&version))).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn get_settings(app: AppHandle) -> Settings {
    load_settings(&app)
}

/// 给设备改名；name 为空或 null 表示恢复设备自己的名字。改完马上更新菜单栏。
#[tauri::command]
fn set_device_name(
    app: AppHandle,
    names: State<'_, Names>,
    hub: State<'_, HubState>,
    key: String,
    name: Option<String>,
) -> Result<(), String> {
    let name = name.map(|n| n.trim().chars().take(40).collect::<String>()).filter(|n| !n.is_empty());
    let mut s = load_settings(&app);
    match &name {
        Some(n) => s.names.insert(key.clone(), n.clone()),
        None => s.names.remove(&key),
    };
    save_settings(&app, &s)?;
    *names.0.lock().unwrap_or_else(|e| e.into_inner()) = s.names;
    update_tray(&app, &hub.with(|h| h.devices()));
    Ok(())
}

/// 设置低电量提醒阈值；null 表示关闭。托盘图标的低电量样式跟着变。
#[tauri::command]
fn set_low_battery_alert(
    app: AppHandle,
    alerts: State<'_, AlertState>,
    hub: State<'_, HubState>,
    threshold: Option<u8>,
) -> Result<(), String> {
    let threshold = threshold.map(|t| t.clamp(5, 50));
    let mut s = load_settings(&app);
    s.low_battery_alert = threshold;
    save_settings(&app, &s)?;
    alerts.0.lock().unwrap_or_else(|e| e.into_inner()).threshold = threshold;
    update_tray(&app, &hub.with(|h| h.devices()));
    Ok(())
}

/// 选一台设备在 Windows 通知区显不显示单独的电量图标（其他系统只存下设置）。
#[tauri::command]
fn set_tray_device(app: AppHandle, key: String, shown: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        tray_win::set_choice(&app, &key, shown, low_at(&app), rebuild_tray_menu);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let mut s = load_settings(&app);
        s.tray.insert(key, shown);
        save_settings(&app, &s)
    }
}

// ---------- 设备图片 ----------

fn image_store(app: &AppHandle) -> Result<images::Store, String> {
    Ok(images::Store::new(data_dir(app, "device-images")?))
}

/// 全部自选的设备图：设备 key → 图片绝对路径（前端用 asset 协议加载）。
#[tauri::command]
fn device_images(app: AppHandle) -> Result<std::collections::BTreeMap<String, String>, String> {
    Ok(image_store(&app)?.all())
}

/// 保存一台设备的图片。请求体是图片的原始字节，设备 key 放在请求头 x-device-key 里，
/// 这样几 MB 的图片不用转成 JSON 数组。
#[tauri::command]
fn set_device_image(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("没有收到图片数据".into()) };
    let key = request.headers().get("x-device-key").and_then(|v| v.to_str().ok()).ok_or("缺少设备标识")?;
    image_store(&app)?.set(key, bytes)
}

fn model_store(app: &AppHandle) -> Result<images::Store, String> {
    Ok(images::Store::of(data_dir(app, "device-models")?, images::Kind::Model))
}

/// 全部自选的 3D 模型：设备 key → .glb 文件的绝对路径。
#[tauri::command]
fn device_models(app: AppHandle) -> Result<std::collections::BTreeMap<String, String>, String> {
    Ok(model_store(&app)?.all())
}

/// 保存一台设备的 .glb 模型（和图片一样：请求体是原始字节，设备 key 在请求头里）。
#[tauri::command]
fn set_device_model(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("没有收到模型数据".into()) };
    let key = request.headers().get("x-device-key").and_then(|v| v.to_str().ok()).ok_or("缺少设备标识")?;
    model_store(&app)?.set(key, bytes)
}

/// 删掉一台设备的自选模型，回到内置模型。
#[tauri::command]
fn clear_device_model(app: AppHandle, key: String) -> Result<(), String> {
    model_store(&app)?.clear(&key)
}

/// 删掉一台设备的自选图片，回到默认图。
#[tauri::command]
fn clear_device_image(app: AppHandle, key: String) -> Result<(), String> {
    image_store(&app)?.clear(&key)
}

/// 设备数据文件夹里有问题的文件（格式错误等）。
#[tauri::command]
fn device_data_problems(hub: State<'_, HubState>) -> Vec<String> {
    hub.with(|h| h.problems())
}

// ---------- 用户主题和设备数据 ----------

#[derive(Debug, Serialize)]
struct UserTheme {
    /// 主题文件夹的绝对路径，前端用它把 CSS 里的相对图片路径换成本地资源地址。
    dir: String,
    /// theme.json 原文，由前端校验。
    manifest: String,
    css: Option<String>,
}

fn data_dir(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join(name);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// 读取主题文件夹里的所有主题。只读 theme.json 和 theme.css，不执行任何东西。
#[tauri::command]
fn list_user_themes(app: AppHandle) -> Result<Vec<UserTheme>, String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(data_dir(&app, "themes")?).map_err(|e| e.to_string())?.flatten() {
        let dir = entry.path();
        let Ok(manifest) = std::fs::read_to_string(dir.join("theme.json")) else { continue };
        let css = std::fs::read_to_string(dir.join("theme.css")).ok();
        out.push(UserTheme { dir: dir.to_string_lossy().into_owned(), manifest, css });
    }
    Ok(out)
}

/// 用系统的默认方式打开文件夹或网址。
fn reveal(dir: PathBuf) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let cmd = "xdg-open";
    std::process::Command::new(cmd).arg(dir).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// 打开文件所在的文件夹并选中它。
fn reveal_file(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // explorer 自己解析命令行：/select, 后面的路径要带引号，不能让标准库按通常的规则转义
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg("-R").arg(path).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    reveal(path.parent().unwrap_or(path).to_path_buf())
}

/// 灯光正由 Windows 动态光效管着的设备（key），灯光页据此提示。只读系统信息，不碰设备。
#[tauri::command]
async fn dynamic_lighting(hub: State<'_, HubState>) -> Result<Vec<String>, String> {
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || hub.with(|h| h.dynamic_lighting())).await.map_err(|e| e.to_string())
}

/// 打开 Windows 设置里的「动态光效」页，开关由用户自己改。
#[tauri::command]
fn open_dynamic_lighting_settings() -> Result<(), String> {
    if cfg!(windows) {
        reveal("ms-settings:personalization-lighting".into())
    } else {
        Err("只有 Windows 有动态光效".into())
    }
}

/// 在访达 / 资源管理器里打开主题文件夹。
#[tauri::command]
fn open_themes_dir(app: AppHandle) -> Result<(), String> {
    reveal(data_dir(&app, "themes")?)
}

/// 打开设备数据文件夹（放 JSON 设备描述，重启后生效）。
#[tauri::command]
fn open_devices_dir(app: AppHandle) -> Result<(), String> {
    reveal(data_dir(&app, "devices")?)
}

/// 前端日志：写到标准错误输出，调试用。
#[tauri::command]
fn ui_log(msg: String) {
    eprintln!("[ui] {msg}");
}

/// Windows 的强调色（"#rrggbb"），给界面的「跟随 Windows 强调色」用；不是 Windows 或读不到时为 null。
#[tauri::command]
fn system_accent() -> Option<String> {
    periph::sysinfo::accent_color()
}

#[tauri::command]
fn host_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "Mac"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else {
        "Linux"
    }
}

fn toggle_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        if w.is_visible().unwrap_or(false) {
            let _ = w.hide();
        } else {
            show_window(app);
        }
    }
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// 后台刷新一次，并把结果推给前端。
async fn background_refresh(app: AppHandle) {
    if let Ok(devs) = scan(&app, true).await {
        let _ = app.emit("devices", &devs);
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            list_devices,
            set_dpi,
            set_report_rate,
            set_effect,
            set_custom_light,
            key_colors,
            set_key_colors,
            restore_key_colors,
            list_schemes,
            create_scheme,
            rename_scheme,
            update_scheme,
            delete_scheme,
            export_schemes,
            import_schemes,
            dynamic_lighting,
            open_dynamic_lighting_settings,
            slot_names,
            set_slot_name,
            device_data_problems,
            device_history,
            diagnostics,
            get_settings,
            set_low_battery_alert,
            set_tray_device,
            #[cfg(windows)]
            tray_win::tray_card_hover,
            #[cfg(windows)]
            tray_win::tray_card_current,
            set_device_name,
            device_images,
            set_device_image,
            clear_device_image,
            device_models,
            set_device_model,
            clear_device_model,
            list_user_themes,
            open_themes_dir,
            open_devices_dir,
            host_os,
            system_accent,
            update::update_status,
            update::check_update,
            update::install_update,
            update::set_prerelease_updates,
            update::open_update_page,
            ui_log
        ])
        .setup(|app| {
            // macOS：只在菜单栏显示，不占 Dock
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let devices_dir = data_dir(app.handle(), "devices").ok();
            let mut hub = Hub::new(devices_dir.as_deref())?;
            if let Some(path) = data_file(app.handle(), "history.json") {
                hub = hub.with_history_file(&path);
            }
            let settings = load_settings(app.handle());
            app.manage(AlertState(Mutex::new(LowBattery::new(settings.low_battery_alert))));
            app.manage(Names(Mutex::new(settings.names)));
            #[cfg(windows)]
            tray_win::manage(app.handle(), settings.tray);
            for p in hub.problems() {
                eprintln!("设备数据：{p}");
            }
            app.manage(HubState(Arc::new(Mutex::new(hub))));
            update::start(app.handle());
            // 托盘卡片窗口：建窗口时主窗口的页面可能已经开始调用命令，所以放在所有状态都登记好之后
            #[cfg(windows)]
            tray_win::create_card(app.handle())?;

            let menu = tray_menu(app.handle(), &[])?;

            // macOS 菜单栏用单色模板图标（icons/icon-tray-template.png，编译时嵌进去），
            // 系统按深浅菜单栏自动上色。
            // Windows / Linux 不认模板图标，纯黑图标在 Windows 11 默认的深色任务栏上几乎看不见，
            // 所以继续用彩色的应用图标。以后要单色，就按系统深浅色主题换白 / 黑两个版本。
            #[cfg(target_os = "macos")]
            let tray_builder = TrayIconBuilder::with_id(TRAY_ID).icon_templated(
                tauri::image::Image::from_bytes(include_bytes!("../icons/icon-tray-template.png")).expect("托盘模板图标加载失败"),
            );
            // 拿不到默认图标也照常启动（托盘用系统默认的空图标），不要因此整个程序起不来
            #[cfg(not(target_os = "macos"))]
            let tray_builder = match app.default_window_icon() {
                Some(icon) => TrayIconBuilder::with_id(TRAY_ID).icon(icon.clone()),
                None => TrayIconBuilder::with_id(TRAY_ID),
            };
            tray_builder
                .tooltip("星枢")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id.as_ref() {
                    "open" => toggle_window(app),
                    "update" => {
                        show_window(app);
                        let _ = app.emit("open-settings", ());
                    }
                    "refresh" => {
                        tauri::async_runtime::spawn(background_refresh(app.clone()));
                    }
                    "quit" => app.exit(0),
                    #[cfg(windows)]
                    id => {
                        tray_win::on_menu_event(app, id, low_at(app), rebuild_tray_menu);
                    }
                    #[cfg(not(windows))]
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                        toggle_window(tray.app_handle());
                    }
                })
                .build(app)?;

            // 插拔检测：HID 设备列表变了就马上读一轮（BatteryHub 也是插拔即刷新）。
            // 读设备时 Hub 被占用就跳过这一次，不排队等待。
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let hub = handle.state::<HubState>().inner().clone();
                let mut last = None;
                loop {
                    std::thread::sleep(HOTPLUG_EVERY);
                    let Ok(mut h) = hub.0.try_lock() else { continue };
                    let fp = h.hid_fingerprint();
                    drop(h);
                    if last.is_some_and(|l| l != fp) {
                        tauri::async_runtime::spawn(background_refresh(handle.clone()));
                    }
                    last = Some(fp);
                }
            });

            // 后台定时刷新电量
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    background_refresh(handle.clone()).await;
                    tokio::time::sleep(REFRESH_EVERY).await;
                }
            });
            Ok(())
        })
        .on_window_event(|w, ev| {
            // 关窗口只是隐藏，程序留在托盘
            if let WindowEvent::CloseRequested { api, .. } = ev {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("启动失败");
}

#[cfg(test)]
mod tests {
    use super::{short_name, write_new};

    #[test]
    fn exported_file_never_overwrites_an_existing_one() {
        let dir = std::env::temp_dir().join(format!("starpivot-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = write_new(&dir, "方案", "json", b"1").unwrap();
        let b = write_new(&dir, "方案", "json", b"2").unwrap();
        assert_eq!((a.file_name().unwrap(), b.file_name().unwrap()), ("方案.json".as_ref(), "方案 (2).json".as_ref()));
        assert_eq!(std::fs::read(&a).unwrap(), b"1");
        // 文件夹不在：报错，不会一直试下去
        assert!(write_new(&dir.join("没有这个文件夹"), "方案", "json", b"3").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tray_short_names() {
        assert_eq!(short_name("PRO Wireless"), "PRO");
        assert_eq!(short_name("Signature M650 L"), "M650");
        assert_eq!(short_name("Logitech G502 X PLUS"), "G502");
        assert_eq!(short_name("DualSense 无线控制器"), "DualSense");
    }
}
