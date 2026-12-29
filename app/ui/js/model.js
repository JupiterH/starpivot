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
//   note（概览和灯光页里的说明）, alert（主页卡片状态行上的短提示）,
//   buttons: [按键名], rumble, sticks, demo }
import * as store from "./store.js";

const KINDS = { mouse: "mouse", keyboard: "keyboard", gamepad: "pad", headset: "headset", other: "other" };
const EFFECT_IDS = { 0x0000: "off", 0x0001: "static", 0x000a: "breathe", 0x0003: "cycle" };

/** 从键盘读来的每键颜色，按设备记住：后台刷新会重建设备对象，颜色不能跟着丢。 */
const keyboards = new Map();
function keyboardCache(key, slots) {
  let c = keyboards.get(key);
  if (!c || c.pictures.length !== slots) keyboards.set(key, (c = { pictures: Array.from({ length: slots }, () => ({})), loaded: new Set() }));
  return c;
}

/** 键盘读来的颜色 [{code, rgb}] → 编辑器用的 { 键码: "#rrggbb" }，黑色（不亮）不记。 */
export function pictureOf(colors) {
  const pic = {};
  for (const { code, rgb } of colors) {
    if (rgb.some((v) => v)) pic[code] = "#" + rgb.map((v) => v.toString(16).padStart(2, "0")).join("");
  }
  return pic;
}

/** 单键灯光（键盘支持自定义灯色时）：效果里加上「自定义按键」，带上键位、套数、当前套和亮度。 */
function keyLightingOf(r, saved) {
  const kl = r.key_lighting;
  // 这次没有单键灯光（例如这种连接下还没验证过）：不沿用上次存的「自定义」
  if (!kl) return saved?.effect === "custom" ? { effect: "static" } : {};
  const cache = keyboardCache(r.key, kl.slots);
  return {
    layout: kl.layout, matrix: kl.matrix ?? [], gridRows: kl.grid_rows ?? 0, slots: kl.slots, live: true,
    slot: kl.active ? kl.slot : Math.min(saved?.slot ?? 0, kl.slots - 1),
    customBright: kl.brightness, pictures: cache.pictures, loaded: cache.loaded,
    // 键盘正在用自定义灯色就显示它；没在用时不沿用上次存的「自定义」（键盘可能被别的软件改过）
    ...(kl.active ? { effect: "custom" } : saved?.effect === "custom" ? { effect: "static" } : {}),
  };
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
  // 灯光：先用星枢上次存的；设备读得回当前灯效时以设备为准（自定义灯色在用时由 keyLightingOf 给）
  const lastSet = { effect: "static", color: "#ec9bbd", period: 4000, bright: 100, ...saved };
  const read = r.effect && !r.key_lighting?.active ? lightFromDevice(lastSet, r.effect) : null;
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
    lighting: effects.length
      ? { effects: r.key_lighting ? [...effects, "custom"] : effects, ...lastSet, ...keyLightingOf(r, saved), ...read,
        // 读不回灯效的设备（界面注明「上次由星枢设置」）
        fromDevice: !!read || !!r.key_lighting?.active }
      : null,
    buttons: [], // 改键还没实现
    // 概览和灯光页里的说明：先是需要用户动手的提示（例如「重新插拔接收器」），
    // 再是型号有、但这种连接下还没实机验证过写入的功能（只显示读数）
    note: [r.notice?.text, r.unverified?.length
      ? `${r.unverified.join("、")}在当前连接下还没实机验证过修改。为免把错误的设置存进设备，暂时只显示读数、不开放修改。`
      : null].filter(Boolean).join("") || null,
    // 有把握的提示在主页卡片的状态行也说一句
    alert: r.notice?.short ?? null,
    demo: false,
  };
}

const hex = (rgb) => "#" + rgb.map((v) => v.toString(16).padStart(2, "0")).join("");

/**
 * 设备读回的灯效（后端的 Effect）→ 界面的灯光字段 { effect, color, period, bright }。
 * 和星枢上次设的（saved）写出来一样时用 saved：常亮的亮度缩进了颜色里，读回来分不出颜色和亮度。
 * 不一样（被别的软件改过）就按设备上的；关灯时颜色、周期沿用 saved。
 */
export function lightFromDevice(saved, e) {
  const fromDev = fromEffect(saved, e);
  const same = saved.effect === e.kind && JSON.stringify(effectOf(saved)) === JSON.stringify(effectOf(fromDev));
  return same ? { effect: saved.effect, color: saved.color, period: saved.period, bright: saved.bright } : fromDev;
}

function fromEffect(saved, e) {
  const bright = (i) => (i ? i : 100);
  switch (e.kind) {
    case "off": return { effect: "off", color: saved.color, period: saved.period, bright: saved.bright };
    case "static": return { effect: "static", color: hex(e.rgb), period: saved.period, bright: 100 };
    case "breathe": return { effect: "breathe", color: hex(e.rgb), period: e.period_ms, bright: bright(e.intensity) };
    case "cycle": return { effect: "cycle", color: saved.color, period: e.period_ms, bright: bright(e.intensity) };
  }
  return { ...saved };
}

/** 统一成 0~100 的电量；只报档位的设备按档位换算。 */
export const pct = (d) => (d.battery ? d.battery.pct ?? [5, 15, 35, 65, 100][d.battery.level ?? 0] : 0);
export const pctText = (d) => {
  // 没有电量读数的设备（有线耳机、有线键盘等）直接写「有线连接」，不画空的电量条
  if (!d.battery) return d.online === false ? "离线" : "有线连接";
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

/**
 * 主页设备卡片上的状态行：{ state: "alert" | "offline" | "wired" | "charging" | "battery", text }。
 * 卡片窄，只写一句：需要用户动手的提示最先（接收器卡住时上次的读数会显示成离线，但键盘其实在线）；离线写多久以前读到的；充电写充满时间；用电池写预计时长（不带括号里的说明）。
 */
export function cardStatus(d, now = Date.now() / 1000) {
  if (d.alert) return { state: "alert", text: d.alert };
  if (d.online === false) {
    const age = ageText(d, now);
    return { state: "offline", text: age ? `离线 · ${age}` : "离线" };
  }
  if (!d.battery) return { state: "wired", text: "有线连接" };
  const eta = etaText(d)?.replace(/（.*）$/, "");
  if (d.battery.charging) return { state: "charging", text: eta ? `充电中 · ${eta}` : "充电中" };
  if (d.battery.full) return { state: "battery", text: "已充满" };
  return { state: "battery", text: eta ?? "续航收集数据中" };
}

/** 还没有估算时的说明（数据不够、不硬猜）：[短句, 补充说明]；不需要说明时（充满、离线、没有电量）返回 null。 */
export function etaPendingText(d) {
  const b = d.battery;
  if (d.eta || !b || b.full || d.online === false || b.pct == null) return null;
  return b.charging ? ["充满时间：收集数据中", "，充一会儿后显示"] : ["预计使用时长：收集数据中", "，连续用满 1 小时、电量降 5% 后显示"];
}

/** 名字下面的小字：只写品牌。类型在名字上面的标签里；改过名也不带原名（原来的设备名在「自定义」分区里看）。 */
export const subtitle = (d) => d.brand ?? "";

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
