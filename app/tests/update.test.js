// 软件更新卡片：后端给的状态 → 显示的文字和按钮。
import { test } from "node:test";
import assert from "node:assert/strict";
import { checkedAt, hasUpdate, updateView } from "../ui/js/update.js";

const now = new Date(2026, 11, 29, 15, 0);
const at = (...a) => Math.floor(new Date(...a).getTime() / 1000);
const idle = { current: "0.1.0", phase: "idle", found: null, installable: false, checked_at: null, percent: null, error: null };
const found = { version: "0.2.0", prerelease: false };
const acts = (s) => updateView(s, now).buttons.map((b) => b.act);

test("没有新版本：显示已是最新和检查时间，只能再查一次", () => {
  const s = { ...idle, checked_at: at(2026, 11, 29, 9, 5) };
  assert.equal(updateView(s, now).text, "已是最新版本（今天 09:05 检查）");
  assert.deepEqual(acts(s), ["check"]);
  assert.equal(hasUpdate(s), false);
});

test("还没查过：不说已是最新", () => {
  assert.equal(updateView(idle, now).text, "还没有检查过更新");
  assert.equal(hasUpdate(null), false);
});

test("有新版本：可以直接更新，也能看更新说明", () => {
  const s = { ...idle, found, installable: true };
  assert.equal(updateView(s, now).text, "有新版本 0.2.0");
  assert.deepEqual(acts(s), ["install", "page"]);
  assert.equal(hasUpdate(s), true);
});

test("预发布版本标明是预发布", () => {
  assert.equal(updateView({ ...idle, found: { ...found, version: "0.2.0-1", prerelease: true } }, now).text, "有新版本 0.2.0-1（预发布）");
});

test("不能在应用里更新时只给下载页面", () => {
  const v = updateView({ ...idle, found }, now);
  assert.deepEqual(v.buttons, [{ act: "page", label: "打开下载页面" }]);
});

test("检查、下载、安装时没有按钮，下载显示进度", () => {
  for (const phase of ["checking", "downloading", "installing"]) {
    const v = updateView({ ...idle, found, installable: true, phase, percent: 45 }, now);
    assert.deepEqual([v.busy, v.buttons.length], [true, 0], phase);
  }
  assert.equal(updateView({ ...idle, found, phase: "downloading", percent: 45 }, now).text, "正在下载 0.2.0 45%");
  assert.equal(updateView({ ...idle, found, phase: "downloading" }, now).text, "正在下载 0.2.0…");
});

test("失败：写出原因，按钮还在，可以重试", () => {
  const check = updateView({ ...idle, error: "检查失败：连不上 GitHub" }, now);
  assert.deepEqual([check.text, check.error], ["检查失败：连不上 GitHub", true]);
  assert.equal(check.buttons[0].act, "check");
  assert.deepEqual(acts({ ...idle, found, installable: true, error: "更新失败：下载中断" }), ["install", "page"]);
});

test("检查时间：不是今天的写日期", () => {
  assert.equal(checkedAt(at(2026, 11, 28, 23, 59), now), "12月28日 23:59");
});
