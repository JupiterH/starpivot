// 灯光方案和键盘各套的名字：在星枢里存在后端（数据目录的 light-schemes.json），
// 浏览器预览和演示设备存在本地（localStorage），用法一样。
import * as api from "./api.js";
import * as store from "./store.js";

const local = (demo) => !api.inApp || demo;
const MAX_NAME = 40;
const clean = (name) => [...String(name ?? "").trim()].slice(0, MAX_NAME).join("");

/** 全部方案：[{ id, name, layout, body, created }]。 */
export function list(demo) {
  return local(demo) ? Promise.resolve(store.get("schemes") ?? []) : api.listSchemes();
}

export async function create(demo, name, layout, body) {
  if (!local(demo)) return api.createScheme(name, layout, body);
  const n = clean(name);
  if (!n) throw new Error("方案名不能为空");
  const all = store.get("schemes") ?? [];
  const next = (store.get("schemeNext") ?? 0) + 1;
  const s = { id: `s${next}`, name: n, layout, body, created: Math.floor(Date.now() / 1000) };
  store.set("schemeNext", next);
  store.set("schemes", [...all, s]);
  return s;
}

export async function rename(demo, id, name) {
  if (!local(demo)) return api.renameScheme(id, name);
  const n = clean(name);
  if (!n) throw new Error("方案名不能为空");
  store.set("schemes", (store.get("schemes") ?? []).map((s) => (s.id === id ? { ...s, name: n } : s)));
}

export async function remove(demo, id) {
  if (!local(demo)) return api.deleteScheme(id);
  store.set("schemes", (store.get("schemes") ?? []).filter((s) => s.id !== id));
}

/** 读到过的套名（灯光页的摘要用，不用等后端）。 */
const nameCache = new Map();
export const cachedSlotNames = (key) => nameCache.get(key) ?? [];
export const hasSlotNames = (key) => nameCache.has(key);

/** 一台键盘各套的名字（按套号，没起名的是 null）。 */
export async function slotNames(demo, key) {
  const names = local(demo) ? store.get("slotNames")?.[key] ?? [] : await api.slotNames(key);
  nameCache.set(key, names);
  return names;
}

export async function setSlotName(demo, key, slot, name) {
  if (!local(demo)) return api.setSlotName(key, slot, name);
  const names = [...(store.get("slotNames")?.[key] ?? [])];
  while (names.length <= slot) names.push(null);
  names[slot] = clean(name) || null;
  store.patchMap("slotNames", key, names);
}
