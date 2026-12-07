// 布局「展台」（星枢唯一的布局，id: select）。分两级：
// - 主页：每台设备一张设备卡片（小图、名称、电量、状态），点卡片进入它的设备页。
// - 设备页：默认只有 3D 展台；点模型或模型旁的「设置 ›」，模型往左收、右侧滑出详情卡片（概览、灯光、性能……）。
import { h, toast } from "../dom.js";
import { pct, pctText, typeText, isLow, subtitle, cardStatus } from "../model.js";
import { deviceImage, deviceThumb, imageAspect } from "../images.js";
import { emptyState, tabs } from "./common.js";
import { GEAR } from "../settings.js";
import { cardGrid, detailShift, editShift } from "./geometry.js";
import { getPainter, setPaintingEnabled } from "../paint.js";

const backdrop = () => h("div.sel-bg", { part: "backdrop", "aria-hidden": "true" }, h("i.sel-dots"));
const logo = () => h("div.sel-logo", { part: "logo" }, h("b", {}, "STAR"), h("span", {}, "✦"), h("b", {}, "PIVOT"));
/** 右上角齿轮：进设置页（全局设置，不属于哪一台设备）。 */
const gear = (ctx) => h("button.sel-gear", { type: "button", part: "settings-button", title: "设置", "aria-label": "设置", html: GEAR, onclick: ctx.openSettings });

/** 元素的尺寸变了就重新算一遍（窗口缩放）。元素离开页面后观察器跟着被回收。 */
function onResize(el, fn) {
  fn();
  new ResizeObserver(fn).observe(el);
}

// ---------- 主页 ----------

/** 主页：所有设备的设备卡片。 */
function home(root, ctx) {
  const devs = ctx.devices;
  if (!devs.length) { root.append(h("div.sel", { part: "app", "data-3d-layer": "" }, backdrop(), h("header.sel-top", { part: "header" }, logo(), gear(ctx)), emptyState(ctx))); return; }
  const low = devs.filter((x) => x.online !== false && isLow(x));
  const online = devs.filter((x) => x.online !== false).length;
  const grid = h("main.home-grid", { part: "device-list", "aria-label": "所有设备" }, devs.map((d) => card(d, ctx)));

  root.append(h("div.sel", { part: "app" },
    backdrop(),
    h("header.sel-top", { part: "header" },
      logo(),
      h("div.row", {},
        h("span.chip", { part: "chip" }, `${devs.length} 台设备 · 在线 ${online}`),
        low.length ? h("span.chip", { part: "chip", state: "low-battery" }, `${low.map((x) => x.label).join("、")} 电量低`) : null,
        gear(ctx))),
    grid));

  // 列数、行数、卡片大小按网格区域的宽高算（geometry.js），图片随卡片缩放，任何情况下都不出滚动条
  onResize(grid, () => {
    const g = cardGrid({ count: devs.length, width: grid.clientWidth, height: grid.clientHeight });
    grid.style.setProperty("--cols", g.cols);
    grid.style.setProperty("--rows", g.rows);
    grid.style.setProperty("--card-w", `${Math.floor(g.cardW)}px`);
    grid.style.setProperty("--card-h", `${Math.floor(g.cardH)}px`);
  });
}

/** 一张设备卡片：小图（3D 快照或 2D 图）、名称、电量条和数值、状态行（充电 / 有线连接 / 离线 / 预计时长）。 */
function card(d, ctx) {
  const st = cardStatus(d);
  const img = deviceThumb(d);
  // 离线时数值后面不再带「· 离线」，状态行里已经写了
  const num = d.battery ? pctText({ ...d, online: true }) : null;
  return h("button.home-card", {
    type: "button", part: "device-item", title: `查看「${d.label}」`,
    state: [isLow(d) && "low-battery", d.battery?.charging && "charging", d.online === false && "offline"],
    style: { "--ar": imageAspect(d) },
    onclick: () => ctx.open(d, img),
  },
  h("div.hc-img", {}, img),
  h("div.hc-text", {},
    h("span.hc-name", {}, d.label),
    // 没有电量读数的设备（有线耳机等）不画空的电量条，状态行写「有线连接」
    d.battery ? h("div.hc-batt", {},
      h("span.hc-bar", {}, h("i", { style: { width: pct(d) + "%" } })),
      h("b.hc-pct", {}, num, d.battery.charging ? h("span.bolt", {}, "⚡") : null)) : null,
    h("span.hc-status", { state: st.state }, st.text)));
}

// ---------- 设备页 ----------

/** 设备展示区：名字、设备图、底座、电量卡和「设置 ›」把手。点设备图（拖动旋转后松手不算）或把手展开 / 收起详情卡片。 */
function hero(d, ctx, toggle) {
  // 3D 图可以拖动旋转，拖完松手浏览器也会算一次点击：移动超过几像素就当成拖动。
  // 没有记下按下位置的点击也不算（在键帽上涂色时，按下被涂色抢走了）。
  let down = null;
  const figure = h("div.sel-figure", { role: "button", tabindex: "0", title: "点一下展开或收起设置", "aria-controls": "sel-panel",
    onpointerdown: (e) => { down = [e.clientX, e.clientY]; },
    // 在 3D 键盘上涂色时（灯光页的单键编辑器开着），点空了键帽也不收起卡片
    onclick: (e) => { const tap = down && Math.hypot(e.clientX - down[0], e.clientY - down[1]) < 5; down = null; if (tap && !getPainter()) toggle(); },
    onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); toggle(); } } }, deviceImage(d, { hero: true }));
  ctx.imageEl = () => figure;
  return h("div.sel-hero", {},
    h("div.sel-name", {}, h("span.tag", { part: "tag" }, typeText[d.type]), ctx.widgets.nameTitle(d, ctx, "h1"), h("p", {}, subtitle(d))),
    // 设备图、底座、把手放在一层里：展开详情卡片时这一层整体往左挪、需要时缩小（CSS translate / scale），
    // 3D 模型读这一层的计算样式跟着走（data-3d-follow，见 device3d.js）
    h("div.sel-shift", { "data-3d-follow": "" },
      h("div.sel-pedestal", { "aria-hidden": "true" }, h("i"), h("i"), h("i")),
      figure,
      h("button.sel-handle", { type: "button", part: "details-handle", "aria-controls": "sel-panel", onclick: () => toggle(true) }, "设置 ›")),
    h("div.sel-hp", { part: "card" }, h("span", {}, "BATTERY"), ctx.widgets.battery(d)));
}

/** 展台：左右箭头在设备之间切换，中间是设备展示区。 */
function stage(d, ctx, toggle) {
  const devs = ctx.devices, i = devs.indexOf(d);
  const pick = (k) => ctx.select(devs[(k + devs.length) % devs.length]);
  const many = devs.length > 1;
  return h("section.sel-stage", { part: "select-stage" },
    many ? h("button.sel-arrow", { "aria-label": "上一个", onclick: () => pick(i - 1) }, "‹") : h("span"),
    hero(d, ctx, toggle),
    many ? h("button.sel-arrow", { "aria-label": "下一个", onclick: () => pick(i + 1) }, "›") : h("span"));
}

// 和 layout-select.css 一致：页面左右边距、箭头宽度、详情卡片和模型之间的空隙
const PAD_X = 28, ARROW_W = 50, PANEL_GAP = 20;

/** 设备页：默认只有 3D 展台，详情卡片收在右边，点模型或把手滑出来。 */
function detail(root, ctx) {
  const d = ctx.selected;
  const close = h("button.sel-close", { type: "button", part: "close", title: "收起（Esc）", "aria-label": "收起设置", onclick: () => toggle(false) }, "›");
  const panel = h("aside.sel-panel", { part: "panel", id: "sel-panel", "aria-label": "设置" },
    h("div.sel-head", {}, tabs(ctx, d, "sel-tabs"), close), h("div.sel-body", {}, ctx.body(d)));
  const main = h("main.sel-main.sel-detail", {});
  // 展开 / 收起只改这一页的属性（CSS 过渡负责动画），不重画页面；状态记在 main.js 里，重画后保持
  const toggle = (want = main.dataset.panel !== "open") => {
    if (main.dataset.mode === "edit") return; // 编辑灯光时点模型是涂色，不开关详情卡片
    if (!want && ctx.editing) {
      // 有没保存的编辑时不收起，免得改到一半的东西看不见了
      panel.classList.remove("shake"); void panel.offsetWidth; panel.classList.add("shake");
      toast("先保存或取消正在编辑的设置");
      return;
    }
    main.dataset.panel = want ? "open" : "closed";
    panel.inert = !want;
    setPaintingEnabled(want);
    ctx.setPanel(want);
  };
  main.dataset.panel = ctx.panelOpen ? "open" : "closed";
  panel.inert = !ctx.panelOpen;
  setPaintingEnabled(ctx.panelOpen);
  ctx.registerPanel(toggle);
  main.append(stage(d, ctx, toggle), panel);

  root.append(h("div.sel", { part: "app", "data-3d-layer": "" },
    backdrop(),
    h("header.sel-top", { part: "header" },
      h("button.btn.sel-back", { part: "button", "aria-label": "返回主页", onclick: ctx.back }, "‹ 返回"),
      h("div.row", {}, logo(), gear(ctx))),
    main));

  // 展开时模型往左收多少、缩多少（geometry.js），写成 CSS 变量给 translate / scale 用
  const fig = main.querySelector(".sel-figure");
  const shift = main.querySelector(".sel-shift"), pedestal = main.querySelector(".sel-pedestal");
  const layout = () => {
    const s = detailShift({ pageW: main.clientWidth, padX: PAD_X, arrowW: ARROW_W, panelW: panel.offsetWidth, gap: PANEL_GAP, figureW: fig.offsetWidth });
    main.style.setProperty("--shift-x", `${s.dx.toFixed(1)}px`);
    main.style.setProperty("--shift-k", s.k.toFixed(3));
    main.style.setProperty("--arrow-x", `${s.arrowDx}px`);
    // 灯光编辑：模型连同底座收到页头和编辑区之间（按布局位置算，不受当前的 translate / scale 影响）
    const editor = main.querySelector(".light-editor");
    if (editor) {
      const box = [fig, pedestal].map((el) => ({ top: pageTop(el), bottom: pageTop(el) + el.offsetHeight }));
      const e = editShift({
        shiftTop: pageTop(shift), shiftH: shift.offsetHeight,
        boxTop: Math.min(...box.map((b) => b.top)), boxH: Math.max(...box.map((b) => b.bottom)) - Math.min(...box.map((b) => b.top)),
        top: pageTop(main) + 8, bottom: pageTop(editor) - 10,
      });
      main.style.setProperty("--edit-y", `${e.dy.toFixed(1)}px`);
      main.style.setProperty("--edit-k", e.k.toFixed(3));
    }
  };
  onResize(main, layout);

  // 灯光编辑：编辑区从下面滑上来，模型往上收小（同一条缓动曲线）；收起时反过来
  const mountEditor = () => {
    main.querySelector(".light-editor")?.remove();
    const ed = ctx.mountLightEditor(d);
    main.append(ed);
    layout();
    panel.inert = true;
    setPaintingEnabled(true);
    return ed;
  };
  ctx.registerLightEdit({
    enter: () => { const ed = mountEditor(); void ed.offsetWidth; main.dataset.mode = "edit"; },
    exit: () => {
      main.dataset.mode = "";
      panel.inert = main.dataset.panel !== "open";
      setPaintingEnabled(main.dataset.panel === "open");
    },
  });
  // 页面因为别的原因重画时正在编辑：直接摆成编辑的样子（不播动画）
  if (ctx.lightEdit?.key === d.key) { mountEditor(); main.dataset.mode = "edit"; }
}

/** 元素在页面里的上沿位置（按布局算，不受 transform 影响）。 */
function pageTop(el) {
  let y = 0;
  for (let e = el; e; e = e.offsetParent) y += e.offsetTop;
  return y;
}

export function render(root, ctx) {
  if (ctx.view === "device" && ctx.selected) detail(root, ctx);
  else { setPaintingEnabled(true); home(root, ctx); }
}
