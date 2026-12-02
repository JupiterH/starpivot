// 演示设备：没有接设备、或在设置里打开「演示模式」时显示。手柄和 NJ98 的后端还没做，
// 在接入前也只在演示模式里出现。改动只存在内存里。
const MOUSE_BUTTONS = ["左键", "右键", "中键", "前侧键", "后侧键"];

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
      key: "demo:gpw", model: "logitech:pro-wireless", type: "mouse", brand: "Logitech", name: "PRO Wireless", nick: "小黑",
      conn: "LIGHTSPEED 接收器", host, battery: { pct: 53, charging: false, mv: 3827, approx: true }, eta: { minutes: 21 * 60, charging: false, current: true },
      dpi: { current: 1600, default: 800, min: 100, max: 25600, step: 50, list: null },
      rate: { current: 1000, choices: [125, 250, 500, 1000] },
      lighting: { effects: ["off", "static", "breathe", "cycle"], effect: "static", color: "#ec9bbd", period: 4000, bright: 100 },
      buttons: [...MOUSE_BUTTONS, "DPI 键"], demo: true,
    },
    {
      key: "demo:m650", model: "logitech:m650", type: "mouse", brand: "Logitech", name: "M650 B", nick: "小灰",
      conn: "蓝牙", host, battery: { pct: 15, charging: false }, dpi: null, rate: null, lighting: null,
      buttons: [...MOUSE_BUTTONS, "滚轮左倾", "滚轮右倾"], demo: true,
    },
    {
      key: "demo:gpx2", model: "logitech:pro-x-2-lightspeed", type: "headset", brand: "Logitech", name: "PRO X 2 LIGHTSPEED", nick: "小耳",
      conn: "无线接收器", host, online: false, seenAt: Math.floor(Date.now() / 1000) - 47 * 60, source: "HID++（演示：耳机关机时显示上次的读数）",
      battery: { pct: 72, charging: false, mv: 3920 }, dpi: null, rate: null, lighting: null, buttons: [], demo: true,
    },
    {
      key: "demo:xbox", model: "microsoft:xbox-wireless", type: "pad", brand: "Microsoft", name: "Xbox 无线控制器", nick: "雪球",
      conn: "蓝牙", host, battery: { pct: 80, charging: false }, dpi: null, rate: null, lighting: null,
      rumble: { left: 60, right: 60, triggers: 40 }, sticks: { deadzone: 8 },
      buttons: ["A", "B", "X", "Y", "LB", "RB", "LT", "RT", "View", "Menu"], demo: true,
    },
    {
      key: "demo:pro", model: "nintendo:switch-pro", type: "pad", brand: "Nintendo", name: "Pro 手柄", nick: "墨墨",
      conn: "蓝牙", host, battery: { pct: null, level: 3, charging: true }, dpi: null, rate: null,
      lighting: { kind: "pad", players: [true, false, false, false], home: 60 },
      rumble: { left: 50, right: 50 }, sticks: { deadzone: 10 },
      buttons: ["A", "B", "X", "Y", "L", "R", "ZL", "ZR", "−", "+", "Home", "截图"], demo: true,
    },
    {
      key: "demo:nj98", model: "keydous:nj98", type: "keyboard", brand: "Keydous", name: "NJ98", nick: "九八",
      conn: "蓝牙", host, battery: { pct: 62, charging: false }, dpi: null, rate: null,
      note: "NJ98 的后端还没接入，现在的灯光设置只是演示",
      lighting: {
        effects: ["off", "static", "breathe", "cycle", "custom"], effect: "custom", color: "#ec9bbd", period: 6000, bright: 80,
        layout: "nj98", slot: 0,
        pictures: [{ 26: "#ec9bbd", 4: "#ec9bbd", 22: "#ec9bbd", 7: "#ec9bbd", 41: "#df5a5e", 44: "#f2c84b" }, {}, {}, {}, {}],
      },
      buttons: [], demo: true,
    },
  ];
}
