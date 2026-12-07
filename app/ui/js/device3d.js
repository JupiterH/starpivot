// 3D 设备展示（three.js）。只在「外观 → 设备展示：3D」时按需加载，不影响启动速度。
//
// * 全程序只有一个 WebGL 渲染器：每次重画页面时把同一块画布挪进新的容器，不会越开越多 WebGL 上下文。
// * 只在需要时渲染：自动旋转、拖动、灯效动画进行中才逐帧画；静止时停下来，窗口隐藏时浏览器也会停。
// * 内置模型用代码生成（鼠标、键盘、耳机、手柄、其他），不用厂商模型；用户可以给设备换成自己的 .glb。
// * 灯光联动：读设备当前的灯效（常亮 / 呼吸 / 彩虹），实时映射到模型的发光部位和底部光晕。
// * 有键位数据的键盘（如 NJ98）按真实配列生成，自定义灯色时每个键帽显示实际颜色，灯光页上还能直接在键帽上涂色。
import * as THREE from "../vendor/three/build/three.module.js";
import { OrbitControls } from "../vendor/three/addons/controls/OrbitControls.js";
import { RoundedBoxGeometry } from "../vendor/three/addons/geometries/RoundedBoxGeometry.js";
import { RoomEnvironment } from "../vendor/three/addons/environments/RoomEnvironment.js";
import { mergeVertices } from "../vendor/three/addons/utils/BufferGeometryUtils.js";
import { UNIT, keyboardKeys, knobOf } from "./keyboards/index.js";
import { getPainter } from "./paint.js";

let V = null; // 唯一的查看器

// 画布铺满整个页面（容器所在的、带 data-3d-layer 的祖先；没有就是容器自己），模型怎么转、怎么拖都不会被切掉。
// 取景仍按设备图容器算（frame），再用离轴投影（setViewOffset）把容器那一块对到画布上的同一位置，
// 所以模型的大小、位置和画布只有容器大时一样。
// 画布不接收鼠标（CSS pointer-events: none），拖动由容器接收，不会挡住页面上的按钮和文字。
const BASE_FOV = 30;

const reducedMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const css = (name, fallback) => getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;

/** 场景：环境光照、主光、轮廓光、底部补光（跟着灯效）和贴地的影子。主查看器和离屏快照共用同一套。 */
function buildScene(renderer) {
  const scene = new THREE.Scene();
  const pmrem = new THREE.PMREMGenerator(renderer);
  scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
  pmrem.dispose();
  scene.environmentIntensity = 0.55;
  const key = new THREE.DirectionalLight(0xffffff, 1.6);
  key.position.set(2.5, 4, 3);
  const rim = new THREE.DirectionalLight(0xffffff, 0.8);
  rim.position.set(-3, 2, -3);
  const glowLight = new THREE.PointLight(0xffffff, 0, 6, 1.6);
  glowLight.position.set(0, -0.1, 0);
  scene.add(key, rim, glowLight, new THREE.HemisphereLight(0xffffff, 0x888888, 0.6));
  const shadow = contactShadow();
  scene.add(shadow);
  return { scene, glowLight, shadow };
}

function createViewer() {
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "low-power" });
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.domElement.className = "dev-3d-canvas";
  const { scene, glowLight, shadow } = buildScene(renderer);

  const camera = new THREE.PerspectiveCamera(BASE_FOV, 1, 0.05, 100);
  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.enablePan = false;
  // 按真实时间转（update 传入帧间隔）：约 50 秒一圈，和显示器刷新率无关（原来按帧算，165Hz 屏上快近 3 倍）
  controls.autoRotateSpeed = 1.2;
  controls.minPolarAngle = 0.15;
  controls.maxPolarAngle = Math.PI / 2 + 0.25;

  const v = {
    renderer, scene, camera, controls, glowLight, shadow,
    root: null, glowMats: [], softMats: [], model: null, d: null, container: null, resize: null, innerAspect: 1, layer: null, view: null,
    autoRotate: false, running: false, dirty: true, interacting: false, lastFrame: 0, prevT: 0, turn0: 0,
    keycaps: null, paintEl: null,
  };
  setupPainting(v);
  renderer.domElement.addEventListener("webglcontextlost", () => contextLost(v));
  controls.addEventListener("change", () => { v.dirty = true; kick(); });
  controls.addEventListener("start", () => { v.interacting = true; kick(); });
  controls.addEventListener("end", () => { v.interacting = false; });
  return v;
}

/**
 * WebGL 上下文丢了（显卡驱动重置、GPU 进程重启、睡眠唤醒）：画布还在但成了空白，页面上只剩底座和光晕。
 * 不等浏览器恢复：恢复后 three.js 不会重画环境贴图，模型发黑；有时也根本不恢复。
 * 直接扔掉这个渲染器，先露出 2D 图，过一会儿用新的渲染器把同一台设备重新显示出来；新的也建不起来就一直用 2D 图。
 */
function contextLost(v) {
  if (V !== v) return;
  V = null;
  const last = v.mounted;
  last?.container.classList.remove("ready", "instant");
  v.resize?.disconnect();
  v.controls.disconnect();
  v.paintEl?.removeEventListener("pointerdown", v.onPaintDown, true);
  v.paintEl?.removeEventListener("pointermove", v.onPaintHover);
  v.renderer.domElement.remove();
  v.renderer.dispose();
  console.warn("3D 画面的 WebGL 上下文丢了，换一个新的渲染器");
  if (!last) return;
  setTimeout(() => {
    // 这期间换了页面的话，新页面自己会挂上 3D
    if (V || !last.container.isConnected) return;
    mount(last.container, v.d, last.modelUrl, { autoRotate: v.autoRotate }).then(() => last.container.classList.add("ready"))
      .catch((e) => console.warn("3D 没能恢复，继续显示图片：", e));
  }, 500);
}

/** 模型下面一块柔和的圆形影子（贴图，不开实时阴影，省 GPU）。 */
function contactShadow() {
  const c = Object.assign(document.createElement("canvas"), { width: 128, height: 128 });
  const g = c.getContext("2d");
  const grad = g.createRadialGradient(64, 64, 0, 64, 64, 64);
  for (const [t, a] of [[0, 0.22], [0.35, 0.16], [0.65, 0.06], [1, 0]]) grad.addColorStop(t, `rgba(0,0,0,${a})`);
  g.fillStyle = grad;
  g.fillRect(0, 0, 128, 128);
  const mesh = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.MeshBasicMaterial({ map: new THREE.CanvasTexture(c), transparent: true, depthWrite: false }));
  mesh.rotation.x = -Math.PI / 2;
  return mesh;
}

// ---------- 内置模型（单位：1 ≈ 5 厘米） ----------

// 材质颜色用单独的 --model-* 变量（appearance.js），不用界面的墨色、面板色：深色界面里鼠标仍是石墨黑
function materials() {
  const body = new THREE.MeshStandardMaterial({ color: new THREE.Color(css("--model-body", "#2a2930")), roughness: 0.55, metalness: 0.1 });
  const trim = new THREE.MeshStandardMaterial({ color: new THREE.Color(css("--model-trim", "#7b7781")), roughness: 0.4, metalness: 0.25 });
  const light = new THREE.MeshStandardMaterial({ color: new THREE.Color(css("--model-cap", "#f6f4ef")), roughness: 0.7 });
  const glow = () => new THREE.MeshStandardMaterial({ color: 0x111111, emissive: 0x000000, roughness: 0.3 });
  return { body, trim, light, glow };
}

// ---- 鼠标：参数化外壳，接近常见的对称游戏鼠标（长约 12.5 厘米、宽约 6 厘米、高约 4 厘米） ----
// 坐标：前方是 -z，上方是 +y。u 是从前（0）到后（1）的位置，a 是横截面上的角度：
// 右侧底边 0 → 顶部 π/2 → 左侧底边 π。
const MS = { L: 2.5, W: 0.62, H: 0.74, base: 0.05 };

/** 俯视轮廓的半宽：两头圆、中段直，前窄后宽，按键后方略收腰。 */
function mouseHalfW(u) {
  const t = Math.abs(2 * u - 1);
  const ends = Math.pow(Math.max(0, 1 - Math.pow(t, 2.6)), 1 / 2.6);
  const waist = 1 - 0.06 * Math.exp(-((u - 0.42) ** 2) / 0.012);
  return MS.W * ends * waist * (0.86 + 0.14 * u);
}

/** 中线处的高度（不含底座）：前低后高，最高点在掌托（u≈0.64），两头圆滑收到底。 */
function mouseTopH(u) {
  const k = 0.64, d = (u - k) / (u < k ? k : 1 - k);
  const prof = 1 - (u < k ? 0.5 : 0.62) * d * d;
  const ends = Math.sqrt(Math.max(0, 1 - Math.pow(Math.abs(2 * u - 1), 6)));
  return MS.H * prof * ends;
}

/** 外壳表面上的点；lift 是沿表面往外浮出的距离（画分缝、贴标志用）。 */
function mousePoint(u, a, lift = 0, out = new THREE.Vector3()) {
  const c = Math.cos(a), s = Math.max(0, Math.sin(a));
  const w = mouseHalfW(u) + lift, hh = mouseTopH(u) + lift;
  // 横截面：侧面接近竖直，顶部是圆拱
  return out.set(w * Math.sign(c) * Math.pow(Math.abs(c), 0.55), MS.base + hh * Math.pow(s, 0.8), (u - 0.5) * MS.L);
}

/** 表面在 (u, a) 处朝外的法线（数值求导）。 */
function mouseNormal(u, a) {
  const e = 1e-3;
  const du = mousePoint(u + e, a).sub(mousePoint(u - e, a));
  const da = mousePoint(u, a + e).sub(mousePoint(u, a - e));
  return da.cross(du).normalize();
}

function mouseShell() {
  const NU = 140, NA = 72, pos = [], idx = [], v = new THREE.Vector3();
  for (let i = 0; i <= NU; i++) {
    const u = 0.5 - 0.5 * Math.cos((Math.PI * i) / NU); // 两头网格加密，鼻尖和尾部更圆
    for (let j = 0; j <= NA; j++) { mousePoint(u, (Math.PI * j) / NA, 0, v); pos.push(v.x, v.y, v.z); }
  }
  for (let i = 0; i < NU; i++) {
    for (let j = 0; j < NA; j++) {
      const a = i * (NA + 1) + j, b = a + NA + 1;
      idx.push(a, a + 1, b, a + 1, b + 1, b); // 逆时针朝外
    }
  }
  const geo = new THREE.BufferGeometry();
  geo.setAttribute("position", new THREE.Float32BufferAttribute(pos, 3));
  geo.setIndex(idx);
  geo.computeVertexNormals();
  return geo;
}

/** 俯视轮廓（底边一圈），用来做底座和底部灯带。 */
function mouseOutline(n = 96) {
  const pts = [];
  for (let i = 0; i <= n; i++) { const u = i / n; pts.push([mouseHalfW(u), (u - 0.5) * MS.L]); }
  for (let i = n - 1; i > 0; i--) { const u = i / n; pts.push([-mouseHalfW(u), (u - 0.5) * MS.L]); }
  return pts;
}

/** 沿表面的一条细线（按键分缝）。 */
function seam(points, r, mat) {
  return new THREE.Mesh(new THREE.TubeGeometry(new THREE.CatmullRomCurve3(points), points.length * 4, r, 6, false), mat);
}

function mouseModel(m) {
  const g = new THREE.Group();
  m.body.roughness = 0.42;
  const shell = new THREE.Mesh(mouseShell(), m.body);
  g.add(shell);

  const dark = new THREE.MeshStandardMaterial({ color: 0x0b0b0e, roughness: 0.85 });
  const rubber = new THREE.MeshStandardMaterial({ color: 0x1c1c21, roughness: 0.95 });
  const keyGrey = new THREE.MeshStandardMaterial({ color: 0x3a3a42, roughness: 0.6, metalness: 0.2 }); // DPI 键、侧键、滚轮中缝

  // 底座：沿轮廓挤出一圈薄边，同时封住底面
  const outline = mouseOutline();
  const shape = new THREE.Shape(outline.map(([x, z]) => new THREE.Vector2(x, -z)));
  const base = new THREE.Mesh(new THREE.ExtrudeGeometry(shape, { depth: MS.base, bevelEnabled: false, curveSegments: 4 }), dark);
  base.rotation.x = -Math.PI / 2;
  g.add(base);

  // 按键分缝：左右键的外沿（U 形）+ 中缝
  const BTN_END = 0.42, EDGE = 0.26 * Math.PI, lift = 0.004;
  const P = (u, a) => mousePoint(u, a, lift);
  const span = (u0, u1, a, n = 14) => Array.from({ length: n + 1 }, (_, i) => P(u0 + ((u1 - u0) * i) / n, a));
  const across = Array.from({ length: 17 }, (_, i) => P(BTN_END, Math.PI - EDGE - ((Math.PI - 2 * EDGE) * i) / 16));
  g.add(seam([...span(0.035, BTN_END, Math.PI - EDGE).slice(0, -1), ...across, ...span(BTN_END, 0.035, EDGE).slice(1)], 0.009, dark));
  g.add(seam(span(0.03, BTN_END, Math.PI / 2, 16), 0.008, dark));

  // 滚轮：嵌在中缝里的槽中，露出上半截
  const uW = 0.2, top = mousePoint(uW, Math.PI / 2);
  const slope = (u) => -Math.atan((mouseTopH(u + 0.01) - mouseTopH(u - 0.01)) / (0.02 * MS.L));
  const slot = new THREE.Mesh(new RoundedBoxGeometry(0.15, 0.08, 0.36, 2, 0.03), dark);
  slot.position.set(0, top.y - 0.036, top.z);
  slot.rotation.x = slope(uW);
  g.add(slot);
  const wheel = new THREE.Group();
  wheel.add(new THREE.Mesh(new THREE.CylinderGeometry(0.112, 0.112, 0.085, 48), rubber));
  // 胶面中间一道细缝，看得出是滚轮
  wheel.add(new THREE.Mesh(new THREE.CylinderGeometry(0.114, 0.114, 0.01, 48), keyGrey));
  wheel.rotation.z = Math.PI / 2;
  wheel.position.set(0, top.y - 0.03, top.z);
  g.add(wheel);

  // 滚轮后面的 DPI 键
  const uD = 0.34, dp = mousePoint(uD, Math.PI / 2);
  const dpi = new THREE.Mesh(new RoundedBoxGeometry(0.08, 0.03, 0.15, 2, 0.012), keyGrey);
  dpi.position.set(0, dp.y + 0.004, dp.z);
  dpi.rotation.x = slope(uD);
  g.add(dpi);

  // 左侧两个侧键
  for (const u of [0.35, 0.51]) {
    const sb = new THREE.Mesh(new THREE.CapsuleGeometry(0.03, 0.17, 6, 16), keyGrey);
    sb.rotation.x = Math.PI / 2;
    sb.scale.set(0.7, 1, 1);
    sb.position.copy(mousePoint(u, 0.83 * Math.PI, -0.006));
    g.add(sb);
  }

  // 发光部位：掌托上的四芒星标志 + 底座一圈灯带
  const glowA = m.glow(), glowB = m.glow();
  const star = new THREE.Shape();
  for (let i = 0; i <= 64; i++) {
    const t = (2 * Math.PI * i) / 64, r = 0.13;
    const x = r * Math.sign(Math.cos(t)) * Math.abs(Math.cos(t)) ** 3.2, y = r * Math.sign(Math.sin(t)) * Math.abs(Math.sin(t)) ** 3.2;
    i ? star.lineTo(x, y) : star.moveTo(x, y);
  }
  const logo = new THREE.Mesh(new THREE.ShapeGeometry(star, 32), glowA);
  const uL = 0.72, n = mouseNormal(uL, Math.PI / 2);
  logo.position.copy(mousePoint(uL, Math.PI / 2, 0.003));
  logo.quaternion.setFromUnitVectors(new THREE.Vector3(0, 0, 1), n);
  g.add(logo);
  const ring = outline.map(([x, z]) => new THREE.Vector3(x * 1.012 + Math.sign(x) * 0.004, MS.base * 0.5, z * 1.006));
  g.add(new THREE.Mesh(new THREE.TubeGeometry(new THREE.CatmullRomCurve3(ring, true), 240, 0.014, 8, true), glowB));

  return { group: g, glow: [glowA, glowB] };
}

// 87 键（TKL，ANSI）布局：每排是 [宽度(u), …]，负数表示空出这么宽。主键区 15u，隔 0.25u 是 3u 宽的编辑键区；
// 功能键排和数字排之间空 0.5u。数一数：16 + 17 + 17 + 13 + 13 + 11 = 87；主键区每排都是 15u。
const TKL = [
  [1, -1, 1, 1, 1, 1, -0.5, 1, 1, 1, 1, -0.5, 1, 1, 1, 1, -0.25, 1, 1, 1],          // Esc  F1–F12  PrtSc ScrLk Pause
  null,                                                                              // 空 0.5u
  [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, -0.25, 1, 1, 1],                        // ` 1–0 - = Backspace  Ins Home PgUp
  [1.5, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1.5, -0.25, 1, 1, 1],                    // Tab Q–] \  Del End PgDn
  [1.75, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2.25],                                     // Caps A–' Enter（A–' 是 11 个）
  [2.25, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2.75, -1.25, 1],                              // Shift Z–/ Shift  ↑
  [1.25, 1.25, 1.25, 6.25, 1.25, 1.25, 1.25, 1.25, -0.25, 1, 1, 1],                  // Ctrl Win Alt 空格 Alt Win Menu Ctrl  ← ↓ →
];

function keyboardModel(m) {
  const g = new THREE.Group();
  const u = 0.19, capGap = 0.032, capH = 0.09, rowGap = 0.5;
  const cols = 18.25, rowsU = TKL.filter(Boolean).length + rowGap; // 18.25u × 6.5u
  const pad = 0.11;
  const W = cols * u + pad * 2, D = rowsU * u + pad * 2;
  const base = new THREE.Mesh(new RoundedBoxGeometry(W, 0.16, D, 3, 0.06), m.body);
  g.add(base);

  // 算出每个键的位置，按宽度分组：同宽的键用一个实例化网格一次画完（圆角不会因为拉伸变形）
  const byWidth = new Map();
  let z = -rowsU * u / 2;
  for (const row of TKL) {
    if (!row) { z += rowGap * u; continue; }
    let x = -cols * u / 2;
    for (const w of row) {
      if (w > 0) {
        if (!byWidth.has(w)) byWidth.set(w, []);
        byWidth.get(w).push([x + (w * u) / 2, z + u / 2]);
      }
      x += Math.abs(w) * u;
    }
    z += u;
  }
  const keyMat = m.light.clone();
  keyMat.emissive = new THREE.Color(0x000000);
  const mtx = new THREE.Matrix4();
  for (const [w, list] of byWidth) {
    const mesh = new THREE.InstancedMesh(new RoundedBoxGeometry(w * u - capGap, capH, u - capGap, 2, 0.028), keyMat, list.length);
    list.forEach(([x, zz], i) => mesh.setMatrixAt(i, mtx.makeTranslation(x, 0.12, zz)));
    g.add(mesh);
  }

  const glowB = underglow(g, W, D, m);
  g.rotation.x = 0.06;
  // 键帽背光也跟着灯效发光（亮度低一些）
  return { group: g, glow: [glowB], soft: [keyMat] };
}

/** 底部灯带：沿底边一圈细灯条，收在外壳下沿（原来是一块比外壳还大的薄板，亮灯时像垫了一块粉色底板）。 */
function underglow(g, W, D, m) {
  const glowB = m.glow();
  const hw = W / 2 - 0.02, hd = D / 2 - 0.02, cr = 0.05;
  const edge = [];
  for (const [cx, cz, a0] of [[hw - cr, hd - cr, 0], [-(hw - cr), hd - cr, Math.PI / 2], [-(hw - cr), -(hd - cr), Math.PI], [hw - cr, -(hd - cr), Math.PI * 1.5]]) {
    for (let i = 0; i <= 8; i++) {
      const t = a0 + (i / 8) * (Math.PI / 2);
      edge.push(new THREE.Vector3(cx + cr * Math.cos(t), -0.078, cz + cr * Math.sin(t)));
    }
  }
  const curve = new THREE.CatmullRomCurve3(edge, true, "centripetal");
  g.add(new THREE.Mesh(new THREE.TubeGeometry(curve, 240, 0.012, 8, true), glowB));
  return glowB;
}

// ---- 按键位生成的键盘（例如 NJ98 的 98 键配列，或没有键位数据时按矩阵画的方格） ----
// 键位坐标里键距是 41（keyboards/index.js 的 UNIT）、1u 键帽 29×30；1 个键距对齐通用模型的 1u = 0.19。
// 键帽按「键距 − 一点缝」放大，看起来像真键盘。同样大小的键帽用一个实例化网格画，每个实例单独着色，
// 自定义灯色时显示每个键实际的颜色；userData.keys 记着每个实例是哪个键，在键帽上涂色时用来找键。
const PX = 0.19 / UNIT;
const CAP_GROW = 8;

function layoutKeyboardModel(m, keys) {
  const plain = keys.filter((k) => !k.knob), kn = knobOf(keys);
  const xs = plain.flatMap((k) => [k.x, k.x + k.w]).concat(kn ? [kn.cx - kn.size / 2, kn.cx + kn.size / 2] : []);
  const ys = plain.flatMap((k) => [k.y, k.y + k.h]).concat(kn ? [kn.cy - kn.size / 2] : []);
  const x0 = Math.min(...xs) - CAP_GROW / 2, x1 = Math.max(...xs) + CAP_GROW / 2;
  const y0 = Math.min(...ys) - CAP_GROW / 2, y1 = Math.max(...ys) + CAP_GROW / 2;
  const pad = 0.11, capH = 0.09;
  const W = (x1 - x0) * PX + pad * 2, D = (y1 - y0) * PX + pad * 2;
  const toX = (x) => (x - (x0 + x1) / 2) * PX, toZ = (y) => (y - (y0 + y1) / 2) * PX;

  const g = new THREE.Group();
  g.add(new THREE.Mesh(new RoundedBoxGeometry(W, 0.16, D, 3, 0.06), m.body));
  const keyMat = m.light.clone();
  keyMat.emissive = new THREE.Color(0x000000);
  const bySize = new Map();
  for (const k of plain) {
    const id = `${k.w}x${k.h}`;
    if (!bySize.has(id)) bySize.set(id, []);
    bySize.get(id).push(k);
  }
  const keycaps = [], mtx = new THREE.Matrix4(), white = new THREE.Color(1, 1, 1);
  for (const list of bySize.values()) {
    const { w, h } = list[0];
    const geo = new RoundedBoxGeometry((w + CAP_GROW) * PX, capH, (h + CAP_GROW) * PX, 2, 0.026);
    const mesh = new THREE.InstancedMesh(geo, keyMat, list.length);
    list.forEach((k, i) => {
      mesh.setMatrixAt(i, mtx.makeTranslation(toX(k.x + k.w / 2), 0.12, toZ(k.y + k.h / 2)));
      mesh.setColorAt(i, white);
    });
    mesh.userData.keys = list;
    keycaps.push(mesh);
    g.add(mesh);
  }
  if (kn) {
    const r = (kn.size * PX) / 2 * 1.1;
    const knob = new THREE.Mesh(new THREE.CylinderGeometry(r, r, 0.15, 48), m.trim);
    knob.position.set(toX(kn.cx), 0.13, toZ(kn.cy));
    g.add(knob);
  }
  const glowB = underglow(g, W, D, m);
  g.rotation.x = 0.06;
  return { group: g, glow: [glowB], soft: [keyMat], keycaps };
}

function headsetModel(m) {
  const g = new THREE.Group();
  const band = new THREE.Mesh(new THREE.TorusGeometry(0.95, 0.075, 20, 80, Math.PI), m.body);
  band.position.y = 0.25;
  g.add(band);
  const glows = [];
  for (const side of [-1, 1]) {
    const cup = new THREE.Mesh(new THREE.CylinderGeometry(0.45, 0.45, 0.3, 48), m.body);
    cup.rotation.z = Math.PI / 2;
    cup.position.set(side * 0.98, -0.12, 0);
    g.add(cup);
    const pad = new THREE.Mesh(new THREE.TorusGeometry(0.33, 0.11, 16, 48), m.trim);
    pad.rotation.y = Math.PI / 2;
    pad.position.set(side * 0.8, -0.12, 0);
    g.add(pad);
    const gm = m.glow();
    const ring = new THREE.Mesh(new THREE.TorusGeometry(0.36, 0.028, 10, 64), gm);
    ring.rotation.y = Math.PI / 2;
    ring.position.set(side * 1.135, -0.12, 0);
    g.add(ring);
    glows.push(gm);
  }
  return { group: g, glow: glows };
}

// ---- 手柄：常见的「两侧握把」造型（参照 Xbox 手柄的比例，不含任何厂商标志） ----
// 俯视轮廓挤出后加大圆角，再把顶面拱起、两侧握把往下弯，得到一整块曲面外壳；
// 摇杆、十字键、按键都用射线落到外壳表面上，顺着曲面法线摆，不会悬空、也不会伸出外壳。
// 坐标：x 向右，-z 是远离使用者的一侧（肩键那边），+z 是握把那边，+y 向上。

const smooth = (a, b, x) => { const t = Math.min(1, Math.max(0, (x - a) / (b - a))); return t * t * (3 - 2 * t); };

function gamepadShell() {
  // 俯视轮廓（右半边，第二个坐标是 -z），每段是 [控制点 1, 控制点 2, 终点]；左半边镜像
  const start = [0, 0.6];
  const segs = [
    [[0.35, 0.6], [0.55, 0.68], [0.78, 0.66]],    // 肩部
    [[1.02, 0.64], [1.17, 0.5], [1.22, 0.3]],     // 外侧上角
    [[1.28, 0.08], [1.4, -0.25], [1.36, -0.55]],  // 外侧往下到握把
    [[1.33, -0.85], [1.2, -1.04], [1.02, -1.02]], // 握把底
    [[0.84, -1.0], [0.74, -0.8], [0.66, -0.66]],  // 握把内侧
    [[0.52, -0.46], [0.25, -0.4], [0, -0.42]],    // 中间下沿
  ];
  const shape = new THREE.Shape();
  shape.moveTo(...start);
  for (const [c1, c2, p] of segs) shape.bezierCurveTo(...c1, ...c2, ...p);
  // 左半边：倒着走回去、x 取反（每段的起点是上一段的终点）
  for (let i = segs.length - 1; i >= 0; i--) {
    const [c1, c2] = segs[i];
    const from = i ? segs[i - 1][2] : start;
    shape.bezierCurveTo(-c2[0], c2[1], -c1[0], c1[1], -from[0], from[1]);
  }
  let geo = new THREE.ExtrudeGeometry(shape, { depth: 0.18, bevelEnabled: true, bevelThickness: 0.16, bevelSize: 0.15, bevelSegments: 8, curveSegments: 40 });
  geo.rotateX(-Math.PI / 2); // 轮廓平放：挤出方向朝上
  geo.translate(0, -0.09, 0);
  // 合并重复顶点，变形后法线是平滑的（不然每个三角形一个面）
  geo.deleteAttribute("normal");
  geo.deleteAttribute("uv");
  geo = mergeVertices(geo, 1e-4);
  const p = geo.attributes.position, v = new THREE.Vector3();
  for (let i = 0; i < p.count; i++) {
    v.fromBufferAttribute(p, i);
    const t = (v.y + 0.25) / 0.5; // 0 底面 → 1 顶面
    // 顶面中间拱起
    const bump = Math.max(0, 1 - (v.x / 1.45) ** 2) * Math.max(0, 1 - ((v.z + 0.05) / 1.05) ** 2);
    v.y += 0.1 * t * bump;
    // 握把往下弯，尾部更厚一点
    const grip = smooth(-0.05, 0.85, v.z) * smooth(0.45, 1.1, Math.abs(v.x));
    v.y -= 0.22 * grip + 0.06 * grip * (1 - t);
    p.setXYZ(i, v.x, v.y, v.z);
  }
  geo.computeVertexNormals();
  return geo;
}

function gamepadModel(m) {
  const g = new THREE.Group();
  const body = new THREE.Mesh(gamepadShell(), m.body);
  g.add(body);
  g.updateMatrixWorld(true);

  // 把零件落到外壳表面 (x, z) 处，顺着表面法线摆正；lift 是离表面的高度
  const ray = new THREE.Raycaster(), down = new THREE.Vector3(0, -1, 0), up = new THREE.Vector3(0, 1, 0);
  const place = (obj, x, z, lift = 0) => {
    ray.set(new THREE.Vector3(x, 5, z), down);
    const hit = ray.intersectObject(body)[0];
    const n = hit ? hit.face.normal.clone().transformDirection(body.matrixWorld) : up.clone();
    obj.quaternion.setFromUnitVectors(up, n);
    obj.position.copy(hit ? hit.point : new THREE.Vector3(x, 0.3, z)).addScaledVector(n, lift);
    g.add(obj);
    return obj;
  };

  // 摇杆：深色浅圆座 + 白色短杆、帽子和防滑边（白色和键盘键帽同一种材质）
  const well = m.body.clone();
  well.color.offsetHSL(0, 0, -0.04);
  const stick = () => {
    const s = new THREE.Group();
    const base = new THREE.Mesh(new THREE.CylinderGeometry(0.2, 0.21, 0.02, 40), well);
    const stem = new THREE.Mesh(new THREE.CylinderGeometry(0.06, 0.07, 0.1, 20), m.light);
    stem.position.y = 0.05;
    const cap = new THREE.Mesh(new THREE.CylinderGeometry(0.155, 0.145, 0.05, 40), m.light);
    cap.position.y = 0.12;
    const rim = new THREE.Mesh(new THREE.TorusGeometry(0.145, 0.02, 10, 40), m.light);
    rim.rotation.x = Math.PI / 2;
    rim.position.y = 0.145;
    s.add(base, stem, cap, rim);
    return s;
  };
  place(stick(), -0.7, -0.1);
  place(stick(), 0.4, 0.27);

  // 十字键：深色浅圆座 + 白色十字
  const dpad = new THREE.Group();
  dpad.add(new THREE.Mesh(new THREE.CylinderGeometry(0.17, 0.17, 0.02, 40), well));
  for (const r of [0, Math.PI / 2]) {
    const arm = new THREE.Mesh(new RoundedBoxGeometry(0.28, 0.05, 0.09, 2, 0.02), m.light);
    arm.rotation.y = r;
    arm.position.y = 0.035;
    dpad.add(arm);
  }
  place(dpad, -0.4, 0.27);

  // 四个功能键（上黄、右红、左蓝、下绿，用主题调色板）
  const btnGeo = new THREE.SphereGeometry(0.076, 24, 12);
  btnGeo.scale(1, 0.55, 1);
  const tint = (v, fb) => new THREE.MeshStandardMaterial({ color: new THREE.Color(css(v, fb)), roughness: 0.35 });
  for (const [dx, dz, col, fb] of [[0, -0.15, "--palette-2", "#e6b84c"], [0.15, 0, "--palette-4", "#e0605f"],
    [-0.15, 0, "--palette-3", "#5b8def"], [0, 0.15, "--palette-5", "#4fb39a"]]) {
    place(new THREE.Mesh(btnGeo, tint(col, fb)), 0.7 + dx, -0.1 + dz, 0.014);
  }

  // 中间：主页键（外圈发光，跟着灯效）、两个小功能键、分享键
  const gm = m.glow();
  const home = new THREE.Group();
  home.add(new THREE.Mesh(new THREE.CylinderGeometry(0.095, 0.1, 0.035, 36), m.light));
  const ring = new THREE.Mesh(new THREE.TorusGeometry(0.118, 0.013, 10, 48), gm);
  ring.rotation.x = Math.PI / 2;
  home.add(ring);
  place(home, 0, -0.36, 0.005);
  for (const x of [-0.2, 0.2]) place(new THREE.Mesh(new THREE.CylinderGeometry(0.038, 0.04, 0.03, 24), m.trim), x, -0.1, 0.005);
  place(new THREE.Mesh(new RoundedBoxGeometry(0.08, 0.03, 0.045, 2, 0.012), m.trim), 0, 0.06, 0.005);

  // 肩键和扳机：沿上边缘两侧，和外壳同色（灰色的话从正面看像在上沿冒出两只角）
  for (const sx of [-1, 1]) {
    const bumper = new THREE.Mesh(new RoundedBoxGeometry(0.62, 0.09, 0.13, 3, 0.04), well);
    bumper.position.set(sx * 0.74, 0.03, -0.74);
    bumper.rotation.y = sx * 0.2;
    const trigger = new THREE.Mesh(new RoundedBoxGeometry(0.4, 0.15, 0.2, 3, 0.06), m.body);
    trigger.position.set(sx * 0.8, -0.06, -0.66);
    trigger.rotation.y = sx * 0.2;
    g.add(trigger, bumper);
  }
  return { group: g, glow: [gm] };
}

function genericModel(m) {
  const g = new THREE.Group();
  g.add(new THREE.Mesh(new RoundedBoxGeometry(1.4, 0.5, 1, 4, 0.18), m.body));
  const gm = m.glow();
  const dot = new THREE.Mesh(new THREE.CircleGeometry(0.12, 32), gm);
  dot.rotation.x = -Math.PI / 2;
  dot.position.y = 0.26;
  g.add(dot);
  return { group: g, glow: [gm] };
}

const BUILDERS = { mouse: mouseModel, keyboard: keyboardModel, headset: headsetModel, pad: gamepadModel };

function builtinModel(type, d) {
  // 有键位的键盘（键位数据或按矩阵画的方格）按键位生成，其余用通用模型
  const keys = type === "keyboard" ? keyboardKeys(d?.lighting) : null;
  if (keys) return layoutKeyboardModel(materials(), keys);
  return (BUILDERS[type] ?? genericModel)(materials());
}

/** 用户自选的 .glb：缩放到统一大小、放到地面中间。 */
async function customModel(url) {
  const { GLTFLoader } = await import("../vendor/three/addons/loaders/GLTFLoader.js");
  const gltf = await new GLTFLoader().loadAsync(url);
  const obj = gltf.scene;
  const box = new THREE.Box3().setFromObject(obj);
  const size = box.getSize(new THREE.Vector3());
  const s = 2.2 / Math.max(size.x, size.y, size.z, 1e-6);
  obj.scale.setScalar(s);
  const b2 = new THREE.Box3().setFromObject(obj);
  const c = b2.getCenter(new THREE.Vector3());
  obj.position.sub(new THREE.Vector3(c.x, b2.min.y, c.z));
  const g = new THREE.Group();
  g.add(obj);
  return { group: g, glow: [] };
}

function dispose(obj) {
  obj?.traverse((o) => {
    o.geometry?.dispose();
    for (const mat of [o.material].flat().filter(Boolean)) {
      for (const v of Object.values(mat)) if (v?.isTexture) v.dispose();
      mat.dispose();
    }
  });
}

/**
 * 投影：容器（w×h，在画布里的位置 x,y）里看到的画面和视角 BASE_FOV、宽高比 w/h 的普通相机一样，
 * 画布其余部分接着往外画。做法是以容器中心为主点，虚拟一块对称的大画面（Wv×Hv），画布是其中一块（setViewOffset）。
 */
function project(v) {
  const c = v.camera;
  const { W, H, ...r } = v.view ?? { W: 1, H: 1, x: 0, y: 0, w: 1, h: 1 };
  const { x, y, w, h } = followed(v, r);
  const t = Math.tan(THREE.MathUtils.degToRad(BASE_FOV / 2));
  const cx = x + w / 2, cy = y + h / 2;
  const Wv = 2 * Math.max(cx, W - cx), Hv = 2 * Math.max(cy, H - cy);
  c.fov = THREE.MathUtils.radToDeg(2 * Math.atan((t * Hv) / h));
  c.aspect = Wv / Hv;
  c.setViewOffset(Wv, Hv, Wv / 2 - cx, Hv / 2 - cy, W, H);
  c.updateProjectionMatrix();
}

/**
 * 页面用 CSS 的 translate / scale 挪动、缩放设备图所在的那一层（带 data-3d-follow 的祖先）时（设备页展开详情卡片，模型往左收），
 * 模型跟着走：把同样的平移、缩放套到容器的位置上再投影，画布大小不变。读的是计算样式，CSS 过渡进行中拿到的就是这一帧的值，
 * 所以模型和页面上的 2D 元素用的是同一条缓动曲线、同一个时长。缩放以那一层的中心为原点（transform-origin 默认值）。
 */
function followed(v, r) {
  const f = v.follow;
  if (!f?.isConnected || !v.layer) return r;
  const cs = getComputedStyle(f);
  const [tx = 0, ty = 0] = cs.translate === "none" ? [] : cs.translate.split(" ").map((x) => parseFloat(x) || 0);
  const k = cs.scale === "none" ? 1 : parseFloat(cs.scale) || 1;
  if (!tx && !ty && k === 1) return r;
  const o = offsetRect(f, v.layer), ox = o.x + o.w / 2, oy = o.y + o.h / 2;
  return { x: ox + (r.x - ox) * k + tx, y: oy + (r.y - oy) * k + ty, w: r.w * k, h: r.h * k };
}

/** 设备图正在做 translate / scale 过渡（不算一直在放的上下浮动动画）。 */
const following = (v) => !!v.follow?.getAnimations?.().some((a) => a.transitionProperty === "translate" || a.transitionProperty === "scale");

/** el 在 layer 里的位置和大小（按排版算，不含 transform：设备图上下浮动、切换时的滑入动画都不影响）。 */
function offsetRect(el, layer) {
  let x = 0, y = 0, e = el;
  while (e && e !== layer) {
    x += e.offsetLeft; y += e.offsetTop;
    e = e.offsetParent;
  }
  if (e !== layer) { // layer 不在 offsetParent 链上（没定位）：退回用屏幕坐标算
    const a = el.getBoundingClientRect(), b = layer.getBoundingClientRect();
    return { x: a.left - b.left, y: a.top - b.top, w: a.width, h: a.height };
  }
  return { x, y, w: el.offsetWidth, h: el.offsetHeight };
}

/** 页面或容器大小、位置变了：画布跟着页面大小走，重新对位；容器宽高比变了就重新取景。 */
function relayout(v) {
  const layer = v.layer, c = v.container;
  if (!layer?.isConnected || !c?.isConnected) return;
  const W = layer.clientWidth, H = layer.clientHeight;
  const r = layer === c ? { x: 0, y: 0, w: W, h: H } : offsetRect(c, layer);
  if (W < 2 || H < 2 || r.w < 2 || r.h < 2) return;
  v.renderer.setSize(W, H, false);
  v.view = { W, H, ...r };
  const aspect = r.w / r.h;
  if (Math.abs(aspect - v.innerAspect) > 0.01) {
    v.innerAspect = aspect;
    frame(v, v.type); // 宽高比变了，重新取景（里面会重新投影）
  } else {
    project(v);
  }
  // 改画布大小会清空画面：马上画一帧，不等下一帧（不然切换设备时会空一下，露出底下的 2D 图）
  if (v.root && v.d) {
    applyLighting(v, performance.now());
    v.renderer.render(v.scene, v.camera);
  }
  v.dirty = true;
  kick();
}

/**
 * 相机摆在哪儿能完整看到模型（画面宽高比 aspect），按设备类型选一个好看的角度。
 * 按画面宽高比分别算水平、竖直方向需要的距离（模型会自转，水平方向按转一圈扫过的半径算）。
 * 主查看器和离屏快照用同一个取景，主页卡片上的快照和设备页的 3D 模型才能严丝合缝地接上。
 */
function poseFor(root, type, aspect) {
  const box = new THREE.Box3().setFromObject(root);
  const center = box.getCenter(new THREE.Vector3());
  const size = box.getSize(new THREE.Vector3());
  const rXZ = Math.hypot(size.x, size.z) / 2;
  // 键盘又长又扁，转一圈不好看，也会被迫缩得很小：不自动旋转，按实际大小取景
  const spin = type !== "keyboard";
  const halfW = spin ? rXZ : size.x / 2;
  const halfD = spin ? rXZ : size.z / 2;
  // 鼠标默认从使用者这一侧看（模型前方是 -z，相机在 +z 的后上方）：左右键和滚轮在远端、掌托在近处，
  // 侧键在左边，和手放在鼠标上时看到的一样。相机放在 -z 那侧会前后、左右都反过来。
  // 键盘从正前方高处往下看（约 62°），键帽一排排看得清，不像原来那样斜着看到侧面
  const dir = type === "keyboard" ? new THREE.Vector3(0, 1.9, 1) : type === "headset" ? new THREE.Vector3(0.9, 0.35, 1.3)
    : type === "mouse" ? new THREE.Vector3(0, 0.8, 1) : type === "pad" ? new THREE.Vector3(0, 1.25, 1)
    : new THREE.Vector3(1.2, 0.9, 1.5);
  dir.normalize();
  const elev = Math.asin(dir.y);
  const vHalf = THREE.MathUtils.degToRad(BASE_FOV / 2);
  const hHalf = Math.atan(Math.tan(vHalf) * aspect);
  const halfH = halfD * Math.sin(elev) + (size.y / 2) * Math.cos(elev);
  const dist = Math.max(halfW / Math.tan(hHalf), halfH / Math.tan(vHalf)) * 1.05 + halfD * 0.35;
  return { box, center, size, rXZ, spin, dist, position: center.clone().addScaledVector(dir, dist) };
}

/** 影子和底部补光放到模型下面。 */
function placeShadow(stage, p) {
  // 影子：会自转的设备用圆影（转到哪个角度都在身下）；键盘按自己的长宽画扁椭圆影，
  // 圆影比键盘宽出一大截，俯视时会在键盘上下各露出一片灰。
  if (!p.spin) stage.shadow.scale.set(p.size.x * 1.12, p.size.z * 1.6, 1); // 平面的局部 y 对应世界的 z
  else stage.shadow.scale.setScalar(p.rXZ * 1.6);
  stage.shadow.position.set(p.center.x, p.box.min.y - 0.005, p.center.z);
  // 底部补光放在模型下面远一点：太近会在底面打出一个小亮斑
  stage.glowLight.position.set(p.center.x, p.box.min.y - 0.35, p.center.z);
}

/** 影子按视线高低淡入淡出：从上往下看最明显，越平越淡，接近平视就隐藏（场景里没有地面，平视时影子是一条悬空的灰带）。 */
const shadowOpacity = (elev) => smooth(0.12, 0.55, elev);

/** 主查看器取景：相机回到默认角度（正面）。 */
function frame(v, type) {
  const p = poseFor(v.root, type, v.innerAspect);
  v.spin = p.spin;
  v.camera.position.copy(p.position);
  v.controls.target.copy(p.center);
  v.controls.minDistance = p.dist * 0.6;
  v.controls.maxDistance = p.dist * 1.8;
  v.camera.near = p.dist / 50;
  v.camera.far = p.dist * 10;
  project(v);
  v.controls.update();
  v.turn0 = v.controls.getAzimuthalAngle(); // 取景后的朝向算作转盘的 0°
  placeShadow(v, p);
}

// ---------- 灯光联动 ----------

const tmp = new THREE.Color();

/** 设备此刻的灯光颜色和强度（0~1）；没有灯、关灯或离线时强度为 0。 */
function lightingNow(d, t) {
  const L = d?.lighting;
  if (!L?.effects || L.effect === "off" || d.online === false) return { color: tmp.set(0x000000), k: 0 };
  const bright = (L.bright ?? 100) / 100;
  const period = Math.max(500, L.period ?? 4000);
  if (L.effect === "cycle") return { color: tmp.setHSL(((t / period) % 1 + 1) % 1, 0.9, 0.55), k: bright };
  if (L.effect === "custom") return { color: tmp.set(css("--accent", "#ec9bbd")), k: 0.8 };
  tmp.set(L.color ?? "#ffffff");
  if (L.effect === "breathe") return { color: tmp, k: bright * (0.12 + 0.88 * (0.5 - 0.5 * Math.cos((2 * Math.PI * t) / period))) };
  return { color: tmp, k: bright };
}

const animatedLight = (d) => d?.online !== false && ["breathe", "cycle"].includes(d?.lighting?.effect) && d?.lighting?.effects;

function applyLighting(v, t) {
  const { color, k } = lightingNow(v.d, t);
  // 按键位生成的键盘在自定义灯色时，每个键帽显示自己的颜色，不再整体泛一层主题色
  const perKey = !!v.keycaps && v.d?.lighting?.effect === "custom" && v.d.online !== false;
  for (const mat of v.glowMats) {
    mat.emissive.copy(color);
    mat.emissiveIntensity = 2.2 * k;
  }
  for (const mat of v.softMats) {
    mat.emissive.copy(color);
    mat.emissiveIntensity = perKey ? 0 : 0.35 * k;
  }
  if (v.keycaps) applyKeyColors(v, perKey);
  v.glowLight.color.copy(color);
  v.glowLight.intensity = 3 * k;
}

const keyTint = new THREE.Color(), keyBase = new THREE.Color(1, 1, 1);

/** 每个键帽的颜色：自定义灯色时用编辑器里当前那一套的颜色（不亮的键是白色键帽），否则全部白色。 */
function applyKeyColors(v, perKey) {
  const L = v.d?.lighting;
  const pic = perKey ? L.pictures?.[L.slot] ?? {} : null;
  for (const mesh of v.keycaps) {
    mesh.userData.keys.forEach((k, i) => {
      const c = pic?.[k.code];
      mesh.setColorAt(i, c ? keyTint.set(c) : keyBase);
    });
    mesh.instanceColor.needsUpdate = true;
  }
}

// ---------- 在键帽上涂色 ----------
// 灯光页的单键编辑器登记了画笔（paint.js）时：在键帽上按下开始一笔，拖过的键都涂上，松手交给编辑器提交；
// 按在键帽以外的地方照常旋转模型。用捕获阶段的监听器抢在 OrbitControls 前面，点中键帽时不让它开始旋转。

function setupPainting(v) {
  const ray = new THREE.Raycaster(), ndc = new THREE.Vector2();
  const keyAt = (x, y) => {
    if (!v.keycaps) return null;
    const r = v.renderer.domElement.getBoundingClientRect();
    if (!r.width || !r.height) return null;
    ndc.set(((x - r.left) / r.width) * 2 - 1, -((y - r.top) / r.height) * 2 + 1);
    ray.setFromCamera(ndc, v.camera);
    const hit = ray.intersectObjects(v.keycaps, false)[0];
    return hit ? hit.object.userData.keys[hit.instanceId] : null;
  };
  v.onPaintDown = (e) => {
    const p = getPainter();
    if (!p || e.button !== 0) return;
    const k = keyAt(e.clientX, e.clientY);
    if (!k) return;
    e.stopImmediatePropagation();
    e.preventDefault();
    const el = v.paintEl;
    const done = new Set([k.code]);
    let lx = e.clientX, ly = e.clientY;
    p.begin();
    p.paintKey(k.code);
    // 鼠标移得快时两次事件之间会隔好几个键：按 3 像素一步补上中间经过的点，划过的键一个不漏
    const move = (ev) => {
      const dx = ev.clientX - lx, dy = ev.clientY - ly;
      const steps = Math.max(1, Math.ceil(Math.hypot(dx, dy) / 3));
      for (let i = 1; i <= steps; i++) {
        const kk = keyAt(lx + (dx * i) / steps, ly + (dy * i) / steps);
        if (kk && !done.has(kk.code)) { done.add(kk.code); p.paintKey(kk.code); }
      }
      lx = ev.clientX; ly = ev.clientY;
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      p.end();
      v.dirty = true;
      kick();
    };
    el.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  // 鼠标移到键帽上时显示十字指针，提示这里可以涂
  v.onPaintHover = (e) => {
    if (e.buttons) return;
    v.paintEl.style.cursor = getPainter() && keyAt(e.clientX, e.clientY) ? "crosshair" : "";
  };
}

function attachPainting(v, el) {
  if (v.paintEl === el) return;
  v.paintEl?.removeEventListener("pointerdown", v.onPaintDown, true);
  v.paintEl?.removeEventListener("pointermove", v.onPaintHover);
  v.paintEl = el;
  el.addEventListener("pointerdown", v.onPaintDown, true);
  el.addEventListener("pointermove", v.onPaintHover);
}

// ---------- 渲染循环 ----------

function kick() {
  const v = V;
  if (!v || v.running) return;
  v.running = true;
  requestAnimationFrame(loop);
}

function loop(t) {
  const v = V;
  if (!v.container?.isConnected) { v.running = false; return; }
  v.controls.autoRotate = v.autoRotate && v.spin && !reducedMotion();
  const dt = v.prevT ? Math.min((t - v.prevT) / 1000, 0.1) : 0; // 秒；切回窗口时不会一下转一大截
  v.prevT = t;
  const moving = v.controls.update(dt); // 阻尼、自动旋转时返回 true
  v.shadow.material.opacity = shadowOpacity(Math.PI / 2 - v.controls.getPolarAngle());
  publishTurn(v);
  const anim = animatedLight(v.d);
  // 跟着页面挪动时每帧重新投影、每帧都画（和 CSS 过渡同步）；过渡刚结束的那一帧也按最终位置再投影一次
  const follow = following(v);
  if (follow || v.wasFollowing) { project(v); v.dirty = true; }
  v.wasFollowing = follow;
  // 平时最多 30 帧/秒，够平滑也省电
  if (t - v.lastFrame >= 33 || v.dirty) {
    applyLighting(v, t);
    v.renderer.render(v.scene, v.camera);
    v.lastFrame = t;
    v.dirty = false;
  }
  if (moving || anim || follow || v.interacting || v.controls.autoRotate) requestAnimationFrame(loop);
  else { v.running = false; v.prevT = 0; }
}

/**
 * 把模型转过的角度交给页面（CSS 变量 --dev3d-turn），底座的虚线转盘跟着同步转：
 * 自动旋转、用鼠标拖动都一样，模型不动转盘也不动。
 * 方向：相机方位角减小 θ（自动旋转、往右拖都是这样）时，模型朝向镜头的一侧往右移；
 * 放倒的圆环 rotate(-θ) 时离镜头近的那段弧也往右移，所以用 rotate(Δ方位角)。
 * 以前圆环没有透视，前后两半看不出远近，两种方向都会被看成反的（#11 因此取反过一次，是错的）；现在加了透视，近大远小。
 */
function publishTurn(v) {
  const deg = THREE.MathUtils.radToDeg(v.controls.getAzimuthalAngle() - v.turn0);
  document.documentElement.style.setProperty("--dev3d-turn", `${deg.toFixed(2)}deg`);
}

// ---------- 对外 ----------

/** WebGL 能不能用（老显卡、远程桌面可能不行，这时退回 2D 图片）。 */
export function supported() {
  try { return !!document.createElement("canvas").getContext("webgl2"); } catch { return false; }
}

/** 已经成功显示过 3D 模型（之后切换设备时可以直接盖住 2D 图，不用等淡出）。 */
export function ready() { return !!V?.root; }

export function setAutoRotate(on) {
  if (V) { V.autoRotate = on; kick(); }
}

/** 灯光设置变了：画一帧（静止时也能马上看到新颜色）。 */
export function invalidate() {
  if (V) { V.dirty = true; kick(); }
}

/** 模型的身份：设备、类型、键位、自选模型、外壳颜色都一样，就是同一个模型，不用重建。 */
const modelId = (d, modelUrl) => `${d.key}|${d.type}|${d.lighting?.layout ?? ""}|${d.lighting?.matrix?.length ?? 0}|${modelUrl ?? "builtin"}|${css("--model-body", "")}`;

/**
 * 在 container 里显示设备 d。modelUrl 是用户自选的 .glb（没有就用内置模型）。
 * reset 为 true 时模型没换也回到默认角度。返回 Promise，模型加载失败时 reject，调用方保留 2D 图片。
 */
export async function mount(container, d, modelUrl, { autoRotate = false, reset = false } = {}) {
  // 页面已经重画过、这是旧页面的设备图：什么都不做，不能把唯一的画布从新页面挪走。
  // 启动时第一次加载 three.js 要一会儿，这期间设备陆续到达、页面会重画好几次，每次都排了一个 mount；
  // three.js 加载完后这些 mount 的执行顺序不一定，旧页面的排在后面就会把画布挪进已经扔掉的页面，
  // 新页面的设备图却已标成就绪（2D 图隐藏），主设备区域就成了一片空白。
  if (!container.isConnected) return;
  V ??= createViewer();
  const v = V;
  v.autoRotate = autoRotate;
  const id = modelId(d, modelUrl);
  // 快速切换设备时，较早发起、较晚加载完的模型不能盖掉新的
  const seq = (v.seq = (v.seq ?? 0) + 1);
  if (v.model !== id) {
    const built = modelUrl ? await customModel(modelUrl) : builtinModel(d.type, d);
    if (seq !== v.seq || !container.isConnected) { dispose(built.group); return; }
    if (v.root) { v.scene.remove(v.root); dispose(v.root); }
    v.root = built.group;
    v.glowMats = built.glow;
    v.softMats = built.soft ?? [];
    v.keycaps = built.keycaps ?? null;
    v.scene.add(v.root);
    v.model = id;
    v.type = d.type;
    frame(v, d.type);
  } else if (reset) {
    frame(v, d.type); // 从主页点进来：回到默认角度（正面），和卡片上的快照一致
  }
  v.d = d;
  // 把唯一的画布挪进新页面（铺满页面，见文件开头）；拖动由设备图容器接收
  v.container = container;
  v.layer = container.closest("[data-3d-layer]") ?? container;
  v.layer.append(v.renderer.domElement);
  if (v.controls.domElement !== container) {
    v.controls.disconnect();
    v.controls.domElement = container;
    v.controls.connect(container);
  }
  attachPainting(v, container);
  // 设备图开始挪动（CSS 过渡）时让渲染循环转起来，逐帧跟着走
  v.follow?.removeEventListener("transitionrun", kick);
  v.follow = container.closest("[data-3d-follow]");
  v.follow?.addEventListener("transitionrun", kick);
  v.resize?.disconnect();
  v.resize = new ResizeObserver(() => relayout(v));
  v.resize.observe(v.layer);
  v.resize.observe(container);
  v.mounted = { container, modelUrl };
  relayout(v);
}

// ---------- 离屏快照（主页设备卡片上的小图） ----------
// 用一个单独的、不上屏的渲染器，按设备页同样的取景和灯光画一张图，存成 data URL，按模型和灯光缓存。
// 不碰主查看器那块唯一的画布。闲置一会儿就释放这个渲染器（下次要画再建）。

/** 快照（也就是设备页设备图）的宽高比：键盘 8:3，其余 4:3（和 layout-select.css 的 .sel-figure 一致）。 */
export const snapshotAspect = (d) => (d.type === "keyboard" ? 8 / 3 : 4 / 3);

const snaps = new Map();   // 缓存键 → Promise<data URL>
const snapDone = new Map(); // 缓存键 → data URL（已经画好的，给同步取用）
let snapR = null, snapIdle = 0, snapChain = Promise.resolve();

/** 灯光的签名：灯效、颜色、亮度、自定义灯色那一套的每键颜色、在不在线，任何一样变了快照就要重画。 */
function lightSig(d) {
  const L = d.lighting;
  if (!L?.effects) return `${d.online !== false}`;
  const pic = L.effect === "custom" ? JSON.stringify(L.pictures?.[L.slot] ?? {}) : "";
  return `${d.online !== false}|${L.effect}|${L.color}|${L.bright}|${L.slot ?? ""}|${pic}|${L.effect === "custom" ? css("--accent", "") : ""}`;
}
const snapKey = (d, modelUrl) => `${modelId(d, modelUrl)}#${lightSig(d)}`;

function snapRenderer() {
  clearTimeout(snapIdle);
  snapIdle = setTimeout(() => {
    if (!snapR) return;
    snapR.stage.scene.environment?.dispose();
    snapR.renderer.dispose();
    snapR.renderer.forceContextLoss();
    snapR = null;
  }, 8000);
  if (snapR) return snapR;
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, preserveDrawingBuffer: true, powerPreference: "low-power" });
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.domElement.addEventListener("webglcontextlost", () => { if (snapR?.renderer === renderer) snapR = null; });
  snapR = { renderer, stage: buildScene(renderer) };
  return snapR;
}

async function drawSnapshot(d, modelUrl) {
  const built = modelUrl ? await customModel(modelUrl) : builtinModel(d.type, d);
  try {
    const { renderer, stage } = snapRenderer();
    const aspect = snapshotAspect(d);
    const W = d.type === "keyboard" ? 1080 : 720, H = Math.round(W / aspect);
    renderer.setSize(W, H, false);
    stage.scene.add(built.group);
    const p = poseFor(built.group, d.type, aspect);
    const cam = new THREE.PerspectiveCamera(BASE_FOV, aspect, p.dist / 50, p.dist * 10);
    cam.position.copy(p.position);
    cam.lookAt(p.center);
    placeShadow(stage, p);
    stage.shadow.material.opacity = shadowOpacity(Math.asin(p.position.clone().sub(p.center).normalize().y));
    // 呼吸灯取最亮的那一刻
    applyLighting({ d, glowMats: built.glow, softMats: built.soft ?? [], keycaps: built.keycaps ?? null, glowLight: stage.glowLight }, (d.lighting?.period ?? 4000) / 2);
    renderer.render(stage.scene, cam);
    stage.scene.remove(built.group);
    return renderer.domElement.toDataURL("image/webp", 0.92);
  } finally {
    dispose(built.group);
  }
}

/** 已经画好的快照（没有就是 null，不等）。 */
export function snapshotCached(d, modelUrl) {
  return snapDone.get(snapKey(d, modelUrl)) ?? null;
}

/** 设备 d 的快照（data URL），和设备页默认角度看到的 3D 模型一样。同一个模型、同样的灯光只画一次。 */
export function snapshot(d, modelUrl) {
  const k = snapKey(d, modelUrl);
  let p = snaps.get(k);
  if (!p) {
    p = snapChain.then(() => drawSnapshot(d, modelUrl));
    snapChain = p.catch(() => {});
    p.then((url) => snapDone.set(k, url), () => snaps.delete(k)); // 画失败了下次再试
    snaps.set(k, p);
    // 只留最近的几十张（改灯光会不断产生新的）
    if (snaps.size > 40) { const old = snaps.keys().next().value; snaps.delete(old); snapDone.delete(old); }
  }
  return p;
}
