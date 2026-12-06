// 布局「展台」（星枢唯一的布局，id: select）。分两级：
// - 主界面：中间展示一台设备，底部列出所有设备和电量；点设备进入它的详情页。
// - 详情页：左边展示设备，右边按分区放设置（概览、灯光、性能、按键、手柄、自定义）。
import { h } from "../dom.js";
import { pct, pctText, typeText, isLow, subtitle } from "../model.js";
import { deviceImage } from "../images.js";
import { emptyState, tabs } from "./common.js";
import { GEAR } from "../settings.js";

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
/** 右上角齿轮：进设置页（全局设置，不属于哪一台设备）。 */
const gear = (ctx) => h("button.sel-gear", { type: "button", part: "settings-button", title: "设置", "aria-label": "设置", html: GEAR, onclick: ctx.openSettings });

/** 主界面：所有设备和电量。 */
function home(root, ctx) {
  const devs = ctx.devices;
  if (!devs.length) { root.append(h("div.sel", { part: "app", "data-3d-layer": "" }, backdrop(), h("header.sel-top", { part: "header" }, logo(), gear(ctx)), emptyState(ctx))); return; }
  const d = ctx.selected ?? devs[0];
  const low = devs.filter((x) => x.online !== false && isLow(x));
  const online = devs.filter((x) => x.online !== false).length;

  root.append(h("div.sel", { part: "app", "data-3d-layer": "" },
    backdrop(),
    h("header.sel-top", { part: "header" },
      logo(),
      h("div.row", {},
        h("span.chip", { part: "chip" }, `${devs.length} 台设备 · 在线 ${online}`),
        low.length ? h("span.chip", { part: "chip", state: "low-battery" }, `${low.map((x) => x.label).join("、")} 电量低`) : null,
        gear(ctx))),
    h("main.sel-main", {}, stage(d, ctx, () => ctx.open(d))),
    roster(devs, d, ctx)));
}

// 底部设备列表：转盘式。正中间是当前展示的设备（放大，名字和电量往下让一点），左右各两台，一共 5 台都清晰显示；
// 设备多于 5 台时首尾相接成一条无限循环的带子，左右两边各再露出一台虚化的（多出来的那部分），更远的隐藏。
//
// 动画：每次切换整页都会重画，CSS 过渡接不上（元素是新的），所以用 Web Animations 从上一次的位置滑到新位置，
// 主要动 transform / opacity（交给合成器，3D 模型同时在重建也不卡）。格子复用，缩略图不会重新加载。
const SLOT = 128;            // 相邻两格的间距（px）
const SHOW = 2;              // 正中间左右各清晰显示几台
const EASE = { duration: 460, easing: "cubic-bezier(.2, .8, .2, 1)" };
// 离正中间 0、1、2 格清晰；3 格虚化；4 格以外看不见（滑进滑出时经过这里）
const SCALE = [1, 1, 1, 0.86, 0.76];
const OPACITY = [1, 1, 1, 0.42, 0];
const BLUR = [0, 0, 0, 2.5, 4];

const look = (o) => {
  const a = Math.min(Math.abs(o), 4);
  return {
    slot: { transform: `translateX(calc(-50% + ${o * SLOT}px)) scale(${SCALE[a]})`, opacity: OPACITY[a], filter: `blur(${BLUR[a]}px)` },
    box: { transform: `scale(${a === 0 ? 1.22 : 1})` },
    text: { transform: `translateY(${a === 0 ? 12 : 0}px)` },
  };
};

// 格子按「带子上的位置 v」缓存（设备多于 5 台时同一台设备可能同时出现在两头的虚化位置上）
const cache = new Map();     // v → { el, sig }
let strip = null;            // { keys, center }：上一次的设备列表和正中间的位置 v

function slotFor(v, x, d, ctx) {
  // 选中与否不算进签名（只改 data-state），切换时格子不用重建，缩略图不闪
  const state = [isLow(x) && "low-battery", x.battery?.charging && "charging", x.online === false && "offline"];
  const img = deviceImage(x);
  const sig = JSON.stringify([x.key, x.label, pctText(x), pct(x), state, img.outerHTML]);
  let hit = cache.get(v);
  if (!hit || hit.sig !== sig) {
    const el = h("button.sel-slot", { part: "device-item", title: `查看「${x.label}」的详情` },
      h("div.sel-dbox", {}, h("div.sel-diamond", {}, h("div.sel-diamond-in", {}, img))),
      h("div.sel-slot-text", {},
        h("span.sel-slot-name", {}, x.label),
        h("span.sel-slot-pct", {}, pctText(x), x.battery?.charging ? " ⚡" : ""),
        // 没有电量读数的设备（有线耳机等）写「有线连接」，不画空的电量条
        x.battery ? h("span.sel-slot-bar", {}, h("i", { style: { width: pct(x) + "%" } })) : null));
    hit = { el, sig };
    cache.set(v, hit);
  }
  hit.el.onclick = () => ctx.open(x);
  hit.el.dataset.state = [x === d && "selected", ...state].filter(Boolean).join(" ");
  return hit.el;
}

/** 把格子摆到离正中间 o 格的位置（最终状态写在内联样式上，动画放完停在这里）。 */
function setLook(el, o) {
  const L = look(o), away = Math.abs(o) > SHOW;
  (el._anims ?? []).forEach((a) => a.cancel()); // 上一次还没放完的滑动（自己记的，不用 getAnimations：WebKit 不支持 subtree）
  el._anims = [];
  Object.assign(el.style, L.slot);
  Object.assign(el.firstChild.style, L.box);
  Object.assign(el.lastChild.style, L.text);
  el.dataset.dist = String(Math.min(Math.abs(o), 4));
  el.tabIndex = away ? -1 : 0;
  el.toggleAttribute("aria-hidden", away);
}

/** 从 from 格滑到 to 格。wrap 非 0 表示这台要从一头绕到另一头：先朝 wrap 方向滑出去、淡掉，再从另一头外面滑进来。 */
function slide(el, from, to, wrap = 0) {
  if (from === to || typeof el.animate !== "function") return; // 没有 Web Animations 就直接到位
  const A = look(from), B = look(to);
  const frames = wrap ? [A.slot, { ...look(from + wrap).slot, opacity: 0, offset: 0.5 }, { ...look(to - wrap).slot, opacity: 0, offset: 0.5 }, B.slot]
    : [A.slot, B.slot];
  try {
    el._anims = [el.animate(frames, EASE), el.firstChild.animate([A.box, B.box], EASE), el.lastChild.animate([A.text, B.text], EASE)];
  } catch (e) {
    console.warn("设备列表动画失败，直接到位：", e);
  }
}

function roster(devs, d, ctx) {
  const n = devs.length, c = devs.indexOf(d);
  const keys = devs.map((x) => x.key).join("\n");
  const loop = n > SHOW * 2 + 1; // 多于 5 台：无限循环的带子
  const half = Math.floor(n / 2);
  const cyc = (k, i) => ((k - i + n + half) % n) - half; // 首尾相接时第 k 台离第 i 台几格
  // 上一次的正中间 → 这一次：设备列表没变就按最短的方向挪（左右箭头每次一格），变了就重新开始、不做动画
  let from = null, center = c, step = 0;
  if (strip?.keys === keys) {
    const p = ((strip.center % n) + n) % n;
    step = cyc(c, p);
    from = loop ? strip.center : p;
    center = loop ? strip.center + step : c;
  } else cache.clear();
  strip = { keys, center };

  if (!loop) {
    // 不多于 5 台：每台一格，正中间是当前设备，其余首尾相接排在两边，全部清晰
    return h("nav.sel-roster", { part: "device-list", "aria-label": "所有设备" }, devs.map((x, k) => {
      const el = slotFor(k, x, d, ctx);
      const now = cyc(k, c), before = from == null ? now : cyc(k, from);
      setLook(el, now);
      slide(el, before, now, Math.abs(before - now) > SHOW ? -step : 0);
      return el;
    }));
  }

  // 带子上要摆出来的位置：新旧两个窗口合起来再各多一格（滑出去、滑进来的也在里面）
  const R = SHOW + 2;
  const lo = Math.min(center, from ?? center) - R, hi = Math.max(center, from ?? center) + R;
  const vs = [];
  for (let v = lo; v <= hi; v++) vs.push(v);
  for (const v of cache.keys()) if (!vs.includes(v)) cache.delete(v);

  const slots = vs.map((v) => {
    const el = slotFor(v, devs[((v % n) + n) % n], d, ctx);
    const now = v - center, before = from == null ? now : v - from;
    setLook(el, now);
    slide(el, before, now);
    return el;
  });
  return h("nav.sel-roster", { part: "device-list", "aria-label": "所有设备" }, slots);
}

/** 详情页：一台设备的电量、设置和自定义。 */
function detail(root, ctx) {
  const d = ctx.selected;
  root.append(h("div.sel", { part: "app", "data-3d-layer": "" },
    backdrop(),
    h("header.sel-top", { part: "header" },
      h("button.btn.sel-back", { part: "button", "aria-label": "返回主界面", onclick: ctx.back }, "‹ 返回"),
      h("div.row", {}, logo(), gear(ctx))),
    h("main.sel-main.sel-detail", {},
      stage(d, ctx, null),
      h("aside.sel-panel", { part: "panel" }, tabs(ctx, d, "sel-tabs"), h("div.sel-body", {}, ctx.body(d))))));
}

export function render(root, ctx) {
  if (ctx.view === "device" && ctx.selected) detail(root, ctx);
  else home(root, ctx);
}
