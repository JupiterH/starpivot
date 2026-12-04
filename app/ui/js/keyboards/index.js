// 键盘键位数据的登记处：2D 单键编辑器和 3D 键盘模型都从这里取。
import { NJ98 } from "./nj98.js";

/** 键位数据名（设备的 lighting.layout）→ 键位表。 */
export const KEYBOARD_LAYOUTS = { nj98: NJ98 };

/** 键位表 → 键列表：{ name, code, x, y, w, h, knob }，y 取正（原数据向下为负）。 */
export function keysOf(layout) {
  return layout.map(([name, code, x, y, w, h, knob]) => ({ name, code, x, y: Math.abs(y), w, h, knob }));
}

/**
 * 旋钮画成一个圆：返回圆心和直径（和键位同一套坐标），没有旋钮返回 null。
 * 键位数据把旋钮拆成左转、按下、右转三个细长区域，纵向一直延伸到数字行，按它们的范围画会压住数字行的键；
 * 实物旋钮和最上面一行（F 键）齐平：横向取三个区域的中点，纵向对齐最上面一行，直径取那一行键高的 1.3 倍。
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
