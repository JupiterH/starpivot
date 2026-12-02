// 布局「列表」：左边编号列出设备，右边是所选设备的详情和设置。
import { h } from "../dom.js";
import { pct, pctText, typeText, isLow, subtitle } from "../model.js";
import { deviceImage } from "../images.js";
import { emptyState, colorOf, tabs } from "./common.js";

export function render(root, ctx) {
  const devs = ctx.devices;
  const avg = devs.length ? Math.round(devs.reduce((s, x) => s + pct(x), 0) / devs.length) : 0;
  const low = devs.filter((x) => x.online !== false && isLow(x));
  const d = ctx.selected ?? devs[0];

  const head = h("header.set-head", { part: "header" },
    h("div.set-title", {}, h("span.stamp", { part: "stamp" }, "STARPIVOT"), h("h1", {}, "我的设备"),
      h("p", {}, devs.length ? `${devs.length} 台设备 · 平均电量 ${avg}%` : "还没有设备")),
    h("div.set-ticket", { part: "ticket" },
      h("div", {}, h("small", {}, "需要充电"), h("b", {}, low.length ? low.map((x) => x.label).join("、") : "暂无")),
      h("div.set-stub", {}, h("small", {}, "在线"), h("b", {}, String(devs.filter((x) => x.online !== false).length)))));

  if (!d) { root.append(h("div.set", { part: "app" }, h("div.set-deco", { part: "backdrop" }), head, emptyState(ctx))); return; }

  const img = deviceImage(d, { hero: true });
  const photo = h("div.set-photo", {}, img);
  ctx.imageEl = () => photo;
  root.append(h("div.set", { part: "app" },
    h("div.set-deco", { part: "backdrop", "aria-hidden": "true" }, h("i.d1"), h("i.d2"), h("i.d3"), h("i.d4")),
    head,
    h("main.set-main", {},
      h("ol.set-list", { part: "device-list" }, devs.map((x, k) =>
        h("li", {}, h("button.set-song", { part: "device-item", state: [x === d && "selected", isLow(x) && "low-battery", x.online === false && "offline"],
          style: { "--device-color": colorOf(ctx, x) }, onclick: () => ctx.select(x) },
          h("span.set-no", {}, String(k + 1).padStart(2, "0")),
          h("span.set-chip"),
          h("span.set-song-text", {}, h("b", {}, x.label), h("small", {}, subtitle(x))),
          h("span.set-pct", {}, pctText(x), x.battery?.charging ? " ⚡" : ""),
          ctx.widgets.meter(x, 8))))),
      h("section.set-profile", { part: "setlist-profile", style: { "--device-color": colorOf(ctx, d) } },
        h("div.set-profile-top", {},
          h("figure.set-polaroid", { part: "photo-frame" }, h("i.tape", { part: "tape" }), h("i.tape.r", { part: "tape" }), photo, h("figcaption", {}, d.label)),
          h("div.set-info", {},
            h("span.tag", { part: "tag" }, typeText[d.type]),
            h("h2", {}, d.label),
            h("p.muted", {}, subtitle(d)),
            h("div.set-meter", {}, h("span", {}, "BATTERY"), ctx.widgets.meter(d), h("b", {}, pctText(d), d.battery?.charging ? " ⚡" : "")),
            h("dl.set-facts", {}, h("div", {}, h("dt", {}, "连接"), h("dd", {}, d.conn)), h("div", {}, h("dt", {}, "这台电脑"), h("dd", {}, d.host))))),
        tabs(ctx, d, "set-tabs"),
        h("div.set-body", {}, ctx.body(d))))));
}
