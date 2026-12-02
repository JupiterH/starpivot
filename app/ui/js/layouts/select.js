// 布局「展台」（星枢唯一的布局，id: select）。分两级：
// - 主界面：中间展示一台设备，底部列出所有设备和电量；点设备进入它的详情页。
// - 详情页：左边展示设备，右边按分区放设置（概览、灯光、性能、按键、手柄、自定义）。
import { h } from "../dom.js";
import { pct, pctText, typeText, isLow, subtitle } from "../model.js";
import { deviceImage } from "../images.js";
import { emptyState, tabs } from "./common.js";

/** 设备展示区：名字、设备图、底座和电量卡。onOpen 有值时点设备图进入详情页。 */
function hero(d, ctx, onOpen) {
  // 3D 图可以拖动旋转，拖完松手浏览器也会算一次点击：移动超过几像素就当成拖动，不进详情页
  let down = null;
  const figure = h("div.sel-figure", onOpen ? { role: "button", tabindex: "0", title: `查看「${d.label}」的详情`,
    onpointerdown: (e) => { down = [e.clientX, e.clientY]; },
    onclick: (e) => { if (!down || Math.hypot(e.clientX - down[0], e.clientY - down[1]) < 5) onOpen(); down = null; },
    onkeydown: (e) => { if (e.key === "Enter") onOpen(); } } : {}, deviceImage(d, { hero: true }));
  ctx.imageEl = () => figure;
  return h("div.sel-hero", {},
    h("div.sel-name", {}, h("span.tag", { part: "tag" }, typeText[d.type]), ctx.widgets.nameTitle(d, ctx, "h1"), h("p", {}, subtitle(d))),
    figure,
    h("div.sel-pedestal", { "aria-hidden": "true" }, h("i"), h("i"), h("i")),
    h("div.sel-hp", { part: "card" }, h("span", {}, "BATTERY"), ctx.widgets.battery(d)));
}

/** 左右箭头：在设备之间切换（主界面切换展示的设备，详情页切换到另一台的详情）。 */
function stage(d, ctx, onOpen) {
  const devs = ctx.devices, i = devs.indexOf(d);
  const pick = (k) => ctx.select(devs[(k + devs.length) % devs.length]);
  const many = devs.length > 1;
  return h("section.sel-stage", { part: "select-stage" },
    many ? h("button.sel-arrow", { "aria-label": "上一个", onclick: () => pick(i - 1) }, "‹") : h("span"),
    hero(d, ctx, onOpen),
    many ? h("button.sel-arrow", { "aria-label": "下一个", onclick: () => pick(i + 1) }, "›") : h("span"));
}

const backdrop = () => h("div.sel-bg", { part: "backdrop", "aria-hidden": "true" }, h("i.sel-dots"));
const logo = () => h("div.sel-logo", { part: "logo" }, h("b", {}, "STAR"), h("span", {}, "✦"), h("b", {}, "PIVOT"));

/** 主界面：所有设备和电量。 */
function home(root, ctx) {
  const devs = ctx.devices;
  if (!devs.length) { root.append(h("div.sel", { part: "app" }, backdrop(), h("header.sel-top", { part: "header" }, logo()), emptyState(ctx))); return; }
  const d = ctx.selected ?? devs[0];
  const low = devs.filter((x) => x.online !== false && isLow(x));
  const online = devs.filter((x) => x.online !== false).length;

  root.append(h("div.sel", { part: "app" },
    backdrop(),
    h("header.sel-top", { part: "header" },
      logo(),
      h("div.row", {},
        h("span.chip", { part: "chip" }, `${devs.length} 台设备 · 在线 ${online}`),
        low.length ? h("span.chip", { part: "chip", state: "low-battery" }, `${low.map((x) => x.label).join("、")} 电量低`) : null)),
    h("main.sel-main", {}, stage(d, ctx, () => ctx.open(d))),
    h("nav.sel-roster", { part: "device-list", "aria-label": "所有设备" }, devs.map((x) =>
      h("button.sel-slot", { part: "device-item", title: `查看「${x.label}」的详情`,
        state: [x === d && "selected", isLow(x) && "low-battery", x.battery?.charging && "charging", x.online === false && "offline"],
        onclick: () => ctx.open(x) },
        h("div.sel-diamond", {}, h("div.sel-diamond-in", {}, deviceImage(x))),
        h("span.sel-slot-name", {}, x.label),
        h("span.sel-slot-pct", {}, pctText(x), x.battery?.charging ? " ⚡" : ""),
        x.battery ? h("span.sel-slot-bar", {}, h("i", { style: { width: pct(x) + "%" } })) : null)))));
}

/** 详情页：一台设备的电量、设置和自定义。 */
function detail(root, ctx) {
  const d = ctx.selected;
  root.append(h("div.sel", { part: "app" },
    backdrop(),
    h("header.sel-top", { part: "header" },
      h("button.btn.sel-back", { part: "button", "aria-label": "返回主界面", onclick: ctx.back }, "‹ 返回"),
      logo()),
    h("main.sel-main.sel-detail", {},
      stage(d, ctx, null),
      h("aside.sel-panel", { part: "panel" }, tabs(ctx, d, "sel-tabs"), h("div.sel-body", {}, ctx.body(d))))));
}

export function render(root, ctx) {
  if (ctx.view === "device" && ctx.selected) detail(root, ctx);
  else home(root, ctx);
}
