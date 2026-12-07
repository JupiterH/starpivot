// 单键编辑的选择工具（纯函数）：整排、反选、油漆桶、拖选。键用键位坐标（keyboards/index.js，1u = 41）。

/** 键帽之间的缝（横 12、竖 11）多留一点：两个键的间距不超过它就算挨着。 */
const TOUCH = 14;
const plain = (keys) => keys.filter((k) => !k.knob);

/** 和这个键同一行的键（上沿相差不到半个键距；两行高的键按它的上沿算）。 */
export function rowOf(keys, code) {
  const k0 = keys.find((k) => k.code === code);
  if (!k0) return [];
  return plain(keys).filter((k) => Math.abs(k.y - k0.y) < 41 / 2).map((k) => k.code);
}

/** 反选：没选中的键。 */
export function invert(selected, keys) {
  return new Set(plain(keys).map((k) => k.code).filter((c) => !selected.has(c)));
}

const touches = (a, b) => a.x - TOUCH < b.x + b.w && b.x - TOUCH < a.x + a.w && a.y - TOUCH < b.y + b.h && b.y - TOUCH < a.y + a.h;
const colorOf = (pic, code) => (pic[code] ?? "#000000").toLowerCase();

/** 油漆桶：从这个键开始，挨着的、颜色一样的键连成的一片（不亮也算一种颜色）。 */
export function bucket(keys, picture, code) {
  const all = plain(keys);
  const start = all.find((k) => k.code === code);
  if (!start) return [];
  const color = colorOf(picture, code);
  const seen = new Set([code]);
  const todo = [start];
  while (todo.length) {
    const k = todo.pop();
    for (const n of all) {
      if (!seen.has(n.code) && colorOf(picture, n.code) === color && touches(k, n)) { seen.add(n.code); todo.push(n); }
    }
  }
  return [...seen];
}

/** 拖选：框（两个角，顺序不限）碰到的键。 */
export function inBox(keys, { x0, y0, x1, y1 }) {
  const [l, r, t, b] = [Math.min(x0, x1), Math.max(x0, x1), Math.min(y0, y1), Math.max(y0, y1)];
  return plain(keys).filter((k) => k.x < r && k.x + k.w > l && k.y < b && k.y + k.h > t).map((k) => k.code);
}
