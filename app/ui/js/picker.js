// 「外观」面板（只在主界面显示）：选主题、设备展示方式、低电量提醒、演示模式、主题文件夹。
import { h, put } from "./dom.js";
import { seg } from "./widgets.js";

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
  wrap.hidden = !o.visible;
  if (!o.visible) wrap.classList.remove("open");
  // 两栏：左边主题，右边其他设置；窗口最小时也能一屏放下
  put(wrap.querySelector(".picker-panel"), h("div.picker-col", {},
    h("div.picker-title", {}, "主题", h("small", {}, `${o.themes.length} 个`)),
    h("div.picker-themes", {}, o.themes.map((t) =>
      h("button.picker-theme", { "aria-pressed": t.id === o.theme, state: t.id === o.theme ? "selected" : null, onclick: () => o.onTheme(t.id) },
        h("span.picker-swatch", {}, [t.tokens?.paper, t.tokens?.ink, ...(t.tokens?.palette ?? []).slice(0, 4)].filter(Boolean).map((c) => h("i", { style: { background: c } }))),
        h("span.picker-theme-text", {}, h("b", {}, t.name), h("small", {}, t.description ?? ""), h("em", {}, `${t.builtin ? "内置" : "已安装"} · ${t.author ?? "未知作者"}`))))),
    o.errors.length ? h("div.picker-errors", {}, h("b", {}, "有主题没能加载："), o.errors.map((e) => h("div", {}, e))) : null,
    o.inApp ? h("div.row", {},
      h("button.btn.small", { part: "button", onclick: o.onOpenDir }, "打开主题文件夹"),
      h("button.btn.small", { part: "button", onclick: o.onReload }, "重新载入主题")) : null),
  h("div.picker-col", {},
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
    o.deviceProblems?.length ? h("div.picker-errors", {}, h("b", {}, "设备读取问题："), o.deviceProblems.map((e) => h("div", {}, e))) : null,
    h("label.picker-demo", {},
      h("input", { type: "checkbox", checked: o.demo, disabled: !o.inApp, onchange: (e) => o.onDemo(e.target.checked) }),
      o.inApp ? "演示模式（显示示例设备，不连真实设备）" : "浏览器预览只能显示示例设备")));
}
