// 主页设备卡片网格、设备页详情卡片展开时模型往左收的位置，以及卡片上的状态文字。
import { test } from "node:test";
import assert from "node:assert/strict";
import { cardGrid, detailShift } from "../ui/js/layouts/geometry.js";
import { cardStatus } from "../ui/js/model.js";

const GAP = 16;

/** 排出来的网格不超出给定的宽高（不会出滚动条），并且放得下所有设备。 */
function fits(g, n, width, height) {
  assert.ok(g.cols * g.rows >= n, `${g.cols}×${g.rows} 放不下 ${n} 台`);
  assert.ok(g.cols * g.cardW + (g.cols - 1) * GAP <= width + 0.01, `宽 ${g.cols}×${g.cardW} 超出 ${width}`);
  assert.ok(g.rows * g.cardH + (g.rows - 1) * GAP <= height + 0.01, `高 ${g.rows}×${g.cardH} 超出 ${height}`);
}

// 两种要实测的窗口尺寸下，主页网格区域大约的宽高（窗口减去标题栏、页头和边距）
const BIG = { width: 1124, height: 640 };   // 1180×780
const SMALL = { width: 904, height: 500 };  // 960×640

test("1 到 12 台设备、两种窗口尺寸：网格都不超出区域，设备都放得下", () => {
  for (const area of [BIG, SMALL]) {
    for (let n = 1; n <= 12; n++) fits(cardGrid({ count: n, ...area }), n, area.width, area.height);
  }
});

test("只有 1 台：一张卡片，不会撑满整个窗口", () => {
  const g = cardGrid({ count: 1, ...BIG });
  assert.equal(g.cols, 1);
  assert.equal(g.rows, 1);
  assert.ok(g.cardW < BIG.width / 2, `卡片宽 ${g.cardW}，太大了`);
});

test("4 台在大窗口里排成一行", () => {
  const g = cardGrid({ count: 4, ...BIG });
  assert.deepEqual([g.cols, g.rows], [4, 1]);
});

test("5 台不排成 4+1：每行数量尽量平均", () => {
  const g = cardGrid({ count: 5, ...BIG });
  assert.equal(g.rows, 2);
  assert.equal(g.cols, 3);
});

test("7 台在小窗口里排两行，每张卡片的图片还看得清（不被压成一条）", () => {
  const g = cardGrid({ count: 7, ...SMALL });
  assert.equal(g.rows, 2);
  assert.equal(g.cols, 4);
  assert.ok(g.imgH >= 100, `图片只有 ${g.imgH}px 高`);
});

test("12 台在小窗口：卡片不会窄到名字和预计时长都显示不全（宁可图片小一点）", () => {
  const g = cardGrid({ count: 12, ...SMALL });
  assert.ok(g.cardW >= 170, `卡片只有 ${g.cardW}px 宽`);
  fits(g, 12, SMALL.width, SMALL.height);
});

test("图片区域 = 卡片减去文字和内边距，随卡片一起缩放", () => {
  const big = cardGrid({ count: 2, ...BIG }), small = cardGrid({ count: 6, ...SMALL });
  for (const g of [big, small]) {
    assert.ok(g.imgW > 0 && g.imgH > 0);
    assert.ok(g.imgW < g.cardW && g.imgH < g.cardH);
  }
  assert.ok(small.imgH < big.imgH);
});

test("区域太小（窗口最小时）也不会排出负数尺寸", () => {
  const g = cardGrid({ count: 12, width: 300, height: 200 });
  assert.ok(g.cardW > 0 && g.cardH > 0 && g.imgW >= 0 && g.imgH >= 0);
  fits(g, 12, 300, 200);
});

// 设备页：页宽 1124（左右各留 28），左右箭头各 50 宽，详情卡片 420 宽、离右边 28、和模型之间隔 20
const PAGE = { pageW: 1180, padX: 28, arrowW: 50, panelW: 420, gap: 20 };

test("详情卡片展开：模型移到卡片左边那块空地的正中", () => {
  const s = detailShift({ ...PAGE, figureW: 380 });
  const left = PAGE.padX + PAGE.arrowW;                                         // 左箭头右边
  const right = PAGE.pageW - PAGE.padX - PAGE.panelW - PAGE.gap - PAGE.arrowW;  // 右箭头挪到卡片左边后的左沿
  assert.equal(PAGE.pageW / 2 + s.dx, (left + right) / 2);
  assert.equal(s.k, 1); // 放得下就不缩
});

test("右箭头挪到详情卡片左边，不被卡片盖住", () => {
  const s = detailShift({ ...PAGE, figureW: 380 });
  const arrowRight = PAGE.pageW - PAGE.padX + s.arrowDx;
  assert.equal(arrowRight, PAGE.pageW - PAGE.padX - PAGE.panelW - PAGE.gap);
});

test("模型比空地宽（小窗口里的键盘）：缩小到放得下", () => {
  const p = { ...PAGE, pageW: 960, panelW: 346 };
  const s = detailShift({ ...p, figureW: 620 });
  const free = p.pageW - 2 * p.padX - 2 * p.arrowW - p.panelW - p.gap;
  assert.ok(s.k < 1);
  assert.ok(620 * s.k <= free, `缩到 ${620 * s.k}，空地只有 ${free}`);
});

// 卡片上的状态行
const dev = (o) => ({ key: "k", label: "鼠标", online: true, battery: { pct: 53, charging: false }, eta: null, ...o });

test("状态行：正在用电池，显示预计时长", () => {
  const s = cardStatus(dev({ eta: { minutes: 21 * 60, charging: false, current: true } }));
  assert.equal(s.state, "battery");
  assert.equal(s.text, "预计还能用约 21 小时");
});

test("状态行：按平均速度估的时长不带括号里的说明（卡片放不下）", () => {
  const s = cardStatus(dev({ eta: { minutes: 3 * 1440, charging: false, current: false } }));
  assert.equal(s.text, "预计还能用约 3 天");
});

test("状态行：充电中，带充满时间", () => {
  const s = cardStatus(dev({ battery: { pct: 40, charging: true }, eta: { minutes: 40, charging: true } }));
  assert.equal(s.state, "charging");
  assert.equal(s.text, "充电中 · 约 40 分钟充满");
});

test("状态行：没有电量读数的设备写「有线连接」", () => {
  const s = cardStatus(dev({ battery: null }));
  assert.equal(s.state, "wired");
  assert.equal(s.text, "有线连接");
});

test("状态行：离线写多久以前读到的", () => {
  const now = 1_000_000;
  const s = cardStatus(dev({ online: false, seenAt: now - 47 * 60 }), now);
  assert.equal(s.state, "offline");
  assert.equal(s.text, "离线 · 47 分钟前");
});

test("状态行：还没有估算时写「续航收集数据中」，不留空", () => {
  assert.equal(cardStatus(dev({})).text, "续航收集数据中");
  assert.equal(cardStatus(dev({ battery: { pct: 100, full: true } })).text, "已充满");
});

// 灯光编辑：模型（连同底座）往上收到页头和编辑区之间，放不下就等比缩小
import { editShift } from "../ui/js/layouts/geometry.js";

/** 变换后的盒子：.sel-shift 以自己的中心缩放，再往下挪 dy。 */
function moved({ shiftTop, shiftH, boxTop, boxH }, s) {
  const c = shiftTop + shiftH / 2;
  const top = c + (boxTop - c) * s.k + s.dy;
  return { top, bottom: top + boxH * s.k };
}

test("灯光编辑：模型和底座整个落在页头和编辑区之间，居中", () => {
  const m = { shiftTop: 100, shiftH: 560, boxTop: 260, boxH: 360 };
  const s = editShift({ ...m, top: 110, bottom: 400 });
  const r = moved(m, s);
  assert.ok(r.top >= 110 - 0.01 && r.bottom <= 400 + 0.01, `落在 ${r.top}–${r.bottom}`);
  assert.ok(Math.abs((r.top + r.bottom) / 2 - 255) < 0.01, "上下居中");
  assert.ok(s.k < 1);
});

test("灯光编辑：地方够就不缩小（也不放大），只往上挪", () => {
  const m = { shiftTop: 100, shiftH: 560, boxTop: 400, boxH: 120 };
  const s = editShift({ ...m, top: 110, bottom: 400 });
  assert.equal(s.k, 1);
  const r = moved(m, s);
  assert.ok(Math.abs((r.top + r.bottom) / 2 - 255) < 0.01);
});

test("灯光编辑：窗口很矮也不会缩成看不见", () => {
  const s = editShift({ shiftTop: 80, shiftH: 300, boxTop: 120, boxH: 260, top: 90, bottom: 110 });
  assert.ok(s.k >= 0.25);
});
