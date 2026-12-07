//! Windows 通知区：每台设备一个电量图标，鼠标停在图标上弹出托盘卡片。
//!
//! 显示哪些设备、图标上写什么由 [`crate::tray::entries`] 决定，这里只负责把条目变成托盘图标、
//! 管托盘卡片窗口的出现和淡出。
//!
//! 锁的规矩：`state` 只在短时间内持有，拿着它时不调用任何 Tauri 接口（Tauri 的托盘、窗口操作
//! 会转到主线程执行，主线程的托盘事件又要拿 `state`，拿着锁去等主线程会死锁）。
//! `syncing` 让同一时间只有一个后台线程在增删图标，主线程从不拿它。

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;

use periph::DeviceInfo;
use serde::Serialize;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, Rect, WebviewUrl, WebviewWindowBuilder, Wry};
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowRect, HWND_TOPMOST, IsIconic, IsWindowVisible, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetWindowPos, ShowWindow,
};

use crate::tray::{TrayEntry, TrayPrefs, entries};
use crate::tray_icon;

pub const CARD_LABEL: &str = "tray-card";
/// 托盘卡片窗口的大小（逻辑像素），四周各留 [`CARD_MARGIN`] 给阴影。
const CARD_W: f64 = 320.0;
const CARD_H: f64 = 264.0;
const CARD_MARGIN: f64 = 12.0;
/// 离开图标和卡片后多久开始淡出，淡出动画多长。
const HIDE_AFTER: Duration = Duration::from_millis(350);
const FADE: Duration = Duration::from_millis(180);

const ICON_PREFIX: &str = "dev:";
/// 菜单项 id 前缀：切换某台设备在托盘上显示与否。
pub const TOGGLE_PREFIX: &str = "tray-toggle:";

#[derive(Default)]
pub struct DeviceTrays {
    state: Mutex<State>,
    syncing: Mutex<()>,
}

#[derive(Default)]
struct State {
    /// 最近一轮的设备（托盘卡片用）
    devices: Vec<DeviceInfo>,
    /// 用户手动选过的设备
    chosen: BTreeMap<String, bool>,
    /// 托盘上现在的图标：key → (条目, 画图标时的任务栏深浅、图标大小)
    drawn: HashMap<String, (TrayEntry, bool, u32)>,
    /// 设置菜单「托盘上显示的设备」上次的内容，没变就不重建菜单
    menu_sig: Vec<(String, String, bool)>,
    hover: Hover,
}

#[derive(Default)]
struct Hover {
    /// 鼠标停在哪台设备的图标上
    icon: Option<String>,
    /// 鼠标在不在托盘卡片上
    card: bool,
    /// 卡片正在显示哪台设备（淡出后为空）
    showing: Option<String>,
    /// 卡片最后显示的设备
    last: Option<String>,
    /// 每次进出都加一，延迟隐藏时用来判断期间有没有新的进出
    generation: u64,
}

/// 发给托盘卡片页面的内容。
#[derive(Clone, Serialize)]
pub struct CardPayload {
    device: DeviceInfo,
    /// 显示的名字（用户改过名就用改的名字）
    name: String,
}

fn trays(app: &AppHandle) -> &DeviceTrays {
    app.state::<DeviceTrays>().inner()
}

fn lock(app: &AppHandle) -> std::sync::MutexGuard<'_, State> {
    trays(app).state.lock().unwrap_or_else(|e| e.into_inner())
}

/// 启动时调用，在第一次刷新托盘之前：登记状态和用户的选择。
pub fn manage(app: &AppHandle, chosen: BTreeMap<String, bool>) {
    app.manage(DeviceTrays::default());
    lock(app).chosen = chosen;
}

/// 启动时调用：建好（隐藏的）托盘卡片窗口。
pub fn create_card(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, CARD_LABEL, WebviewUrl::App("tray-card.html".into()))
        .title("星枢")
        .inner_size(CARD_W, CARD_H)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .always_on_top(true)
        .focusable(false)
        .focused(false)
        .visible(false)
        .build()?;
    Ok(())
}

/// 用新一轮的设备更新托盘图标。会增删托盘图标，放到后台线程执行，不阻塞调用方。
/// `rebuild_menu` 在「托盘上显示的设备」菜单需要变化时被调用。
pub fn sync(app: &AppHandle, devs: Vec<DeviceInfo>, low_at: u8, rebuild_menu: fn(&AppHandle, &[DeviceInfo])) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _one_at_a_time = trays(&app).syncing.lock().unwrap_or_else(|e| e.into_inner());
        let (light, size) = (tray_icon::light_taskbar(), tray_icon::icon_size());
        let (want, drawn, menu_changed) = {
            let mut st = lock(&app);
            st.devices = devs.clone();
            let want = entries(&devs, &TrayPrefs { chosen: &st.chosen, low_at });
            let sig = menu_signature(&app, &devs, &want);
            let menu_changed = sig != st.menu_sig;
            st.menu_sig = sig;
            (want, st.drawn.clone(), menu_changed)
        };

        // 不再显示的设备：移掉图标
        for key in drawn.keys().filter(|k| !want.iter().any(|e| &e.key == *k)) {
            lock(&app).drawn.remove(key);
            // 最后一个句柄释放时图标从通知区消失
            drop(app.remove_tray_by_id(&icon_id(key)));
        }
        // 新出现的、变了的：画图标
        for e in &want {
            if drawn.get(&e.key).is_some_and(|(old, l, s)| old == e && *l == light && *s == size) {
                continue;
            }
            let image = tauri::image::Image::new_owned(tray_icon::render(e, light, size), size, size);
            let done = match app.tray_by_id(&icon_id(&e.key)) {
                Some(icon) => icon.set_icon(Some(image)),
                None => build_icon(&app, &e.key, image),
            };
            match done {
                Ok(()) => {
                    lock(&app).drawn.insert(e.key.clone(), (e.clone(), light, size));
                }
                Err(err) => eprintln!("托盘图标 {}：{err}", e.key),
            }
        }
        if menu_changed {
            rebuild_menu(&app, &devs);
        }
        // 卡片正开着：内容跟着刷新
        let showing = lock(&app).hover.showing.clone();
        if let Some(key) = showing {
            emit_card(&app, &key);
        }
    });
}

/// 「托盘上显示的设备」菜单的内容：每台设备的 (key, 名字, 是否勾选)。
fn menu_signature(app: &AppHandle, devs: &[DeviceInfo], shown: &[TrayEntry]) -> Vec<(String, String, bool)> {
    devs.iter().map(|d| (d.key.clone(), crate::display_name(app, d, false), shown.iter().any(|e| e.key == d.key))).collect()
}

/// 总托盘菜单里的子菜单「托盘上显示的设备」：每台设备一个勾选项。
pub fn choices_submenu(app: &AppHandle, devs: &[DeviceInfo]) -> tauri::Result<Submenu<Wry>> {
    let sig = lock(app).menu_sig.clone();
    let sub = Submenu::with_id(app, "tray-devices", "托盘上显示的设备", !devs.is_empty())?;
    for (key, name, checked) in sig {
        sub.append(&CheckMenuItem::with_id(app, format!("{TOGGLE_PREFIX}{key}"), name, true, checked, None::<&str>)?)?;
    }
    Ok(sub)
}

/// 菜单点击：切换某台设备在托盘上显示与否。不是这里的菜单项返回 false。
pub fn on_menu_event(app: &AppHandle, id: &str, low_at: u8, rebuild_menu: fn(&AppHandle, &[DeviceInfo])) -> bool {
    let Some(key) = id.strip_prefix(TOGGLE_PREFIX) else { return false };
    let shown = lock(app).drawn.contains_key(key);
    set_choice(app, key, !shown, low_at, rebuild_menu);
    true
}

/// 设定一台设备在托盘上显示与否（存进设置），然后按最近一轮的设备刷新托盘。
pub fn set_choice(app: &AppHandle, key: &str, show: bool, low_at: u8, rebuild_menu: fn(&AppHandle, &[DeviceInfo])) {
    let (chosen, devs) = {
        let mut st = lock(app);
        st.chosen.insert(key.to_string(), show);
        (st.chosen.clone(), st.devices.clone())
    };
    let mut s = crate::load_settings(app);
    s.tray = chosen;
    if let Err(e) = crate::save_settings(app, &s) {
        eprintln!("保存托盘设置失败：{e}");
    }
    sync(app, devs, low_at, rebuild_menu);
}

fn icon_id(key: &str) -> String {
    format!("{ICON_PREFIX}{key}")
}

fn build_icon(app: &AppHandle, key: &str, image: tauri::image::Image<'static>) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "打开星枢", true, None::<&str>)?;
    let hide = MenuItem::with_id(app, format!("{TOGGLE_PREFIX}{key}"), "不在托盘显示这台设备", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &hide])?;
    let key = key.to_string();
    TrayIconBuilder::with_id(icon_id(&key))
        .icon(image)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(move |tray, ev| {
            let app = tray.app_handle();
            match ev {
                TrayIconEvent::Enter { rect, .. } | TrayIconEvent::Move { rect, .. } => hover_icon(app, &key, rect),
                TrayIconEvent::Leave { .. } => leave(app, |h| h.icon = None),
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
                    leave(app, |h| h.icon = None);
                    crate::show_window(app);
                }
                _ => {}
            }
        })
        .build(app)?;
    Ok(())
}

// ---------- 托盘卡片 ----------

fn hover_icon(app: &AppHandle, key: &str, rect: Rect) {
    let show = {
        let mut st = lock(app);
        let h = &mut st.hover;
        h.icon = Some(key.to_string());
        h.generation += 1;
        let show = h.showing.as_deref() != Some(key);
        if show {
            h.showing = Some(key.to_string());
            h.last = Some(key.to_string());
        }
        show
    };
    if show {
        emit_card(app, key);
        place_card(app, rect);
    }
}

/// 托盘卡片页面报告鼠标进出卡片。
#[tauri::command]
pub fn tray_card_hover(app: AppHandle, inside: bool) {
    if !inside {
        leave(&app, |h| h.card = false);
        return;
    }
    // 正在淡出时鼠标回到卡片上：恢复显示
    let back = {
        let mut st = lock(&app);
        let h = &mut st.hover;
        h.card = true;
        h.generation += 1;
        if h.showing.is_none() {
            h.showing = h.last.clone();
            h.showing.clone()
        } else {
            None
        }
    };
    if let Some(key) = back {
        emit_card(&app, &key);
    }
}

/// 托盘卡片页面加载完时取当前要显示的内容（页面还没加载好时错过的事件）。
#[tauri::command]
pub fn tray_card_current(app: AppHandle) -> Option<CardPayload> {
    let key = lock(&app).hover.showing.clone()?;
    payload(&app, &key)
}

/// 鼠标离开图标或卡片：过一会儿还不在两者之上，就淡出、隐藏卡片。
fn leave(app: &AppHandle, change: impl FnOnce(&mut Hover)) {
    let generation = {
        let mut st = lock(app);
        change(&mut st.hover);
        st.hover.generation += 1;
        st.hover.generation
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let still_away = |fade: bool| {
            let mut st = lock(&app);
            let h = &mut st.hover;
            let away = h.generation == generation && h.icon.is_none() && !h.card;
            if away && fade {
                h.showing = None;
            }
            away
        };
        std::thread::sleep(HIDE_AFTER);
        if !still_away(true) {
            return;
        }
        let _ = app.emit_to(CARD_LABEL, "tray-card-fade", ());
        std::thread::sleep(FADE);
        if still_away(false)
            && let Some(w) = app.get_webview_window(CARD_LABEL)
        {
            let _ = w.hide();
        }
    });
}

fn payload(app: &AppHandle, key: &str) -> Option<CardPayload> {
    let device = lock(app).devices.iter().find(|d| d.key == key).cloned()?;
    let name = crate::display_name(app, &device, false);
    Some(CardPayload { device, name })
}

fn emit_card(app: &AppHandle, key: &str) {
    if let Some(p) = payload(app, key) {
        let _ = app.emit_to(CARD_LABEL, "tray-card", p);
    }
}

/// 把卡片放到图标旁边并显示出来（不抢焦点）。
fn place_card(app: &AppHandle, rect: Rect) {
    let Some(w) = app.get_webview_window(CARD_LABEL) else { return };
    let icon_pos = rect.position.to_physical::<f64>(1.0);
    let icon_size = rect.size.to_physical::<f64>(1.0);
    let (cx, cy) = (icon_pos.x + icon_size.width / 2.0, icon_pos.y + icon_size.height / 2.0);
    let Ok(Some(monitor)) = app.monitor_from_point(cx, cy) else { return };
    let scale = monitor.scale_factor();
    let card = PhysicalSize::new((CARD_W * scale).round(), (CARD_H * scale).round());
    let work = monitor.work_area();
    let work = (
        f64::from(work.position.x),
        f64::from(work.position.y),
        f64::from(work.position.x) + f64::from(work.size.width),
        f64::from(work.position.y) + f64::from(work.size.height),
    );
    let icon = (icon_pos.x, icon_pos.y, icon_pos.x + icon_size.width, icon_pos.y + icon_size.height);
    // 图标在折叠的托盘弹出框里时，卡片放在整个弹出框的上方，不盖住弹出框
    let anchor = overflow_rect().filter(|r| r.0 <= cx && cx <= r.2 && r.1 <= cy && cy <= r.3).unwrap_or(icon);
    let at = card_position(anchor, (card.width, card.height), work, CARD_MARGIN * scale);
    let Ok(hwnd) = w.hwnd() else { return };
    // 自己调 Win32 显示：SWP_NOACTIVATE / SW_SHOWNOACTIVATE 保证不抢走当前窗口的焦点
    // （抢了焦点，托盘弹出框会马上收起）；窗口被最小化过时 SW_SHOWNOACTIVATE 也会把它还原
    unsafe {
        SetWindowPos(
            hwnd.0,
            HWND_TOPMOST,
            at.x as i32,
            at.y as i32,
            card.width as i32,
            card.height as i32,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if IsIconic(hwnd.0) != 0 {
            ShowWindow(hwnd.0, SW_SHOWNOACTIVATE);
        }
    }
}

/// 任务栏「显示隐藏的图标」弹出框的位置 (左, 上, 右, 下)；没打开时为空。
fn overflow_rect() -> Option<(f64, f64, f64, f64)> {
    let class: Vec<u16> = "TopLevelWindowForOverflowXamlIsland".encode_utf16().chain(Some(0)).collect();
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), std::ptr::null());
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        (GetWindowRect(hwnd, &mut r) != 0).then(|| (f64::from(r.left), f64::from(r.top), f64::from(r.right), f64::from(r.bottom)))
    }
}

/// 卡片窗口左上角的位置（物理像素）。任务栏在哪边就贴着哪边；图标在折叠的托盘弹出框里时放在弹出框上方。
/// `icon`（图标，或包着它的托盘弹出框）、`work` 是 (左, 上, 右, 下)；卡片窗口四周自带 `margin` 的透明边，所以直接贴边放。
fn card_position(icon: (f64, f64, f64, f64), card: (f64, f64), work: (f64, f64, f64, f64), margin: f64) -> PhysicalPosition<f64> {
    let (cx, cy) = ((icon.0 + icon.2) / 2.0, (icon.1 + icon.3) / 2.0);
    let (w, h) = card;
    let clamp_x = |x: f64| x.clamp(work.0, (work.2 - w).max(work.0));
    let clamp_y = |y: f64| y.clamp(work.1, (work.3 - h).max(work.1));
    let (x, y) = if cy >= work.3 {
        (clamp_x(cx - w / 2.0), work.3 - h)
    } else if cy <= work.1 {
        (clamp_x(cx - w / 2.0), work.1)
    } else if cx >= work.2 {
        (work.2 - w, clamp_y(cy - h / 2.0))
    } else if cx <= work.0 {
        (work.0, clamp_y(cy - h / 2.0))
    } else {
        // 在任务栏的托盘弹出框里：放在弹出框（或图标）正上方，卡片的透明边可以和它重叠
        (clamp_x(cx - w / 2.0), (icon.1 - h + margin).max(work.1))
    };
    PhysicalPosition::new(x, y)
}
