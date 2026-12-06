// 设备图，按顺序取第一个有的：
// 1. 用户给这台设备选的图片（按设备 key，存在数据目录，见 src-tauri/src/images.rs）；
// 2. 主题提供的图（按型号）；
// 3. assets/devices/ 里的图（厂商图版权归厂商，不随仓库分发）；
// 4. 按类型画的简单线稿。图片读不了时也退回线稿。
import { h } from "./dom.js";

const LOCAL = {
  "logitech:pro-wireless": "gpw.png",
  "logitech:m650": "m650.png",
  "microsoft:xbox-wireless": "xbox.png",
  "nintendo:switch-pro": "pro.png",
  "keydous:nj98": "nj98.png",
};

let themeImages = {};
export function setThemeImages(map) { themeImages = map ?? {}; }

// ---------- 3D ----------
let display = "3d";        // 主设备的展示方式："3d" 或 "image"
let autoRotate = false;
let customModels = {};     // 用户自选的 .glb：设备 key → 可加载的地址
let mod3d = null;          // device3d.js 模块（第一次用到时才加载）
let webgl = null;

export function setDisplay(mode, rotate) { display = mode; autoRotate = rotate; mod3d?.setAutoRotate(rotate); }
export function setCustomModels(map) { customModels = map ?? {}; }
export const hasCustomModel = (d) => !!customModels[d.key];
/** 灯光设置变了，让 3D 画面马上更新。 */
export function refresh3d() { mod3d?.invalidate(); }

function load3d() {
  return (mod3d ? Promise.resolve(mod3d) : import("./device3d.js").then((m) => (mod3d = m)));
}

let customImages = {};
/** 用户自选的设备图：设备 key → 可加载的地址。 */
export function setCustomImages(map) { customImages = map ?? {}; }
export const hasCustomImage = (d) => !!customImages[d.key];

const FALLBACK = {
  mouse: `<svg viewBox="0 0 120 160"><path d="M60 10c27 0 44 21 44 56v34c0 30-19 50-44 50S16 130 16 100V66C16 31 33 10 60 10z"/><path d="M60 10v50M16 60h88"/><rect x="54" y="26" width="12" height="22" rx="6"/></svg>`,
  // 键盘线稿：画布不要太扁（太扁放进方形小图只剩一条），每排只画 6 个大键 + 一排带空格键，
  // 缩到列表小图里也看得清，线条粗细和鼠标、手柄线稿一致
  keyboard: `<svg viewBox="0 0 120 64"><rect x="4" y="6" width="112" height="54" rx="8"/>${[15, 29].map((y) => Array.from({ length: 6 }, (_, c) => `<rect x="${13.5 + c * 16.5}" y="${y}" width="12" height="10" rx="2.5"/>`).join("")).join("")}<rect x="13.5" y="43" width="12" height="10" rx="2.5"/><rect x="30" y="43" width="12" height="10" rx="2.5"/><rect x="46.5" y="43" width="45" height="10" rx="2.5"/><rect x="96" y="43" width="12" height="10" rx="2.5"/></svg>`,
  headset: `<svg viewBox="0 0 160 150"><path d="M22 92V76a58 58 0 0 1 116 0v16"/><rect x="12" y="88" width="30" height="48" rx="12"/><rect x="118" y="88" width="30" height="48" rx="12"/><path d="M42 130c10 8 22 12 34 12"/></svg>`,
  pad: `<svg viewBox="0 0 200 130"><path d="M50 18h100c22 0 33 17 39 47 6 32 2 55-13 57-13 2-23-19-32-28H56c-9 9-19 30-32 28C9 120 5 97 11 65c6-30 17-47 39-47z"/><circle cx="62" cy="54" r="12"/><circle cx="124" cy="84" r="12"/><circle cx="150" cy="46" r="5"/><circle cx="162" cy="58" r="5"/><circle cx="138" cy="58" r="5"/><circle cx="150" cy="70" r="5"/></svg>`,
};

const hasWebgl = () => (webgl ??= (() => { try { return !!document.createElement("canvas").getContext("webgl2"); } catch { return false; } })());

let resetNext = false;
/** 下一次显示主设备 3D 时回到默认角度（从主页点进设备页时用，和卡片上的快照对上）。 */
export function reset3dView() { resetNext = true; }

/**
 * 设备图元素。
 * hero 为 true 表示这是页面上的主设备图：展示方式为 3D 时，先显示 2D 图（有 3D 快照就用快照，和 3D 模型一模一样），
 * 3D 准备好后盖上去；3D 出错（没有 WebGL、模型文件坏了）就一直保留 2D。
 */
export function deviceImage(d, { hero = false } = {}) {
  if (!hero || display !== "3d" || !hasWebgl()) {
    if (hero) document.documentElement.style.setProperty("--dev3d-turn", "0deg"); // 图片不转，底座转盘也回正
    return image2d(d);
  }
  const snap = mod3d?.snapshotCached(d, customModels[d.key]);
  const wrap = snap ? snapImage(d, snap) : image2d(d);
  wrap.classList.add("dev-3d");
  // 3D 已经在用（切换设备、重画页面）且是内置模型：一开始就隐藏 2D 图、不做淡出，
  // 不然新页面的 2D 图会在 3D 模型底下显出来再慢慢淡掉，像一层虚影
  if (mod3d?.ready() && !customModels[d.key]) wrap.classList.add("ready", "instant");
  const reset = resetNext;
  resetNext = false;
  load3d()
    .then((m) => m.mount(wrap, d, customModels[d.key], { autoRotate, reset }))
    .then(() => wrap.classList.add("ready"))
    .catch((e) => {
      wrap.classList.remove("dev-3d", "ready", "instant");
      console.warn("3D 显示失败，改用图片：", e);
      if (customModels[d.key]) import("./dom.js").then(({ toast }) => toast("这个 3D 模型读不了，先显示图片", true));
    });
  return wrap;
}

/**
 * 主页设备卡片上的小图。展示方式为 3D 时用 3D 模型离屏画的快照（按模型和灯光缓存），
 * 没有 WebGL、展示方式为图片、或快照画不出来时一直用 2D 图（线稿或照片）。
 */
export function deviceThumb(d) {
  if (display !== "3d" || !hasWebgl()) return image2d(d);
  const url = mod3d?.snapshotCached(d, customModels[d.key]);
  if (url) return snapImage(d, url);
  // 快照一般几十毫秒就画好：先空着，画好后淡入（不先放线稿再换，免得闪一下）
  const wrap = image2d(d, false);
  load3d()
    .then((m) => m.snapshot(d, customModels[d.key]))
    .then((src) => {
      wrap.classList.add("snap", "snap-in");
      wrap.append(h("img", { src, alt: `${d.brand} ${d.name}`, draggable: "false" }));
    })
    .catch((e) => { console.warn("3D 快照没画出来，改用 2D 图：", e); picture(wrap, d); });
  return wrap;
}

/** 快照的宽高比（键盘 8:3，其余 4:3），卡片按它给图片留位置，和设备页的设备图一致。 */
export const imageAspect = (d) => (d.type === "keyboard" ? "8 / 3" : "4 / 3");

function snapImage(d, src) {
  const wrap = image2d(d, false);
  wrap.classList.add("snap");
  wrap.append(h("img", { src, alt: `${d.brand} ${d.name}`, draggable: "false" }));
  return wrap;
}

/** 2D 设备图：外层元素 + 图片（withPicture 为 false 时只要外层，快照自己放图）。 */
function image2d(d, withPicture = true) {
  const L = d.lighting;
  const lit = L?.effects && L.effect !== "off";
  const glow = lit ? (L.effect === "custom" ? "var(--accent)" : L.color) : null;
  const wrap = h("div.dev-img", {
    part: "device-image",
    "data-type": d.type,
    "data-dev": d.key,
    state: [lit && "lit", lit && L.effect, d.online === false && "offline"],
    style: { "--glow": glow ?? "transparent", "--glow-period": (L?.period ?? 4000) + "ms" },
  });
  return withPicture ? picture(wrap, d) : wrap;
}

/** 往设备图里放图片：自选的、主题的、仓库里的照片，都没有（或读不了）就画线稿。 */
function picture(wrap, d) {
  const src = customImages[d.key] ?? themeImages[d.model] ?? (LOCAL[d.model] ? `assets/devices/${LOCAL[d.model]}` : null);
  // 图片加载失败是异步的，这时 3D 画布可能已经挂进 wrap：只换掉 <img>，不能清空整个 wrap，
  // 否则画布被删掉、线稿又因为 .ready 是透明的，主设备区域就成了一片空白。
  const fallback = () => {
    wrap.querySelector(":scope > img")?.remove();
    wrap.insertAdjacentHTML("afterbegin", FALLBACK[d.type] ?? FALLBACK.mouse);
    wrap.classList.add("fallback");
  };
  if (src) {
    const img = h("img", { src, alt: `${d.brand} ${d.name}`, draggable: "false", onerror: fallback });
    wrap.append(img);
  } else fallback();
  return wrap;
}
