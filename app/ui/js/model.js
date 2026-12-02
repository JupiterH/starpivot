// 后端返回的设备数据 → 界面用的设备模型。演示设备直接按这个模型写（见 demo.js）。
//
// 界面设备模型：
// { key, model, type: "mouse"|"keyboard"|"pad"|"headset"|"other", brand, name, nick, conn, host,
//   online（false = 睡眠或关机，读数是上次的）, source（读数来源）,
//   battery: { pct, level(0~4，只给档位的设备), charging, mv },
//   dpi: { current, min, max, step, list } | null,
//   rate: { current, choices } | null,
//   lighting: { effects, effect, color, period, bright, ... } | null,
//   buttons: [按键名], rumble, sticks, demo }
import * as store from "./store.js";

const KINDS = { mouse: "mouse", keyboard: "keyboard", gamepad: "pad", headset: "headset", other: "other" };
const EFFECT_IDS = { 0x0000: "off", 0x0001: "static", 0x000a: "breathe", 0x0003: "cycle" };

/** 默认昵称：型号里最有辨识度的一段。 */
function defaultNick(name) {
  const w = name.replace(/^(logitech|logi)\s+/i, "").split(/\s+/);
  return w.find((x) => /\d/.test(x)) ?? w[0] ?? name;
}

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
    nick: store.get("nicks")[r.key] ?? defaultNick(r.name),
    conn: r.conn,
    host,
    online: r.online !== false,
    source: r.source ?? "",
    battery: b ? {
      pct: b.percent ?? null,
      level: b.percent == null ? ({ Critical: 1, Low: 2, Good: 3, Full: 4 })[b.level] ?? null : null,
      charging: b.state === "Charging",
      full: b.state === "Full",
      mv: b.millivolts ?? null,
    } : null,
    dpi: r.dpi && (choices.Range || choices.List?.length) ? {
      current: r.dpi.current,
      default: r.dpi.default,
      min: choices.Range?.min ?? Math.min(...choices.List),
      max: choices.Range?.max ?? Math.max(...choices.List),
      step: choices.Range?.step ?? null,
      list: choices.List ?? null,
    } : null,
    rate: r.rate && r.rate.choices.length > 1 ? { current: r.rate.current, choices: r.rate.choices } : null,
    lighting: effects.length ? { effects, effect: "static", color: "#ec9bbd", period: 4000, bright: 100, ...saved } : null,
    buttons: [], // 改键还没实现
    demo: false,
  };
}

/** 统一成 0~100 的电量；只报档位的设备按档位换算。 */
export const pct = (d) => (d.battery ? d.battery.pct ?? [5, 15, 35, 65, 100][d.battery.level ?? 0] : 0);
export const pctText = (d) => {
  if (!d.battery) return d.online === false ? "离线" : "—";
  const t = d.battery.pct != null ? `${d.battery.pct}%` : ["空", "很低", "低", "中", "高"][d.battery.level ?? 0];
  return d.online === false ? `${t} · 离线` : t;
};
/** 电量低：有百分比按 ≤20% 算；只报档位的设备，档位是「低」或「很低」就算。 */
export const isLow = (d) => {
  const b = d.battery;
  if (!b) return false;
  return b.pct != null ? b.pct <= 20 : (b.level ?? 0) <= 2;
};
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
