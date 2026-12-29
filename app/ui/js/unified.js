// 「所有设备统一灯光」（纯函数，不碰设备也不碰界面）。main.js 存着状态，按这里算出来的结果写设备。
//
// 状态 U：
//   { on,      开着没有
//     light,   统一的灯光 { effect, color, period, bright }（整台设备的灯效；自定义按键灯色每把键盘不一样，不能统一）
//     own,     单独设置的设备 { 设备 key: true }，不跟着统一灯光走
//     done }   已经换成这种灯光的设备 { 设备 key: 灯光标记 }，换过的不再重复写
//
// 换过一次就不再管：之后在键盘上用快捷键、或用别的软件改了灯光，星枢不会反复改回去。
// 离线的设备先欠着（done 里没有它的当前标记），连上以后再写。
import { effectOf } from "./model.js";

export const EMPTY = { on: false, light: null, own: {}, done: {} };

/** 灯光状态里能给别的设备用的部分。 */
const lightOf = (L) => ({ effect: L.effect, color: L.color, period: L.period, bright: L.bright });
/** 灯光标记：写进设备的内容一样，标记就一样。 */
export const markOf = (light) => JSON.stringify(effectOf(light));

/** 灯能不能从星枢里改（手柄的指示灯、没验证过写入的设备不算）。 */
const adjustable = (d) => !!d.lighting?.effects?.length && d.lighting.kind !== "pad";
/** 现在的灯光能不能给别的设备用：自定义按键不能。 */
export const canShare = (d) => adjustable(d) && d.lighting.effect !== "custom";
/** 这台设备有没有统一的那种灯效。 */
const supports = (d, light) => d.lighting.effects.includes(light.effect);

/**
 * 一台设备和统一灯光的关系：
 * off 没开；own 单独设置；unsupported 没有这种灯效，保持原来的；waiting 离线或还没写成，之后再换；following 已经跟着。
 */
export function roleOf(U, d) {
  if (!U.on || !adjustable(d)) return "off";
  if (U.own[d.key]) return "own";
  if (!supports(d, U.light)) return "unsupported";
  return U.done[d.key] === markOf(U.light) ? "following" : "waiting";
}

/** 从这台设备打开统一灯光的话，会改到哪些别的设备（开之前列给用户看）。 */
export const affected = (U, d, devices) =>
  devices.filter((x) => x.key !== d.key && adjustable(x) && !U.own[x.key] && supports(x, d.lighting));

/** 打开：用这台设备现在的灯光。这台自己不再算「单独设置」，别的设备原来的单独设置留着。 */
export function turnOn(U, d) {
  const light = lightOf(d.lighting);
  const own = { ...U.own };
  delete own[d.key];
  // 读不回灯光的设备，界面上的样子只是上次设的，不一定真是这样：不算换过，跟着一起写一遍
  return { on: true, light, own, done: d.lighting.fromDevice || d.demo ? { [d.key]: markOf(light) } : {} };
}

/** 关掉：设备保持现在的灯光，单独设置的名单留着，下次打开还用。 */
export const turnOff = (U) => ({ ...U, on: false, done: {} });

/** 一台设备改成单独设置，或改回跟着统一灯光（改回后它是 waiting，要写一次）。 */
export function setOwn(U, key, own) {
  const next = { ...U, own: { ...U.own }, done: { ...U.done } };
  delete next.done[key];
  if (own) next.own[key] = true; else delete next.own[key];
  return next;
}

/**
 * 在灯光编辑器里存了一台设备的灯光以后：
 * - 跟着统一灯光的设备：新灯光就是新的统一灯光，别的设备跟着换；
 * - 存成自定义按键：没法给别的设备用，这台改成单独设置；
 * - 单独设置的设备：只影响它自己。
 */
export function afterSave(U, key, cur) {
  if (!U.on || U.own[key]) return U;
  if (cur.effect === "custom") return setOwn(U, key, true);
  const light = lightOf(cur), mark = markOf(light);
  // 写进设备的内容没变的话，换过的设备不用重写
  return { ...U, light, done: { ...(mark === markOf(U.light) ? U.done : {}), [key]: mark } };
}

/** 现在该写的设备：跟着统一灯光、在线、还没换成的。 */
export const pending = (U, devices) => devices.filter((d) => d.online !== false && roleOf(U, d) === "waiting");

/** 记下一台设备已经换成 mark 这种灯光（写的过程中统一灯光又变了的话，标记对不上，会再写一次）。 */
export const markDone = (U, key, mark) => (U.on ? { ...U, done: { ...U.done, [key]: mark } } : U);

/** 从存储里读出来的状态：缺的、坏的部分按没开处理。 */
export function restore(saved) {
  if (!saved || typeof saved !== "object") return EMPTY;
  const map = (m) => (m && typeof m === "object" ? m : {});
  let ok = false;
  try { ok = !!saved.light && !!effectOf(saved.light); } catch { /* 灯光坏了 */ }
  return { on: !!saved.on && ok, light: ok ? saved.light : null, own: map(saved.own), done: map(saved.done) };
}
