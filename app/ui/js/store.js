// 本地偏好：外观、主题包、演示模式、灯光设置。存在 localStorage。
// 设备改名存在后端的 settings.json（菜单栏和通知也要用）；names 只在浏览器预览时用。
const KEY = "periph.prefs.v1";

const defaults = {
  theme: "plain",     // 主题包（高级选项，内置只有「素白」）
  // 外观：mode 是 light / dark / system；accent 是 null（用主题包的）、"system"（跟随 Windows）或 "#rrggbb"
  appearance: { mode: "light", accent: null },
  demo: false,
  display: "3d",      // 主设备图："3d" 或 "image"
  autoRotate: false,  // 3D 时自动慢慢旋转（默认不转，在「外观」里勾选）
  names: {},   // 浏览器预览时的设备改名：设备 key -> 名字
  lights: {},  // 设备 key -> 上次的灯光设置（读不回当前灯效的设备，由程序记住）
  unified: null, // 「所有设备统一灯光」的状态（unified.js）；演示设备的不存
  recentColors: [], // 灯光编辑：最近用过的颜色（新的在前）
  savedColors: [],  // 灯光编辑：自己保存的颜色
  // 浏览器预览和演示设备的灯光方案、键盘套名（在星枢里存在后端）
  schemes: [], schemeNext: 0, slotNames: {},
};

let prefs;
try { prefs = { ...defaults, ...JSON.parse(localStorage.getItem(KEY) || "{}") }; }
catch { prefs = { ...defaults }; }

export function get(k) { return prefs[k]; }
export function set(k, v) { prefs[k] = v; localStorage.setItem(KEY, JSON.stringify(prefs)); }
export function patchMap(k, id, v) { set(k, { ...prefs[k], [id]: v }); }
