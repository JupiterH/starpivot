// 本地偏好：布局、主题、演示模式、设备昵称、灯光设置。存在 localStorage。
const KEY = "periph.prefs.v1";

const defaults = {
  layout: "setlist",
  theme: "band",
  demo: false,
  nicks: {},   // 设备 key -> 昵称
  lights: {},  // 设备 key -> 上次的灯光设置（设备读不回当前灯效，所以由程序记住）
};

let prefs;
try { prefs = { ...defaults, ...JSON.parse(localStorage.getItem(KEY) || "{}") }; }
catch { prefs = { ...defaults }; }

export function get(k) { return prefs[k]; }
export function set(k, v) { prefs[k] = v; localStorage.setItem(KEY, JSON.stringify(prefs)); }
export function patchMap(k, id, v) { set(k, { ...prefs[k], [id]: v }); }
