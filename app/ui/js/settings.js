// 设置页（右上角齿轮进入）：外观、设备展示、低电量提醒、设备数据、演示模式、软件更新，最后是高级选项「主题包」。
// 只负责画；设置怎么存、怎么生效由 main.js 传进来的回调决定。
import { h } from "./dom.js";
import { updateBody } from "./update.js";
import { seg } from "./widgets.js";

/** 强调色候选：常见的几种，和 Windows 自带的强调色接近。 */
const ACCENTS = [
  ["#e98fb4", "樱粉"], ["#0078d4", "蓝"], ["#0f9d58", "绿"], ["#ff8c00", "橙"], ["#8764b8", "紫"], ["#e81123", "红"], ["#5f6b7a", "石板灰"],
];

export const GEAR = `<svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg>`;

const card = (title, note, ...body) => h("section.st-card", { part: "settings-card" },
  h("div.st-head", {}, h("h2", {}, title), note ? h("small", {}, note) : null), ...body);

/** 强调色一排：主题默认、几种常见色、跟随 Windows（读得到时）、自己挑。 */
function accentRow(o) {
  const cur = o.appearance.accent;
  const dot = (value, color, label, extra = {}) => h("button.st-accent", {
    type: "button", title: label, "aria-label": label, "aria-pressed": cur === value, state: cur === value ? "selected" : null,
    style: { "--dot": color }, onclick: () => o.onAccent(value), ...extra });
  const custom = typeof cur === "string" && cur.startsWith("#") && !ACCENTS.some(([c]) => c === cur);
  return h("div.st-accents", {},
    dot(null, o.themeAccent, "主题默认", { "data-kind": "theme" }),
    // 和主题默认同色的候选（素白的樱粉）不再重复列出
    ACCENTS.filter(([c]) => c.toLowerCase() !== String(o.themeAccent).toLowerCase()).map(([c, name]) => dot(c, c, name)),
    o.systemAccent ? dot("system", o.systemAccent, "跟随 Windows 强调色", { "data-kind": "system" }) : null,
    h("label.st-accent", { title: "自己挑一个颜色", state: custom ? "selected" : null, style: { "--dot": custom ? cur : "conic-gradient(red, yellow, lime, cyan, blue, magenta, red)" }, "data-kind": "custom" },
      h("input", { type: "color", value: custom ? cur : "#e98fb4", "aria-label": "自己挑一个颜色", onchange: (e) => o.onAccent(e.target.value) })));
}

export function renderSettings(root, o) {
  const a = o.appearance;
  const noDark = a.mode !== "light" && o.wantsDarkButLight;
  root.append(h("div.sel", { part: "app" },
    h("div.sel-bg", { part: "backdrop", "aria-hidden": "true" }, h("i.sel-dots")),
    h("header.sel-top", { part: "header" },
      h("button.btn.sel-back", { part: "button", "aria-label": "返回", onclick: o.onBack }, "‹ 返回"),
      h("div.sel-logo", { part: "logo" }, h("b", {}, "设置"))),
    h("main.st-main", {},
      h("div.st-grid", {},
        card("外观", "星枢自己界面的样子，和设备灯光无关",
          h("div.field", {}, h("span.field-label", {}, "界面"),
            seg([["light", "浅色"], ["dark", "深色"], ["system", "跟随系统"]], a.mode, o.onMode)),
          noDark ? h("p.notice", {}, "当前主题包没有深色配色，先按浅色显示。") : null,
          h("div.field", {}, h("span.field-label", {}, "强调色"), accentRow(o))),
        card("设备展示", null,
          seg([["3d", "3D 模型"], ["image", "图片"]], o.display, o.onDisplay),
          o.display === "3d" ? h("label.st-check", {},
            h("input", { type: "checkbox", checked: o.autoRotate, onchange: (e) => o.onAutoRotate(e.target.checked) }), "自动慢慢旋转") : null),
        o.inApp ? card("低电量提醒", "每台设备每次放电只提醒一次",
          seg([[null, "关闭"], [10, "10%"], [15, "15%"], [20, "20%"], [30, "30%"]], o.alert, o.onAlert)) : null,
        o.inApp ? card("设备数据", "放 JSON 描述文件，重启后生效",
          h("div.row.wrap", {},
            h("button.btn.small", { part: "button", onclick: o.onOpenDevicesDir }, "打开设备数据文件夹"),
            h("button.btn.small", { part: "button", onclick: o.onCopyDiagnostics }, "复制诊断信息")),
          o.deviceProblems?.length ? h("div.st-errors", {}, h("b", {}, "设备读取问题："), o.deviceProblems.map((e) => h("div", {}, e))) : null) : null,
        card("演示模式", null,
          h("label.st-check", {},
            h("input", { type: "checkbox", checked: o.demo, disabled: !o.inApp, onchange: (e) => o.onDemo(e.target.checked) }),
            o.inApp ? "显示示例设备，不连真实设备" : "浏览器预览只能显示示例设备")),
        o.update ? card("软件更新", `当前版本 ${o.update.status.current}`, updateBody(o.update)) : null,
        card("主题包", "高级：自己做的配色和样式（JSON + CSS + 图片）",
          o.themes.length > 1 ? h("div.st-themes", {}, o.themes.map((t) =>
            h("button.st-theme", { type: "button", "aria-pressed": t.id === o.theme, state: t.id === o.theme ? "selected" : null, onclick: () => o.onTheme(t.id) },
              h("span.st-swatch", {}, [t.tokens?.paper, t.tokens?.ink, t.tokens?.accent].filter(Boolean).map((c) => h("i", { style: { background: c } }))),
              h("span", {}, h("b", {}, t.name), h("small", {}, `${t.builtin ? "内置" : "已安装"} · ${t.darkTokens ? "有深色" : "只有浅色"}`))))) : h("p.muted", {}, "现在只有内置的「素白」。把主题包放进主题文件夹，再点「重新载入」。"),
          o.errors.length ? h("div.st-errors", {}, h("b", {}, "有主题包没能加载："), o.errors.map((e) => h("div", {}, e))) : null,
          o.inApp ? h("div.row.wrap", {},
            h("button.btn.small", { part: "button", onclick: o.onOpenDir }, "打开主题文件夹"),
            h("button.btn.small", { part: "button", onclick: o.onReload }, "重新载入")) : null)))));
}
