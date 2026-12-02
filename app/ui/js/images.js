// 设备图。优先用主题提供的图，其次用 assets/devices/ 里的图（厂商图版权归厂商，不随仓库分发，
// 由用户自己放），都没有就画一个按类型区分的简单线稿。
import { h } from "./dom.js";

const LOCAL = {
  "logitech:pro-wireless": "gpw.png",
  "logitech:m650": "m650.png",
  "microsoft:xbox-wireless": "xbox.png",
  "nintendo:switch-pro": "pro.png",
  "keydous:nj98": "nj98.png",
};

let themeImages = {};
export function setThemeImages(map) { themeImages = map ?? {}; }

const FALLBACK = {
  mouse: `<svg viewBox="0 0 120 160"><path d="M60 10c27 0 44 21 44 56v34c0 30-19 50-44 50S16 130 16 100V66C16 31 33 10 60 10z"/><path d="M60 10v50M16 60h88"/><rect x="54" y="26" width="12" height="22" rx="6"/></svg>`,
  keyboard: `<svg viewBox="0 0 200 80"><rect x="6" y="8" width="188" height="64" rx="8"/>${Array.from({ length: 4 }, (_, r) => Array.from({ length: 13 }, (_, c) => `<rect x="${15 + c * 13.5}" y="${16 + r * 13}" width="10" height="10" rx="2"/>`).join("")).join("")}</svg>`,
  headset: `<svg viewBox="0 0 160 150"><path d="M22 92V76a58 58 0 0 1 116 0v16"/><rect x="12" y="88" width="30" height="48" rx="12"/><rect x="118" y="88" width="30" height="48" rx="12"/><path d="M42 130c10 8 22 12 34 12"/></svg>`,
  pad: `<svg viewBox="0 0 200 130"><path d="M50 18h100c22 0 33 17 39 47 6 32 2 55-13 57-13 2-23-19-32-28H56c-9 9-19 30-32 28C9 120 5 97 11 65c6-30 17-47 39-47z"/><circle cx="62" cy="54" r="12"/><circle cx="124" cy="84" r="12"/><circle cx="150" cy="46" r="5"/><circle cx="162" cy="58" r="5"/><circle cx="138" cy="58" r="5"/><circle cx="150" cy="70" r="5"/></svg>`,
};

/** 设备图元素。glow 是灯光颜色（没有灯或关灯时为空）。 */
export function deviceImage(d) {
  const L = d.lighting;
  const lit = L?.effects && L.effect !== "off";
  const glow = lit ? (L.effect === "custom" ? "var(--accent)" : L.color) : null;
  const wrap = h("div.dev-img", {
    part: "device-image",
    "data-type": d.type,
    "data-dev": d.key,
    state: [lit && "lit", lit && L.effect, d.online === false && "offline"],
    style: { "--glow": glow ?? "transparent", "--glow-period": (L?.period ?? 4000) + "ms" },
  });
  const src = themeImages[d.model] ?? (LOCAL[d.model] ? `assets/devices/${LOCAL[d.model]}` : null);
  const fallback = () => { wrap.innerHTML = FALLBACK[d.type] ?? FALLBACK.mouse; wrap.classList.add("fallback"); };
  if (src) {
    const img = h("img", { src, alt: `${d.brand} ${d.name}`, draggable: "false", onerror: fallback });
    wrap.append(img);
  } else fallback();
  return wrap;
}
