// 3D 设备展示（three.js）。只在「外观 → 设备展示：3D」时按需加载，不影响启动速度。
//
// * 全程序只有一个 WebGL 渲染器：每次重画页面时把同一块画布挪进新的容器，不会越开越多 WebGL 上下文。
// * 只在需要时渲染：自动旋转、拖动、灯效动画进行中才逐帧画；静止时停下来，窗口隐藏时浏览器也会停。
// * 内置模型用代码生成（鼠标、键盘、耳机、手柄、其他），不用厂商模型；用户可以给设备换成自己的 .glb。
// * 灯光联动：读设备当前的灯效（常亮 / 呼吸 / 彩虹），实时映射到模型的发光部位和底部光晕。
import * as THREE from "../vendor/three/build/three.module.js";
import { OrbitControls } from "../vendor/three/addons/controls/OrbitControls.js";
import { RoundedBoxGeometry } from "../vendor/three/addons/geometries/RoundedBoxGeometry.js";
import { RoomEnvironment } from "../vendor/three/addons/environments/RoomEnvironment.js";

let V = null; // 唯一的查看器

const reducedMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const css = (name, fallback) => getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;

function createViewer() {
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "low-power" });
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.domElement.className = "dev-3d-canvas";

  const scene = new THREE.Scene();
  const pmrem = new THREE.PMREMGenerator(renderer);
  scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
  scene.environmentIntensity = 0.55;
  const key = new THREE.DirectionalLight(0xffffff, 1.6);
  key.position.set(2.5, 4, 3);
  const rim = new THREE.DirectionalLight(0xffffff, 0.8);
  rim.position.set(-3, 2, -3);
  const glowLight = new THREE.PointLight(0xffffff, 0, 6, 1.6);
  glowLight.position.set(0, -0.1, 0);
  scene.add(key, rim, glowLight, new THREE.HemisphereLight(0xffffff, 0x888888, 0.6));

  const camera = new THREE.PerspectiveCamera(30, 1, 0.05, 100);
  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.enablePan = false;
  // 按真实时间转（update 传入帧间隔）：约 50 秒一圈，和显示器刷新率无关（原来按帧算，165Hz 屏上快近 3 倍）
  controls.autoRotateSpeed = 1.2;
  controls.minPolarAngle = 0.15;
  controls.maxPolarAngle = Math.PI / 2 + 0.25;

  const shadow = contactShadow();
  scene.add(shadow);

  const v = {
    renderer, scene, camera, controls, glowLight, shadow,
    root: null, glowMats: [], softMats: [], model: null, d: null, container: null, resize: null,
    autoRotate: false, running: false, dirty: true, interacting: false, lastFrame: 0, prevT: 0, turn0: 0,
  };
  controls.addEventListener("change", () => { v.dirty = true; kick(); });
  controls.addEventListener("start", () => { v.interacting = true; kick(); });
  controls.addEventListener("end", () => { v.interacting = false; });
  return v;
}

/** 模型下面一块柔和的圆形影子（贴图，不开实时阴影，省 GPU）。 */
function contactShadow() {
  const c = Object.assign(document.createElement("canvas"), { width: 128, height: 128 });
  const g = c.getContext("2d");
  const grad = g.createRadialGradient(64, 64, 4, 64, 64, 64);
  grad.addColorStop(0, "rgba(0,0,0,.32)");
  grad.addColorStop(1, "rgba(0,0,0,0)");
  g.fillStyle = grad;
  g.fillRect(0, 0, 128, 128);
  const mesh = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.MeshBasicMaterial({ map: new THREE.CanvasTexture(c), transparent: true, depthWrite: false }));
  mesh.rotation.x = -Math.PI / 2;
  return mesh;
}

// ---------- 内置模型（单位：1 ≈ 5 厘米） ----------

function materials() {
  const body = new THREE.MeshStandardMaterial({ color: new THREE.Color(css("--ink", "#2a2930")), roughness: 0.55, metalness: 0.1 });
  const trim = new THREE.MeshStandardMaterial({ color: new THREE.Color(css("--muted", "#7b7781")), roughness: 0.4, metalness: 0.25 });
  const light = new THREE.MeshStandardMaterial({ color: new THREE.Color(css("--panel", "#fffdf8")), roughness: 0.7 });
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

function keyboardModel(m) {
  const g = new THREE.Group();
  const W = 3.7, D = 1.3;
  const base = new THREE.Mesh(new RoundedBoxGeometry(W, 0.16, D, 3, 0.06), m.body);
  g.add(base);
  // 键帽：普通键用实例化网格，一次画完
  const cols = 15, rows = 5, pitch = 0.235, cap = 0.2;
  const keyMat = m.light.clone();
  keyMat.emissive = new THREE.Color(0x000000);
  const keys = new THREE.InstancedMesh(new RoundedBoxGeometry(cap, 0.09, cap, 2, 0.03), keyMat, cols * (rows - 1) + 8);
  const mtx = new THREE.Matrix4();
  let n = 0;
  const x0 = -((cols - 1) * pitch) / 2, z0 = -((rows - 1) * pitch) / 2;
  for (let r = 0; r < rows - 1; r++) {
    for (let c = 0; c < cols; c++) keys.setMatrixAt(n++, mtx.makeTranslation(x0 + c * pitch, 0.12, z0 + r * pitch));
  }
  // 最下一排：左右各四个键，中间是空格键（单独一块，占 7 个键宽）
  for (const c of [0, 1, 2, 3, 11, 12, 13, 14]) keys.setMatrixAt(n++, mtx.makeTranslation(x0 + c * pitch, 0.12, z0 + (rows - 1) * pitch));
  g.add(keys);
  const space = new THREE.Mesh(new RoundedBoxGeometry(pitch * 7 - 0.035, 0.09, cap, 2, 0.03), keyMat);
  space.position.set(x0 + 7 * pitch, 0.12, z0 + (rows - 1) * pitch);
  g.add(space);
  // 底部灯带
  const glowB = m.glow();
  const strip = new THREE.Mesh(new RoundedBoxGeometry(W + 0.02, 0.03, D + 0.02, 2, 0.015), glowB);
  strip.position.y = -0.085;
  g.add(strip);
  g.rotation.x = 0.06;
  // 键帽背光也跟着灯效发光（亮度低一些）
  return { group: g, glow: [glowB], soft: [keyMat] };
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

function gamepadModel(m) {
  const g = new THREE.Group();
  // 外形：和 2D 线稿同一条轮廓，挤出成实体
  const s = new THREE.Shape();
  s.moveTo(-0.5, 0.56);
  s.lineTo(0.5, 0.56);
  s.bezierCurveTo(0.95, 0.56, 1.1, 0.25, 1.28, -0.2);
  s.bezierCurveTo(1.42, -0.62, 1.32, -0.86, 1.08, -0.86);
  s.bezierCurveTo(0.86, -0.86, 0.7, -0.5, 0.5, -0.4);
  s.lineTo(-0.5, -0.4);
  s.bezierCurveTo(-0.7, -0.5, -0.86, -0.86, -1.08, -0.86);
  s.bezierCurveTo(-1.32, -0.86, -1.42, -0.62, -1.28, -0.2);
  s.bezierCurveTo(-1.1, 0.25, -0.95, 0.56, -0.5, 0.56);
  const geo = new THREE.ExtrudeGeometry(s, { depth: 0.22, bevelEnabled: true, bevelThickness: 0.08, bevelSize: 0.08, bevelSegments: 6, curveSegments: 32 });
  geo.center();
  const body = new THREE.Mesh(geo, m.body);
  body.rotation.x = -Math.PI / 2;
  g.add(body);
  const top = 0.2;
  for (const [x, z] of [[-0.55, 0.05], [0.35, 0.32]]) {
    const stick = new THREE.Mesh(new THREE.CylinderGeometry(0.15, 0.17, 0.1, 32), m.trim);
    stick.position.set(x, top + 0.03, z);
    g.add(stick);
  }
  for (const [x, z] of [[0.75, -0.18], [0.9, -0.04], [0.6, -0.04], [0.75, 0.1]]) {
    const btn = new THREE.Mesh(new THREE.SphereGeometry(0.06, 20, 12), m.light);
    btn.position.set(x, top, z);
    g.add(btn);
  }
  const dpad = new THREE.Mesh(new RoundedBoxGeometry(0.3, 0.05, 0.1, 2, 0.02), m.trim);
  dpad.position.set(-0.3, top, 0.32);
  g.add(dpad, dpad.clone().rotateY(Math.PI / 2));
  // 灯条
  const gm = m.glow();
  const bar = new THREE.Mesh(new RoundedBoxGeometry(0.7, 0.03, 0.08, 2, 0.015), gm);
  bar.position.set(0, top - 0.01, -0.42);
  g.add(bar);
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

function builtinModel(type) {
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
 * 把相机摆到能完整看到模型的位置，按设备类型选一个好看的角度。
 * 按画面宽高比分别算水平、竖直方向需要的距离（模型会自转，水平方向按转一圈扫过的半径算）。
 */
function frame(v, type) {
  const box = new THREE.Box3().setFromObject(v.root);
  const center = box.getCenter(new THREE.Vector3());
  const size = box.getSize(new THREE.Vector3());
  const rXZ = Math.hypot(size.x, size.z) / 2;
  // 键盘又长又扁，转一圈不好看，也会被迫缩得很小：不自动旋转，按实际大小取景
  v.spin = type !== "keyboard";
  const halfW = v.spin ? rXZ : size.x / 2;
  const halfD = v.spin ? rXZ : size.z / 2;
  // 鼠标默认从使用者这一侧看（模型前方是 -z，相机在 +z 的后上方）：左右键和滚轮在远端、掌托在近处，
  // 侧键在左边，和手放在鼠标上时看到的一样。相机放在 -z 那侧会前后、左右都反过来。
  // 键盘从正前方高处往下看（约 62°），键帽一排排看得清，不像原来那样斜着看到侧面
  const dir = type === "keyboard" ? new THREE.Vector3(0, 1.9, 1) : type === "headset" ? new THREE.Vector3(0.9, 0.35, 1.3)
    : type === "mouse" ? new THREE.Vector3(0, 0.8, 1) : new THREE.Vector3(1.2, 0.9, 1.5);
  dir.normalize();
  const elev = Math.asin(dir.y);
  const vHalf = THREE.MathUtils.degToRad(v.camera.fov / 2);
  const hHalf = Math.atan(Math.tan(vHalf) * v.camera.aspect);
  const halfH = halfD * Math.sin(elev) + (size.y / 2) * Math.cos(elev);
  const dist = Math.max(halfW / Math.tan(hHalf), halfH / Math.tan(vHalf)) * 1.05 + halfD * 0.35;
  v.camera.position.copy(center).addScaledVector(dir, dist);
  v.controls.target.copy(center);
  v.controls.minDistance = dist * 0.6;
  v.controls.maxDistance = dist * 1.8;
  v.camera.near = dist / 50;
  v.camera.far = dist * 10;
  v.camera.updateProjectionMatrix();
  v.controls.update();
  v.turn0 = v.controls.getAzimuthalAngle(); // 取景后的朝向算作转盘的 0°
  // 不自转的设备（键盘）拖动范围小一点：左右各 25°、上下小幅调整。转得太偏，长条形的键盘会被画布裁掉
  const fixed = !v.spin;
  v.controls.minAzimuthAngle = fixed ? v.turn0 - 0.44 : -Infinity;
  v.controls.maxAzimuthAngle = fixed ? v.turn0 + 0.44 : Infinity;
  v.controls.minPolarAngle = 0.15;
  v.controls.maxPolarAngle = fixed ? 0.95 : Math.PI / 2 + 0.25;
  // 影子：会自转的设备用圆影（转到哪个角度都在身下）；键盘按自己的长宽画扁椭圆影，
  // 圆影比键盘宽出一大截，俯视时会在键盘上下各露出一片灰，还会被画布边缘切出硬边
  if (fixed) v.shadow.scale.set(size.x * 1.12, size.z * 1.6, 1); // 平面的局部 y 对应世界的 z
  else v.shadow.scale.setScalar(rXZ * 1.6);
  v.shadow.position.set(center.x, box.min.y - 0.005, center.z);
  v.glowLight.position.set(center.x, box.min.y + 0.05, center.z);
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
  for (const mat of v.glowMats) {
    mat.emissive.copy(color);
    mat.emissiveIntensity = 2.2 * k;
  }
  for (const mat of v.softMats) {
    mat.emissive.copy(color);
    mat.emissiveIntensity = 0.35 * k;
  }
  v.glowLight.color.copy(color);
  v.glowLight.intensity = 3 * k;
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
  publishTurn(v);
  const anim = animatedLight(v.d);
  // 最多 30 帧/秒，够平滑也省电
  if (t - v.lastFrame >= 33 || v.dirty) {
    applyLighting(v, t);
    v.renderer.render(v.scene, v.camera);
    v.lastFrame = t;
    v.dirty = false;
  }
  if (moving || anim || v.interacting || v.controls.autoRotate) requestAnimationFrame(loop);
  else { v.running = false; v.prevT = 0; }
}

/**
 * 把模型转过的角度交给页面（CSS 变量 --dev3d-turn），底座的虚线转盘跟着同步转：
 * 自动旋转、用鼠标拖动都一样，模型不动转盘也不动。
 * 方向：相机方位角增加 θ 时，转盘用 rotate(-θ)。用 rotate(+θ) 时实际看到转盘和模型反着转（2026-12-03 实机反馈）。
 */
function publishTurn(v) {
  const deg = -THREE.MathUtils.radToDeg(v.controls.getAzimuthalAngle() - v.turn0);
  document.documentElement.style.setProperty("--dev3d-turn", `${deg.toFixed(2)}deg`);
}

// ---------- 对外 ----------

/** WebGL 能不能用（老显卡、远程桌面可能不行，这时退回 2D 图片）。 */
export function supported() {
  try { return !!document.createElement("canvas").getContext("webgl2"); } catch { return false; }
}

export function setAutoRotate(on) {
  if (V) { V.autoRotate = on; kick(); }
}

/** 灯光设置变了：画一帧（静止时也能马上看到新颜色）。 */
export function invalidate() {
  if (V) { V.dirty = true; kick(); }
}

/**
 * 在 container 里显示设备 d。modelUrl 是用户自选的 .glb（没有就用内置模型）。
 * 返回 Promise，模型加载失败时 reject，调用方保留 2D 图片。
 */
export async function mount(container, d, modelUrl, { autoRotate = false } = {}) {
  V ??= createViewer();
  const v = V;
  v.autoRotate = autoRotate;
  const id = `${d.key}|${d.type}|${modelUrl ?? "builtin"}|${css("--ink", "")}`;
  // 快速切换设备时，较早发起、较晚加载完的模型不能盖掉新的
  const seq = (v.seq = (v.seq ?? 0) + 1);
  if (v.model !== id) {
    const built = modelUrl ? await customModel(modelUrl) : builtinModel(d.type);
    if (seq !== v.seq) { dispose(built.group); return; }
    if (v.root) { v.scene.remove(v.root); dispose(v.root); }
    v.root = built.group;
    v.glowMats = built.glow;
    v.softMats = built.soft ?? [];
    v.scene.add(v.root);
    v.model = id;
    v.type = d.type;
    frame(v, d.type);
  }
  v.d = d;
  // 把唯一的画布挪进新容器，跟着容器大小变
  v.container = container;
  container.append(v.renderer.domElement);
  v.resize?.disconnect();
  v.resize = new ResizeObserver(() => {
    const { width, height } = container.getBoundingClientRect();
    if (width < 2 || height < 2) return;
    v.renderer.setSize(width, height, false);
    const aspect = width / height;
    if (Math.abs(aspect - v.camera.aspect) > 0.01) {
      v.camera.aspect = aspect;
      frame(v, v.type); // 宽高比变了，重新取景
    }
    v.dirty = true;
    kick();
  });
  v.resize.observe(container);
  v.dirty = true;
  kick();
}
