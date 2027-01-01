// 灯光编辑的草稿（纯函数，不碰设备也不碰界面）。
//
// 进入灯光编辑时开一份草稿：base 是打开时设备的样子，cur 是正在改的样子。改动只改 cur，在 3D 模型上预览；
// 点「保存」时用 writePlan 算出要写进设备的内容，「取消」直接丢掉草稿（同时在设备上预览时用 revertPlan 把设备恢复原样）。
// 设备读回来的颜色用 readBack 合进草稿：草稿里那一套没改过就直接换成读到的，改过就报冲突，让用户选。
//
// 草稿：{ base, cur }，两边都是
//   { effect, color, period, bright, slot, customBright, keys: { 套号: { 键码: "#rrggbb" } } }
// keys 里只放读到过的套（不从键盘读的设备，比如演示设备，本地记着的每一套都算）；不亮的键不放（黑色和不亮是一回事）。
import { effectOf } from "./model.js";

const lower = (c) => (typeof c === "string" ? c.toLowerCase() : c);

/** 一套颜色的标准写法：颜色小写，黑色（不亮）去掉。 */
export function normPicture(pic = {}) {
  const out = {};
  for (const [code, c] of Object.entries(pic)) if (c && lower(c) !== "#000000") out[code] = lower(c);
  return out;
}

function snapshot(L) {
  const keys = {};
  for (const s of L.loaded ?? Object.keys(L.pictures ?? {})) keys[s] = normPicture(L.pictures?.[s]);
  return { effect: L.effect, color: lower(L.color), period: L.period, bright: L.bright, slot: L.slot ?? 0, customBright: L.customBright ?? 0, keys };
}

const copy = (snap) => ({ ...snap, keys: Object.fromEntries(Object.entries(snap.keys).map(([s, p]) => [s, { ...p }])) });

/** 按设备现在的灯光状态开一份草稿。 */
export function openDraft(L) {
  const base = snapshot(L);
  return { base, cur: copy(base) };
}

/** 改灯效、颜色、周期、亮度、套号、自定义灯色亮度。 */
export function edit(draft, patch) {
  const p = { ...patch };
  if (p.color) p.color = lower(p.color);
  return { ...draft, cur: { ...draft.cur, ...p } };
}

/** 给草稿正在编辑的那一套涂键；color 为 null 是擦掉（不亮）。 */
export function paintKeys(draft, codes, color) {
  const slot = draft.cur.slot;
  const pic = { ...(draft.cur.keys[slot] ?? {}) };
  for (const code of codes) {
    if (color && lower(color) !== "#000000") pic[code] = lower(color); else delete pic[code];
  }
  return { ...draft, cur: { ...draft.cur, keys: { ...draft.cur.keys, [slot]: pic } } };
}

/** 把一套颜色（新读到的、还不在草稿里的）放进草稿两边。 */
export function setSlotPicture(draft, slot, picture) {
  const pic = normPicture(picture);
  return { base: { ...draft.base, keys: { ...draft.base.keys, [slot]: pic } }, cur: { ...draft.cur, keys: { ...draft.cur.keys, [slot]: { ...pic } } } };
}

const hexRgb = (c) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));

/** 两套颜色里不一样的键（按键码从小到大）。 */
function changedCodes(a = {}, b = {}) {
  const codes = new Set([...Object.keys(a), ...Object.keys(b)]);
  return [...codes].filter((c) => (a[c] ?? null) !== (b[c] ?? null)).map(Number).sort((x, y) => x - y);
}

/**
 * 从 from 改成 to 要写进设备的内容，按顺序执行：
 * - { kind: "effect", effect }：后端的灯效结构（effectOf）
 * - { kind: "custom", slot, brightness }：切到自定义灯色第 slot 套
 * - { kind: "keys", slot, colors: [{ code, rgb }] }：改这一套里的键，不亮写成黑色
 * 改了好几套时，每一套都先切过去再写（键盘只核对得了正在用的那一套），最后停在选中的那一套。
 */
function plan(from, to) {
  const keysOp = (slot) => {
    const codes = changedCodes(from.keys[slot], to.keys[slot]);
    return codes.length ? { kind: "keys", slot, colors: codes.map((code) => ({ code, rgb: to.keys[slot]?.[code] ? hexRgb(to.keys[slot][code]) : [0, 0, 0] })) } : null;
  };
  const custom = (slot) => ({ kind: "custom", slot, brightness: to.customBright });
  const ops = [];
  // 即使最后回到常亮等整体灯效，也要先恢复预览时改过的各套颜色。
  if (to.effect !== "custom") {
    for (const slot of Object.keys(to.keys).map(Number)) {
      const change = keysOp(slot);
      if (change) ops.push(custom(slot), change);
    }
    const effect = effectOf(to);
    if (effect && (ops.length || from.effect === "custom" || JSON.stringify(effectOf(from)) !== JSON.stringify(effect))) {
      ops.push({ kind: "effect", effect });
    }
    return ops;
  }
  const others = Object.keys(to.keys).map(Number).filter((s) => s !== to.slot && keysOp(s)).sort((a, b) => a - b);
  for (const s of others) ops.push(custom(s), keysOp(s));
  if (from.effect !== "custom" || from.slot !== to.slot || from.customBright !== to.customBright || others.length) ops.push(custom(to.slot));
  const mine = keysOp(to.slot);
  if (mine) ops.push(mine);
  return ops;
}

/** 保存草稿要写进设备的内容（见 plan）。 */
export const writePlan = (draft) => plan(draft.base, draft.cur);
/** 把设备恢复成打开草稿时的样子要写的内容（同时在设备上预览时，取消用）。 */
export const revertPlan = (draft) => plan(draft.cur, draft.base);
/** 草稿有没有要保存的改动。 */
export const isDirty = (draft) => writePlan(draft).length > 0;

/**
 * 设备读回第 slot 套的颜色，合进草稿。返回 { status, draft }：
 * - same：和打开时一样，草稿不变
 * - adopted：草稿里这一套没改过（或还没读过），直接换成读到的
 * - conflict：键盘上的变了、草稿里这一套也改过，草稿不变，由用户选（resolveConflict）
 */
export function readBack(draft, slot, picture) {
  const pic = normPicture(picture);
  const base = draft.base.keys[slot];
  if (!base && Object.hasOwn(draft.cur.keys, slot)) return { status: "conflict", draft };
  if (!base) return { status: "adopted", draft: setSlotPicture(draft, slot, pic) };
  if (!changedCodes(base, pic).length) return { status: "same", draft };
  if (!changedCodes(base, draft.cur.keys[slot]).length) return { status: "adopted", draft: setSlotPicture(draft, slot, pic) };
  return { status: "conflict", draft };
}

/** 冲突时的选择：device = 用键盘上的（丢掉这一套的改动）；mine = 保留草稿，之后按键盘上现在的颜色算要写的差别。 */
export function resolveConflict(draft, slot, picture, keep) {
  if (keep === "device") return setSlotPicture(draft, slot, picture);
  return { ...draft, base: { ...draft.base, keys: { ...draft.base.keys, [slot]: normPicture(picture) } } };
}

/** 写完读回核对：want 和 got 不一样的键码（不亮和黑色算一样）。 */
export const mismatches = (want, got) => changedCodes(normPicture(want), normPicture(got));

/** 存成方案的内容：自定义灯色存这一套的每键颜色和亮度，其余存灯效。 */
export function schemeBody(draft) {
  const c = draft.cur;
  if (c.effect === "custom") return { kind: "keys", keys: { ...(c.keys[c.slot] ?? {}) }, brightness: c.customBright };
  return { kind: "effect", effect: c.effect, color: c.color, period: c.period, bright: c.bright };
}

/** 把方案套进草稿（只是预览，保存才写设备）。单键方案套到草稿正在编辑的那一套上。 */
export function applyScheme(draft, body) {
  if (body.kind === "keys") {
    const c = draft.cur;
    return { ...draft, cur: { ...c, effect: "custom", customBright: body.brightness ?? c.customBright, keys: { ...c.keys, [c.slot]: normPicture(body.keys) } } };
  }
  return edit(draft, { effect: body.effect, color: body.color, period: body.period, bright: body.bright });
}
