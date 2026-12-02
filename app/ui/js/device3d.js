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
  controls.autoRotateSpeed = 1.6;
  controls.minPolarAngle = 0.15;
  controls.maxPolarAngle = Math.PI / 2 + 0.25;

  const shadow = contactShadow();
  scene.add(shadow);

  const v = {
    renderer, scene, camera, controls, glowLight, shadow,
    root: null, glowMats: [], softMats: [], model: null, d: null, container: null, resize: null,
    autoRotate: true, running: false, dirty: true, interacting: false, lastFrame: 0,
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

function mouseModel(m) {
  const g = new THREE.Group();
  // 椭球变形成鼠标：底部压平、前窄后宽
  const geo = new THREE.SphereGeometry(1, 64, 40);
  const p = geo.attributes.position;
  for (let i = 0; i < p.count; i++) {
    let x = p.getX(i), y = p.getY(i), z = p.getZ(i);
    y = y < 0 ? y * 0.12 : y * (0.62 + 0.18 * z);
    x *= 0.62 * (1 + 0.12 * z);
    z *= 1.05;
    p.setXYZ(i, x, y, z);
  }
  geo.computeVertexNormals();
  g.add(new THREE.Mesh(geo, m.body));
  // 滚轮
  const wheel = new THREE.Mesh(new THREE.CylinderGeometry(0.1, 0.1, 0.07, 32), m.trim);
  wheel.rotation.z = Math.PI / 2;
  wheel.position.set(0, 0.41, -0.55);
  g.add(wheel);
  // 发光部位：背部标志 + 底部一圈灯带
  const glowA = m.glow(), glowB = m.glow();
  const logo = new THREE.Mesh(new THREE.CircleGeometry(0.13, 40), glowA);
  logo.position.set(0, 0.63, 0.42);
  logo.rotation.x = -Math.PI / 2 + 0.55;
  g.add(logo);
  const strip = new THREE.Mesh(new THREE.TorusGeometry(1, 0.018, 8, 96), glowB);
  strip.rotation.x = Math.PI / 2;
  strip.scale.set(0.6, 1.02, 1);
  strip.position.y = 0.05;
  g.add(strip);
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
  const dir = type === "keyboard" ? new THREE.Vector3(0, 1.0, 1.4) : type === "headset" ? new THREE.Vector3(0.9, 0.35, 1.3) : new THREE.Vector3(1.2, 0.9, 1.5);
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
  v.shadow.scale.setScalar(rXZ * 2.4);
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
  const moving = v.controls.update(); // 阻尼、自动旋转时返回 true
  const anim = animatedLight(v.d);
  // 最多 30 帧/秒，够平滑也省电
  if (t - v.lastFrame >= 33 || v.dirty) {
    applyLighting(v, t);
    v.renderer.render(v.scene, v.camera);
    v.lastFrame = t;
    v.dirty = false;
  }
  if (moving || anim || v.interacting || v.controls.autoRotate) requestAnimationFrame(loop);
  else v.running = false;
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
export async function mount(container, d, modelUrl, { autoRotate = true } = {}) {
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
