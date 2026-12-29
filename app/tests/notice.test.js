// 需要用户动手的提示（例如接收器卡住要重新插拔）：详情里的说明和主页卡片的状态行。
import { test } from "node:test";
import assert from "node:assert/strict";
import { cardStatus, fromBackend } from "../ui/js/model.js";

const raw = (o) => ({ key: "families:1", model: "", kind: "keyboard", brand: "", name: "2.4G 键盘", conn: "USB / 2.4G 接收器", online: true,
  battery: { percent: 88, state: "Unknown" }, zones: [], unverified: [], notice: null, ...o });

test("有把握的提示：详情里写全文，主页卡片状态行写短句", () => {
  const d = fromBackend(raw({ notice: { short: "请重新插拔接收器", text: "接收器可能卡住了。" } }), "PC");
  assert.equal(d.note, "接收器可能卡住了。");
  assert.deepEqual(cardStatus(d), { state: "alert", text: "请重新插拔接收器" });
  // 保留下来的离线读数也一样：键盘其实在线，不写「离线」
  assert.equal(cardStatus({ ...d, online: false }).state, "alert");
});

test("没把握的提示：只在详情里说，主页卡片照常", () => {
  const d = fromBackend(raw({ notice: { short: null, text: "可能是还不支持的键盘。" } }), "PC");
  assert.equal(d.note, "可能是还不支持的键盘。");
  assert.equal(cardStatus(d).state, "battery");
});

test("没有提示就没有说明；和「没验证过修改」同时出现时提示在前", () => {
  assert.equal(fromBackend(raw({}), "PC").note, null);
  const d = fromBackend(raw({ notice: { short: null, text: "先看这句。" }, unverified: ["灯效"] }), "PC");
  assert.match(d.note, /^先看这句。灯效在当前连接下/);
});
