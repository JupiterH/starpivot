// 用最小的 DOM 和模拟设备驱动真实编辑器事件，不访问 HID。
import { test } from "node:test";
import assert from "node:assert/strict";
import { setImmediate as settle } from "node:timers/promises";
import { getPainter } from "../ui/js/paint.js";

class Element {
  nodeType = 1;
  children = [];
  dataset = {};
  style = { setProperty() {} };
  classList = { add() {}, remove() {} };
  append(child) { this.children.push(child); }
  replaceChildren() { this.children = []; }
  setAttribute(k, v) { this[k] = v; }
  addEventListener(k, fn) { this[k] = fn; }
  button(text) {
    if (this.children.some((c) => c.text === text) && this.click) return this;
    for (const c of this.children) {
      const found = c.button?.(text);
      if (found) return found;
    }
  }
}

test("读槽期间禁止涂键、整套写入和保存；确认恢复后回读并更新草稿", async (t) => {
  globalThis.window = globalThis;
  globalThis.addEventListener = globalThis.removeEventListener = () => {};
  globalThis.document = {
    createElement: () => new Element(), createTextNode: (text) => ({ text }), querySelector: () => new Element(),
  };
  const { lightEditor, startSession } = await import("../ui/js/lighteditor.js");
  const device = { key: "k", lighting: { live: true, effects: ["custom"], effect: "custom", color: "#ff0000",
    slot: 0, slots: 5, customBright: 3, layout: "nj98", pictures: [], loaded: new Set() } };
  const session = startSession(device);
  session.tab = "slots";
  let finish;
  const firstRead = new Promise((resolve) => { finish = resolve; });
  const events = [];
  const backup = { 7: "#0000ff" };
  const root = lightEditor(device, session, {
    schemes: async () => [], slotNames: async () => [],
    read: async (slot) => { events.push(["read", slot]); return events.length === 1 ? firstRead : backup; },
    run: async (ops) => { for (const op of ops) events.push([op.kind, op.slot]); },
    restore: async (slot) => { events.push(["restore", slot]); return backup; },
  }, { preview() {}, palette: [] });
  t.after(() => { session.dispose(); });
  await settle();
  assert.equal(getPainter(), null);
  assert.equal(root.button("保存").disabled, "");
  assert.equal(root.button("写入槽位").disabled, "");
  await root.button("写入槽位").click();
  assert.deepEqual(events, [["read", 0]]);
  finish({ 7: "#ff0000" });
  await settle();
  assert.ok(getPainter());
  root.button("恢复备份").click();
  assert.deepEqual(events, [["read", 0]]);
  await root.button("确认恢复").click();
  assert.deepEqual(events, [["read", 0], ["custom", 0], ["restore", 0], ["read", 0]]);
  assert.deepEqual(session.draft.base.keys[0], backup);
  assert.deepEqual(session.draft.cur.keys[0], backup);
  assert.deepEqual(session.applied.keys[0], backup);
});
