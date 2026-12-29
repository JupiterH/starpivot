// 和 Rust 后端通信。不在 App 里（直接用浏览器打开）时，所有调用都返回空，界面走演示模式。
const T = window.__TAURI__;
export const inApp = !!T;

const call = (cmd, args) => (inApp ? T.core.invoke(cmd, args) : Promise.resolve(null));

export const listDevices = () => call("list_devices").then((r) => r ?? []);
export const setDpi = (key, value) => call("set_dpi", { key, value });
export const setRate = (key, hz) => call("set_report_rate", { key, hz });
export const setEffect = (key, effect) => call("set_effect", { key, effect });
/** 自定义灯色：切到第 slot 套（从 0 起）、亮度 0–4；读 / 改 / 恢复这一套的每键颜色（颜色是 [r, g, b]）。 */
export const setCustomLight = (key, slot, brightness) => call("set_custom_light", { key, slot, brightness });
export const keyColors = (key, slot) => call("key_colors", { key, slot }).then((r) => r ?? []);
export const setKeyColors = (key, slot, colors) => call("set_key_colors", { key, slot, colors });
export const restoreKeyColors = (key, slot) => call("restore_key_colors", { key, slot }).then((r) => r ?? []);
export const listUserThemes = () => call("list_user_themes").then((r) => r ?? []);
export const openThemesDir = () => call("open_themes_dir");
export const openDevicesDir = () => call("open_devices_dir");
export const deviceDataProblems = () => call("device_data_problems").then((r) => r ?? []);
export const deviceHistory = (key, hours) => call("device_history", { key, hours }).then((r) => r ?? []);
export const diagnostics = () => call("diagnostics").then((r) => r ?? "");
export const deviceImages = () => call("device_images").then((r) => r ?? {});
/** 图片按原始字节发给后端，设备 key 放在请求头里（大图不用转成 JSON）。 */
export const setDeviceImage = (key, bytes) => (inApp ? T.core.invoke("set_device_image", bytes, { headers: { "x-device-key": key } }) : Promise.resolve(null));
export const clearDeviceImage = (key) => call("clear_device_image", { key });
export const deviceModels = () => call("device_models").then((r) => r ?? {});
export const setDeviceModel = (key, bytes) => (inApp ? T.core.invoke("set_device_model", bytes, { headers: { "x-device-key": key } }) : Promise.resolve(null));
export const clearDeviceModel = (key) => call("clear_device_model", { key });
export const getSettings = () => call("get_settings").then((r) => r ?? { low_battery_alert: 20, names: {} });
/** 给设备改名；name 为 null 表示恢复设备自己的名字。 */
export const setDeviceName = (key, name) => call("set_device_name", { key, name });
export const setLowBatteryAlert = (threshold) => call("set_low_battery_alert", { threshold });
export const hostOs = () => call("host_os").then((r) => r ?? (navigator.platform.includes("Mac") ? "Mac" : "Windows"));
/** Windows 的强调色（"#rrggbb"）；读不到（macOS、浏览器预览）时是 null。 */
export const systemAccent = () => call("system_accent").then((r) => r ?? null);

/** 灯光正由 Windows 动态光效管着的设备（key）；不是 Windows 时是空的。 */
export const dynamicLighting = () => call("dynamic_lighting").then((r) => r ?? []);
export const openDynamicLightingSettings = () => call("open_dynamic_lighting_settings");

/** 主题包里的本地文件 → 可在页面中加载的地址（asset 协议）。 */
export const fileUrl = (path) => (inApp ? T.core.convertFileSrc(path) : path);

/** 后台定时刷新的结果。 */
export function onDevices(cb) {
  if (inApp) T.event.listen("devices", (e) => cb(e.payload));
}

// 软件更新（src-tauri/src/update.rs）；浏览器预览时没有
export const updateStatus = () => call("update_status");
export const checkUpdate = () => call("check_update");
export const installUpdate = () => call("install_update");
export const openUpdatePage = () => call("open_update_page");
export const setPrereleaseUpdates = (on) => call("set_prerelease_updates", { on });
/** 更新状态变了（检查到新版本、下载进度等）。 */
export function onUpdate(cb) { if (inApp) T.event.listen("update", (e) => cb(e.payload)); }
/** 托盘菜单点了「有新版本」：打开设置页。 */
export function onOpenSettings(cb) { if (inApp) T.event.listen("open-settings", () => cb()); }

// 灯光方案和键盘各套的名字（存在数据目录的 light-schemes.json）
export const listSchemes = () => call("list_schemes").then((r) => r ?? []);
export const createScheme = (name, layout, body) => call("create_scheme", { name, layout, body });
export const renameScheme = (id, name) => call("rename_scheme", { id, name });
export const deleteScheme = (id) => call("delete_scheme", { id });
/** 全部方案导出到「下载」文件夹，返回文件路径；导入一个导出文件的内容，返回 { added, skipped }。 */
export const exportSchemes = () => call("export_schemes");
export const importSchemes = (text) => call("import_schemes", { text });
export const slotNames = (key) => call("slot_names", { key }).then((r) => r ?? []);
export const setSlotName = (key, slot, name) => call("set_slot_name", { key, slot, name });
