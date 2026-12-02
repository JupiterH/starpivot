// 布局「消息框」：左边设备缩略图，中间展示设备，底部消息框报告状态，
// 消息框里的选项打开右侧设置窗口。
import { h } from "../dom.js";
import { pct, pctText, isLow, etaText } from "../model.js";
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

/** 拼句子：英文/数字和中文相邻的地方自动加一个空格（「M650 B 电量低」「通过 LIGHTSPEED 接收器」）。 */
function mix(...parts) {
  return parts.filter(Boolean).reduce((out, p) => {
    const a = out.at(-1) ?? "", b = p[0] ?? "";
    const latin = /[A-Za-z0-9%≈]/, cjk = /[\u4e00-\u9fff]/;
    return out + ((latin.test(a) && cjk.test(b)) || (cjk.test(a) && latin.test(b)) ? " " : "") + p;
  }, "");
}

/** 消息框里的状态说明：平实地说电量、连接和剩余时间。 */
function lineFor(d) {
  const b = d.battery;
  const amt = b?.pct != null ? `电量 ${b.approx ? "≈" : ""}${b.pct}%` : `电量档位：${pctText(d)}`;
  const conn = mix("通过", d.conn, "连接这台", d.host);
  if (d.online === false) return mix(d.label, "现在离线（睡眠或已关机），显示的是上次的读数：", amt, "。");
  if (!b) return mix(conn, "，读不到电量。");
  const eta = etaText(d);
  if (b.charging) return mix("正在充电，", amt, eta ? `，${eta}` : "", "。");
  if (isLow(d)) return mix(amt, "，电量低，建议尽快充电。");
  if (d.note) return mix(amt, "。", d.note, "。");
  return mix(amt, "，", conn, eta ? `。${eta}` : "", "。");
}

export function render(root, ctx) {
  const d = ctx.selected;
  const choice = (label, on, sel) => h("button.vn-choice", { part: "choice", state: sel ? "selected" : null, onclick: on }, label);
  let main;
  if (!ctx.devices.length) main = h("main.vn-stage", {}, emptyState(ctx));
  else if (!d) {
    const low = ctx.devices.filter((x) => x.online !== false && isLow(x));
    main = h("main.vn-stage", {},
      h("div.vn-crowd", {}, ctx.devices.map((x, i) => h("button.vn-crowd-item", { style: { animationDelay: i * 0.3 + "s" }, onclick: () => ctx.select(x) }, deviceImage(x)))),
      dialog("星枢", low.length ? mix(low.map((x) => x.label).join("、"), "电量低，建议尽快充电。选一台设备查看详情。") : `${ctx.devices.filter((x) => x.online !== false).length} 台在线设备电量都正常。选一台设备查看详情。`,
        ctx.devices.map((x) => choice(x.label === x.name ? x.label : `${x.label}（${x.name}）`, () => ctx.select(x)))));
  } else {
    const img = deviceImage(d, { hero: true });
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
      dialog(d.label === d.name ? `${d.brand} ${d.name}`.trim() : `${d.label}（${d.name}）`, lineFor(d),
        ctx.sections(d).filter(([k]) => k !== "overview").map(([k, label]) => choice(label, () => ctx.go({ section: k, editing: null }), ctx.section === k))));
  }
  root.append(h("div.vn", { part: "app" },
    h("div.vn-bg", { part: "backdrop", "aria-hidden": "true" }),
    h("nav.vn-roster", { part: "device-list", "aria-label": "设备" },
      h("button.vn-home", { title: "全部设备", state: !d ? "selected" : null, onclick: () => ctx.select(null) }, "✦"),
      ctx.devices.map((x) => h("button.vn-avatar", { part: "device-item", state: [x === d && "selected", pct(x) <= 20 && "low-battery"], title: x.name, onclick: () => ctx.select(x) },
        ring(x), h("div.vn-avatar-img", {}, deviceImage(x)), h("span.vn-avatar-name", {}, x.label), h("span.vn-avatar-pct", {}, pctText(x))))),
    main));
}
