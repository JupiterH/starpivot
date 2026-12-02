// 星枢前端入口：状态、设备刷新、写设备、渲染布局。
import { debounce, toast } from "./dom.js";
import * as api from "./api.js";
import * as store from "./store.js";
import * as W from "./widgets.js";
import { fromBackend, effectOf } from "./model.js";
import { demoDevices, demoHistory } from "./demo.js";
import { loadThemes, applyTheme, palette } from "./themes.js";
import { setCustomImages } from "./images.js";
import { drawPicker } from "./picker.js";
import * as vn from "./layouts/vn.js";
import * as select from "./layouts/select.js";
import * as setlist from "./layouts/setlist.js";

const LAYOUTS = {
  vn: { name: "视觉小说", desc: "对话框报告状态，选项打开设置", render: vn.render },
  select: { name: "角色选择", desc: "展台展示设备，右侧设置面板", render: select.render },
  setlist: { name: "演出歌单", desc: "编号列出设备，右侧成员介绍", render: setlist.render },
};

const S = { devices: [], selKey: null, section: "overview", editing: null, themes: [], themeErrors: [], deviceProblems: [], host: "Mac",
  settings: { low_battery_alert: 20 }, images: {} };
const root = document.getElementById("root");
const demoOn = () => !api.inApp || store.get("demo");

// ---------- 设备 ----------
async function refresh() {
  if (demoOn()) S.devices = demoDevices(S.host);
  else {
    try { S.devices = (await api.listDevices()).map((r) => fromBackend(r, S.host)); }
    catch (e) { toast(`读取设备失败：${e}`, true); }
  }
  render();
}

/** 用户正在操作：按着鼠标（拖滑块、涂键盘）、焦点在文字输入框里，或正在编辑按键。
 *  滑块、复选框、取色器松手后焦点会留在上面，不能算「正在操作」，否则后台数据永远进不来。 */
let pointerDown = false;
window.addEventListener("pointerdown", () => (pointerDown = true), true);
const TEXT_FIELDS = "#root input:not([type]), #root input[type=text], #root input[type=search], #root textarea";
const busy = () => pointerDown || S.editing || !!document.activeElement?.closest?.(TEXT_FIELDS);

/** 后台刷新推来的新数据。用户正在操作时先存着，等松手或离开输入框再更新，不打断设置。 */
let pending = null;
function onBackend(raw) {
  if (demoOn()) return;
  pending = raw;
  flushPending();
}
function flushPending() {
  if (!pending || busy()) return;
  S.devices = pending.map((r) => fromBackend(r, S.host));
  pending = null;
  render();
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
}

const actions = {
  onLight(d) {
    d ??= selected();
    if (!d) return;
    updateImages(d);
    if (d.demo || !d.lighting?.effects) return;
    const L = d.lighting;
    store.patchMap("lights", d.key, { effect: L.effect, color: L.color, period: L.period, bright: L.bright });
    const effect = effectOf(L);
    if (effect) debounce("light:" + d.key, 250, () => api.setEffect(d.key, effect).catch((e) => toast(`灯光设置失败：${e}`, true)));
  },
  setDpi(d, v) {
    if (d.demo) return toast(`DPI → ${v}（演示）`);
    debounce("dpi:" + d.key, 200, () => api.setDpi(d.key, v).then(() => toast(`DPI 已设为 ${v}`)).catch((e) => toast(`DPI 设置失败：${e}`, true)));
  },
  setRate(d, hz) {
    if (d.demo) return toast(`回报率 → ${hz} Hz（演示）`);
    api.setRate(d.key, hz).then(() => toast(`回报率已设为 ${hz} Hz`)).catch((e) => toast(`回报率设置失败：${e}`, true));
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

/** 把没识别的设备信息复制下来，用来申请支持（不含序列号和系统路径）。 */
async function copyUnrecognized() {
  try {
    const text = await api.unrecognizedDevices();
    await copyText(text);
    toast("已复制没识别的设备信息，可以贴到 GitHub issue 里申请支持");
  } catch (e) { toast(`复制失败：${e}`, true); }
}

// ---------- 设备图片 ----------
const MAX_IMAGE = 8 * 1024 * 1024;

async function loadImages() {
  const paths = await api.deviceImages().catch(() => ({}));
  S.images = Object.fromEntries(Object.entries(paths).map(([k, p]) => [k, api.fileUrl(p)]));
  setCustomImages(S.images);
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
    toast(`已给「${d.nick}」换上新图片`);
    render();
  } catch (e) { toast(`换图片失败：${e}`, true); }
}

async function clearImage(d) {
  try {
    if (api.inApp) await api.clearDeviceImage(d.key);
    delete S.images[d.key];
    setCustomImages(S.images);
    toast(`「${d.nick}」恢复默认图片`);
    render();
  } catch (e) { toast(`恢复失败：${e}`, true); }
}

async function setAlert(threshold) {
  try {
    await api.setLowBatteryAlert(threshold);
    S.settings.low_battery_alert = threshold;
    toast(threshold == null ? "已关闭低电量提醒" : `电量降到 ${threshold}% 时提醒`);
  } catch (e) { toast(`保存失败：${e}`, true); }
  render();
}

// ---------- 渲染 ----------
const selected = () => S.devices.find((d) => d.key === S.selKey) ?? null;
const currentTheme = () => S.themes.find((t) => t.id === store.get("theme")) ?? S.themes[0];

function go(patch) { Object.assign(S, patch); render(); if (pending) setTimeout(flushPending, 0); }

function render() {
  const layout = LAYOUTS[store.get("layout")] ? store.get("layout") : "setlist";
  document.body.dataset.layout = layout;
  const ctx = {
    devices: S.devices, selected: selected(), section: S.section, editing: S.editing, host: S.host,
    palette: palette(currentTheme() ?? {}), widgets: W, sections: W.sections,
    go, refresh, imageEl: null, loadHistory, pickImage, clearImage, copyUnrecognized: api.inApp ? copyUnrecognized : null,
    select: (d) => go({ selKey: d?.key ?? null, section: "overview", editing: null }),
    setDemo: (on) => { store.set("demo", on); refresh(); },
    ...actions,
  };
  ctx.body = (d) => W.sectionBody(d, ctx.sections(d).some(([k]) => k === S.section) ? S.section : "overview", ctx);
  const scroll = root.querySelector("[data-part=panel], .set-body")?.scrollTop;
  root.replaceChildren();
  LAYOUTS[layout].render(root, ctx);
  if (scroll) { const p = root.querySelector("[data-part=panel], .set-body"); if (p) p.scrollTop = scroll; }
  drawPicker({
    layouts: LAYOUTS, layout, themes: S.themes, theme: currentTheme()?.id, errors: S.themeErrors, deviceProblems: S.deviceProblems,
    demo: demoOn(), inApp: api.inApp,
    onLayout: (id) => { store.set("layout", id); render(); },
    onTheme: (id) => { store.set("theme", id); applyTheme(currentTheme()); render(); },
    onDemo: (on) => { store.set("demo", on); refresh(); },
    onOpenDir: () => api.openThemesDir().catch((e) => toast(`打不开主题文件夹：${e}`, true)),
    alert: S.settings.low_battery_alert, onAlert: setAlert, onCopyUnrecognized: copyUnrecognized,
    onOpenDevicesDir: () => api.openDevicesDir().catch((e) => toast(`打不开设备数据文件夹：${e}`, true)),
    onReload: reloadThemes,
  });
}

async function reloadThemes() {
  const { themes, errors } = await loadThemes();
  S.themes = themes; S.themeErrors = errors;
  applyTheme(currentTheme());
  render();
  if (errors.length) toast(`${errors.length} 个主题没能加载，详情见「外观」`, true);
}

window.addEventListener("keydown", (e) => {
  if (e.target.closest("input, textarea, select, [contenteditable]")) return;
  if (e.key === "Escape") {
    if (S.editing) go({ editing: null });
    else if (S.section !== "overview") go({ section: "overview" });
  }
});

(async () => {
  window.__uiLog?.("main start");
  S.host = await api.hostOs();
  S.deviceProblems = await api.deviceDataProblems().catch(() => []);
  S.settings = await api.getSettings().catch(() => S.settings);
  await loadImages();
  await reloadThemes();
  api.onDevices(onBackend);
  await refresh();
  window.__uiLog?.(`启动完成：${S.devices.length} 个设备，布局 ${document.body.dataset.layout}，主题 ${document.body.dataset.theme}（共 ${S.themes.length} 个${S.themeErrors.length ? `，${S.themeErrors.length} 个加载失败` : ''}）`);
})().catch((e) => {
  // 启动失败时把原因显示出来，不留一片空白
  root.innerHTML = "";
  const box = document.createElement("pre");
  box.style.cssText = "margin:40px;padding:16px;border:1px solid #c33;color:#c33;white-space:pre-wrap;user-select:text";
  box.textContent = `星枢启动失败：\n${e?.stack ?? e}`;
  root.append(box);
});

