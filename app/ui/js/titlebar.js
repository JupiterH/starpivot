// 自绘标题栏：透明的一条，背景就是界面本身，空白处可以拖动、双击最大化。
// - Windows：tauri.windows.conf.json 关掉了系统标题栏（它的颜色跟着系统强调色走，和界面不搭），右上角放最小化 / 最大化 / 关闭；
// - macOS：tauri.macos.conf.json 把标题栏设成透明叠在界面上（Overlay），红绿灯还是系统的，这里只补一条拖动区；
// - 浏览器预览：什么也不做。
import { h } from "./dom.js";

// Windows 自带图标字体里的标题栏按钮（Win11 是 Segoe Fluent Icons，Win10 是 Segoe MDL2 Assets，码位相同）
const GLYPH = { min: "", max: "", restore: "", close: "" };

export async function mountTitlebar() {
  const win = window.__TAURI__?.window?.getCurrentWindow?.();
  if (!win) return;
  if (/Mac/.test(navigator.platform || navigator.userAgent)) {
    document.body.classList.add("has-titlebar", "mac-titlebar");
    document.body.append(h("div.titlebar", { part: "titlebar", "data-tauri-drag-region": true }, h("div.tb-drag", { "data-tauri-drag-region": true })));
    return;
  }
  if (await win.isDecorated().catch(() => true)) return;

  const btn = (cls, label, glyph, onclick) =>
    h(`button.tb-btn.${cls}`, { type: "button", part: "window-button", title: label, "aria-label": label, tabindex: "-1", onclick }, glyph);
  const max = btn("tb-max", "最大化", GLYPH.max, () => win.toggleMaximize());
  const bar = h("div.titlebar", { part: "titlebar", "data-tauri-drag-region": true },
    h("div.tb-drag", { "data-tauri-drag-region": true }),
    btn("tb-min", "最小化", GLYPH.min, () => win.minimize()),
    max,
    btn("tb-close", "关闭", GLYPH.close, () => win.close()));

  const sync = async () => {
    const m = await win.isMaximized().catch(() => false);
    max.textContent = m ? GLYPH.restore : GLYPH.max;
    max.title = m ? "向下还原" : "最大化";
    max.setAttribute("aria-label", max.title);
  };
  win.onResized(sync);
  sync();
  // 窗口不在前台时按钮变淡，和系统标题栏的习惯一致
  const focus = (on) => bar.toggleAttribute("data-inactive", !on);
  window.addEventListener("focus", () => focus(true));
  window.addEventListener("blur", () => focus(false));

  document.body.classList.add("has-titlebar");
  document.body.append(bar);
}
