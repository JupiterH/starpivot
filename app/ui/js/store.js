// 本地偏好：布局、主题、演示模式、灯光设置。存在 localStorage。
// 设备改名存在后端的 settings.json（菜单栏和通知也要用）；names 只在浏览器预览时用。
const KEY = "periph.prefs.v1";

const defaults = {
  layout: "setlist",
  theme: "band",
  demo: false,
  display: "3d",      // 主设备图："3d" 或 "image"
  autoRotate: true,   // 3D 时自动慢慢旋转
  names: {},   // 浏览器预览时的设备改名：设备 key -> 名字
  lights: {},  // 设备 key -> 上次的灯光设置（设备读不回当前灯效，所以由程序记住）
};

let prefs;
try { prefs = { ...defaults, ...JSON.parse(localStorage.getItem(KEY) || "{}") }; }
catch { prefs = { ...defaults }; }

export function get(k) { return prefs[k]; }
export function set(k, v) { prefs[k] = v; localStorage.setItem(KEY, JSON.stringify(prefs)); }
export function patchMap(k, id, v) { set(k, { ...prefs[k], [id]: v }); }
