// 演示设备：没有接设备、或在设置里打开「演示模式」时显示。手柄和 NJ98 的后端还没做，
// 在接入前也只在演示模式里出现。改动只存在内存里。
import { LAYOUT_DATA } from "./keyboards/layouts.js";
import { templateKeys } from "./keyboards/index.js";

const MOUSE_BUTTONS = ["左键", "右键", "中键", "前侧键", "后侧键"];

/**
 * 演示「没有键位数据的键盘」：拿 75% 模板拼一个按列排、每列 6 个位置的键盘矩阵（和容源键盘的矩阵一样的排法），
 * 界面只拿到矩阵，按它画方格。
 */
function demoMatrix() {
  const matrix = new Array(128).fill(0);
  let y0 = -1, row = -1;
  for (const k of templateKeys(LAYOUT_DATA.templates["75"].rows, { fn: 167837696 })) {
    if (k.y !== y0) { y0 = k.y; row += 1; }
    matrix[Math.floor(k.x) * 6 + row] = k.code;
  }
  return matrix;
}

const H = 3600;

/** 演示用的电量历史：过去 24 小时，中间充过一次电，最后落在设备当前的电量上。 */
export function demoHistory(d) {
  const now = Math.floor(Date.now() / 1000);
  const end = d.battery?.pct ?? [5, 15, 35, 65, 100][d.battery?.level ?? 3];
  const pts = [];
  // 24 小时前到 14 小时前：放电；14→12 小时前：充电到 100；之后放电到现在
  for (let t = now - 24 * H; t <= now; t += H / 2) {
    const age = (now - t) / H;
    let pct, chg = false;
    if (age > 14) pct = Math.round(70 - (24 - age) * 3);
    else if (age > 12) { pct = Math.round(40 + (14 - age) * 30); chg = true; }
    else pct = Math.round(100 - (12 - age) * ((100 - end) / 12));
    pts.push({ t, pct: Math.max(1, Math.min(100, pct)), chg });
  }
  pts[0].start = true;
  return pts;
}

export function demoDevices(host) {
  return [
    {
      key: "demo:gpw", model: "logitech:pro-wireless", type: "mouse", brand: "Logitech", name: "PRO Wireless",
      conn: "LIGHTSPEED 接收器", host, battery: { pct: 53, charging: false, mv: 3827, approx: true }, eta: { minutes: 21 * 60, charging: false, current: true },
      dpi: { current: 1600, default: 800, min: 100, max: 25600, step: 50, list: null },
      rate: { current: 1000, choices: [125, 250, 500, 1000], writable: true },
      lighting: { effects: ["off", "static", "breathe", "cycle"], effect: "static", color: "#ec9bbd", period: 4000, bright: 100 },
      buttons: [...MOUSE_BUTTONS, "DPI 键"], demo: true,
    },
    {
      key: "demo:m650", model: "logitech:m650", type: "mouse", brand: "Logitech", name: "M650 B",
      conn: "蓝牙", host, battery: { pct: 15, charging: false }, dpi: null, rate: null, lighting: null,
      buttons: [...MOUSE_BUTTONS, "滚轮左倾", "滚轮右倾"], demo: true,
    },
    {
      key: "demo:gpx2", model: "logitech:pro-x-2-lightspeed", type: "headset", brand: "Logitech", name: "PRO X 2 LIGHTSPEED",
      conn: "无线接收器", host, online: false, seenAt: Math.floor(Date.now() / 1000) - 47 * 60, source: "HID++（演示：耳机关机时显示上次的读数）",
      battery: { pct: 72, charging: false, mv: 3920 }, dpi: null, rate: null, lighting: null, buttons: [], demo: true,
    },
    {
      key: "demo:xbox", model: "microsoft:xbox-wireless", type: "pad", brand: "Microsoft", name: "Xbox 无线控制器",
      conn: "蓝牙", host, battery: { pct: 80, charging: false }, dpi: null, rate: null, lighting: null,
      rumble: { left: 60, right: 60, triggers: 40 }, sticks: { deadzone: 8 },
      buttons: ["A", "B", "X", "Y", "LB", "RB", "LT", "RT", "View", "Menu"], demo: true,
    },
    {
      key: "demo:pro", model: "nintendo:switch-pro", type: "pad", brand: "Nintendo", name: "Pro 手柄",
      conn: "蓝牙", host, battery: { pct: null, level: 3, charging: true }, dpi: null, rate: null,
      lighting: { kind: "pad", players: [true, false, false, false], home: 60 },
      rumble: { left: 50, right: 50 }, sticks: { deadzone: 10 },
      buttons: ["A", "B", "X", "Y", "L", "R", "ZL", "ZR", "−", "+", "Home", "截图"], demo: true,
    },
    {
      key: "demo:nj98", model: "keydous:nj98", type: "keyboard", brand: "Keydous", name: "NJ98",
      conn: "蓝牙", host, battery: { pct: 62, charging: false }, dpi: null, rate: null,
      note: "演示设备：接上真的 NJ98 后，自定义灯色会直接读写键盘",
      lighting: {
        effects: ["off", "static", "breathe", "cycle", "custom"], effect: "custom", color: "#ec9bbd", period: 6000, bright: 80,
        layout: "nj98", slot: 0, customBright: 3,
        pictures: [{ 26: "#ec9bbd", 4: "#ec9bbd", 22: "#ec9bbd", 7: "#ec9bbd", 41: "#df5a5e", 44: "#f2c84b" }, {}, {}, {}, {}],
      },
      buttons: [], demo: true,
    },
    {
      key: "demo:grid", model: "", type: "keyboard", brand: "演示", name: "75% 键盘",
      conn: "USB", host, battery: null, dpi: null, rate: null,
      note: "演示设备：星枢还没有这把键盘的键位数据，按键盘矩阵画成方格，照样能涂色",
      lighting: {
        effects: ["off", "static", "breathe", "cycle", "custom"], effect: "custom", color: "#7fb3ff", period: 6000, bright: 80,
        layout: "", matrix: demoMatrix(), gridRows: 6, slot: 0, customBright: 3,
        pictures: [{ 41: "#df5a5e", 26: "#7fb3ff", 4: "#7fb3ff", 22: "#7fb3ff", 7: "#7fb3ff" }, {}, {}, {}, {}],
      },
      buttons: [], demo: true,
    },
  ];
}
