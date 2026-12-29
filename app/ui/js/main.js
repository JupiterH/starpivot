// 星枢前端入口：状态、设备刷新、写设备、渲染界面（主界面 / 设备详情页）。
import { debounce, toast } from "./dom.js";
import * as api from "./api.js";
import * as store from "./store.js";
import * as W from "./widgets.js";
import { effectOf, fromBackend, pictureOf } from "./model.js";
import { setPainter } from "./paint.js";
import { demoDevices, demoHistory } from "./demo.js";
import { loadThemes, applyAppearance, palette } from "./themes.js";
import { setCustomImages, setCustomModels, setDisplay, refresh3d, reset3dView } from "./images.js";
import { renderSettings } from "./settings.js";
import { mountTitlebar } from "./titlebar.js";
import * as select from "./layouts/select.js";
import { lightEditor, startSession } from "./lighteditor.js";
import * as schemes from "./schemes.js";
import * as unified from "./unified.js";
import { hasUpdate, updateBody } from "./update.js";

// 只有「展台」一种布局，不提供切换。body[data-layout=select] 仍然写上，主题 CSS 依赖它；
// body[data-view] 是 home（主页）、device（设备页）或 settings（设置页）。
const LAYOUT = "select";

// panel：设备页的详情卡片是否展开（从主页点进设备页时收起，切换设备、进出设置页时保持）
// lightEdit：正在编辑灯光时的编辑会话（lighteditor.js），页面重画后接着用
const S = { view: "home", backTo: "home", panel: false, lightEdit: null, wantsDarkButLight: false, devices: [], selKey: null, section: "overview", editing: null, themes: [], themeErrors: [], deviceProblems: [], dynamic: [], host: "Mac",
  settings: { low_battery_alert: 20, names: {} }, images: {}, models: {}, update: null };
const root = document.getElementById("root");
const demoOn = () => !api.inApp || store.get("demo");

// ---------- 设备 ----------
/** 设备改过的名字（应用里存在后端，浏览器预览时存在本地）。 */
const names = () => (api.inApp ? S.settings.names : store.get("names")) ?? {};
/** 界面上显示的名字：改过名就用改的名字，否则用设备名。 */
const withLabels = (list) => list.map((d) => ({ ...d, label: names()[d.key] || d.name }));
const relabel = () => { S.devices = withLabels(S.devices); };

async function refresh() {
  if (demoOn()) {
    S.devices = withLabels(demoDevices(S.host));
    demoUnified = { ...demoUnified, done: {} }; // 演示设备每次都是新的，重新换一遍
  } else {
    try {
      S.devices = withLabels((await api.listDevices()).map((r) => fromBackend(r, S.host)));
      await Promise.all([loadProblems(), loadDynamic()]);
    }
    catch (e) { toast(`读取设备失败：${e}`, true); }
  }
  render();
  applyUnified();
}

/** 用户正在操作：按着鼠标（拖滑块、涂键盘）、焦点在文字输入框里，或正在编辑按键。
 *  滑块、复选框、取色器松手后焦点会留在上面，不能算「正在操作」，否则后台数据永远进不来。 */
let pointerDown = false;
window.addEventListener("pointerdown", () => (pointerDown = true), true);
const TEXT_FIELDS = "#root input:not([type]), #root input[type=text], #root input[type=search], #root textarea";
// 页面过渡（主页 ↔ 设备页）进行中也先不重画，免得过渡里的新页面被换掉
let transitioning = false;
const busy = () => pointerDown || transitioning || S.editing || !!document.activeElement?.closest?.(TEXT_FIELDS);

/** 后台刷新推来的新数据。用户正在操作时先存着，等松手或离开输入框再更新，不打断设置。 */
let pending = null;
function onBackend(raw) {
  if (demoOn()) return;
  pending = raw;
  Promise.all([loadProblems(), loadDynamic()]).then(flushPending);
}

/** 设备数据文件的问题和这一轮的读写错误（每次读完设备后更新）。 */
async function loadProblems() {
  S.deviceProblems = await api.deviceDataProblems().catch(() => S.deviceProblems);
}
/** 哪些设备的灯光正由 Windows 动态光效管着。返回变没变。 */
async function loadDynamic() {
  const now = await api.dynamicLighting().catch(() => []);
  const changed = now.join() !== S.dynamic.join();
  S.dynamic = now;
  return changed;
}
// 从 Windows 设置切回来：用户可能刚开关过动态光效
window.addEventListener("focus", async () => {
  if (!demoOn() && await loadDynamic() && S.view === "device" && !busy()) render();
});

function flushPending() {
  if (!pending || busy()) return;
  const wasOffline = new Set(S.devices.filter((d) => d.online === false).map((d) => d.key));
  S.devices = withLabels(pending.map((r) => fromBackend(r, S.host)));
  // 设备重连：键盘上的颜色可能在断开期间被改过，已读的几套作废，下次用到时重新读
  for (const d of S.devices) if (wasOffline.has(d.key) && d.online !== false) d.lighting?.loaded?.clear();
  pending = null;
  // 重连的设备：上次没写成统一灯光的再试一次
  for (const k of wasOffline) unifiedFailed.delete(k);
  render();
  applyUnified();
}
// 在窗口外松开鼠标、或被系统打断时收不到 pointerup，靠 pointercancel / blur 复位
const released = () => { pointerDown = false; setTimeout(flushPending, 300); };
window.addEventListener("pointerup", released, true);
window.addEventListener("pointercancel", released, true);
window.addEventListener("blur", released);
document.addEventListener("focusout", () => setTimeout(flushPending, 300));

function updateImages(d) {
  // 灯光变化时只更新设备图的发光，不重画整页
  const L = d.lighting, lit = L?.effects && L.effect !== "off";
  document.querySelectorAll(`[data-part=device-image][data-dev="${CSS.escape(d.key)}"]`).forEach((el) => {
    el.style.setProperty("--glow", lit ? (L.effect === "custom" ? "var(--accent)" : L.color) : "transparent");
    el.style.setProperty("--glow-period", (L.period ?? 4000) + "ms");
    el.dataset.state = [lit && "lit", lit && L.effect, d.online === false && "offline"].filter(Boolean).join(" ");
  });
  refresh3d();
}

/** 读键盘第 slot 套的每键颜色到编辑器（每套只读一次，之后以编辑器里的为准）。 */
function loadKeyColors(d, slot, force = false) {
  const L = d.lighting;
  if (!force && L.loaded.has(slot)) return Promise.resolve();
  return api.keyColors(d.key, slot).then((colors) => {
    L.pictures[slot] = pictureOf(colors);
    L.loaded.add(slot);
    render();
  });
}

const lastKeyTry = new Map();

/** 写设备按设备排队：一批写完再写下一批（自定义灯色要先切套号再写键，顺序不能乱）。 */
const writeChain = new Map();
function runOps(d, ops) {
  const next = (writeChain.get(d.key) ?? Promise.resolve()).catch(() => {}).then(async () => {
    for (const op of ops) {
      if (op.kind === "effect") await api.setEffect(d.key, op.effect);
      else if (op.kind === "custom") await api.setCustomLight(d.key, op.slot, op.brightness);
      else if (op.kind === "keys") await api.setKeyColors(d.key, op.slot, op.colors);
    }
  });
  writeChain.set(d.key, next);
  return next;
}

// ---------- 所有设备统一灯光（unified.js 算，这里写设备、存状态） ----------
/** 演示设备的状态只放在内存里，不和真实设备的混在一起。 */
let demoUnified = unified.EMPTY;
const getUnified = () => (demoOn() ? demoUnified : unified.restore(store.get("unified")));
const saveUnified = (U) => { if (demoOn()) demoUnified = U; else store.set("unified", U); };
/** 写失败的设备：设备 key → 灯光标记。同一种灯光不反复重试，等设备重连、换了灯光或重启后再试。 */
const unifiedFailed = new Map();
let unifiedChain = Promise.resolve();

/** 把统一灯光写到还没换成的设备上（一台一台写）。说明写了几台、哪台没成。 */
function applyUnified() {
  unifiedChain = unifiedChain.then(async () => {
    const demo = demoOn();
    const done = [], failed = [];
    for (;;) {
      const U = getUnified();
      if (!U.on || demoOn() !== demo) break;
      const mark = unified.markOf(U.light);
      // 正在编辑灯光的那台先不动，编辑完再说
      const d = unified.pending(U, S.devices).find((x) => unifiedFailed.get(x.key) !== mark && S.lightEdit?.key !== x.key);
      if (!d) break;
      try {
        if (!d.demo) await runOps(d, unifiedOps(U.light));
        saveUnified(unified.markDone(getUnified(), d.key, mark));
        // 写的时候后台可能刷新过设备列表，改的是现在这一份
        const L = S.devices.find((x) => x.key === d.key)?.lighting;
        if (L) {
          Object.assign(L, U.light);
          store.patchMap("lights", d.key, { ...U.light, slot: L.slot });
        }
        done.push(d.label);
      } catch (e) {
        unifiedFailed.set(d.key, mark);
        failed.push(`「${d.label}」${e}`);
      }
    }
    if (failed.length) toast(`统一灯光没写成：${failed.join("；")}`, true);
    else if (done.length) toast(`统一灯光已用到 ${done.join("、")}${demo ? "（演示）" : ""}`);
    if ((done.length || failed.length) && !S.lightEdit && !busy()) render();
  }).catch((e) => console.error("统一灯光：", e));
  return unifiedChain;
}
const unifiedOps = (light) => [{ kind: "effect", effect: effectOf(light) }];

/** 改统一灯光的状态：存下、重画、写设备。 */
function changeUnified(U) {
  unifiedFailed.clear();
  saveUnified(U);
  render();
  applyUnified();
}

/** 灯光编辑器读写设备和方案用的接口；演示设备和浏览器预览时不碰设备，方案存在本地。 */
function lightIO(d) {
  const demo = !!d.demo || !api.inApp;
  return {
    demo,
    run: (ops) => (demo ? Promise.resolve() : runOps(d, ops)),
    read: (slot) => (demo ? Promise.resolve({ ...(d.lighting.pictures?.[slot] ?? {}) }) : api.keyColors(d.key, slot).then(pictureOf)),
    restore: (slot) => api.restoreKeyColors(d.key, slot).then(pictureOf),
    slotNames: () => schemes.slotNames(demo, d.key),
    setSlotName: (slot, name) => schemes.setSlotName(demo, d.key, slot, name),
    schemes: () => schemes.list(demo),
    create: (name, layout, body) => schemes.create(demo, name, layout, body),
    rename: (id, name) => schemes.rename(demo, id, name),
    remove: (id) => schemes.remove(demo, id),
    // 导入导出只在星枢里、对真实的方案库用
    exportAll: demo ? null : () => api.exportSchemes(),
    importText: demo ? null : (text) => api.importSchemes(text),
  };
}

/** 灯光编辑：开始（布局把编辑区滑出来）、结束（收起编辑区，动画结束后重画详情卡片）。 */
let lightEditHooks = null;
function startLightEdit(d) {
  if (!d?.lighting || S.lightEdit) return;
  S.lightEdit = startSession(d);
  S.editing = "lighting";
  if (lightEditHooks) lightEditHooks.enter(); else render();
}
function endLightEdit() {
  S.lightEdit?.dispose?.();
  S.lightEdit = null;
  S.editing = null;
  setPainter(null);
  lightEditHooks?.exit();
  // 编辑区收起的动画结束后再重画（详情卡片里的灯光摘要换成刚保存的）
  setTimeout(() => { if (!S.lightEdit) { render(); flushPending(); applyUnified(); } }, 520);
}
/** 要离开编辑（Esc、返回、齿轮）：交给编辑器，有没保存的改动时它会先问。返回 true 表示正在编辑。 */
const leaveLightEdit = () => { if (!S.lightEdit) return false; S.lightEdit.requestClose?.(); return true; };

const actions = {
  /** 手柄的指示灯：只更新设备图（手柄的灯还不能写）。其余设备的灯光都在灯光编辑器里改（lighteditor.js）。 */
  onLight(d) {
    d ??= selected();
    if (d) updateImages(d);
  },
  /** 编辑器要显示的这一套还没读过：从键盘读（键盘正在用这一套时）。quiet：读失败只记日志不弹提示（主页上预读时）。 */
  loadKeys(d = selected(), { quiet = false } = {}) {
    if (!d?.lighting?.live) return;
    // 读失败了 10 秒内不再试，免得每次重画都弹一次错
    const tag = `${d.key}#${d.lighting.slot}`;
    if (Date.now() - (lastKeyTry.get(tag) ?? 0) < 10000) return;
    lastKeyTry.set(tag, Date.now());
    debounce("loadkeys:" + d.key, 50, () => loadKeyColors(d, d.lighting.slot)
      .catch((e) => (quiet ? console.warn("读键盘灯色失败：", e) : toast(`读键盘灯色失败：${e}`, true))));
  },
  setDpi(d, v) {
    if (d.demo) return toast(`DPI → ${v}（演示）`);
    debounce("dpi:" + d.key, 200, () => api.setDpi(d.key, v).then(() => toast(`DPI 已设为 ${v}`)).catch((e) => toast(`DPI 设置失败：${e}`, true)));
  },
  setRate(d, hz) {
    if (d.demo) return toast(`回报率 → ${hz} Hz（演示）`);
    // 失败时重读一次设备，界面不再停在没生效的选项上
    api.setRate(d.key, hz).then(() => toast(`回报率已设为 ${hz} Hz`)).catch((e) => { toast(`回报率设置失败：${e}`, true); refresh(); });
  },
};

/** 电量历史：演示设备用生成的数据，真实设备向后端要。 */
const loadHistory = (d) => (d.demo ? Promise.resolve(demoHistory(d)) : api.deviceHistory(d.key, 24));

/** 复制到剪贴板（webview 没有剪贴板权限时退回旧办法）。 */
async function copyText(text) {
  try { await navigator.clipboard.writeText(text); return; } catch { /* 退回下面的办法 */ }
  const ta = Object.assign(document.createElement("textarea"), { value: text });
  document.body.append(ta); ta.select(); document.execCommand("copy"); ta.remove();
}

/** 把诊断信息复制下来，用来申请支持新设备（不含序列号和系统路径）。要向设备发几条只读查询，约一两秒。 */
async function copyDiagnostics() {
  try {
    toast("正在收集诊断信息…");
    const text = await api.diagnostics();
    await copyText(text);
    toast("已复制诊断信息：到 GitHub 的 JupiterH/starpivot 新建 Issue，选「申请支持新设备」，贴进去就行");
  } catch (e) { toast(`复制失败：${e}`, true); }
}

// ---------- 设备图片和 3D 模型 ----------
const applyDisplay = () => setDisplay(store.get("display") ?? "3d", store.get("autoRotate") ?? false);
applyDisplay();
const MAX_IMAGE = 8 * 1024 * 1024;

async function loadImages() {
  const paths = await api.deviceImages().catch(() => ({}));
  S.images = Object.fromEntries(Object.entries(paths).map(([k, p]) => [k, api.fileUrl(p)]));
  setCustomImages(S.images);
  const models = await api.deviceModels().catch(() => ({}));
  S.models = Object.fromEntries(Object.entries(models).map(([k, p]) => [k, api.fileUrl(p)]));
  setCustomModels(S.models);
}

const MAX_MODEL = 50 * 1024 * 1024;

/** 用户给设备选了一个 .glb 3D 模型。 */
async function pickModel(d, file) {
  if (file.size > MAX_MODEL) return toast("模型太大了（最多 50 MB）", true);
  if (!/\.glb$/i.test(file.name)) return toast("只支持 .glb 格式的 3D 模型", true);
  try {
    if (api.inApp) {
      const path = await api.setDeviceModel(d.key, new Uint8Array(await file.arrayBuffer()));
      S.models[d.key] = api.fileUrl(path);
    } else {
      S.models[d.key] = URL.createObjectURL(file);
    }
    setCustomModels(S.models);
    if (store.get("display") !== "3d") { store.set("display", "3d"); applyDisplay(); }
    toast(`已给「${d.label}」换上 3D 模型`);
    render();
  } catch (e) { toast(`换模型失败：${e}`, true); }
}

async function clearModel(d) {
  try {
    if (api.inApp) await api.clearDeviceModel(d.key);
    delete S.models[d.key];
    setCustomModels(S.models);
    toast(`「${d.label}」恢复内置 3D 模型`);
    render();
  } catch (e) { toast(`恢复失败：${e}`, true); }
}

/** 用户给设备选了一张图片：存到数据目录（浏览器预览时只放在内存里）。 */
async function pickImage(d, file) {
  if (file.size > MAX_IMAGE) return toast("图片太大了（最多 8 MB）", true);
  if (!/^image\/(png|jpeg|gif|webp)$/.test(file.type)) return toast("只支持 PNG、JPEG、GIF、WebP 图片", true);
  try {
    if (api.inApp) {
      const path = await api.setDeviceImage(d.key, new Uint8Array(await file.arrayBuffer()));
      S.images[d.key] = `${api.fileUrl(path)}`;
    } else {
      S.images[d.key] = URL.createObjectURL(file);
    }
    setCustomImages(S.images);
    toast(`已给「${d.label}」换上新图片`);
    render();
  } catch (e) { toast(`换图片失败：${e}`, true); }
}

async function clearImage(d) {
  try {
    if (api.inApp) await api.clearDeviceImage(d.key);
    delete S.images[d.key];
    setCustomImages(S.images);
    toast(`「${d.label}」恢复默认图片`);
    render();
  } catch (e) { toast(`恢复失败：${e}`, true); }
}

/** 给设备改名；空名字或和设备名一样表示恢复设备名。 */
async function renameDevice(d, name) {
  name = (name ?? "").trim().slice(0, 40);
  const value = name && name !== d.name ? name : null;
  try {
    if (api.inApp) {
      await api.setDeviceName(d.key, value);
      S.settings.names = { ...S.settings.names };
      if (value) S.settings.names[d.key] = value; else delete S.settings.names[d.key];
    } else {
      const map = { ...(store.get("names") ?? {}) };
      if (value) map[d.key] = value; else delete map[d.key];
      store.set("names", map);
    }
    relabel();
    toast(value ? `已改名为「${value}」` : `已恢复设备名「${d.name}」`);
    render();
  } catch (e) { toast(`改名失败：${e}`, true); }
}

async function setAlert(threshold) {
  try {
    await api.setLowBatteryAlert(threshold);
    S.settings.low_battery_alert = threshold;
    toast(threshold == null ? "已关闭低电量提醒" : `电量降到 ${threshold}% 时提醒`);
  } catch (e) { toast(`保存失败：${e}`, true); }
  render();
}

// ---------- 软件更新 ----------
/** 更新状态变了：只换设置页里那张卡片的内容，不重画整页（下载时每个百分点来一次）。 */
function onUpdate(status) {
  if (!status) return;
  S.update = status;
  document.body.toggleAttribute("data-update", hasUpdate(status));
  document.querySelector("[data-part=update]")?.replaceWith(updateBody(updateProps()));
}
const updateProps = () => ({
  status: S.update, prerelease: !!S.settings.prerelease_updates,
  onCheck: () => api.checkUpdate().catch((e) => toast(`检查更新失败：${e}`, true)),
  onInstall: () => api.installUpdate().catch((e) => toast(`更新失败：${e}`, true)),
  onPage: () => api.openUpdatePage().catch((e) => toast(`打不开发布页：${e}`, true)),
  onPrerelease: (on) => {
    S.settings.prerelease_updates = on;
    api.setPrereleaseUpdates(on).catch((e) => { S.settings.prerelease_updates = !on; toast(`保存失败：${e}`, true); render(); });
  },
});

// ---------- 外观 ----------
// 系统此刻的状态：深浅色看 prefers-color-scheme（WebView2 和 macOS 都跟系统走），强调色问后端（读 Windows 注册表）
const darkQuery = matchMedia("(prefers-color-scheme: dark)");
const system = { dark: darkQuery.matches, accent: null };

/** 按外观设置、系统状态、主题包重新套一遍颜色。 */
function applyLook() {
  const t = currentTheme();
  if (!t) return;
  const prefs = store.get("appearance");
  const { scheme } = applyAppearance(t, prefs, system);
  S.wantsDarkButLight = scheme === "light" && (prefs.mode === "dark" || (prefs.mode === "system" && system.dark));
}

function setAppearance(patch) {
  store.set("appearance", { ...store.get("appearance"), ...patch });
  applyLook();
  render();
}

/** 重新读 Windows 强调色，变了就重新上色（启动时、窗口回到前台时各读一次）。 */
async function syncSystemAccent() {
  const accent = await api.systemAccent().catch(() => null);
  if (accent === system.accent) return;
  system.accent = accent;
  applyLook();
  if (S.view === "settings") render();
}
darkQuery.addEventListener("change", (e) => { system.dark = e.matches; applyLook(); if (S.view === "settings") render(); });
window.addEventListener("focus", () => { syncSystemAccent(); });

// ---------- 渲染 ----------
const selected = () => S.devices.find((d) => d.key === S.selKey) ?? null;
const currentTheme = () => S.themes.find((t) => t.id === store.get("theme")) ?? S.themes[0];

function go(patch) { Object.assign(S, patch); render(); if (pending) setTimeout(flushPending, 0); }

/**
 * 主页 ↔ 设备页的过渡（View Transitions）。hero 是被点的卡片上的设备图：它放大成设备页的设备图，其余部分淡入淡出。
 * 过渡期间设备页显示 3D 快照（和卡片上的同一张图），3D 画布先藏着，过渡结束再露出来（画面一样，看不出切换）。
 * 不支持 View Transitions 或系统要求减少动态效果时直接切换。
 */
function transition(patch, hero = null) {
  if (!document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches) return go(patch);
  const html = document.documentElement;
  if (hero) { hero.style.viewTransitionName = "dev-hero"; html.classList.add("vt-open"); }
  transitioning = true;
  // 过渡本身就是入场动画：新页面不再播自己的入场动画（不能靠 vt-open 去掉，类名一拿掉动画会从头再播一遍）
  const t = document.startViewTransition(() => { quietEntrance = true; try { go(patch); } finally { quietEntrance = false; } });
  t.finished.finally(() => { html.classList.remove("vt-open"); transitioning = false; flushPending(); });
}

/** 详情卡片的开关由布局登记（只改那一页的属性，不重画）；Esc 收起时用。 */
let panelToggle = null;
/** 上次画的是哪一页（视图 + 设备）：同一页重画时不播入场动画。 */
let lastPage = null;
/** 上次画的灯光页是哪台设备的（不在灯光页是 null）：刚进灯光页时重读键盘颜色。 */
let lastLightPage = null;
/** 这次重画是 View Transition 里的新页面：不播入场动画。 */
let quietEntrance = false;

function render() {
  // 涂色画笔由灯光页的单键编辑器登记；重画前先清掉，离开灯光页后 3D 模型上就不能涂了
  setPainter(null);
  panelToggle = null;
  lightEditHooks = null;
  // 离开了那台设备的灯光页：「统一灯光」没点确定就不算
  if (S.view !== "device" || S.section !== "lighting" || S.askUnify !== S.selKey) S.askUnify = null;
  // 详情页的设备不在了（断开超过保留时间），回到主界面
  if (S.view === "device" && !selected()) Object.assign(S, { view: "home", editing: null });
  // 灯光编辑只属于那一台设备的设备页：离开了（设备断开等）就丢掉
  if (S.lightEdit && (S.view !== "device" || S.lightEdit.key !== S.selKey)) { S.lightEdit.dispose?.(); Object.assign(S, { lightEdit: null, editing: null }); }
  document.body.dataset.layout = LAYOUT;
  document.body.dataset.view = S.view;
  const page = `${S.view}:${S.view === "device" ? S.selKey : ""}`;
  document.body.toggleAttribute("data-still", page === lastPage || quietEntrance);
  lastPage = page;
  // 上下浮动（bob，3.2 秒一圈）按页面时间对齐相位：重画后新挂上的元素接着浮，不会跳回起点
  document.body.style.setProperty("--bob-at", `${-(performance.now() % 3200).toFixed(0)}ms`);
  const ctx = {
    view: S.view, devices: S.devices, selected: selected(), section: S.section, editing: S.editing, host: S.host,
    palette: palette(currentTheme() ?? {}), widgets: W, sections: W.sections,
    go, refresh, imageEl: null, loadHistory, pickImage, clearImage, pickModel, clearModel, renameDevice, copyDiagnostics: api.inApp ? copyDiagnostics : null,
    select: (d) => go({ selKey: d?.key ?? null, section: "overview", editing: null }),
    // 从主页点进设备页：详情卡片收起、3D 回到默认角度（和卡片上的快照对上）
    open: (d, hero) => { reset3dView(); transition({ view: "device", selKey: d.key, section: "overview", editing: null, panel: false }, hero); },
    back: () => leaveLightEdit() || transition({ view: "home", editing: null }),
    panelOpen: S.panel,
    setPanel: (on) => { S.panel = on; },
    registerPanel: (fn) => { panelToggle = fn; },
    // 灯光编辑：lightEdit 是正在编辑的会话；布局登记 enter / exit（滑出 / 收起编辑区），mountLightEditor 造编辑区
    lightEdit: S.lightEdit,
    startLightEdit,
    registerLightEdit: (hooks) => { lightEditHooks = hooks; },
    mountLightEditor: (d) => lightEditor(d, S.lightEdit, lightIO(d), {
      palette: palette(currentTheme() ?? {}),
      preview: updateImages,
      close: endLightEdit,
      shared: ["following", "waiting"].includes(unified.roleOf(getUnified(), d)),
      commit: (dev, cur) => {
        store.patchMap("lights", dev.key, { effect: cur.effect, color: cur.color, period: cur.period, bright: cur.bright, slot: cur.slot });
        const before = getUnified(), after = unified.afterSave(before, dev.key, cur);
        saveUnified(after);
        return after.own[dev.key] && !before.own[dev.key] ? "自定义按键只能用在这台，已改成「这台单独设置」" : null;
      },
    }),
    openSettings,
    setDemo: (on) => { store.set("demo", on); refresh(); },
    ...actions,
    // 灯光页：Windows 动态光效有没有在管这台、所有设备统一灯光
    dynamicLighting: (d) => S.dynamic.includes(d.key),
    openDynamicLightingSettings: () => api.openDynamicLightingSettings().catch((e) => toast(`打不开 Windows 设置：${e}`, true)),
    unified: (d) => {
      const U = getUnified();
      return { role: unified.roleOf(U, d), light: U.light, canShare: unified.canShare(d), affected: unified.affected(U, d, S.devices), asking: S.askUnify === d.key };
    },
    askUnify: (d) => { S.askUnify = d?.key ?? null; render(); },
    setUnified: (d, on) => { S.askUnify = null; changeUnified(on ? unified.turnOn(getUnified(), d) : unified.turnOff(getUnified())); },
    setOwnLight: (d, own) => changeUnified(unified.setOwn(getUnified(), d.key, own)),
  };
  ctx.body = (d) => W.sectionBody(d, ctx.sections(d).some(([k]) => k === S.section) ? S.section : "overview", ctx);
  const scroll = root.querySelector("[data-part=panel]")?.scrollTop;
  root.replaceChildren();
  try {
    if (S.view === "settings") renderSettings(root, settingsProps());
    else select.render(root, ctx);
  } catch (e) {
    // 画界面时出错：把原因显示出来，不留一整页空白
    console.error(e);
    root.replaceChildren(Object.assign(document.createElement("pre"), { className: "render-error", textContent: `界面出错：${e?.stack ?? e}` }));
  }
  if (scroll) { const p = root.querySelector("[data-part=panel]"); if (p) p.scrollTop = scroll; }
  // 键盘正用自定义灯色：不用等打开灯光页，先把这一套颜色读出来，3D 模型一进来就是键盘上的颜色。
  // 主页上也读：卡片上的 3D 快照要画出键盘上的颜色，点进设备页时快照和 3D 模型才对得上
  const unread = (d) => d?.lighting?.effect === "custom" && d.lighting.live && !d.lighting.loaded?.has(d.lighting.slot);
  // 每次进灯光页重新读一次键盘上的颜色（可能被别的软件改过）
  const d = selected();
  const lightPage = S.view === "device" && S.section === "lighting" && !S.lightEdit ? d?.key : null;
  if (lightPage && lightPage !== lastLightPage && d.lighting?.live && d.lighting.effect === "custom") d.lighting.loaded.delete(d.lighting.slot);
  // 套名在灯光页的摘要里也要显示：没读过就读一次，读到名字再重画
  if (lightPage && lightPage !== lastLightPage && (d.lighting?.live || (d.demo && d.lighting?.pictures)) && !schemes.hasSlotNames(d.key)) {
    schemes.slotNames(!api.inApp || !!d.demo, d.key).then((n) => { if (n.some(Boolean) && !S.lightEdit) render(); }).catch(() => {});
  }
  lastLightPage = lightPage;
  if (S.view === "device") { if (unread(d)) actions.loadKeys(); }
  else if (S.view === "home") S.devices.filter(unread).forEach((d) => actions.loadKeys(d, { quiet: true }));
}

/** 打开设置页，记住是从哪一页进来的，返回时回到那里。 */
const openSettings = () => leaveLightEdit() || go({ view: "settings", backTo: S.view === "settings" ? S.backTo : S.view, editing: null });

/** 设置页要的数据和回调。 */
function settingsProps() {
  const t = currentTheme() ?? {};
  return {
    inApp: api.inApp,
    appearance: store.get("appearance"),
    themeAccent: t.tokens?.accent ?? "#e98fb4",
    // 「跟随 Windows 强调色」只在读得到系统强调色时出现
    systemAccent: system.accent,
    wantsDarkButLight: S.wantsDarkButLight,
    onMode: (mode) => setAppearance({ mode }),
    onAccent: (accent) => setAppearance({ accent }),
    display: store.get("display"), autoRotate: store.get("autoRotate"),
    onDisplay: (mode) => { store.set("display", mode); applyDisplay(); render(); },
    onAutoRotate: (on) => { store.set("autoRotate", on); applyDisplay(); render(); },
    alert: S.settings.low_battery_alert, onAlert: setAlert,
    deviceProblems: S.deviceProblems, onCopyDiagnostics: copyDiagnostics,
    onOpenDevicesDir: () => api.openDevicesDir().catch((e) => toast(`打不开设备数据文件夹：${e}`, true)),
    update: S.update && updateProps(),
    demo: demoOn(), onDemo: (on) => { store.set("demo", on); refresh(); },
    themes: S.themes, theme: t.id, errors: S.themeErrors,
    onTheme: (id) => { store.set("theme", id); applyLook(); render(); },
    onOpenDir: () => api.openThemesDir().catch((e) => toast(`打不开主题文件夹：${e}`, true)),
    onReload: reloadThemes,
    onBack: () => go({ view: S.backTo === "device" && selected() ? "device" : "home" }),
  };
}

async function reloadThemes() {
  const { themes, errors } = await loadThemes();
  S.themes = themes; S.themeErrors = errors;
  applyLook();
  render();
  if (errors.length) toast(`${errors.length} 个主题包没能加载，详情见「设置 → 主题包」`, true);
}

window.addEventListener("keydown", (e) => {
  if (e.target.closest?.("input, textarea, select, [contenteditable]")) return;
  if (e.key === "Escape") {
    if (leaveLightEdit()) return;
    if (S.editing) go({ editing: null });
    else if (S.view === "settings") settingsProps().onBack();
    // 设备页：先收起详情卡片，再按一次回主页
    else if (S.view === "device" && S.panel && panelToggle) panelToggle(false);
    else if (S.view === "device") transition({ view: "home" });
  }
});

(async () => {
  window.__uiLog?.("main start");
  mountTitlebar().catch((e) => console.warn("标题栏加载失败：", e));
  S.host = await api.hostOs();
  S.settings = await api.getSettings().catch(() => S.settings);
  system.accent = await api.systemAccent().catch(() => null);
  await loadImages();
  await reloadThemes();
  api.onDevices(onBackend);
  api.onUpdate(onUpdate);
  api.onOpenSettings(openSettings);
  onUpdate(await api.updateStatus().catch(() => null));
  await refresh();
  window.__uiLog?.(`启动完成：${S.devices.length} 个设备，主题 ${document.body.dataset.theme}（共 ${S.themes.length} 个${S.themeErrors.length ? `，${S.themeErrors.length} 个加载失败` : ''}）`);
})().catch((e) => {
  // 启动失败时把原因显示出来，不留一片空白
  root.innerHTML = "";
  const box = document.createElement("pre");
  box.style.cssText = "margin:40px;padding:16px;border:1px solid #c33;color:#c33;white-space:pre-wrap;user-select:text";
  box.textContent = `星枢启动失败：\n${e?.stack ?? e}`;
  root.append(box);
});

