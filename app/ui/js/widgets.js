// 界面控件。结构和交互在这里，外观由布局 CSS + 主题决定。
import { h, put, toast } from "./dom.js";
import { pct, pctText, typeText, isLow, ageText, etaText, etaPendingText } from "./model.js";
import { NJ98 } from "./keyboards/nj98.js";
import { hasCustomImage, hasCustomModel } from "./images.js";

const KEYBOARD_LAYOUTS = { nj98: NJ98 };

// ---------- 基础 ----------
export function seg(options, value, onChange, part = "segmented") {
  const box = h("div.seg", { part, role: "radiogroup" });
  const draw = () => put(box, options.map(([v, label]) =>
    h("button", { part: "option", role: "radio", "aria-checked": v === value, state: v === value ? "selected" : null,
      onclick: () => { if (v === value) return; value = v; draw(); onChange(v); } }, label)));
  draw();
  return box;
}

/** onInput 拖动时调用，onCommit 松手时调用（用来真正写设备）。 */
export function slider(label, { min, max, step, value, fmt = (v) => v, onInput = () => {}, onCommit = () => {} }) {
  const out = h("span.slider-val", {}, fmt(value));
  const input = h("input", { type: "range", min, max, step, value,
    oninput: (e) => { out.textContent = fmt(+e.target.value); onInput(+e.target.value); },
    onchange: (e) => onCommit(+e.target.value) });
  return h("label.slider", { part: "slider" }, h("span.slider-label", {}, label), input, out);
}

export function battery(d) {
  if (!d.battery) return h("div.battery", { part: "battery", state: "no-battery" }, h("div.battery-num", {}, pctText(d)));
  const p = pct(d);
  const level = isLow(d) ? (p <= 10 ? "critical" : "low") : "ok";
  const age = ageText(d);
  const sub = [d.online === false ? "离线，显示上次的读数" : d.battery.charging ? "充电中" : d.battery.full ? "已充满" : "使用电池",
    age ? `读到于 ${age}` : null,
    d.battery.approx ? "按电压估算" : null,
    d.battery.mv ? `${(d.battery.mv / 1000).toFixed(2)} V` : null];
  return h("div.battery", { part: "battery", state: [level !== "ok" && "low-battery", level === "critical" && "critical", d.battery.charging && "charging"], "data-level": level },
    h("div.battery-num", {}, pctText(d), d.battery.charging ? h("span.bolt", {}, "⚡") : null),
    h("div.battery-bar", {}, h("div.battery-fill", { style: { width: p + "%" } })),
    h("div.battery-sub", {}, sub.filter(Boolean).join(" · ")),
    etaText(d) ? h("div.battery-eta", { part: "eta" }, etaText(d))
      : etaPendingText(d) ? h("div.battery-eta", { part: "eta", state: "pending", title: etaPendingText(d).join("") },
        etaPendingText(d)[0], h("span.eta-more", {}, etaPendingText(d)[1])) : null);
}

// ---------- 设备图片 ----------
const IMAGE_TYPES = "image/png,image/jpeg,image/gif,image/webp";

/** 改名：点「改名」后原地换成输入框，回车或「保存」生效，Esc 或「取消」放弃。 */
export function nameControls(d, ctx) {
  const box = h("div.row", { part: "name-controls" });
  const view = () => put(box,
    h("button.btn.small", { part: "button", onclick: edit }, "改名"),
    d.label !== d.name ? h("button.btn.small", { part: "button", onclick: () => ctx.renameDevice(d, null) }, "恢复设备名") : null);
  const edit = () => {
    const input = h("input.text", { value: d.label, maxlength: "40", placeholder: d.name, "aria-label": "设备名称",
      onkeydown: (e) => {
        if (e.key === "Enter") ctx.renameDevice(d, input.value);
        if (e.key === "Escape") { e.stopPropagation(); view(); }
      } });
    put(box, input,
      h("button.btn.small.primary", { part: "button", onclick: () => ctx.renameDevice(d, input.value) }, "保存"),
      h("button.btn.small", { part: "button", onclick: view }, "取消"));
    input.focus(); input.select();
  };
  view();
  return box;
}

const PENCIL = `<svg viewBox="0 0 24 24" width="1em" height="1em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>`;

/**
 * 设备大标题：鼠标移上去时名字旁边出现铅笔按钮，点它就地改名（「自定义」分区里的改名是同一件事）。
 * 回车或点别处保存，Esc 放弃；清空后保存表示恢复设备自己的名字。
 */
export function nameTitle(d, ctx, tag = "h1") {
  const el = h(`${tag}.name-title`, { part: "device-name" });
  // 铅笔和名字的最后一个词（中文是最后一个字）绑在一起不折行，名字折行时铅笔不会单独掉到下一行留出空白
  const view = () => {
    const label = d.label;
    const cut = /\s/.test(label.trim()) ? label.search(/\S+\s*$/) : Math.max(0, label.length - 1);
    put(el, h("span.name-text", {}, label.slice(0, cut),
      h("span.name-tail", {}, label.slice(cut),
        h("button.name-edit", { type: "button", part: "rename", title: "改名", "aria-label": `给「${label}」改名`, html: PENCIL,
          onclick: (e) => { e.stopPropagation(); edit(); } }))));
  };
  const edit = () => {
    // 输入框至少和原来的名字一样宽（标题所在的容器可能是按内容收缩的，100% 宽会被压窄）
    const textW = el.querySelector(".name-text")?.getBoundingClientRect().width ?? 0;
    let done = false;
    const finish = (save) => {
      if (done) return;
      done = true;
      const v = input.value.trim();
      if (save && v !== d.label) ctx.renameDevice(d, v); else view();
    };
    const input = h("input.name-input", { value: d.label, maxlength: "40", placeholder: d.name, "aria-label": "设备名称", spellcheck: "false",
      onkeydown: (e) => {
        if (e.key === "Enter") { e.preventDefault(); finish(true); }
        if (e.key === "Escape") { e.stopPropagation(); finish(false); }
      },
      onclick: (e) => e.stopPropagation(),
      onblur: () => finish(true) });
    const room = el.parentElement?.clientWidth ?? Infinity;  // 最宽不超过标题所在的区域，名字更长就在框里横向滚动
    if (textW) input.style.minWidth = `${Math.min(Math.ceil(textW) + 8, room)}px`;
    put(el, input);
    input.focus();
    input.select();
  };
  view();
  return el;
}

/** 「换设备图片」和「恢复默认图片」按钮。 */
export function imageControls(d, ctx) {
  const input = h("input", { type: "file", accept: IMAGE_TYPES, hidden: true,
    onchange: (e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) ctx.pickImage(d, f); } });
  return h("div.row", { part: "image-controls" }, input,
    h("button.btn.small", { part: "button", onclick: () => input.click() }, hasCustomImage(d) ? "换一张图片" : "给它换张图片"),
    hasCustomImage(d) ? h("button.btn.small", { part: "button", onclick: () => ctx.clearImage(d) }, "恢复默认图片") : null);
}

/** 「选 3D 模型」和「恢复内置模型」按钮（.glb，按设备保存）。 */
export function modelControls(d, ctx) {
  const input = h("input", { type: "file", accept: ".glb,model/gltf-binary", hidden: true,
    onchange: (e) => { const f = e.target.files?.[0]; e.target.value = ""; if (f) ctx.pickModel(d, f); } });
  return h("div.row", { part: "model-controls" }, input,
    h("button.btn.small", { part: "button", onclick: () => input.click() }, hasCustomModel(d) ? "换一个 3D 模型" : "选 3D 模型（.glb）"),
    hasCustomModel(d) ? h("button.btn.small", { part: "button", onclick: () => ctx.clearModel(d) }, "恢复内置模型") : null);
}

// ---------- 电量曲线 ----------
const PAST_H = 24, FUTURE_H = 12;

/** 过去 24 小时的电量曲线，右边 12 小时是按剩余时间画的虚线预测。数据异步加载。 */
export function historyChart(d, ctx) {
  const box = h("div.history", { part: "history" }, h("p.muted", {}, "正在读取电量历史…"));
  if (!d.battery) { box.replaceChildren(); return box; }
  ctx.loadHistory(d).then((pts) => drawHistory(box, d, pts)).catch(() => box.replaceChildren());
  return box;
}

function drawHistory(box, d, pts) {
  const now = Date.now() / 1000;
  const t0 = now - PAST_H * 3600, t1 = now + FUTURE_H * 3600;
  const W = 360, Hh = 90;
  const x = (t) => ((t - t0) / (t1 - t0)) * W;
  const y = (p) => Hh - (p / 100) * Hh;
  pts = pts.filter((p) => p.t >= t0);
  if (pts.length < 2) {
    put(box, h("p.muted", {}, "电量数据还不够，用一阵子后这里会出现最近 24 小时的曲线。"));
    return;
  }
  // 按「新的一段」或「充电状态变化」切开，充电段用强调色
  const runs = [];
  for (const p of pts) {
    const last = runs.at(-1);
    if (!last || p.start || last.chg !== p.chg) {
      const run = { chg: p.chg, pts: [] };
      // 充放电切换处接上前一个点，曲线不断开；真正的空白（start）不接
      if (last && !p.start) run.pts.push(last.pts.at(-1));
      runs.push(run);
    }
    runs.at(-1).pts.push(p);
  }
  const ns = "http://www.w3.org/2000/svg";
  const el = (tag, attrs) => { const e = document.createElementNS(ns, tag); for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v); return e; };
  const svg = el("svg", { viewBox: `0 0 ${W} ${Hh}`, preserveAspectRatio: "none", class: "history-svg", role: "img", "aria-label": "最近 24 小时电量曲线" });
  for (const g of [0, 50, 100]) svg.append(el("line", { x1: 0, x2: W, y1: y(g), y2: y(g), class: "history-grid" }));
  svg.append(el("line", { x1: x(now), x2: x(now), y1: 0, y2: Hh, class: "history-now" }));
  for (const r of runs) {
    svg.append(el("polyline", { points: r.pts.map((p) => `${x(p.t).toFixed(1)},${y(p.pct).toFixed(1)}`).join(" "), class: r.chg ? "history-line charging" : "history-line" }));
  }
  // 预测：从最后一个点按估算速度延伸，最多画到 12 小时后（放电到 0、充电到 100）
  const lastP = pts.at(-1);
  if (d.eta && d.online !== false && lastP) {
    const target = d.eta.charging ? 100 : 0;
    const tEnd = lastP.t + d.eta.minutes * 60;
    const tClip = Math.min(tEnd, t1);
    const pClip = lastP.pct + (target - lastP.pct) * ((tClip - lastP.t) / Math.max(1, tEnd - lastP.t));
    svg.append(el("polyline", { points: `${x(lastP.t)},${y(lastP.pct)} ${x(tClip)},${y(pClip)}`, class: "history-line forecast" }));
  }
  put(box,
    h("div.history-head", {}, h("span.field-label", {}, "最近 24 小时"), h("span.muted", {}, d.eta ? "虚线是预测" : "")),
    svg,
    h("div.history-axis", {}, h("span", {}, "24 小时前"), h("span", {}, "现在"), h("span", {}, "12 小时后")));
}

/** 电平表样式的电量格。 */
export function meter(d, n = 12) {
  const p = pct(d), lit = Math.round((p / 100) * n);
  return h("div.meter", { part: "meter", state: isLow(d) ? "low-battery" : null },
    Array.from({ length: n }, (_, k) => h("i", { state: k < lit ? "on" : null })));
}

export function info(d) {
  const rows = [["类型", typeText[d.type]], ["品牌", d.brand], ["连接", d.conn],
    d.rate ? ["回报率", d.rate.current + " Hz"] : null, d.dpi ? ["DPI", d.dpi.current] : null,
    d.source ? ["读数来源", d.source, "wide"] : null];
  // 空值（例如共用 ID 的设备没有品牌）不显示；读数来源常常很长，单独占一整行、可以折行
  return h("dl.info", { part: "info" }, rows.filter((r) => r && r[1] !== "" && r[1] != null)
    .map(([k, v, wide]) => h(wide ? "div.wide" : "div", {}, h("dt", {}, k), h("dd", {}, v))));
}

// ---------- 灯光 ----------
const EFFECT_NAMES = { off: "关闭", static: "常亮", breathe: "呼吸", cycle: "彩虹循环", custom: "自定义按键" };

/** 色块：点色块直接选定；自选颜色拖动时只调 onPreview，关掉取色器（选定）才调 onPick，免得拖一下写一次设备。 */
function swatches(colors, value, onPick, onPreview = onPick) {
  const box = h("div.swatches", { part: "swatches" });
  const draw = () => put(box,
    colors.map((c) => h("button.swatch", { style: { background: c }, title: c, "aria-pressed": c === value, state: c === value ? "selected" : null,
      onclick: () => { value = c; draw(); onPick(c); } })),
    h("input.color-input", { type: "color", value, title: "自选颜色",
      oninput: (e) => { value = e.target.value; onPreview(value); },
      onchange: (e) => { value = e.target.value; onPick(value); } }));
  draw();
  return box;
}

export function lighting(d, ctx) {
  const L = d.lighting;
  if (!L) return h("p.muted", {}, "这个设备没有可调的灯。");
  if (L.kind === "pad") {
    return h("div.stack", { part: "lighting" },
      h("div.field", {}, h("span.field-label", {}, "玩家指示灯"),
        h("div.player-leds", {}, L.players.map((on, i) => h("button.player-led", { "aria-pressed": on, state: on ? "selected" : null,
          onclick: (e) => { L.players[i] = !L.players[i]; e.currentTarget.setAttribute("aria-pressed", L.players[i]); e.currentTarget.dataset.state = L.players[i] ? "selected" : ""; ctx.onLight(d); } }, `P${i + 1}`)))),
      slider("Home 键亮度", { min: 0, max: 100, step: 5, value: L.home, fmt: (v) => `${v}%`, onInput: (v) => (L.home = v), onCommit: () => ctx.onLight(d) }));
  }
  const box = h("div.stack", { part: "lighting" });
  const draw = () => put(box,
    d.note ? h("p.notice", { part: "notice" }, d.note) : null,
    h("div.field", {}, h("span.field-label", {}, "灯效"), seg(L.effects.map((e) => [e, EFFECT_NAMES[e]]), L.effect, (v) => { L.effect = v; draw(); ctx.onLight(d); })),
    L.effect === "custom" ? keyPainter(L, ctx) : null,
    ["static", "breathe"].includes(L.effect)
      ? h("div.field", {}, h("span.field-label", {}, "颜色"), swatches([...ctx.palette, "#ffffff"], L.color,
        (c) => { L.color = c; ctx.onLight(d); },
        (c) => { L.color = c; ctx.previewLight?.(d); }))
      : null,
    ["breathe", "cycle"].includes(L.effect)
      ? slider("周期", { min: 1000, max: 20000, step: 500, value: L.period, fmt: (v) => `${(v / 1000).toFixed(1)} 秒`, onInput: (v) => (L.period = v), onCommit: () => ctx.onLight(d) })
      : null,
    ["static", "breathe", "cycle"].includes(L.effect)
      ? slider("亮度", { min: 5, max: 100, step: 5, value: L.bright, fmt: (v) => `${v}%`, onInput: (v) => (L.bright = v), onCommit: () => ctx.onLight(d) })
      : null,
    // 键盘里的自定义灯色有自己的亮度档（0–4）
    L.effect === "custom" && L.live
      ? slider("亮度", { min: 0, max: 4, step: 1, value: L.customBright, fmt: (v) => `${v} 档`, onInput: (v) => (L.customBright = v), onCommit: () => ctx.onLight(d) })
      : null);
  draw();
  return box;
}

/** 单键改色：按布局数据把键盘画出来，点击或按住拖动涂色。 */
export function keyPainter(L, ctx) {
  const layout = KEYBOARD_LAYOUTS[L.layout];
  if (!layout) return h("p.muted", {}, "没有这把键盘的键位数据。");
  let brush = L.color, erase = false, painting = false;
  // 一笔（按下到松手）改到的键，松手时一起交给 ctx.onKeys：拖动时不写键盘
  let stroke = null;
  const pic = () => L.pictures[L.slot];
  const keys = layout.map(([name, code, x, y, w, hh, knob]) => ({ name, code, x, y: Math.abs(y), w, h: hh, knob }));
  const W = Math.max(...keys.map((k) => k.x + k.w)), H = Math.max(...keys.map((k) => k.y + k.h));
  const label = (n) => ({ "(space)": "", BackSpace: "⌫", "Caps Lock": "Caps", Calculator: "Calc", r_Shift: "Shift", r_Alt: "Alt", r_Ctrl: "Ctrl", num_Enter: "↵" })[n]
    ?? n.replace(/^num_/, "").replace("Page\nUp", "PgUp").replace("Page\nDown", "PgDn").replace("Num\nLock", "Num");
  const lum = (c) => { const n = parseInt(c.slice(1), 16); return ((n >> 16) * 299 + ((n >> 8) & 255) * 587 + (n & 255) * 114) / 1000; };
  const style = (el, k) => {
    const c = pic()[k.code];
    el.style.background = c ?? "";
    el.style.color = c ? (lum(c) < 140 ? "#fff" : "#222") : "";
    el.dataset.state = c ? "lit" : "";
  };
  // 改了哪些键告诉 ctx.onKeys（真键盘会写进去；演示设备只更新发光效果）
  const notify = (changes) => (ctx.onKeys ? ctx.onKeys(changes) : ctx.onLight(null));
  const paint = (el, k) => {
    if (erase) delete pic()[k.code]; else pic()[k.code] = brush;
    style(el, k);
    if (stroke) stroke[k.code] = erase ? null : brush; else notify({ [k.code]: erase ? null : brush });
  };
  // 键位数据把旋钮拆成左转、按下、右转三个细长区域；合起来画成一个圆形旋钮（不能涂色）
  const knobs = keys.filter((k) => k.knob);
  let knob = null;
  if (knobs.length) {
    // 三个区域纵向一直延伸到数字行，按它们的范围画会压住数字行的键；实物旋钮和最上面一行（F 键）齐平：
    // 横向取三个区域的中点，纵向对齐最上面一行，直径取那一行键高的 1.3 倍
    const x0 = Math.min(...knobs.map((k) => k.x)), x1 = Math.max(...knobs.map((k) => k.x + k.w));
    const top = keys.filter((k) => !k.knob && k.y === Math.min(...keys.filter((q) => !q.knob).map((q) => q.y)));
    const rowH = top.length ? top[0].h : 30, rowY = top.length ? top[0].y : 0;
    const size = rowH * 1.3, cx = (x0 + x1) / 2, cy = rowY + rowH / 2;
    // 宽按 W、高按 H 折算百分比，键盘框的宽高比是 W:H，所以实际是正圆
    knob = h("div.kb-knob", { part: "knob", title: "旋钮：左转音量减、按下静音、右转音量加",
      style: { left: ((cx - size / 2) / W) * 100 + "%", top: ((cy - size / 2) / H) * 100 + "%", width: (size / W) * 100 + "%", height: (size / H) * 100 + "%" } });
  }
  const board = h("div.kb", { part: "keyboard", style: { aspectRatio: `${W} / ${H}` } },
    knob,
    keys.filter((k) => !k.knob).map((k) => {
      const el = h("button.kb-key", { part: "key", title: k.name,
        style: { left: (k.x / W) * 100 + "%", top: (k.y / H) * 100 + "%", width: (k.w / W) * 100 + "%", height: (k.h / H) * 100 + "%" },
        onpointerdown: (e) => {
          e.preventDefault(); painting = true; stroke = {}; paint(el, k);
          // 只在这次按下期间监听松开，松开后自动移除，重画页面不会累积监听器
          window.addEventListener("pointerup", () => {
            painting = false;
            const done = stroke; stroke = null;
            if (done && Object.keys(done).length) notify(done);
          }, { once: true });
        },
        onpointerenter: () => { if (painting) paint(el, k); },
      }, label(k.name));
      el._k = k; style(el, k);
      return el;
    }));
  const restyle = () => board.querySelectorAll(".kb-key").forEach((el) => style(el, el._k));
  const fill = (codes) => {
    for (const c of codes) erase ? delete pic()[c] : (pic()[c] = brush);
    restyle();
    notify(Object.fromEntries(codes.map((c) => [c, erase ? null : brush])));
  };
  const byName = (re) => keys.filter((k) => !k.knob && re.test(k.name)).map((k) => k.code);
  const tools = h("div.kb-tools");
  const drawTools = () => put(tools,
    h("div.row", {},
      swatches([...ctx.palette, "#ffffff"], brush, (c) => { brush = c; erase = false; drawTools(); }, (c) => { brush = c; erase = false; }),
      h("button.btn", { part: "button", state: erase ? "selected" : null, onclick: () => { erase = !erase; drawTools(); } }, "橡皮")),
    h("div.kb-quick", {}, h("span.muted", {}, "快速选择"),
      [["WASD", /^[WASD]$/], ["F 区", /^F\d+$/], ["数字行", /^\d$/], ["小键盘", /^num_/], ["方向键", /^[←↑↓→]$/]].map(([t, re]) =>
        h("button.btn.small", { part: "button", onclick: () => fill(byName(re)) }, t)),
      h("button.btn.small", { part: "button", onclick: () => fill(keys.filter((k) => !k.knob).map((k) => k.code)) }, "全部"),
      h("button.btn.small", { part: "button", onclick: () => {
        const codes = keys.filter((k) => !k.knob).map((k) => k.code);
        L.pictures[L.slot] = {}; restyle(); notify(Object.fromEntries(codes.map((c) => [c, null])));
      } }, "清空"),
      L.live && ctx.restoreKeys ? h("button.btn.small", { part: "button", title: "恢复成星枢第一次改动这一套之前的颜色", onclick: () => ctx.restoreKeys() }, "恢复原来的颜色") : null));
  drawTools();
  const slots = L.slots ?? 5;
  const loading = L.live && !L.loaded?.has(L.slot);
  if (loading) ctx.loadKeys?.();
  return h("div.stack.kb-editor", {},
    h("div.field", {}, h("span.field-label", {}, `方案（键盘里能存 ${slots} 套）`),
      seg(Array.from({ length: slots }, (_, i) => [i, `方案 ${i + 1}`]), L.slot, (v) => { L.slot = v; restyle(); ctx.onLight(null); })),
    loading ? h("p.muted", {}, "正在从键盘读取这一套的颜色…") : null,
    board, tools,
    h("p.muted", {}, L.live
      ? `点按键涂色，按住拖动可以连续涂，改动会直接存进键盘。第一次改某一套之前，星枢会先备份它原来的颜色，可以用「恢复原来的颜色」还原。`
      : `点按键涂色，按住拖动可以连续涂。共 ${keys.filter((k) => !k.knob).length} 个键，右上角是旋钮。`));
}

// ---------- 性能 ----------
export function performance(d, ctx) {
  const box = h("div.stack", { part: "performance" });
  if (d.dpi) {
    const D = d.dpi;
    const presets = (D.list ?? [400, 800, 1200, 1600, 3200, 6400].filter((v) => v >= D.min && v <= D.max));
    const field = h("div.field");
    // 改了 DPI 就整块重画：数字、滑块位置、预设按钮的选中状态一起跟着变
    //（原来只改了数字，演示模式和设备还没回读时，按钮和滑块停在旧值上）
    const draw = () => {
      const val = h("b.big-num", {}, D.current);
      put(field,
        h("div.row.spread", {}, h("span.field-label", {}, "DPI"), val),
        D.list
          ? seg(D.list.map((v) => [v, String(v)]), D.current, commit)
          : [slider("拖动调节", { min: D.min, max: Math.min(D.max, 12800), step: D.step ?? 50, value: D.current, onInput: (v) => (val.textContent = v), onCommit: commit }),
             h("div.row.wrap", {}, presets.map((p) => h("button.btn.small", { part: "button", state: p === D.current ? "selected" : null, onclick: () => commit(p) }, p)))]);
    };
    const commit = (v) => { D.current = v; ctx.setDpi(d, v); draw(); };
    draw();
    box.append(field);
  }
  // 回报率只在能改时给选项（罗技鼠标在板载配置模式下由鼠标里存的配置决定，写了会被拒绝）；当前值在「概览」里
  if (d.rate?.writable) {
    box.append(h("div.field", {}, h("span.field-label", {}, "回报率"),
      seg(d.rate.choices.map((v) => [v, v + " Hz"]), d.rate.current, (v) => { d.rate.current = v; ctx.setRate(d, v); })));
  }
  if (!d.dpi && !d.rate?.writable) box.append(h("p.muted", {}, "这个设备不支持调 DPI 和回报率。"));
  return box;
}

// ---------- 手柄 ----------
export function pad(d, ctx) {
  const R = d.rumble, S = d.sticks;
  const test = () => {
    const el = ctx.imageEl?.();
    el?.classList.remove("shake"); void el?.offsetWidth; el?.classList.add("shake");
    toast("震动测试中～");
  };
  const stick = (label) => {
    const dot = h("div.stick-dot");
    const dz = h("div.stick-dz", { style: { width: S.deadzone * 2 + "%", height: S.deadzone * 2 + "%" } });
    const area = h("div.stick-area", {
      onpointermove: (e) => {
        const r = e.currentTarget.getBoundingClientRect();
        let x = ((e.clientX - r.left) / r.width) * 2 - 1, y = ((e.clientY - r.top) / r.height) * 2 - 1;
        const m = Math.hypot(x, y); if (m > 1) { x /= m; y /= m; }
        dot.style.left = `${50 + x * 42}%`; dot.style.top = `${50 + y * 42}%`;
        dot.dataset.state = Math.hypot(x, y) * 100 < S.deadzone ? "deadzone" : "";
      },
      onpointerleave: () => { dot.style.left = dot.style.top = "50%"; },
    }, dz, dot);
    return h("div.stick", {}, area, h("span", {}, label));
  };
  const sticks = h("div.row.center.sticks", {}, stick("左摇杆"), stick("右摇杆"));
  return h("div.stack", { part: "gamepad" },
    h("div.field", {}, h("span.field-label", {}, "震动"),
      slider("左马达", { min: 0, max: 100, step: 5, value: R.left, fmt: (v) => `${v}%`, onInput: (v) => (R.left = v) }),
      slider("右马达", { min: 0, max: 100, step: 5, value: R.right, fmt: (v) => `${v}%`, onInput: (v) => (R.right = v) }),
      R.triggers != null ? slider("扳机马达", { min: 0, max: 100, step: 5, value: R.triggers, fmt: (v) => `${v}%`, onInput: (v) => (R.triggers = v) }) : null,
      h("button.btn.primary", { part: "button", onclick: test }, "测试震动")),
    h("div.field", {}, h("span.field-label", {}, "摇杆"), sticks,
      slider("死区", { min: 0, max: 30, step: 1, value: S.deadzone, fmt: (v) => `${v}%`,
        onInput: (v) => { S.deadzone = v; sticks.querySelectorAll(".stick-dz").forEach((el) => (el.style.width = el.style.height = v * 2 + "%")); } }),
      h("p.muted", {}, d.demo ? "演示：鼠标在圆里移动模拟摇杆。" : "")));
}

// ---------- 按键 ----------
const bindings = {}; // 设备 key -> 按键 -> { type, value }（演示，只在内存里）
const bindText = (b) => !b ? "默认" : ({ key: `按键：${b.value}`, app: `打开：${b.value}`, dpi: "切换 DPI", off: "禁用" })[b.type];

function comboOf(e) {
  const mods = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && (navigator.platform.includes("Mac") ? "Cmd" : "Win")].filter(Boolean);
  if (["Control", "Alt", "Shift", "Meta"].includes(e.key)) return mods.join("+");
  return [...mods, e.key.length === 1 ? e.key.toUpperCase() : e.key].join("+");
}

export function keys(d, ctx) {
  const B = (bindings[d.key] ??= {});
  if (ctx.editing) {
    const btn = ctx.editing, draft = { ...(B[btn] ?? { type: "default" }) };
    const types = [["default", "默认"], ["key", "按键组合"], ["app", "打开程序"], d.dpi ? ["dpi", "切换 DPI"] : null, ["off", "禁用"]].filter(Boolean);
    const box = h("div.stack", { part: "bind-editor" });
    const draw = () => put(box,
      h("div.row", {}, h("b.big-num", {}, btn), h("span.muted", {}, `${d.label} 的按键`)),
      seg(types, draft.type, (v) => { draft.type = v; draft.value = v === "dpi" ? "next" : undefined; draw(); }),
      draft.type === "key" ? h("input.text", { readonly: true, value: draft.value ?? "", placeholder: "点这里，然后按下组合键",
        onkeydown: (e) => { e.preventDefault(); draft.value = comboOf(e); e.target.value = draft.value; } }) : null,
      draft.type === "app" ? h("input.text", { value: draft.value ?? "", placeholder: "程序名或路径", oninput: (e) => (draft.value = e.target.value) }) : null,
      h("div.row.end", {},
        h("button.btn", { part: "button", onclick: () => ctx.go({ editing: null }) }, "取消"),
        h("button.btn.primary", { part: "button", onclick: () => {
          if (draft.type === "default") delete B[btn]; else B[btn] = draft;
          toast(`${btn} → ${bindText(B[btn])}`); ctx.go({ editing: null });
        } }, "保存")));
    draw();
    return box;
  }
  return h("div.stack", { part: "bindings" },
    d.demo ? h("p.notice", { part: "notice" }, "改键还在开发中，这里是演示。") : null,
    d.buttons.map((btn) => h("button.bind-row", { part: "bind-row", state: B[btn] ? "custom" : null, onclick: () => ctx.go({ editing: btn }) },
      h("b", {}, btn), h("span", {}, bindText(B[btn])), h("span.chev", {}, "›"))));
}

// ---------- 自定义 ----------
/** 只影响这一台设备的个性化：显示名称、图片、3D 模型。 */
function custom(d, ctx) {
  return h("div.stack", { part: "personalize" },
    h("div.field", {}, h("span.field-label", {}, "名称"),
      h("p.muted", {}, d.label !== d.name ? `设备原名：${d.name}` : "改个好认的名字，托盘和提醒里也会用它。"), nameControls(d, ctx)),
    h("div.field", {}, h("span.field-label", {}, "图片"),
      h("p.muted", {}, "PNG、JPEG、GIF、WebP，最多 8 MB。设备展示设为「图片」时用它。"), imageControls(d, ctx)),
    h("div.field", {}, h("span.field-label", {}, "3D 模型"),
      h("p.muted", {}, ".glb 格式，最多 50 MB。设备展示设为「3D」时用它。"), modelControls(d, ctx)));
}

// ---------- 分区 ----------
export function sections(d) {
  return [
    ["overview", "概览"],
    d.lighting ? ["lighting", "灯光"] : null,
    d.dpi || d.rate?.writable ? ["perf", "性能"] : null,
    d.type === "pad" && d.rumble ? ["pad", "震动与摇杆"] : null,
    d.buttons?.length ? ["keys", "按键"] : null,
    ["custom", "自定义"],
  ].filter(Boolean);
}

export function sectionBody(d, sec, ctx) {
  switch (sec) {
    case "lighting": return lighting(d, ctx);
    case "perf": return performance(d, ctx);
    case "pad": return pad(d, ctx);
    case "keys": return keys(d, ctx);
    case "custom": return custom(d, ctx);
    default: return h("div.stack", { part: "overview" }, battery(d), historyChart(d, ctx), info(d), d.note ? h("p.notice", { part: "notice" }, d.note) : null);
  }
}
