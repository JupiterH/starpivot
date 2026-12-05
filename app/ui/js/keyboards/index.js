// 键盘键位：2D 单键编辑器和 3D 键盘模型都从这里取。
// 有键位数据的键盘（layouts.js 里的模板 + 差异）按标准配列画；没有的，按后端给的键盘矩阵画成方格，至少能涂色。
import { LAYOUT_DATA } from "./layouts.js";

/** 1u（一个标准键距）在键位坐标里的长度；键帽比键距小一圈缝。3D 模型按 1u = 41 换算尺寸。 */
export const UNIT = 41;
const GAP_X = 12, GAP_Y = 11;

/** u 为单位的一个键 → 键位坐标（键帽的左上角和宽高）。 */
const toPx = (k) => ({ ...k, x: k.x * UNIT, y: k.y * UNIT, w: k.w * UNIT - GAP_X, h: k.h * UNIT - GAP_Y });

/**
 * 模板的行 → 键（单位 u）：{ name, code, x, y, w, h }。
 * 字符串键码用 codes 给值，没给值的键跳过（例如不同键盘 Fn 的编码不同）。
 */
export function templateKeys(rows, codes = {}) {
  const keys = [];
  let y = 0;
  rows.forEach((row, i) => {
    if (i > 0) y += 1;
    y += row.y ?? 0;
    let x = 0;
    for (const item of row.keys) {
      if (!Array.isArray(item)) { x += item.x ?? 0; continue; }
      const [name, raw, w = 1, h = 1] = item;
      const code = typeof raw === "string" ? codes[raw] : raw;
      if (code) keys.push({ name, code, x, y, w, h });
      x += w;
    }
  });
  return keys;
}

/** 键盘名 → 每个键的位置（键位坐标），旋钮拆成左转、按下、右转三段（knob: true）。没有这把键盘返回 null。 */
export function buildLayout(name, data = LAYOUT_DATA) {
  const kb = data.keyboards[name];
  const base = kb && data.templates[kb.base];
  if (!base) return null;
  const removed = new Set(kb.remove ?? []);
  const keys = templateKeys(base.rows, kb.codes)
    .filter((k) => !removed.has(k.code))
    .concat((kb.add ?? []).map(([name, code, x, y, w = 1, h = 1]) => ({ name, code, x, y, w, h })))
    .map(toPx);
  if (kb.knob) {
    const { x, w, codes } = kb.knob;
    const part = (w * UNIT) / codes.length;
    codes.forEach((code, i) => keys.push({ name: ["旋钮左转", "旋钮按下", "旋钮右转"][i] ?? "旋钮", code, x: x * UNIT + i * part, y: 0, w: part, h: UNIT - GAP_Y, knob: true }));
  }
  return keys;
}

/** 键位数据名（设备的 lighting.layout）→ 键位。 */
export const KEYBOARD_LAYOUTS = Object.fromEntries(Object.keys(LAYOUT_DATA.keyboards).map((n) => [n, buildLayout(n)]));

/** 键码 → 键名（取键位数据里第一个用到它的键），给方格布局的键起名。键盘自己的特殊键码（如 Fn）也算上。 */
const NAMES = new Map();
for (const keys of [...Object.values(KEYBOARD_LAYOUTS), ...Object.values(LAYOUT_DATA.templates).map((t) => templateKeys(t.rows))]) {
  for (const k of keys ?? []) if (!k.knob && !NAMES.has(k.code)) NAMES.set(k.code, k.name);
}
export const keyName = (code) => NAMES.get(code) ?? "·";

/**
 * 没有键位数据时，按键盘矩阵画方格：matrix 是矩阵顺序的键码（0 是空位）。
 * rows > 0 表示矩阵按列排、每列 rows 个位置（例如容源 yc500 每列 6 个，从上到下就是键盘的 6 行），画出来接近实物；
 * 否则每行 16 个依次排。全空的列不画。
 */
export function gridKeys(matrix, rows = 0) {
  const cells = matrix
    .map((code, i) => ({ code, col: rows > 0 ? Math.floor(i / rows) : i % 16, row: rows > 0 ? i % rows : Math.floor(i / 16) }))
    .filter((c) => c.code);
  const cols = [...new Set(cells.map((c) => c.col))].sort((a, b) => a - b);
  return cells.map((c) => toPx({ name: keyName(c.code), code: c.code, x: cols.indexOf(c.col), y: c.row, w: 1, h: 1 }));
}

/** 设备的灯光状态 → 要画的键：有键位数据用它，没有就按矩阵画方格，都没有返回 null。 */
export function keyboardKeys(lighting) {
  if (!lighting) return null;
  return KEYBOARD_LAYOUTS[lighting.layout] ?? (lighting.matrix?.some((c) => c) ? gridKeys(lighting.matrix, lighting.gridRows) : null);
}

/**
 * 旋钮画成一个圆：返回圆心和直径（和键位同一套坐标），没有旋钮返回 null。
 * 旋钮在键位里是左转、按下、右转三段：横向取三段的中点，纵向和最上面一行（F 键）齐平，直径取那一行键高的 1.3 倍。
 */
export function knobOf(keys) {
  const knobs = keys.filter((k) => k.knob);
  const plain = keys.filter((k) => !k.knob);
  if (!knobs.length || !plain.length) return null;
  const x0 = Math.min(...knobs.map((k) => k.x)), x1 = Math.max(...knobs.map((k) => k.x + k.w));
  const topY = Math.min(...plain.map((k) => k.y));
  const top = plain.find((k) => k.y === topY);
  return { cx: (x0 + x1) / 2, cy: top.y + top.h / 2, size: top.h * 1.3 };
}
