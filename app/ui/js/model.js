// 后端返回的设备数据 → 界面用的设备模型。演示设备直接按这个模型写（见 demo.js）。
//
// 界面设备模型：
// { key, model, type: "mouse"|"keyboard"|"pad"|"headset"|"other", brand, name, conn, host,
//   label（界面上显示的名字：用户改过名就用改的名字，否则就是设备名 name，由 main.js 填）,
//   online（false = 睡眠或关机，读数是上次的）, source（读数来源）, seenAt（最后读到的 Unix 秒）,
//   eta: { minutes, charging, current } | null（剩余时间 / 充满时间估算）,
//   battery: { pct, level(0~4，只给档位的设备), charging, mv },
//   dpi: { current, min, max, step, list } | null,
//   rate: { current, choices, writable（能不能从这里改） } | null,
//   lighting: { effects, effect, color, period, bright, ... } | null,
//   buttons: [按键名], rumble, sticks, demo }
import * as store from "./store.js";

const KINDS = { mouse: "mouse", keyboard: "keyboard", gamepad: "pad", headset: "headset", other: "other" };
const EFFECT_IDS = { 0x0000: "off", 0x0001: "static", 0x000a: "breathe", 0x0003: "cycle" };

export function fromBackend(r, host) {
  const b = r.battery;
  const zones = r.zones ?? [];
  // 只列出所有灯区都支持的效果
  const effects = Object.entries(EFFECT_IDS)
    .filter(([id]) => zones.length && zones.every((z) => z.effects.some((e) => e.id === +id)))
    .map(([, k]) => k);
  const saved = store.get("lights")[r.key];
  const choices = r.dpi?.choices;
  return {
    key: r.key,
    model: r.model,
    type: KINDS[r.kind] ?? "other",
    brand: r.brand,
    name: r.name,
    conn: r.conn,
    host,
    online: r.online !== false,
    source: r.source ?? "",
    seenAt: r.seen_at ?? null,
    eta: r.eta ?? null,
    battery: b ? {
      pct: b.percent ?? null,
      level: b.percent == null ? ({ Critical: 1, Low: 2, Good: 3, Full: 4 })[b.level] ?? null : null,
      charging: b.state === "Charging",
      full: b.state === "Full",
      mv: b.millivolts ?? null,
      // 由电压换算的百分比只是估计：数值照常显示，概览的电量说明里注明「按电压估算」
      approx: b.millivolts != null,
    } : null,
    dpi: r.dpi && (choices.Range || choices.List?.length) ? {
      current: r.dpi.current,
      default: r.dpi.default,
      min: choices.Range?.min ?? Math.min(...choices.List),
      max: choices.Range?.max ?? Math.max(...choices.List),
      step: choices.Range?.step ?? null,
      list: choices.List ?? null,
    } : null,
    // writable 为 false（罗技鼠标在板载配置模式）时只显示当前值，不给选项
    rate: r.rate ? { current: r.rate.current, choices: r.rate.choices, writable: r.rate.writable !== false && r.rate.choices.length > 1 } : null,
    lighting: effects.length ? { effects, effect: "static", color: "#ec9bbd", period: 4000, bright: 100, ...saved } : null,
    buttons: [], // 改键还没实现
    demo: false,
  };
}

/** 统一成 0~100 的电量；只报档位的设备按档位换算。 */
export const pct = (d) => (d.battery ? d.battery.pct ?? [5, 15, 35, 65, 100][d.battery.level ?? 0] : 0);
export const pctText = (d) => {
  if (!d.battery) return d.online === false ? "离线" : "—";
  // 按电压估算的电量也直接标数值，不加「≈」；是不是估算在概览的电量说明里写（「按电压估算」）
  const t = d.battery.pct != null ? `${d.battery.pct}%` : ["空", "很低", "低", "中", "高"][d.battery.level ?? 0];
  return d.online === false ? `${t} · 离线` : t;
};
/** 电量低：有百分比按 ≤20% 算；只报档位的设备，档位是「低」或「很低」就算。 */
export const isLow = (d) => {
  const b = d.battery;
  if (!b) return false;
  return b.pct != null ? b.pct <= 20 : (b.level ?? 0) <= 2;
};
/** 读数是多久以前的，例如「3 分钟前」；读数不到 90 秒算新鲜，返回 null。 */
export function ageText(d, now = Date.now() / 1000) {
  if (!d.seenAt) return null;
  const s = Math.max(0, now - d.seenAt);
  if (s < 90) return null;
  if (s < 3600) return `${Math.round(s / 60)} 分钟前`;
  if (s < 86400) return `${Math.round(s / 3600)} 小时前`;
  return `${Math.round(s / 86400)} 天前`;
}

/** 剩余时间文字，例如「预计还能用约 12 小时」「约 40 分钟充满」。 */
export function etaText(d) {
  const e = d.eta;
  if (!e) return null;
  const m = e.minutes;
  const span = m < 90 ? `${m} 分钟` : m < 48 * 60 ? `${Math.round(m / 60)} 小时` : `${Math.round(m / 1440)} 天`;
  if (e.charging) return `约 ${span}充满`;
  return `预计还能用约 ${span}${e.current ? "" : "（按过去几天的平均速度）"}`;
}

/** 还没有估算时的说明（数据不够、不硬猜）：[短句, 补充说明]；不需要说明时（充满、离线、没有电量）返回 null。 */
export function etaPendingText(d) {
  const b = d.battery;
  if (d.eta || !b || b.full || d.online === false || b.pct == null) return null;
  return b.charging ? ["充满时间：收集数据中", "，充一会儿后显示"] : ["预计使用时长：收集数据中", "，连续用满 1 小时、电量降 5% 后显示"];
}

/** 名字下面的小字：改过名时显示原来的设备名，否则显示品牌和类型。 */
/** 名字下面那一行：品牌；改过名字时再带上原来的型号名。类型不写，名字上面的标签已经有了。 */
export const subtitle = (d) => (d.label && d.label !== d.name ? [d.brand, d.name] : [d.brand]).filter(Boolean).join(" · ");

export const typeText = { mouse: "鼠标", keyboard: "键盘", pad: "手柄", headset: "耳机", other: "外设" };

/** 灯光设置 → 后端的 Effect 结构。常亮没有亮度参数，按亮度缩放颜色。 */
export function effectOf(L) {
  const rgb = [1, 3, 5].map((i) => parseInt(L.color.slice(i, i + 2), 16));
  const scaled = rgb.map((v) => Math.round((v * L.bright) / 100));
  switch (L.effect) {
    case "off": return { kind: "off" };
    case "static": return { kind: "static", rgb: scaled };
    case "breathe": return { kind: "breathe", rgb, period_ms: L.period, intensity: L.bright };
    case "cycle": return { kind: "cycle", period_ms: L.period, intensity: L.bright };
  }
  return null;
}
