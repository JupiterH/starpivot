// 灯光编辑的草稿：改动先放在草稿里，点「保存」才算出要写进设备的内容；读回的颜色和草稿冲突时不直接覆盖。
// 还有单键选择（整排、反选、油漆桶、拖选）和色板（HEX 输入、最近用过的颜色）。
import { test } from "node:test";
import assert from "node:assert/strict";
import {
  openDraft, edit, paintKeys, isDirty, writePlan, revertPlan, readBack, resolveConflict, mismatches,
  schemeBody, applyScheme, setSlotPicture,
} from "../ui/js/lightdraft.js";
import { rowOf, invert, bucket, inBox } from "../ui/js/keysel.js";
import { parseHex, pushRecent } from "../ui/js/palette.js";

// 一台键盘的灯光状态（和 model.js fromBackend 给的一样），正在用第 1 套（slot 0）
const keyboard = () => ({
  effects: ["off", "static", "breathe", "cycle", "custom"], effect: "custom", color: "#ec9bbd", period: 4000, bright: 100,
  live: true, slot: 0, slots: 5, customBright: 3,
  pictures: [{ 41: "#ff0000", 30: "#00ff00" }, {}, {}, {}, {}], loaded: new Set([0]),
});
// 一只鼠标：只有灯效
const mouse = () => ({ effects: ["off", "static", "breathe", "cycle"], effect: "static", color: "#ff0000", period: 4000, bright: 100 });

test("刚打开的草稿没有改动，算不出要写的东西", () => {
  for (const L of [keyboard(), mouse()]) {
    const d = openDraft(L);
    assert.equal(isDirty(d), false);
    assert.deepEqual(writePlan(d), []);
  }
});

test("草稿和灯光状态互不影响：改草稿不改设备的状态", () => {
  const L = keyboard();
  const d = paintKeys(edit(openDraft(L), { color: "#000000" }), [41], "#0000ff");
  assert.equal(L.color, "#ec9bbd");
  assert.equal(L.pictures[0][41], "#ff0000");
  assert.equal(d.cur.color, "#000000");
});

test("改灯效、颜色：保存时写一次灯效；改回原样就不算改动", () => {
  let d = edit(openDraft(mouse()), { effect: "breathe", color: "#00ff00", period: 6000 });
  assert.equal(isDirty(d), true);
  assert.deepEqual(writePlan(d), [{ kind: "effect", effect: { kind: "breathe", rgb: [0, 255, 0], period_ms: 6000, intensity: 100 } }]);
  d = edit(d, { effect: "static", color: "#FF0000", period: 4000 }); // 大小写不同也是同一个颜色
  assert.equal(isDirty(d), false);
  assert.deepEqual(writePlan(d), []);
});

test("只改呼吸的周期也要写；常亮的亮度按比例缩放进颜色", () => {
  const d = edit(openDraft(mouse()), { bright: 50 });
  assert.deepEqual(writePlan(d), [{ kind: "effect", effect: { kind: "static", rgb: [128, 0, 0] } }]);
});

test("涂键：只写改了的键，擦掉的键写成黑色（不亮）", () => {
  let d = openDraft(keyboard());
  d = paintKeys(d, [41, 42], "#0000ff");
  d = paintKeys(d, [30], null);
  d = paintKeys(d, [42], null); // 涂了又擦：和原来一样（原来就不亮），不用写
  assert.deepEqual(writePlan(d), [{ kind: "keys", slot: 0, colors: [{ code: 30, rgb: [0, 0, 0] }, { code: 41, rgb: [0, 0, 255] }] }]);
});

test("换一套、调自定义灯色的亮度：先切到那一套，再写那一套的键", () => {
  let d = openDraft(keyboard());
  d = setSlotPicture(d, 2, { 4: "#ffffff" });
  d = edit(d, { slot: 2, customBright: 4 });
  d = paintKeys(d, [4], "#ff0000");
  assert.deepEqual(writePlan(d), [
    { kind: "custom", slot: 2, brightness: 4 },
    { kind: "keys", slot: 2, colors: [{ code: 4, rgb: [255, 0, 0] }] },
  ]);
});

test("改了两套的键：每一套都先切过去再写（写完能读回核对），最后停在选中的那一套", () => {
  let d = openDraft(keyboard());
  d = paintKeys(d, [41], "#123456");
  d = setSlotPicture(d, 1, {});
  d = edit(d, { slot: 1 });
  d = paintKeys(d, [4], "#ffffff");
  assert.deepEqual(writePlan(d), [
    { kind: "custom", slot: 0, brightness: 3 },
    { kind: "keys", slot: 0, colors: [{ code: 41, rgb: [0x12, 0x34, 0x56] }] },
    { kind: "custom", slot: 1, brightness: 3 },
    { kind: "keys", slot: 1, colors: [{ code: 4, rgb: [255, 255, 255] }] },
  ]);
});

test("从自定义灯色换成常亮：只写灯效", () => {
  const d = edit(openDraft(keyboard()), { effect: "static" });
  assert.deepEqual(writePlan(d), [{ kind: "effect", effect: { kind: "static", rgb: [0xec, 0x9b, 0xbd] } }]);
});

test("从常亮换成自定义灯色：切到那一套", () => {
  const L = { ...keyboard(), effect: "static" };
  const d = edit(openDraft(L), { effect: "custom" });
  assert.deepEqual(writePlan(d), [{ kind: "custom", slot: 0, brightness: 3 }]);
});

test("取消（同时在设备上预览时）：算出把设备恢复原样要写的内容", () => {
  let d = openDraft(keyboard());
  d = paintKeys(d, [41], "#0000ff");
  d = edit(d, { customBright: 1 });
  assert.deepEqual(revertPlan(d), [
    { kind: "custom", slot: 0, brightness: 3 },
    { kind: "keys", slot: 0, colors: [{ code: 41, rgb: [255, 0, 0] }] },
  ]);
  assert.deepEqual(revertPlan(openDraft(mouse())), []);
});

test("读回：和打开时一样就什么都不做；草稿没改过就直接换成键盘上的", () => {
  const d = openDraft(keyboard());
  assert.equal(readBack(d, 0, { 41: "#FF0000", 30: "#00ff00" }).status, "same");
  const r = readBack(d, 0, { 41: "#ffffff" });
  assert.equal(r.status, "adopted");
  assert.deepEqual(r.draft.cur.keys[0], { 41: "#ffffff" });
  assert.equal(isDirty(r.draft), false);
});

test("读回的颜色和草稿冲突（键盘被别的软件改了、草稿里也有改动）：提示，不直接覆盖", () => {
  const d = paintKeys(openDraft(keyboard()), [30], "#0000ff");
  const r = readBack(d, 0, { 41: "#ffffff" });
  assert.equal(r.status, "conflict");
  assert.equal(r.draft, d); // 草稿原封不动
  // 选「用键盘上的」：丢掉这一套的改动
  const dev = resolveConflict(d, 0, { 41: "#ffffff" }, "device");
  assert.deepEqual(dev.cur.keys[0], { 41: "#ffffff" });
  assert.equal(isDirty(dev), false);
  // 选「保留我的」：草稿不变，但保存时按键盘上现在的颜色算差别
  const mine = resolveConflict(d, 0, { 41: "#ffffff" }, "mine");
  assert.deepEqual(mine.cur.keys[0], { 41: "#ff0000", 30: "#0000ff" });
  assert.deepEqual(writePlan(mine), [{ kind: "keys", slot: 0, colors: [{ code: 30, rgb: [0, 0, 255] }, { code: 41, rgb: [255, 0, 0] }] }]);
});

test("还没读过的那一套读回来：直接放进草稿", () => {
  const r = readBack(openDraft(keyboard()), 3, { 5: "#00ff00" });
  assert.equal(r.status, "adopted");
  assert.deepEqual(r.draft.cur.keys[3], { 5: "#00ff00" });
});

test("写完读回核对：列出没写对的键（不亮和黑色算一样）", () => {
  const want = { 41: "#ff0000", 30: "#000000", 4: "#00ff00" };
  assert.deepEqual(mismatches(want, { 41: "#FF0000", 4: "#00ff00" }), []);
  assert.deepEqual(mismatches(want, { 41: "#ff0000", 4: "#00fe00", 5: "#111111" }), [4, 5]);
});

test("存为方案、套用方案：键盘存每键颜色和亮度，鼠标存灯效", () => {
  const kb = paintKeys(openDraft(keyboard()), [4], "#ffffff");
  const body = schemeBody(kb);
  assert.deepEqual(body, { kind: "keys", keys: { 41: "#ff0000", 30: "#00ff00", 4: "#ffffff" }, brightness: 3 });
  // 套到另一套上：草稿那一套的颜色换成方案的，灯效变成自定义
  const other = applyScheme(edit(setSlotPicture(openDraft({ ...keyboard(), effect: "static" }), 1, {}), { slot: 1 }), body);
  assert.equal(other.cur.effect, "custom");
  assert.deepEqual(other.cur.keys[1], body.keys);
  assert.equal(other.cur.customBright, 3);

  const m = edit(openDraft(mouse()), { effect: "breathe", period: 6000 });
  const mb = schemeBody(m);
  assert.deepEqual(mb, { kind: "effect", effect: "breathe", color: "#ff0000", period: 6000, bright: 100 });
  assert.deepEqual(applyScheme(openDraft(mouse()), mb).cur, m.cur);
});

// ---------- 单键选择 ----------
// 一小块键盘（键位坐标，1u = 41）：第一行 Q W E，第二行 A S（S 比 A 窄一点），右边隔得远的一个键 P
const KEYS = [
  { code: 20, name: "Q", x: 0, y: 0, w: 29, h: 30 },
  { code: 26, name: "W", x: 41, y: 0, w: 29, h: 30 },
  { code: 8, name: "E", x: 82, y: 0, w: 29, h: 30 },
  { code: 4, name: "A", x: 10, y: 41, w: 29, h: 30 },
  { code: 22, name: "S", x: 51, y: 41, w: 29, h: 30 },
  { code: 19, name: "P", x: 400, y: 0, w: 29, h: 30 },
];

test("整排：同一行的键（按键的上下位置算）", () => {
  assert.deepEqual(rowOf(KEYS, 26).sort((a, b) => a - b), [8, 19, 20, 26]);
  assert.deepEqual(rowOf(KEYS, 4).sort((a, b) => a - b), [4, 22]);
});

test("反选：没选中的变成选中", () => {
  assert.deepEqual([...invert(new Set([20, 4]), KEYS)].sort((a, b) => a - b), [8, 19, 22, 26]);
});

test("油漆桶：从点的键开始，挨着的、颜色一样的键连成一片（隔得远的不算）", () => {
  const pic = { 20: "#ff0000", 26: "#FF0000", 4: "#ff0000", 22: "#00ff00", 19: "#ff0000" };
  assert.deepEqual(bucket(KEYS, pic, 20).sort((a, b) => a - b), [4, 20, 26]);
  // 不亮的键也算一种颜色
  assert.deepEqual(bucket(KEYS, pic, 8), [8]);
});

test("拖选：框到的键（碰到就算）", () => {
  assert.deepEqual(inBox(KEYS, { x0: 30, y0: 20, x1: 60, y1: 50 }).sort((a, b) => a - b), [4, 22, 26]);
  // 从右下往左上拖也一样
  assert.deepEqual(inBox(KEYS, { x0: 60, y0: 50, x1: 30, y1: 20 }).sort((a, b) => a - b), [4, 22, 26]);
});

// ---------- 色板 ----------
test("HEX 输入：带不带 #、三位或六位、大小写都认；认不出返回 null", () => {
  assert.equal(parseHex("#FF88aa"), "#ff88aa");
  assert.equal(parseHex(" f8a "), "#ff88aa");
  assert.equal(parseHex("ff88aa"), "#ff88aa");
  for (const bad of ["", "#ff88a", "gg0000", "#12345678", "red"]) assert.equal(parseHex(bad), null);
});

test("最近用过的颜色：新的放最前面，不重复，最多留 10 个", () => {
  let r = [];
  for (let i = 0; i < 12; i++) r = pushRecent(r, `#0000${i.toString(16).padStart(2, "0")}`);
  assert.equal(r.length, 10);
  assert.equal(r[0], "#00000b");
  r = pushRecent(r, "#00000A");
  assert.equal(r[0], "#00000a");
  assert.equal(r.filter((c) => c === "#00000a").length, 1);
});

// ---------- 设备读回的灯效 ----------
import { lightFromDevice } from "../ui/js/model.js";

test("读回的灯效和星枢上次设的一样：用上次存的（常亮的亮度缩进了颜色，读回来分不出）", () => {
  const saved = { effect: "static", color: "#ff0000", period: 4000, bright: 50 };
  assert.deepEqual(lightFromDevice(saved, { kind: "static", rgb: [128, 0, 0] }), { effect: "static", color: "#ff0000", period: 4000, bright: 50 });
});

test("读回的灯效和上次存的不一样（被别的软件改了）：按设备上的", () => {
  const saved = { effect: "static", color: "#ff0000", period: 4000, bright: 50 };
  assert.deepEqual(lightFromDevice(saved, { kind: "static", rgb: [0, 0, 255] }), { effect: "static", color: "#0000ff", period: 4000, bright: 100 });
  assert.deepEqual(lightFromDevice(saved, { kind: "breathe", rgb: [0, 255, 0], period_ms: 6000, intensity: 80 }),
    { effect: "breathe", color: "#00ff00", period: 6000, bright: 80 });
  assert.deepEqual(lightFromDevice(saved, { kind: "cycle", period_ms: 8000, intensity: 0 }), { effect: "cycle", color: "#ff0000", period: 8000, bright: 100 });
  assert.deepEqual(lightFromDevice(saved, { kind: "off" }), { effect: "off", color: "#ff0000", period: 4000, bright: 50 });
});

test("不从键盘读灯色的设备（演示设备）：本地记着的每一套都进草稿，涂一个键不会冲掉别的键", () => {
  const L = { ...keyboard(), live: undefined, loaded: undefined };
  const d = paintKeys(openDraft(L), [4], "#0000ff");
  assert.deepEqual(d.cur.keys[0], { 41: "#ff0000", 30: "#00ff00", 4: "#0000ff" });
  assert.deepEqual(Object.keys(d.base.keys).sort(), ["0", "1", "2", "3", "4"]);
});

test("以常亮进入，预览两套单键颜色后取消，先还原两套再恢复常亮", () => {
  let d = openDraft({ ...keyboard(), effect: "static" });
  d = paintKeys(edit(d, { effect: "custom" }), [41], "#0000ff");
  d = setSlotPicture(d, 1, {});
  d = paintKeys(edit(d, { slot: 1 }), [7], "#abcdef");
  assert.deepEqual(revertPlan(d), [
    { kind: "custom", slot: 0, brightness: 3 },
    { kind: "keys", slot: 0, colors: [{ code: 41, rgb: [255, 0, 0] }] },
    { kind: "custom", slot: 1, brightness: 3 },
    { kind: "keys", slot: 1, colors: [{ code: 7, rgb: [0, 0, 0] }] },
    { kind: "effect", effect: { kind: "static", rgb: [236, 155, 189] } },
  ]);
});

test("迟到的首次读回不能覆盖用户已经涂过或清空的草稿", () => {
  for (const color of ["#0000ff", null]) {
    const d = paintKeys(edit(openDraft(keyboard()), { slot: 2 }), [7], color);
    const result = readBack(d, 2, { 7: "#ff0000" });
    assert.equal(result.status, "conflict");
    assert.equal(result.draft, d);
    assert.deepEqual(resolveConflict(d, 2, { 7: "#ff0000" }, "mine").base.keys[2], { 7: "#ff0000" });
  }
});
