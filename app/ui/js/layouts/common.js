// 布局共用的小部件。
import { h } from "../dom.js";

/** 没有设备时的提示。 */
export function emptyState(ctx) {
  return h("div.empty", { part: "empty" },
    h("b", {}, "没有发现设备"),
    h("p", {}, "确认接收器已插好、设备已开机。", h("br"), "G HUB 或 Logi Options+ 开着时可能读不到，先退出它们再刷新。"),
    h("div.row.center", {},
      h("button.btn", { part: "button", onclick: ctx.refresh }, "刷新"),
      h("button.btn.primary", { part: "button", onclick: () => ctx.setDemo(true) }, "看看演示")),
    ctx.copyUnrecognized ? h("p.muted", {}, "设备插着却没出现？",
      h("button.btn.small", { part: "button", onclick: ctx.copyUnrecognized }, "复制设备信息，申请支持")) : null);
}

/** 设备代表色：按设备在列表里的顺序取主题配色。 */
export const colorOf = (ctx, d) => ctx.palette[ctx.devices.indexOf(d) % ctx.palette.length];

export function tabs(ctx, d, cls = "tabs") {
  return h(`nav.${cls}`, { part: "tabs", role: "tablist" }, ctx.sections(d).map(([k, label]) =>
    h("button", { part: "tab", role: "tab", "aria-selected": ctx.section === k, state: ctx.section === k ? "selected" : null,
      onclick: () => ctx.go({ section: k, editing: null }) }, label)));
}
