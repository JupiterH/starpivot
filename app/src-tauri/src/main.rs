// Windows 正式版不弹控制台窗口
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use hidpp::battery::{Battery, ChargeState};
use hidpp::device::{Device, DeviceKind, LedZone};
use hidpp::dpi::DpiChoices;
use hidpp::led::Effect;
use hidpp::transport::{discover, Endpoint, HidTransport};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};

const TRAY_ID: &str = "main-tray";
/// 后台刷新电量的间隔。
const REFRESH_EVERY: Duration = Duration::from_secs(300);

/// HID 访问一次只允许一个，避免两个请求的回包串在一起。
static HID_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize)]
struct DpiInfo {
    current: u16,
    default: u16,
    choices: DpiChoices,
}

#[derive(Debug, Clone, Serialize)]
struct RateInfo {
    current: u16,
    choices: Vec<u16>,
}

#[derive(Debug, Clone, Serialize)]
struct DevInfo {
    /// "接收器产品 ID:设备索引"，前端设置时用它指定设备。
    key: String,
    /// 设备型号 id，例如 "logitech:pro-wireless"，前端用来找设备图。
    model: String,
    kind: DeviceKind,
    brand: &'static str,
    name: String,
    /// 连接方式："LIGHTSPEED 接收器" / "Bolt 接收器" / "蓝牙" / "USB"
    conn: String,
    battery: Option<Battery>,
    dpi: Option<DpiInfo>,
    rate: Option<RateInfo>,
    zones: Vec<LedZone>,
}

fn key_of(ep: &Endpoint, idx: u8) -> String {
    format!("{:04x}:{:02x}", ep.transport.product_id, idx)
}

/// 由设备名推出型号 id：小写、去掉品牌前缀、非字母数字换成连字符。
fn model_of(name: &str) -> String {
    let n = name.to_lowercase();
    if n.contains("pro") && n.contains("wireless") && !n.contains("superlight") {
        return "logitech:pro-wireless".into();
    }
    if n.contains("m650") {
        return "logitech:m650".into();
    }
    let slug: String = n
        .trim_start_matches("logitech")
        .trim_start_matches("logi")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    format!("logitech:{}", slug.trim_matches('-').split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-"))
}

fn conn_of(ep: &Endpoint) -> String {
    let t = &ep.transport;
    if ep.is_receiver {
        return match t.product_id {
            0xC539 | 0xC53A | 0xC53D | 0xC53F | 0xC541 | 0xC545 | 0xC547 | 0xC54D => "LIGHTSPEED 接收器".into(),
            0xC548 => "Bolt 接收器".into(),
            0xC52B | 0xC532 => "Unifying 接收器".into(),
            _ => "接收器".into(),
        };
    }
    use hidpp::device::Transport;
    if t.long_only() { "蓝牙".into() } else { "USB".into() }
}

fn scan() -> Result<Vec<DevInfo>, String> {
    let _g = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for ep in discover().map_err(|e| e.to_string())? {
        for idx in ep.online_devices() {
            let mut d = Device::new(&ep.transport, idx);
            let name = d.name().unwrap_or_else(|_| ep.transport.product.clone());
            out.push(DevInfo {
                key: key_of(&ep, idx),
                model: model_of(&name),
                kind: d.kind().unwrap_or(DeviceKind::Other),
                brand: "Logitech",
                conn: conn_of(&ep),
                battery: d.battery().ok(),
                dpi: d.dpi().ok().map(|(choices, current, default)| DpiInfo { current, default, choices }),
                rate: d.report_rate().ok().map(|(choices, current)| RateInfo { current, choices }),
                zones: d.led_zones().unwrap_or_default(),
                name,
            });
        }
    }
    Ok(out)
}

/// 找到 key 对应的设备并执行操作。
fn with_device<R>(key: &str, f: impl FnOnce(&mut Device<HidTransport>) -> hidpp::device::Result<R>) -> Result<R, String> {
    let _g = HID_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for ep in discover().map_err(|e| e.to_string())? {
        let pid = format!("{:04x}", ep.transport.product_id);
        if let Some(idx) = key.strip_prefix(&format!("{pid}:")).and_then(|s| u8::from_str_radix(s, 16).ok()) {
            let mut d = Device::new(&ep.transport, idx);
            return f(&mut d).map_err(|e| e.to_string());
        }
    }
    Err("设备已断开".into())
}

/// 托盘上显示的电量文字，例如 "PRO 80% · M650 55%"。
fn tray_text(devs: &[DevInfo]) -> String {
    devs.iter()
        .filter_map(|d| {
            let b = d.battery.as_ref()?;
            let short = d.name.split_whitespace().last().unwrap_or(&d.name).to_string();
            let charging = matches!(b.state, ChargeState::Charging);
            Some(format!("{short} {}{}", b.percent.map(|p| format!("{p}%")).unwrap_or("?".into()), if charging { "⚡" } else { "" }))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn publish(app: &AppHandle, devs: &[DevInfo]) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let text = tray_text(devs);
        let tip = if text.is_empty() { "星枢：没有在线设备".to_string() } else { text.clone() };
        let _ = tray.set_tooltip(Some(&tip));
        // 只有 macOS 菜单栏能显示文字
        #[cfg(target_os = "macos")]
        let _ = tray.set_title(Some(&text));
    }
    let _ = app.emit("devices", devs);
}

async fn refresh(app: AppHandle) -> Result<Vec<DevInfo>, String> {
    let devs = tauri::async_runtime::spawn_blocking(scan).await.map_err(|e| e.to_string())??;
    publish(&app, &devs);
    Ok(devs)
}

#[tauri::command]
async fn list_devices(app: AppHandle) -> Result<Vec<DevInfo>, String> {
    refresh(app).await
}

#[tauri::command]
async fn set_dpi(key: String, value: u16) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || with_device(&key, |d| d.set_dpi(value))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_report_rate(key: String, hz: u16) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || with_device(&key, |d| d.set_report_rate(hz)))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_effect(key: String, effect: Effect) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        with_device(&key, |d| {
            for z in d.led_zones()? {
                d.set_effect(&z, &effect)?;
            }
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------- 用户主题 ----------

#[derive(Debug, Serialize)]
struct UserTheme {
    /// 主题文件夹的绝对路径，前端用它把 CSS 里的相对图片路径换成本地资源地址。
    dir: String,
    /// theme.json 原文，由前端校验。
    manifest: String,
    css: Option<String>,
}

fn themes_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("themes");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// 读取主题文件夹里的所有主题。只读 theme.json 和 theme.css，不执行任何东西。
#[tauri::command]
fn list_user_themes(app: AppHandle) -> Result<Vec<UserTheme>, String> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(themes_dir(&app)?).map_err(|e| e.to_string())?.flatten() {
        let dir = entry.path();
        let Ok(manifest) = std::fs::read_to_string(dir.join("theme.json")) else { continue };
        let css = std::fs::read_to_string(dir.join("theme.css")).ok();
        out.push(UserTheme { dir: dir.to_string_lossy().into_owned(), manifest, css });
    }
    Ok(out)
}

/// 在访达 / 资源管理器里打开主题文件夹。
#[tauri::command]
fn open_themes_dir(app: AppHandle) -> Result<(), String> {
    let dir = themes_dir(&app)?;
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let cmd = "xdg-open";
    std::process::Command::new(cmd).arg(dir).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// 前端日志：写到标准错误输出，调试用。
#[tauri::command]
fn ui_log(msg: String) {
    eprintln!("[ui] {msg}");
}

#[tauri::command]
fn host_os() -> &'static str {
    if cfg!(target_os = "macos") { "Mac" } else if cfg!(target_os = "windows") { "Windows" } else { "Linux" }
}

fn toggle_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        if w.is_visible().unwrap_or(false) {
            let _ = w.hide();
        } else {
            let _ = w.show();
            let _ = w.set_focus();
        }
    }
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            list_devices,
            set_dpi,
            set_report_rate,
            set_effect,
            list_user_themes,
            open_themes_dir,
            host_os,
            ui_log
        ])
        .setup(|app| {
            // macOS：只在菜单栏显示，不占 Dock
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let open = MenuItem::with_id(app, "open", "打开星枢", true, None::<&str>)?;
            let refresh_item = MenuItem::with_id(app, "refresh", "刷新电量", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &refresh_item, &quit])?;

            TrayIconBuilder::with_id(TRAY_ID)
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("星枢")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id.as_ref() {
                    "open" => toggle_window(app),
                    "refresh" => {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = refresh(app).await;
                        });
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                        toggle_window(tray.app_handle());
                    }
                })
                .build(app)?;

            // 后台定时刷新电量
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    let _ = refresh(handle.clone()).await;
                    let _ = tauri::async_runtime::spawn_blocking(|| std::thread::sleep(REFRESH_EVERY)).await;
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
