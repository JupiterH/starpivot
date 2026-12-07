// 布局里要算的尺寸（纯函数，不碰 DOM，测试见 tests/home-cards.test.js）。

/**
 * 主页设备卡片网格：给定设备数和网格区域的宽高，排成几列几行、每张卡片多大、卡片里的图片区域多大。
 * - 列数先按宽度算（卡片不窄于 minCardW），再把每行的数量拉平（5 台排 3+2，不排 4+1）；
 * - 行高平分区域高度，卡片里扣掉文字和内边距剩下的给图片；
 * - 行数太多、图片被压得太矮时，多分几列（卡片变窄、行数变少），直到图片够高或每台一列；
 *   但卡片不窄于 minTextW（名字、预计时长要看得全），宁可图片小一点——除非卡片矮到连文字都放不下；
 * - 卡片有最大尺寸，设备少时不会一张卡片撑满整个窗口。
 * 排出来的总宽高一定不超过给定区域：主页任何情况下都不出滚动条。
 */
export function cardGrid({ count, width, height, gap = 16, minCardW = 240, minTextW = 170, maxCardW = 400, maxCardH = 440, textH = 78, pad = 14, minImgH = 100 }) {
  const n = Math.max(1, count);
  const sizeOf = (cols) => {
    const rows = Math.ceil(n / cols);
    const cardW = Math.max(1, Math.min(maxCardW, (width - (cols - 1) * gap) / cols));
    const cardH = Math.max(1, Math.min(maxCardH, (height - (rows - 1) * gap) / rows));
    return { cols, rows, cardW, cardH, imgW: Math.max(0, cardW - 2 * pad), imgH: Math.max(0, cardH - textH - 2 * pad) };
  };
  const balanced = (cols) => Math.ceil(n / Math.ceil(n / cols));
  let cols = balanced(Math.min(n, Math.max(1, Math.floor((width + gap) / (minCardW + gap)))));
  let g = sizeOf(cols);
  while (g.imgH < minImgH && cols < n) {
    // 多一列能少一行才有用：跳到下一个能减少行数的列数
    const next = sizeOf(Math.ceil(n / (Math.ceil(n / cols) - 1)));
    if (next.cardW < minTextW && g.imgH > 0) break;
    cols = next.cols;
    g = next;
  }
  return g;
}

/**
 * 设备页展开详情卡片时模型往哪儿收：移到左箭头和（挪到卡片左边的）右箭头之间那块空地的正中，
 * 放不下就等比缩小。模型原来在页面正中（舞台左右对称）。
 * 返回 dx（模型水平位移）、k（缩放）、arrowDx（右箭头的水平位移）。
 */
export function detailShift({ pageW, padX, arrowW, panelW, gap, figureW }) {
  const left = padX + arrowW;
  const right = pageW - padX - panelW - gap - arrowW;
  const free = Math.max(0, right - left);
  return {
    dx: (left + right) / 2 - pageW / 2,
    k: figureW > 0 ? Math.min(1, (free * 0.96) / figureW) : 1,
    arrowDx: -(panelW + gap),
  };
}

/**
 * 灯光编辑时设备图那一层（.sel-shift）往上挪多少（dy）、缩多少（k）：
 * 模型连同底座（box，页面坐标）整个放进 [top, bottom]（页头下沿到编辑区上沿），上下居中；放不下就等比缩小，
 * 不放大，最小缩到 0.25（窗口再矮也看得见）。缩放以 .sel-shift 的中心为原点（CSS scale 的默认原点）。
 */
export function editShift({ shiftTop, shiftH, boxTop, boxH, top, bottom }) {
  const room = Math.max(0, bottom - top);
  const k = Math.max(0.25, Math.min(1, boxH > 0 ? room / boxH : 1));
  const c = shiftTop + shiftH / 2;
  const want = top + (room - boxH * k) / 2;
  return { dy: want - (c + (boxTop - c) * k), k };
}
