// 「外观」面板：选布局、选主题、演示模式、主题文件夹。
import { h, put } from "./dom.js";
import { seg } from "./widgets.js";

/** 布局示意小图：几个色块表示布局结构。 */
const SKETCH = {
  vn: [["0", "0", "14%", "100%", "ink"], ["22%", "12%", "36%", "46%", "soft"], ["62%", "6%", "34%", "56%", "card"], ["18%", "68%", "78%", "28%", "card"]],
  select: [["6%", "14%", "54%", "62%", "soft"], ["64%", "10%", "32%", "70%", "card"], ["20%", "82%", "8%", "12%", "card"], ["32%", "82%", "8%", "12%", "accent"], ["44%", "82%", "8%", "12%", "card"]],
  setlist: [["4%", "6%", "92%", "4%", "ink"], ["4%", "22%", "30%", "14%", "accent"], ["4%", "40%", "30%", "14%", "card"], ["4%", "58%", "30%", "14%", "card"], ["40%", "22%", "56%", "72%", "card"]],
};
const sketch = (id) => h("div.tp-sketch", {}, (SKETCH[id] ?? []).map(([l, t, w, hh, k]) => h("i", { "data-k": k, style: { left: l, top: t, width: w, height: hh } })));

let wrap;
export function drawPicker(o) {
  if (!wrap) {
    wrap = h("div.picker", { part: "theme-picker" },
      h("button.picker-toggle", { "aria-expanded": "false", onclick: () => {
        const open = wrap.classList.toggle("open");
        wrap.querySelector(".picker-toggle").setAttribute("aria-expanded", String(open));
      } }, "🎨 外观"),
      h("div.picker-panel", { role: "dialog", "aria-label": "外观" }));
    document.body.append(wrap);
    document.addEventListener("pointerdown", (e) => { if (!wrap.contains(e.target)) wrap.classList.remove("open"); });
  }
  put(wrap.querySelector(".picker-panel"),
    h("div.picker-title", {}, "布局"),
    h("div.picker-layouts", {}, Object.entries(o.layouts).map(([id, L]) =>
      h("button.picker-layout", { "aria-pressed": id === o.layout, state: id === o.layout ? "selected" : null, onclick: () => o.onLayout(id) },
        sketch(id), h("b", {}, L.name), h("small", {}, L.desc)))),
    h("div.picker-title", {}, "主题", h("small", {}, `${o.themes.length} 个`)),
    h("div.picker-themes", {}, o.themes.map((t) =>
      h("button.picker-theme", { "aria-pressed": t.id === o.theme, state: t.id === o.theme ? "selected" : null, onclick: () => o.onTheme(t.id) },
        h("span.picker-swatch", {}, [t.tokens?.paper, t.tokens?.ink, ...(t.tokens?.palette ?? []).slice(0, 4)].filter(Boolean).map((c) => h("i", { style: { background: c } }))),
        h("span.picker-theme-text", {}, h("b", {}, t.name), h("small", {}, t.description ?? ""), h("em", {}, `${t.builtin ? "内置" : "已安装"} · ${t.author ?? "未知作者"}`))))),
    o.errors.length ? h("div.picker-errors", {}, h("b", {}, "有主题没能加载："), o.errors.map((e) => h("div", {}, e))) : null,
    o.inApp ? h("div.row", {},
      h("button.btn.small", { part: "button", onclick: o.onOpenDir }, "打开主题文件夹"),
      h("button.btn.small", { part: "button", onclick: o.onReload }, "重新载入主题")) : null,
    h("div.picker-title", {}, "设备展示", h("small", {}, "3D 可以拖动旋转")),
    seg([["3d", "3D"], ["image", "图片"]], o.display, o.onDisplay),
    o.display === "3d" ? h("label.picker-demo", {},
      h("input", { type: "checkbox", checked: o.autoRotate, onchange: (e) => o.onAutoRotate(e.target.checked) }), "自动慢慢旋转") : null,
    o.inApp ? h("div.picker-title", {}, "低电量提醒", h("small", {}, "每台设备每次放电只提醒一次")) : null,
    o.inApp ? seg([[null, "关闭"], [10, "10%"], [15, "15%"], [20, "20%"], [30, "30%"]], o.alert, o.onAlert) : null,
    o.inApp ? h("div.picker-title", {}, "设备数据", h("small", {}, "放 JSON 描述文件，重启后生效")) : null,
    o.inApp ? h("div.row", {},
      h("button.btn.small", { part: "button", onclick: o.onOpenDevicesDir }, "打开设备数据文件夹"),
      h("button.btn.small", { part: "button", onclick: o.onCopyUnrecognized }, "复制没识别的设备信息")) : null,
    o.deviceProblems?.length ? h("div.picker-errors", {}, h("b", {}, "有设备数据没能加载："), o.deviceProblems.map((e) => h("div", {}, e))) : null,
    h("label.picker-demo", {},
      h("input", { type: "checkbox", checked: o.demo, disabled: !o.inApp, onchange: (e) => o.onDemo(e.target.checked) }),
      o.inApp ? "演示模式（显示示例设备，不连真实设备）" : "浏览器预览只能显示示例设备"));
}
