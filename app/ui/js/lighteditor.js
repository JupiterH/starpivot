// 灯光编辑器：设备页点「编辑灯光」后，3D 模型往上收小，下方展开这块编辑区（位置和动画由 layouts/select.js 管）。
//
// 改动先放在草稿里（lightdraft.js），只在 3D 模型和设备图上预览；点「保存」才写进设备，写完读回核对。
// 「取消」丢掉草稿；有没保存的改动时先问一句。打开「同时在设备上预览」时改动随时写进设备，取消时把设备恢复原样。
//
// 一次编辑的全部状态（会话 E）存在 main.js：页面因为别的原因重画时，编辑区接着用同一份草稿。
// 读写设备都经 io（main.js 给，演示设备和浏览器预览时是假的），这里不直接调后端。
import { h, put, toast } from "./dom.js";
import * as store from "./store.js";
import { keyboardKeys, knobOf } from "./keyboards/index.js";
import { setPainter } from "./paint.js";
import { openDraft, edit, paintKeys, isDirty, writePlan, readBack, resolveConflict, mismatches, schemeBody, applyScheme, normPicture } from "./lightdraft.js";
import { rowOf, invert, bucket, inBox } from "./keysel.js";
import { parseHex, pushRecent } from "./palette.js";
import { slider } from "./widgets.js";

export const EFFECT_NAMES = { off: "关闭", static: "常亮", breathe: "呼吸", cycle: "彩虹循环", custom: "自定义按键" };
/** 常用色（主题色板之外再给一组纯色）。 */
const COMMON = ["#ff3b30", "#ff9500", "#ffcc00", "#34c759", "#00c7be", "#007aff", "#5856d6", "#af52de", "#ffffff"];
const SCHEMES_PER_PAGE = 6;
/** 导入文件的大小上限，和后端 schemes.rs 的 MAX_IMPORT_BYTES 一致。 */
const MAX_IMPORT = 4 * 1024 * 1024;
const clone = (x) => structuredClone(x);

/** 开一次编辑（main.js 存着它）。applied 是设备上此刻的样子（读另一套时键盘要先切过去，取消时据此恢复）。 */
export function startSession(d) {
  const L = d.lighting;
  const draft = openDraft(L);
  return {
    key: d.key, draft, applied: clone(draft.base), live: false,
    tool: "brush", sel: new Set(), brush: L.brush ?? L.color, tab: "color",
    conflict: null, confirm: null, naming: null, loading: false, busy: false, readError: false, liveChain: Promise.resolve(), liveTimer: null,
    names: [], schemes: [], page: 0, writeTo: L.slot ?? 0,
  };
}

/** 导入以后说一声：加了几个、跳过几个、几个是这台设备用不了的（不会出现在这里的列表里）。 */
export function importNote(added, skipped, fits) {
  if (!added.length) return `文件里的 ${skipped} 个方案都已经有了，没有重复导入`;
  const other = added.filter((s) => !fits(s)).length;
  return [`导入了 ${added.length} 个方案`, skipped ? `跳过 ${skipped} 个已有的` : null, other ? `${other} 个是给别的设备用的，在这里不显示` : null].filter(Boolean).join("，");
}

/** 套名：起过名用名字，没起名是「第 N 套」。 */
export const slotLabel = (names, i) => names?.[i] || `第 ${i + 1} 套`;

/**
 * 编辑区。E：编辑会话；io：读写设备和方案；
 * ui：{ preview(d) 只刷新设备图和 3D 的灯光，close() 收起编辑区，commit(d, cur) 保存成功后记下灯光设置、返回要补充告诉用户的话，
 *   shared 这台跟着「所有设备统一灯光」走，保存后别的设备也会换 }。
 */
export function lightEditor(d, E, io, ui) {
  const L = d.lighting;
  const keys = keyboardKeys(L);
  /** 有存在键盘里的几套颜色（真键盘读得到；演示设备的在本地）：才有亮度档、槽位、读键盘颜色存方案。 */
  const slotted = !!(L.live || (d.demo && L.pictures));
  const root = h("section.light-editor", { part: "light-editor", "aria-label": "编辑灯光" });

  // ---------- 预览：把草稿套到设备的灯光状态上（3D 模型和设备图都读它） ----------
  const show = (snap) => {
    Object.assign(L, { effect: snap.effect, color: snap.color, period: snap.period, bright: snap.bright, customBright: snap.customBright, slot: snap.slot });
    if (L.pictures) for (const [s, pic] of Object.entries(snap.keys)) L.pictures[s] = { ...pic };
    ui.preview(d);
  };

  // 同时在设备上预览：改动停 250 毫秒后写进设备，一次只写一批
  const locked = () => E.loading || E.busy || E.readError || !!E.conflict;
  const ready = () => !L.live || E.draft.cur.effect !== "custom" || Object.hasOwn(E.draft.base.keys, E.draft.cur.slot);
  const toDevice = (target) => {
    E.liveChain = E.liveChain.then(async () => {
      const ops = writePlan({ base: E.applied, cur: target });
      if (!ops.length) return;
      await io.run(ops);
      E.applied = clone(target);
    }).catch((e) => toast(`没写进设备：${e}`, true));
    return E.liveChain;
  };
  const scheduleLive = () => { clearTimeout(E.liveTimer); E.liveTimer = setTimeout(() => toDevice(E.draft.cur), 250); };

  /** 草稿变了：预览、（打开时）写设备、重画编辑区。redraw = false 用在拖滑块、涂键这种连续操作中。 */
  const changed = (redraw = true) => {
    show(E.draft.cur);
    if (E.live && ready() && !locked()) scheduleLive();
    if (redraw) draw();
  };

  // ---------- 读设备上某一套的颜色 ----------
  /** 读第 slot 套（键盘要先切过去才读得到），合进草稿；和草稿冲突时记下来让用户选。 */
  async function loadSlot(slot, force = false) {
    if (!L.live || (!force && E.draft.base.keys[slot])) return;
    if (E.loading || E.busy) return;
    clearTimeout(E.liveTimer);
    E.loading = true; E.readError = false; draw();
    try {
      await E.liveChain;
      if (!(E.applied.effect === "custom" && E.applied.slot === slot)) {
        await io.run([{ kind: "custom", slot, brightness: E.applied.customBright }]);
        E.applied = { ...E.applied, effect: "custom", slot };
      }
      const pic = normPicture(await io.read(slot));
      // 聚焦时读到的可能正是自己的实时预览，不能用它替换取消时的原始颜色。
      if (E.live && E.applied.keys[slot] && !mismatches(E.applied.keys[slot], pic).length) return;
      E.applied.keys[slot] = pic;
      L.loaded?.add(slot);
      const r = readBack(E.draft, slot, pic);
      if (r.status === "conflict") E.conflict = { slot, picture: pic };
      else E.draft = r.draft;
      show(E.draft.cur);
    } catch (e) {
      E.readError = true;
      toast(`读键盘第 ${slot + 1} 套的颜色失败：${e}`, true);
    } finally {
      E.loading = false; draw();
      if (E.live && !locked() && ready()) scheduleLive();
    }
  }

  // ---------- 保存、取消 ----------
  async function save() {
    if (locked() || !ready()) return;
    E.busy = true; E.confirm = null; draw();
    clearTimeout(E.liveTimer);
    try {
      await E.liveChain;
      const cur = E.draft.cur;
      await io.run(writePlan({ base: E.applied, cur }));
      E.applied = clone(cur);
      let note = io.demo ? "已保存（演示）" : "已保存";
      // 键盘的颜色写完读回来核对（灯效的读回核对在后端写入时做了）
      if (cur.effect === "custom" && L.live && !io.demo) {
        const got = normPicture(await io.read(cur.slot));
        E.applied.keys[cur.slot] = got;
        const bad = mismatches(cur.keys[cur.slot] ?? {}, got);
        if (bad.length) throw new Error(`${bad.length} 个键读回的颜色和要写的不一样，再点一次保存试试`);
        note = "已保存，读回核对一致";
      }
      const extra = ui.commit(d, cur);
      E.draft = openDraft(L);
      toast(extra ? `${note}。${extra}` : note);
      E.busy = false;
      draw();
      ui.close();
    } catch (e) {
      E.busy = false;
      toast(`保存失败：${e}`, true);
      draw();
    }
  }

  /** 放弃草稿：界面回到打开时的样子；设备被改过（同时预览、读别的套时切过去）就恢复原样。 */
  async function discard() {
    if (E.busy || E.loading) return;
    clearTimeout(E.liveTimer);
    E.busy = true; draw();
    try {
      await E.liveChain;
      // 冲突尚未解决就退出时，保留键盘上外部修改的颜色。
      const base = E.conflict
        ? resolveConflict(E.draft, E.conflict.slot, E.conflict.picture, "device").base
        : E.draft.base;
      await io.run(writePlan({ base: E.applied, cur: base }));
      show(base);
      ui.close();
    } catch (e) {
      E.busy = false; draw();
      toast(`没能把设备恢复原样：${e}`, true);
    }
  }

  /** 要离开编辑（取消、Esc、返回）：有没保存的改动时先问。 */
  E.requestClose = () => {
    if (E.busy || E.loading) return;
    if (E.confirm === "restore") { E.confirm = null; draw(); return; }
    if (isDirty(E.draft)) { E.confirm = "leave"; draw(); return; }
    discard();
  };

  // ---------- 颜色 ----------
  const custom = () => E.draft.cur.effect === "custom";
  const currentColor = () => (custom() ? E.brush : E.draft.cur.color);
  const remember = (c) => store.set("recentColors", pushRecent(store.get("recentColors") ?? [], c));
  const setColor = (c, final = true) => {
    const hex = parseHex(c);
    if (!hex) return toast("颜色的写法不对，例如 #ff88aa", true);
    if (custom()) { E.brush = L.brush = hex; if (final) draw(); return; }
    E.draft = edit(E.draft, { color: hex });
    if (final) remember(hex);
    changed(final);
  };

  // ---------- 单键 ----------
  const pic = () => E.draft.cur.keys[E.draft.cur.slot] ?? {};
  let stroke = null; // 一笔（按下到松手）：{ first, done: Set }
  const els = new Map();
  const styleKey = (el, code) => {
    const c = pic()[code];
    el.style.background = c ?? "";
    el.style.color = c ? (lum(c) < 140 ? "#fff" : "#222") : "";
    el.dataset.state = [c && "lit", E.sel.has(code) && "selected"].filter(Boolean).join(" ");
  };
  const restyle = () => els.forEach((el, code) => styleKey(el, code));
  /** 涂一些键：画笔用当前颜色，橡皮擦掉。 */
  const paint = (codes, color) => {
    if (locked() || !ready()) return;
    E.draft = paintKeys(E.draft, codes, color);
    for (const c of codes) { const el = els.get(c); if (el) styleKey(el, c); }
    show(E.draft.cur);
  };
  /** 按当前工具处理按到（或拖过）的键。 */
  const onKey = (code) => {
    if (!stroke || stroke.done.has(code)) return;
    stroke.done.add(code);
    const first = stroke.done.size === 1;
    switch (E.tool) {
      case "brush": paint([code], E.brush); break;
      case "eraser": paint([code], null); break;
      case "select":
        if (first) stroke.adding = !E.sel.has(code);
        if (stroke.adding) E.sel.add(code); else E.sel.delete(code);
        styleKey(els.get(code) ?? h("i"), code);
        break;
      case "row": if (first) { rowOf(keys, code).forEach((c) => E.sel.add(c)); restyle(); } break;
      case "bucket": if (first) paint(bucket(keys, pic(), code), E.brush); break;
    }
  };
  const beginStroke = () => { stroke = { done: new Set() }; };
  const endStroke = () => {
    if (!stroke) return;
    const painted = ["brush", "bucket"].includes(E.tool) && stroke.done.size;
    stroke = null;
    if (painted) remember(E.brush);
    changed();
  };
  const fillSelection = (color) => {
    if (!E.sel.size) return toast("先选几个键（用「选择」或「整排」工具）");
    paint([...E.sel], color);
    if (color) remember(color);
    changed();
  };

  function board() {
    const W = Math.max(...keys.map((k) => k.x + k.w)), H = Math.max(...keys.map((k) => k.y + k.h));
    const kn = knobOf(keys);
    els.clear();
    const box = h("i.kb-box", { hidden: true });
    const el = h("div.kb.le-kb", { part: "keyboard", style: { aspectRatio: `${W} / ${H}` } },
      kn && h("div.kb-knob", { style: { left: ((kn.cx - kn.size / 2) / W) * 100 + "%", top: ((kn.cy - kn.size / 2) / H) * 100 + "%", width: (kn.size / W) * 100 + "%", height: (kn.size / H) * 100 + "%" } }),
      keys.filter((k) => !k.knob).map((k) => {
        const key = h("button.kb-key", { type: "button", part: "key", title: k.name, "data-code": k.code,
          style: { left: (k.x / W) * 100 + "%", top: (k.y / H) * 100 + "%", width: (k.w / W) * 100 + "%", height: (k.h / H) * 100 + "%" },
          onpointerenter: () => { if (stroke && E.tool !== "select") onKey(k.code); } }, keyLabel(k.name));
        els.set(k.code, key); styleKey(key, k.code);
        return key;
      }),
      box);
    const wrap = h("div.le-kbwrap", { style: { "--kb-ar": (W / H).toFixed(4) } }, el);
    // 「选择」工具：按住拖出一个框，框到的键都选上（框很小就当成点了一下）
    let start = null;
    const toKeyXY = (e) => { const r = el.getBoundingClientRect(); return { x: ((e.clientX - r.left) / r.width) * W, y: ((e.clientY - r.top) / r.height) * H, px: e.clientX - r.left, py: e.clientY - r.top }; };
    el.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      beginStroke();
      const code = Number(e.target.closest?.(".kb-key")?.dataset.code) || null;
      if (E.tool === "select") { start = toKeyXY(e); el.setPointerCapture(e.pointerId); if (code) onKey(code); }
      else if (code) onKey(code);
      window.addEventListener("pointerup", () => { start = null; box.hidden = true; endStroke(); }, { once: true });
    });
    el.addEventListener("pointermove", (e) => {
      if (!start || !stroke) return;
      const p = toKeyXY(e);
      if (Math.hypot(p.px - start.px, p.py - start.py) < 6) return;
      Object.assign(box.style, { left: Math.min(p.px, start.px) + "px", top: Math.min(p.py, start.py) + "px", width: Math.abs(p.px - start.px) + "px", height: Math.abs(p.py - start.py) + "px" });
      box.hidden = false;
      for (const c of inBox(keys, { x0: start.x, y0: start.y, x1: p.x, y1: p.y })) if (!stroke.done.has(c)) { stroke.done.add(c); E.sel.add(c); styleKey(els.get(c), c); }
    });
    return wrap;
  }

  const TOOLS = [["brush", "画笔", "点或拖过的键涂上颜色"], ["eraser", "橡皮", "点或拖过的键不亮"], ["select", "选择", "点选，按住拖出框选"],
    ["row", "整排", "点一个键，选上它那一排"], ["bucket", "油漆桶", "挨着的同色键一起换成当前颜色"]];

  function keyTools() {
    return h("div.le-tools", {},
      h("div.seg.le-seg", { role: "radiogroup", "aria-label": "工具" }, TOOLS.map(([t, label, tip]) =>
        h("button", { type: "button", title: tip, role: "radio", "aria-checked": E.tool === t, state: E.tool === t ? "selected" : null,
          onclick: () => { E.tool = t; draw(); } }, label))),
      h("div.le-row", {},
        h("span.muted", {}, E.sel.size ? `选中 ${E.sel.size} 个键` : "没有选中的键"),
        h("button.btn.small", { type: "button", onclick: () => { E.sel = new Set(keys.filter((k) => !k.knob).map((k) => k.code)); draw(); } }, "全选"),
        h("button.btn.small", { type: "button", onclick: () => { E.sel = invert(E.sel, keys); draw(); } }, "反选"),
        h("button.btn.small", { type: "button", disabled: !E.sel.size, onclick: () => { E.sel = new Set(); draw(); } }, "不选"),
        h("button.btn.small.primary", { type: "button", disabled: !E.sel.size, onclick: () => fillSelection(E.brush) }, "上色"),
        h("button.btn.small", { type: "button", disabled: !E.sel.size, onclick: () => fillSelection(null) }, "擦掉")));
  }

  // ---------- 灯效卡片、颜色、滑块 ----------
  function effectCards() {
    return h("div.le-effects", { role: "radiogroup", "aria-label": "灯效" }, L.effects.map((e) =>
      h("button.le-effect", { type: "button", role: "radio", "aria-checked": E.draft.cur.effect === e, state: E.draft.cur.effect === e ? "selected" : null, "data-effect": e,
        style: { "--c": E.draft.cur.color },
        onclick: () => {
          if (E.draft.cur.effect === e) return;
          E.draft = edit(E.draft, { effect: e });
          changed();
          if (e === "custom") loadSlot(E.draft.cur.slot);
        } },
      h("i.le-effect-look", { "aria-hidden": "true" }), h("span", {}, EFFECT_NAMES[e]))));
  }

  function swatchRow(label, colors, { onRemove } = {}) {
    const cur = currentColor();
    return h("div.le-swatches", {}, h("span.le-label", {}, label),
      colors.length ? colors.map((c) => h("button.swatch", { type: "button", style: { background: c }, title: onRemove ? `${c}（右键删除）` : c,
        state: c === cur ? "selected" : null, "aria-pressed": c === cur,
        onclick: () => setColor(c), oncontextmenu: onRemove ? (e) => { e.preventDefault(); onRemove(c); } : null }))
        : h("span.muted", {}, label === "最近" ? "用过的颜色会出现在这里" : ""));
  }

  function colors(palette) {
    const cur = currentColor();
    const saved = store.get("savedColors") ?? [];
    const hex = h("input.text.le-hex", { value: cur, maxlength: "7", spellcheck: "false", "aria-label": "颜色（HEX）",
      onkeydown: (e) => { if (e.key === "Enter") e.target.blur(); if (e.key === "Escape") { e.stopPropagation(); e.target.value = currentColor(); e.target.blur(); } },
      onchange: (e) => setColor(e.target.value) });
    return h("div.le-colors", {},
      swatchRow("常用", [...new Set([...palette, ...COMMON].map((c) => c.toLowerCase()))].slice(0, 12)),
      swatchRow("最近", store.get("recentColors") ?? []),
      h("div.le-swatches", {}, h("span.le-label", {}, "我的"),
        saved.map((c) => h("button.swatch", { type: "button", style: { background: c }, title: `${c}（右键删除）`, state: c === cur ? "selected" : null,
          onclick: () => setColor(c), oncontextmenu: (e) => { e.preventDefault(); store.set("savedColors", saved.filter((x) => x !== c)); draw(); } })),
        saved.includes(cur) ? null : h("button.swatch.le-add", { type: "button", title: `把 ${cur} 存进「我的」`, "aria-label": "保存当前颜色",
          onclick: () => { store.set("savedColors", [...saved, cur].slice(-12)); draw(); } }, "+")),
      h("div.le-swatches", {}, h("span.le-label", {}, custom() ? "画笔" : "颜色"),
        h("input.color-input", { type: "color", value: cur, title: "自选颜色",
          oninput: (e) => setColor(e.target.value, false), onchange: (e) => setColor(e.target.value) }),
        hex));
  }

  function sliders() {
    const c = E.draft.cur;
    const set = (k) => (v) => { E.draft = edit(E.draft, { [k]: v }); changed(false); };
    return h("div.le-sliders", {},
      ["breathe", "cycle"].includes(c.effect)
        ? slider("周期", { min: 1000, max: 20000, step: 500, value: c.period, fmt: (v) => `${(v / 1000).toFixed(1)} 秒`, onInput: set("period"), onCommit: () => draw() }) : null,
      ["static", "breathe", "cycle"].includes(c.effect)
        ? slider("亮度", { min: 5, max: 100, step: 5, value: c.bright, fmt: (v) => `${v}%`, onInput: set("bright"), onCommit: () => draw() }) : null,
      c.effect === "custom" && slotted
        ? slider("亮度", { min: 0, max: 4, step: 1, value: c.customBright, fmt: (v) => `${v} 档`, onInput: set("customBright"), onCommit: () => draw() }) : null);
  }

  // ---------- 槽位和方案 ----------
  /** 就地起名的小输入框：回车确定，Esc 或点别处取消。 */
  function nameInput(value, onDone, placeholder = "名字") {
    const input = h("input.text.le-name", { value, maxlength: "40", placeholder, spellcheck: "false", "aria-label": placeholder,
      onkeydown: (e) => {
        if (e.key === "Enter") { e.preventDefault(); onDone(input.value); }
        if (e.key === "Escape") { e.stopPropagation(); E.naming = null; draw(); }
      },
      onblur: () => { if (E.naming) { E.naming = null; draw(); } } });
    queueMicrotask(() => { input.focus(); input.select(); });
    return input;
  }

  function slots() {
    const n = L.slots ?? 5, cur = E.draft.cur.slot;
    const naming = E.naming?.kind === "slot";
    return h("div.le-block", {},
      h("div.le-row", {}, h("span.le-label", { title: "存在键盘里的几套颜色" }, "槽位"),
        h("div.seg.le-seg", { role: "radiogroup" }, Array.from({ length: n }, (_, i) =>
          h("button", { type: "button", role: "radio", "aria-checked": i === cur, state: i === cur ? "selected" : null, title: slotLabel(E.names, i),
            onclick: () => { if (i === cur) return; E.draft = edit(E.draft, { slot: i, effect: "custom" }); changed(); loadSlot(i); } }, slotLabel(E.names, i)))),
        naming
          ? nameInput(E.names[cur] ?? "", async (v) => {
            E.naming = null;
            try { await io.setSlotName(cur, v); E.names = await io.slotNames(); } catch (e) { toast(`改名失败：${e}`, true); }
            draw();
          }, `第 ${cur + 1} 套的名字`)
          : h("button.btn.small", { type: "button", onclick: () => { E.naming = { kind: "slot" }; draw(); } }, "改名")),
      h("div.le-row", {}, h("span.le-label", {}, "写入"),
        h("select.text.le-select", { "aria-label": "写入哪一套", onchange: (e) => { E.writeTo = +e.target.value; } },
          Array.from({ length: n }, (_, i) => h("option", { value: i, selected: i === E.writeTo }, slotLabel(E.names, i)))),
        h("button.btn.small", { type: "button", disabled: locked() || !ready() || !keys, title: "把编辑器里这一套的颜色整套写进键盘的那一套（覆盖原来的）",
          onclick: () => writeSlot(E.writeTo) }, "写入槽位"),
        L.live && !io.demo ? h("button.btn.small", { type: "button", disabled: locked() || !ready(),
          title: "恢复当前正在编辑的槽位首次备份的颜色", onclick: () => { E.confirm = "restore"; draw(); } }, "恢复备份") : null));
  }

  /** 把草稿里这一套的颜色整套写进键盘第 slot 套，读回核对，再切回原来的灯效。 */
  async function writeSlot(slot, restore = false) {
    if (locked() || !ready()) return;
    clearTimeout(E.liveTimer);
    E.confirm = null;
    E.busy = true; draw();
    try {
      await E.liveChain;
      const before = clone(E.applied);
      const brightness = E.draft.cur.customBright;
      await io.run([{ kind: "custom", slot, brightness }]);
      E.applied = { ...clone(before), effect: "custom", slot, customBright: brightness };
      let want;
      if (restore) {
        want = normPicture(await io.restore(slot));
      } else {
        want = { ...pic() };
        const codes = L.matrix?.length ? [...new Set(L.matrix.filter(Boolean))] : keys.map((k) => k.code);
        const colors = codes.map((code) => ({ code, rgb: want[code] ? hexRgb(want[code]) : [0, 0, 0] }));
        await io.run([{ kind: "keys", slot, colors }]);
      }
      if (!io.demo) {
        const got = normPicture(await io.read(slot));
        const bad = mismatches(want, got);
        if (bad.length) throw new Error(`${bad.length} 个键读回的颜色不对`);
      }
      // 第 slot 套现在就是这些颜色：草稿两边和设备状态都记上；再把键盘切回写入之前的样子
      E.draft = { base: { ...E.draft.base, keys: { ...E.draft.base.keys, [slot]: { ...want } } }, cur: { ...E.draft.cur, keys: { ...E.draft.cur.keys, [slot]: { ...want } } } };
      before.keys[slot] = { ...want };
      E.applied.keys[slot] = { ...want };
      await io.run(writePlan({ base: E.applied, cur: before }));
      E.applied = before;
      if (L.pictures) L.pictures[slot] = { ...want };
      L.loaded?.add(slot);
      show(E.draft.cur);
      toast(`${restore ? "已恢复" : "已写入"}键盘的「${slotLabel(E.names, slot)}」${io.demo ? "（演示）" : "，读回核对一致"}`);
    } catch (e) {
      toast(`写入失败：${e}`, true);
    } finally { E.busy = false; draw(); }
  }

  /** 这个方案这台设备能不能用：单键方案只给同一种键盘；灯效方案给所有能调这种灯效的设备。 */
  const fits = (s) => (s.body?.kind === "keys" ? L.effects.includes("custom") && s.layout === L.layout : s.body?.kind === "effect" && L.effects.includes(s.body.effect));

  function schemes() {
    const mine = E.schemes.filter((s) => fits(s) && (s.body.kind === "keys") === custom());
    const pages = Math.max(1, Math.ceil(mine.length / SCHEMES_PER_PAGE));
    E.page = Math.min(E.page, pages - 1);
    const shown = mine.slice(E.page * SCHEMES_PER_PAGE, (E.page + 1) * SCHEMES_PER_PAGE);
    const naming = E.naming;
    const saveAs = async (name, body) => {
      E.naming = null;
      try { await io.create(name, body.kind === "keys" ? L.layout : null, body); E.schemes = await io.schemes(); toast(`已存为方案「${name.trim()}」`); }
      catch (e) { toast(`没存上：${e}`, true); }
      draw();
    };
    const deviceSlot = E.applied.effect === "custom" ? E.applied.slot : null;
    return h("div.le-block", {},
      h("div.le-row.le-schemes", {}, h("span.le-label", {}, "方案"),
        shown.length ? shown.map((s) => naming?.kind === "rename" && naming.id === s.id
          ? nameInput(s.name, async (v) => { E.naming = null; try { await io.rename(s.id, v); E.schemes = await io.schemes(); } catch (e) { toast(`改名失败：${e}`, true); } draw(); })
          : h("span.le-scheme", {},
            h("button.le-scheme-name", { type: "button", title: "套用（保存后才写进设备）", onclick: () => { E.draft = applyScheme(E.draft, s.body); changed(); } }, s.name),
            h("button.le-scheme-act", { type: "button", title: "改名", "aria-label": `给方案「${s.name}」改名`, onclick: () => { E.naming = { kind: "rename", id: s.id }; draw(); } }, "✎"),
            h("button.le-scheme-act", { type: "button", title: E.confirm === `del:${s.id}` ? "再点一次删除" : "删除", "aria-label": `删除方案「${s.name}」`,
              state: E.confirm === `del:${s.id}` ? "armed" : null,
              onclick: async () => {
                if (E.confirm !== `del:${s.id}`) { E.confirm = `del:${s.id}`; draw(); return; }
                E.confirm = null;
                try { await io.remove(s.id); E.schemes = await io.schemes(); } catch (e) { toast(`删除失败：${e}`, true); }
                draw();
              } }, E.confirm === `del:${s.id}` ? "删除?" : "×")))
          : h("span.muted", {}, "还没有方案"),
        pages > 1 ? h("span.le-pager", {},
          h("button.btn.small", { type: "button", disabled: E.page === 0, "aria-label": "上一页", onclick: () => { E.page--; draw(); } }, "‹"),
          h("span.muted", {}, `${E.page + 1}/${pages}`),
          h("button.btn.small", { type: "button", disabled: E.page >= pages - 1, "aria-label": "下一页", onclick: () => { E.page++; draw(); } }, "›")) : null),
      h("div.le-row", {},
        naming?.kind === "new"
          ? nameInput("", (v) => saveAs(v, schemeBody(E.draft)), "方案名")
          : naming?.kind === "fromDevice"
            ? nameInput(naming.name, (v) => saveAs(v, naming.body), "方案名")
            : [h("button.btn.small", { type: "button", onclick: () => { E.naming = { kind: "new" }; draw(); } }, "存为方案"),
              custom() && slotted ? h("button.btn.small", { type: "button", disabled: deviceSlot == null || E.busy,
                title: deviceSlot == null ? "键盘现在没在用自定义灯色" : `读键盘「${slotLabel(E.names, deviceSlot)}」现在的颜色，存成方案`,
                onclick: async () => {
                  try {
                    const got = normPicture(await io.read(deviceSlot));
                    E.naming = { kind: "fromDevice", name: `${slotLabel(E.names, deviceSlot)} ${new Date().toLocaleDateString("zh-CN", { month: "numeric", day: "numeric" })}`,
                      body: { kind: "keys", keys: got, brightness: E.applied.customBright } };
                  } catch (e) { toast(`读键盘颜色失败：${e}`, true); }
                  draw();
                } }, "把键盘当前的颜色存为方案") : null,
              transfer()]));
  }

  /** 全部方案导出成一个文件、从文件导入（导入只会增加方案，文件有问题时方案库不动）。 */
  function transfer() {
    const off = io.exportAll ? null : "演示设备的方案不能导入导出";
    const input = h("input", { type: "file", accept: ".json,application/json", hidden: true,
      onchange: async (e) => {
        const f = e.target.files?.[0];
        e.target.value = "";
        if (!f) return;
        try {
          if (f.size > MAX_IMPORT) throw "文件太大，不像是灯光方案";
          const { added, skipped } = await io.importText(await f.text());
          E.schemes = await io.schemes();
          toast(importNote(added, skipped, (s) => fits(s)));
        } catch (err) { toast(`没有导入：${err}`, true); }
        draw();
      } });
    return h("span.le-transfer", {}, input,
      h("button.btn.small", { type: "button", disabled: !!off, title: off ?? "从文件导入方案，加到现有的方案后面", onclick: () => input.click() }, "导入"),
      h("button.btn.small", { type: "button", disabled: !!off || !E.schemes.length, title: off ?? "把全部方案存成一个文件，放进「下载」文件夹",
        onclick: async () => {
          try { toast(`${E.schemes.length} 个方案已导出到 ${await io.exportAll()}`); } catch (err) { toast(`导出失败：${err}`, true); }
        } }, "导出"));
  }

  // ---------- 整块 ----------
  /** 要用户拿主意的提示：占掉标题栏右边（不另起一行，矮窗口里编辑区不会被撑高）。 */
  function notices() {
    if (E.confirm === "restore") {
      const slot = E.draft.cur.slot;
      return h("div.notice.le-notice", { role: "alert" },
        h("span", {}, `用首次备份覆盖「${slotLabel(E.names, slot)}」及当前草稿？`),
        h("button.btn.small", { type: "button", onclick: () => { E.confirm = null; draw(); } }, "取消"),
        h("button.btn.small.primary", { type: "button", onclick: () => writeSlot(slot, true) }, "确认恢复"));
    }
    if (E.readError && E.confirm !== "leave") {
      return h("div.notice.le-notice", { role: "alert" }, h("span", {}, "未读到槽位，已暂停编辑"),
        h("button.btn.small", { type: "button", onclick: () => loadSlot(E.draft.cur.slot, true) }, "重新读取"),
        h("button.btn.small", { type: "button", onclick: () => E.requestClose() }, "取消"));
    }
    if (E.confirm === "leave") {
      return h("div.notice.le-notice", { role: "alert" }, h("span", {}, "有没保存的改动。"),
        h("button.btn.small", { type: "button", onclick: () => { E.confirm = null; discard(); } }, "放弃改动"),
        h("button.btn.small", { type: "button", onclick: () => { E.confirm = null; draw(); } }, "继续编辑"),
        h("button.btn.small.primary", { type: "button", disabled: locked() || !ready(), onclick: save }, "保存"));
    }
    if (E.conflict) {
      const { slot, picture } = E.conflict;
      const pick = (keep) => { E.draft = resolveConflict(E.draft, slot, picture, keep); E.conflict = null; changed(); };
      return h("div.notice.le-notice", { role: "alert" },
        h("span", { title: "可能被别的软件或键盘上的快捷键改过" }, `键盘上「${slotLabel(E.names, slot)}」的颜色变过了。`),
        h("button.btn.small", { type: "button", onclick: () => pick("device") }, "用键盘上的"),
        h("button.btn.small.primary", { type: "button", onclick: () => pick("mine") }, "保留我的"));
    }
    return null;
  }

  function draw() {
    if (E.redraw && E.redraw !== draw) return E.redraw();
    setPainter(null);
    const c = E.draft.cur;
    const showBoard = c.effect === "custom" && keys;
    const dirty = isDirty(E.draft);
    const blocked = locked() || !ready() || ["restore", "leave"].includes(E.confirm);
    if (showBoard && !blocked) setPainter({ begin: beginStroke, paintKey: (code) => onKey(code), end: endStroke });
    const tabs = [["color", "灯效和颜色"], ["slots", slotted ? "槽位和方案" : "方案"]];
    const note = notices();
    put(root,
      h("header.le-head", {},
        ui.shared && c.effect !== "custom"
          ? h("b.le-title", { title: "正在统一灯光：保存后，跟着走的设备都会换成这个灯光" }, "编辑灯光 · 所有设备")
          : h("b.le-title", {}, "编辑灯光"),
        note ?? [h("span.le-state", { state: dirty ? "dirty" : null }, E.busy ? "正在写入…" : E.loading ? "正在读键盘…" : dirty ? "草稿 · 还没保存" : "没有改动"),
        h("label.le-live", { title: "打开后改动会马上写进设备；取消时恢复原样" },
          h("input", { type: "checkbox", checked: E.live, disabled: io.demo || blocked,
            onchange: (e) => {
              E.live = e.target.checked;
              clearTimeout(E.liveTimer);
              if (E.live) toDevice(E.draft.cur); else toDevice(E.draft.base);
              draw();
            } }),
          "同时在设备上预览"),
        h("div.le-actions", {},
          h("button.btn", { type: "button", disabled: E.busy || E.loading, onclick: () => E.requestClose() }, "取消"),
          h("button.btn.primary", { type: "button", disabled: blocked || (!dirty && !E.live), onclick: save }, "保存"))]),
      h("div.le-body", { inert: blocked, state: showBoard ? "board" : null },
        showBoard ? h("div.le-left", {}, board(), keyTools()) : null,
        h("div.le-side", {},
          h("div.seg.le-tabs", { role: "tablist" }, tabs.map(([t, label]) =>
            h("button", { type: "button", role: "tab", "aria-selected": E.tab === t, state: E.tab === t ? "selected" : null, onclick: () => { E.tab = t; E.naming = null; draw(); } }, label))),
          E.tab === "color"
            ? [effectCards(), colors(ui.palette), sliders()]
            : [c.effect === "custom" && slotted ? slots() : null, schemes()])));
  }

  E.redraw = draw;
  // 打开时：读一次方案和套名；键盘正用自定义灯色的话，读一次当前这一套（和草稿比，冲突时提示）
  Promise.all([io.schemes(), slotted ? io.slotNames() : []]).then(([s, n]) => { E.schemes = s; E.names = n; draw(); }).catch(() => {});
  if (E.draft.cur.effect === "custom" && L.live && !E.readOnOpen) { E.readOnOpen = true; E.readAt = Date.now(); loadSlot(E.draft.cur.slot, true); }
  // 编辑中切回星枢窗口：键盘可能刚被别的软件改过，重读键盘正在用的这一套（草稿也改过这一套时让用户选，不直接覆盖）
  E.dispose?.();
  const onFocus = () => {
    const a = E.applied, c = E.draft.cur;
    if (!L.live || locked() || E.confirm || a.effect !== "custom" || c.effect !== "custom" || a.slot !== c.slot) return;
    if (Date.now() - (E.readAt ?? 0) < 3000) return;
    E.readAt = Date.now();
    loadSlot(c.slot, true);
  };
  addEventListener("focus", onFocus);
  E.dispose = () => removeEventListener("focus", onFocus);
  show(E.draft.cur);
  draw();
  return root;
}

const hexRgb = (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));
const lum = (c) => { const n = parseInt(c.slice(1), 16); return ((n >> 16) * 299 + ((n >> 8) & 255) * 587 + (n & 255) * 114) / 1000; };
const keyLabel = (n) => ({ "(space)": "", BackSpace: "⌫", "Caps Lock": "Caps", Calculator: "Calc", r_Shift: "Shift", r_Alt: "Alt", r_Ctrl: "Ctrl", num_Enter: "↵" })[n]
  ?? n.replace(/^num_/, "").replace("Page\nUp", "PgUp").replace("Page\nDown", "PgDn").replace("Num\nLock", "Num");
