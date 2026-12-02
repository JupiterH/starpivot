// 三种布局共用的控件。结构和交互在这里，外观由布局 CSS + 主题决定。
import { h, put, toast } from "./dom.js";
import { pct, pctText, typeText, isLow } from "./model.js";
import { NJ98 } from "./keyboards/nj98.js";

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
  if (!d.battery) return h("div.battery", { part: "battery" }, h("div.battery-num", {}, "—"), h("div.battery-sub", {}, "读不到电量"));
  const p = pct(d);
  const level = isLow(d) ? (p <= 10 ? "critical" : "low") : "ok";
  const sub = [d.online === false ? "离线，显示上次的读数" : d.battery.charging ? "充电中" : d.battery.full ? "已充满" : "使用电池",
    d.battery.mv ? `${(d.battery.mv / 1000).toFixed(2)} V` : null];
  return h("div.battery", { part: "battery", state: [level !== "ok" && "low-battery", level === "critical" && "critical", d.battery.charging && "charging"], "data-level": level },
    h("div.battery-num", {}, pctText(d), d.battery.charging ? h("span.bolt", {}, "⚡") : null),
    h("div.battery-bar", {}, h("div.battery-fill", { style: { width: p + "%" } })),
    h("div.battery-sub", {}, sub.filter(Boolean).join(" · ")));
}

/** 电平表样式的电量格。 */
export function meter(d, n = 12) {
  const p = pct(d), lit = Math.round((p / 100) * n);
  return h("div.meter", { part: "meter", state: isLow(d) ? "low-battery" : null },
    Array.from({ length: n }, (_, k) => h("i", { state: k < lit ? "on" : null })));
}

export function info(d) {
  const rows = [["类型", typeText[d.type]], ["品牌", d.brand], ["连接", d.conn], ["这台电脑", d.host],
    d.rate ? ["回报率", d.rate.current + " Hz"] : null, d.dpi ? ["DPI", d.dpi.current] : null,
    d.source ? ["读数来源", d.source] : null];
  return h("dl.info", { part: "info" }, rows.filter(Boolean).map(([k, v]) => h("div", {}, h("dt", {}, k), h("dd", {}, v))));
}

// ---------- 灯光 ----------
const EFFECT_NAMES = { off: "关闭", static: "常亮", breathe: "呼吸", cycle: "彩虹循环", custom: "自定义按键" };

function swatches(colors, value, onPick) {
  const box = h("div.swatches", { part: "swatches" });
  const draw = () => put(box,
    colors.map((c) => h("button.swatch", { style: { background: c }, title: c, "aria-pressed": c === value, state: c === value ? "selected" : null,
      onclick: () => { value = c; draw(); onPick(c); } })),
    h("input.color-input", { type: "color", value, title: "自选颜色", oninput: (e) => { value = e.target.value; onPick(value); } }));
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
      ? h("div.field", {}, h("span.field-label", {}, "颜色"), swatches([...ctx.palette, "#ffffff"], L.color, (c) => { L.color = c; ctx.onLight(d); }))
      : null,
    ["breathe", "cycle"].includes(L.effect)
      ? slider("周期", { min: 1000, max: 20000, step: 500, value: L.period, fmt: (v) => `${(v / 1000).toFixed(1)} 秒`, onInput: (v) => (L.period = v), onCommit: () => ctx.onLight(d) })
      : null,
    ["static", "breathe", "cycle"].includes(L.effect)
      ? slider("亮度", { min: 5, max: 100, step: 5, value: L.bright, fmt: (v) => `${v}%`, onInput: (v) => (L.bright = v), onCommit: () => ctx.onLight(d) })
      : null);
  draw();
  return box;
}

/** 单键改色：按布局数据把键盘画出来，点击或按住拖动涂色。 */
export function keyPainter(L, ctx) {
  const layout = KEYBOARD_LAYOUTS[L.layout];
  if (!layout) return h("p.muted", {}, "没有这把键盘的键位数据。");
  let brush = L.color, erase = false, painting = false;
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
  const paint = (el, k) => { if (erase) delete pic()[k.code]; else pic()[k.code] = brush; style(el, k); ctx.onLight(null); };
  const board = h("div.kb", { part: "keyboard", style: { aspectRatio: `${W} / ${H}` } },
    keys.map((k) => {
      const el = h("button.kb-key", { part: k.knob ? "knob" : "key", title: k.name,
        style: { left: (k.x / W) * 100 + "%", top: (k.y / H) * 100 + "%", width: (k.w / W) * 100 + "%", height: (k.h / H) * 100 + "%" },
        onpointerdown: (e) => {
          if (k.knob) return;
          e.preventDefault(); painting = true; paint(el, k);
          // 只在这次按下期间监听松开，松开后自动移除，重画页面不会累积监听器
          window.addEventListener("pointerup", () => (painting = false), { once: true });
        },
        onpointerenter: () => { if (painting && !k.knob) paint(el, k); },
      }, k.knob ? "" : label(k.name));
      el._k = k; style(el, k);
      return el;
    }));
  const restyle = () => board.querySelectorAll(".kb-key").forEach((el) => style(el, el._k));
  const fill = (codes) => { for (const c of codes) erase ? delete pic()[c] : (pic()[c] = brush); restyle(); ctx.onLight(null); };
  const byName = (re) => keys.filter((k) => !k.knob && re.test(k.name)).map((k) => k.code);
  const tools = h("div.kb-tools");
  const drawTools = () => put(tools,
    h("div.row", {},
      swatches([...ctx.palette, "#ffffff"], brush, (c) => { brush = c; erase = false; drawTools(); }),
      h("button.btn", { part: "button", state: erase ? "selected" : null, onclick: () => { erase = !erase; drawTools(); } }, "橡皮")),
    h("div.kb-quick", {}, h("span.muted", {}, "快速选择"),
      [["WASD", /^[WASD]$/], ["F 区", /^F\d+$/], ["数字行", /^\d$/], ["小键盘", /^num_/], ["方向键", /^[←↑↓→]$/]].map(([t, re]) =>
        h("button.btn.small", { part: "button", onclick: () => fill(byName(re)) }, t)),
      h("button.btn.small", { part: "button", onclick: () => fill(keys.filter((k) => !k.knob).map((k) => k.code)) }, "全部"),
      h("button.btn.small", { part: "button", onclick: () => { L.pictures[L.slot] = {}; restyle(); ctx.onLight(null); } }, "清空")));
  drawTools();
  return h("div.stack.kb-editor", {},
    h("div.field", {}, h("span.field-label", {}, "方案（键盘里能存 5 套）"),
      seg([0, 1, 2, 3, 4].map((i) => [i, `方案 ${i + 1}`]), L.slot, (v) => { L.slot = v; restyle(); ctx.onLight(null); })),
    board, tools,
    h("p.muted", {}, `点按键涂色，按住拖动可以连续涂。共 ${keys.filter((k) => !k.knob).length} 个键，右上角是旋钮。`));
}

// ---------- 性能 ----------
export function performance(d, ctx) {
  const box = h("div.stack", { part: "performance" });
  if (d.dpi) {
    const D = d.dpi;
    const val = h("b.big-num", {}, D.current);
    const presets = (D.list ?? [400, 800, 1200, 1600, 3200, 6400].filter((v) => v >= D.min && v <= D.max));
    const commit = (v) => { D.current = v; val.textContent = v; ctx.setDpi(d, v); };
    box.append(h("div.field", {},
      h("div.row.spread", {}, h("span.field-label", {}, "DPI"), val),
      D.list
        ? seg(D.list.map((v) => [v, String(v)]), D.current, commit)
        : [slider("拖动调节", { min: D.min, max: Math.min(D.max, 12800), step: D.step ?? 50, value: D.current, onInput: (v) => (val.textContent = v), onCommit: commit }),
           h("div.row.wrap", {}, presets.map((p) => h("button.btn.small", { part: "button", state: p === D.current ? "selected" : null, onclick: () => commit(p) }, p)))]));
  }
  if (d.rate) {
    box.append(h("div.field", {}, h("span.field-label", {}, "回报率"),
      seg(d.rate.choices.map((v) => [v, v + " Hz"]), d.rate.current, (v) => { d.rate.current = v; ctx.setRate(d, v); })));
  }
  if (!d.dpi && !d.rate) box.append(h("p.muted", {}, "这个设备不支持调 DPI 和回报率。"));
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
      h("div.row", {}, h("b.big-num", {}, btn), h("span.muted", {}, `${d.nick} 的按键`)),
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

// ---------- 分区 ----------
export function sections(d) {
  return [
    ["overview", "概览"],
    d.lighting ? ["lighting", "灯光"] : null,
    d.dpi || d.rate ? ["perf", "性能"] : null,
    d.type === "pad" && d.rumble ? ["pad", "震动与摇杆"] : null,
    d.buttons?.length ? ["keys", "按键"] : null,
  ].filter(Boolean);
}

export function sectionBody(d, sec, ctx) {
  switch (sec) {
    case "lighting": return lighting(d, ctx);
    case "perf": return performance(d, ctx);
    case "pad": return pad(d, ctx);
    case "keys": return keys(d, ctx);
    default: return h("div.stack", { part: "overview" }, battery(d), info(d), d.note ? h("p.notice", { part: "notice" }, d.note) : null);
  }
}
