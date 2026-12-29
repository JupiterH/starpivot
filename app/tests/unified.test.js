// 「所有设备统一灯光」：谁跟着走、谁单独设置、哪些设备现在该写。
import { test } from "node:test";
import assert from "node:assert/strict";
import { EMPTY, affected, afterSave, canShare, markDone, markOf, pending, restore, roleOf, setOwn, turnOff, turnOn } from "../ui/js/unified.js";

const ALL = ["off", "static", "breathe", "cycle"];
const red = { effect: "static", color: "#ff0000", period: 4000, bright: 100 };
const dev = (key, light = {}, more = {}) => ({ key, online: true, lighting: { effects: ALL, fromDevice: true, ...red, ...light }, ...more });
const mouse = () => dev("mouse");
const keyboard = () => dev("kb", { effects: [...ALL, "custom"], effect: "custom", slot: 0 });
const keys = (list) => list.map((d) => d.key);

test("没开：谁都不用写", () => {
  assert.deepEqual(pending(EMPTY, [mouse(), keyboard()]), []);
  assert.equal(roleOf(EMPTY, mouse()), "off");
});

test("从鼠标打开：鼠标已经是这种灯光，不重写；别的能调灯的设备要写，没有灯的、手柄指示灯不算", () => {
  const m = mouse(), kb = keyboard();
  const pad = { key: "pad", online: true, lighting: { kind: "pad", players: [true] } };
  const m650 = { key: "m650", online: true, lighting: null };
  const devices = [m, kb, pad, m650];
  assert.deepEqual(keys(affected(EMPTY, m, devices)), ["kb"]);
  const U = turnOn(EMPTY, m);
  assert.deepEqual(U.light, red);
  assert.deepEqual(keys(pending(U, devices)), ["kb"]);
  assert.equal(roleOf(U, m), "following");
  assert.equal(roleOf(U, pad), "off");
});

test("读不回灯光的设备：界面上的样子不一定是真的，打开时它自己也写一遍", () => {
  const m = dev("mouse", { fromDevice: false });
  assert.deepEqual(keys(pending(turnOn(EMPTY, m), [m])), ["mouse"]);
});

test("自定义按键不能给别的设备用", () => {
  assert.equal(canShare(keyboard()), false);
  assert.equal(canShare(mouse()), true);
  assert.equal(canShare({ key: "x", lighting: null }), false);
});

test("写过一次就不再写：之后在设备上改了灯光也不会反复改回去", () => {
  const m = mouse(), kb = keyboard();
  let U = turnOn(EMPTY, m);
  U = markDone(U, "kb", markOf(U.light));
  assert.deepEqual(pending(U, [m, kb]), []);
  assert.deepEqual(pending(U, [m, dev("kb", { effect: "cycle" })]), []);
});

test("离线的设备先欠着，连上再写；新接上的设备也跟着", () => {
  const m = mouse(), kb = keyboard();
  const U = turnOn(EMPTY, m);
  assert.deepEqual(pending(U, [m, { ...kb, online: false }]), []);
  assert.equal(roleOf(U, { ...kb, online: false }), "waiting");
  assert.deepEqual(keys(pending(U, [m, kb, dev("new")])), ["kb", "new"]);
});

test("单独设置的设备不跟着走；改回来要写一次", () => {
  const m = mouse(), kb = keyboard();
  let U = setOwn(turnOn(EMPTY, m), "kb", true);
  assert.equal(roleOf(U, kb), "own");
  assert.deepEqual(pending(U, [m, kb]), []);
  // 单独设置的设备存什么都不影响别的设备
  assert.equal(afterSave(U, "kb", { ...red, color: "#00ff00" }), U);
  U = setOwn(U, "kb", false);
  assert.deepEqual(keys(pending(U, [m, kb])), ["kb"]);
});

test("关掉再打开：单独设置的名单还在，打开用的那台除外", () => {
  const m = mouse(), kb = keyboard();
  let U = turnOff(setOwn(setOwn(turnOn(EMPTY, m), "kb", true), "mouse", true));
  assert.deepEqual(pending(U, [m, kb]), []);
  U = turnOn(U, m);
  assert.deepEqual(U.own, { kb: true });
  assert.deepEqual(affected(U, m, [m, kb]), []);
});

test("跟着的设备存了新灯光：成为新的统一灯光，别的设备要跟着换", () => {
  const m = mouse(), kb = dev("kb");
  let U = turnOn(EMPTY, m);
  U = markDone(U, "kb", markOf(U.light));
  U = afterSave(U, "kb", { ...red, effect: "breathe", color: "#0000ff", slot: 2, keys: {} });
  assert.deepEqual(U.light, { effect: "breathe", color: "#0000ff", period: 4000, bright: 100 });
  assert.deepEqual(keys(pending(U, [m, kb])), ["mouse"]);
});

test("存了但写进设备的内容没变（常亮时改了周期）：别的设备不重写", () => {
  const m = mouse(), kb = dev("kb");
  let U = turnOn(EMPTY, m);
  U = afterSave(markDone(U, "kb", markOf(U.light)), "mouse", { ...red, period: 9000 });
  assert.deepEqual(pending(U, [m, kb]), []);
});

test("跟着的键盘存成自定义按键：这把改成单独设置，统一灯光不变", () => {
  const U = afterSave(turnOn(EMPTY, mouse()), "kb", { ...red, effect: "custom", slot: 0 });
  assert.equal(roleOf(U, keyboard()), "own");
  assert.deepEqual(U.light, red);
});

test("设备没有这种灯效：保持原来的，不写", () => {
  const only = dev("old", { effects: ["off", "static"] });
  const m = dev("mouse", { effect: "cycle" });
  assert.deepEqual(affected(EMPTY, m, [m, only]), []);
  const U = turnOn(EMPTY, m);
  assert.equal(roleOf(U, only), "unsupported");
  assert.deepEqual(pending(U, [m, only]), []);
});

test("写到一半统一灯光又变了、或关掉了：旧的标记不算数", () => {
  const m = mouse(), kb = keyboard();
  let U = turnOn(EMPTY, m);
  const old = markOf(U.light);
  U = afterSave(U, "mouse", { ...red, color: "#00ff00" });
  U = markDone(U, "kb", old);
  assert.deepEqual(keys(pending(U, [m, kb])), ["kb"]);
  const off = turnOff(U);
  assert.equal(markDone(off, "kb", old), off);
});

test("存储里的状态缺了或坏了：当成没开，不会拿坏的灯光去写设备", () => {
  assert.deepEqual(restore(undefined), EMPTY);
  assert.equal(restore({ on: true }).on, false);
  assert.equal(restore({ on: true, light: { effect: "custom" } }).on, false);
  assert.equal(restore({ on: true, light: { effect: "static" } }).on, false);
  const U = turnOn(EMPTY, mouse());
  assert.deepEqual(restore(JSON.parse(JSON.stringify(U))), U);
});
