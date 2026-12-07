// 色板的小工具（纯函数）：HEX 输入、最近用过的颜色。

/** "#ff88aa"、"ff88aa"、"f8a"（大小写、首尾空白都行）→ "#ff88aa"；认不出返回 null。 */
export function parseHex(text) {
  const m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(String(text ?? "").trim());
  if (!m) return null;
  const h = m[1].length === 3 ? [...m[1]].map((c) => c + c).join("") : m[1];
  return "#" + h.toLowerCase();
}

/** 最近用过的颜色：新的放最前面，不重复，最多 max 个。 */
export function pushRecent(list, color, max = 10) {
  const c = color.toLowerCase();
  return [c, ...list.filter((x) => x.toLowerCase() !== c)].slice(0, max);
}
