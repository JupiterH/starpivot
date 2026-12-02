// 布局「展台」：所选设备展示在中间，左右箭头或底部缩略图切换，右侧常驻设置面板。
import { h } from "../dom.js";
import { pct, pctText, typeText, isLow, subtitle } from "../model.js";
import { deviceImage } from "../images.js";
import { emptyState, tabs } from "./common.js";

export function render(root, ctx) {
  const devs = ctx.devices;
  if (!devs.length) { root.append(h("div.sel", { part: "app" }, h("div.sel-bg", { part: "backdrop" }), emptyState(ctx))); return; }
  const d = ctx.selected ?? devs[0];
  const i = devs.indexOf(d);
  const pick = (k) => ctx.select(devs[(k + devs.length) % devs.length]);
  const img = deviceImage(d, { hero: true });
  const figure = h("div.sel-figure", {}, img);
  ctx.imageEl = () => figure;
  const low = devs.filter((x) => x.online !== false && isLow(x));

  root.append(h("div.sel", { part: "app" },
    h("div.sel-bg", { part: "backdrop", "aria-hidden": "true" }, h("i.sel-dots")),
    h("header.sel-top", {},
      h("div.sel-logo", { part: "logo" }, h("b", {}, "STAR"), h("span", {}, "✦"), h("b", {}, "PIVOT")),
      h("div.row", {},
        h("span.chip", { part: "chip" }, `在线 ${devs.filter((x) => x.online !== false).length}`),
        low.length ? h("span.chip", { part: "chip", state: "low-battery" }, `${low.map((x) => x.label).join("、")} 电量低`) : null)),
    h("main.sel-main", {},
      h("section.sel-stage", { part: "select-stage" },
        h("button.sel-arrow", { "aria-label": "上一个", onclick: () => pick(i - 1) }, "‹"),
        h("div.sel-hero", {},
          h("div.sel-name", {}, h("span.tag", { part: "tag" }, typeText[d.type]), h("h1", {}, d.label), h("p", {}, subtitle(d))),
          figure,
          h("div.sel-pedestal", { "aria-hidden": "true" }, h("i"), h("i"), h("i")),
          h("div.sel-hp", { part: "card" }, h("span", {}, "BATTERY"), ctx.widgets.battery(d))),
        h("button.sel-arrow", { "aria-label": "下一个", onclick: () => pick(i + 1) }, "›")),
      h("aside.sel-panel", { part: "panel" }, tabs(ctx, d, "sel-tabs"), h("div.sel-body", {}, ctx.body(d)))),
    h("nav.sel-roster", { part: "device-list", "aria-label": "设备" }, devs.map((x) =>
      h("button.sel-slot", { part: "device-item", state: [x === d && "selected", isLow(x) && "low-battery", x.online === false && "offline"], title: x.name, onclick: () => ctx.select(x) },
        h("div.sel-diamond", {}, h("div.sel-diamond-in", {}, deviceImage(x))),
        h("span.sel-slot-name", {}, x.label),
        h("span.sel-slot-bar", {}, h("i", { style: { width: pct(x) + "%" } })),
        h("span.sr-only", {}, pctText(x)))))));
}
