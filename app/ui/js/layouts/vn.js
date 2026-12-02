// 布局「视觉小说」：左边设备头像，中间舞台站着设备，底部对话框报告状态，
// 对话框里的选项打开右侧设置窗口。
import { h } from "../dom.js";
import { pct, pctText } from "../model.js";
import { deviceImage } from "../images.js";
import { emptyState } from "./common.js";

function ring(d, size = 56) {
  const p = pct(d), r = size / 2 - 4, c = 2 * Math.PI * r;
  return h("div.vn-ring", { state: p <= 20 ? "low-battery" : null, style: { width: size + "px", height: size + "px" }, html:
    `<svg viewBox="0 0 ${size} ${size}"><circle cx="${size / 2}" cy="${size / 2}" r="${r}" class="track"/>
     <circle cx="${size / 2}" cy="${size / 2}" r="${r}" class="val" stroke-dasharray="${c}" stroke-dashoffset="${c * (1 - p / 100)}"/></svg>` });
}

/** 打字机效果，点一下直接显示全文。 */
function dialog(name, text, choices) {
  const p = h("p.vn-line");
  let i = 0;
  const tick = () => { p.textContent = text.slice(0, ++i); if (i < text.length) p._t = setTimeout(tick, 24); };
  p._t = setTimeout(tick, 80);
  return h("div.vn-dialog", { part: "vn-dialog", onclick: (e) => { if (e.target.closest("button")) return; clearTimeout(p._t); p.textContent = text; } },
    h("div.vn-name", { part: "vn-name" }, name), p, h("span.vn-next", { "aria-hidden": "true" }, "▼"),
    choices?.length ? h("div.vn-choices", {}, choices) : null);
}

function lineFor(d) {
  const amt = d.battery?.pct != null ? `电量 ${d.battery.pct}%` : `电量档位「${pctText(d)}」`;
  if (!d.battery) return `通过${d.conn}连着这台 ${d.host}，不过读不到电量。`;
  if (d.battery.charging) return `正在充电……${amt}，再等我一下下。`;
  if (pct(d) <= 15) return `呜……${amt}，快带我去充电吧！`;
  if (d.note) return `${amt}。${d.note}。`;
  return `${amt}，通过${d.conn}连着这台 ${d.host}。今天也一起加油吧！`;
}

export function render(root, ctx) {
  const d = ctx.selected;
  const choice = (label, on, sel) => h("button.vn-choice", { part: "choice", state: sel ? "selected" : null, onclick: on }, label);
  let main;
  if (!ctx.devices.length) main = h("main.vn-stage", {}, emptyState(ctx));
  else if (!d) {
    const low = ctx.devices.filter((x) => pct(x) <= 20);
    main = h("main.vn-stage", {},
      h("div.vn-crowd", {}, ctx.devices.map((x, i) => h("button.vn-crowd-item", { style: { animationDelay: i * 0.3 + "s" }, onclick: () => ctx.select(x) }, deviceImage(x)))),
      dialog("星枢", low.length ? `欢迎回来！${low.map((x) => x.nick).join("、")}快没电了，要先去看看吗？` : "欢迎回来！大家电量都很充足～ 今天要照顾哪位伙伴？",
        ctx.devices.map((x) => choice(`去找${x.nick}（${x.name}）`, () => ctx.select(x)))));
  } else {
    const img = deviceImage(d);
    const actor = h("div.vn-actor", {}, img);
    ctx.imageEl = () => actor;
    const open = ctx.section !== "overview";
    main = h("main.vn-stage", { state: open ? "window-open" : null },
      h("div.vn-actor-wrap", {}, actor, h("div.vn-shadow")),
      h("div.vn-status", { part: "card" }, ctx.widgets.battery(d), ctx.widgets.info(d)),
      open ? h("section.vn-window", { part: "panel" },
        h("header.vn-window-head", {},
          h("h2", {}, ctx.sections(d).find(([k]) => k === ctx.section)?.[1] ?? ""),
          h("button.vn-close", { "aria-label": "关闭", onclick: () => ctx.go({ section: "overview", editing: null }) }, "✕")),
        ctx.body(d)) : null,
      dialog(`${d.nick}（${d.brand} ${d.name}）`, lineFor(d),
        ctx.sections(d).filter(([k]) => k !== "overview").map(([k, label]) => choice(label, () => ctx.go({ section: k, editing: null }), ctx.section === k))));
  }
  root.append(h("div.vn", { part: "app" },
    h("div.vn-bg", { part: "backdrop", "aria-hidden": "true" }),
    h("nav.vn-roster", { part: "device-list", "aria-label": "设备" },
      h("button.vn-home", { title: "全部设备", state: !d ? "selected" : null, onclick: () => ctx.select(null) }, "✦"),
      ctx.devices.map((x) => h("button.vn-avatar", { part: "device-item", state: [x === d && "selected", pct(x) <= 20 && "low-battery"], title: x.name, onclick: () => ctx.select(x) },
        ring(x), h("div.vn-avatar-img", {}, deviceImage(x)), h("span.vn-avatar-name", {}, x.nick), h("span.vn-avatar-pct", {}, pctText(x))))),
    main));
}
