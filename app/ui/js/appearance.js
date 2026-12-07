// 外观解析：外观设置（浅色 / 深色 / 跟随系统 + 强调色）、系统状态和主题包 → 界面用的颜色变量。
// 纯函数，不碰页面；页面怎么套用见 themes.js 的 applyAppearance。

/** 主题包 tokens 里的颜色 / 字体 → CSS 变量名。 */
const TOKEN_VARS = {
  paper: "--paper", ink: "--ink", muted: "--muted", line: "--line", panel: "--panel", accent: "--accent",
  font: "--font", displayFont: "--display",
};

/**
 * @param {{ mode: "light"|"dark"|"system", accent: null|"system"|string }} prefs 外观设置
 * @param {{ dark: boolean, accent: string|null }} system 系统此刻是不是深色、强调色是什么
 * @param {{ tokens?: object, darkTokens?: object }} theme 主题包
 * @returns {{ scheme: "light"|"dark", vars: Record<string, string> }}
 */
export function resolveAppearance(prefs, system, theme) {
  const wantsDark = prefs.mode === "dark" || (prefs.mode === "system" && system.dark);
  // 主题包没写深色配色：作者没设计深色，保持浅色，不硬造一套
  const scheme = wantsDark && theme.darkTokens ? "dark" : "light";
  // 深色配色盖在浅色配色上：深色里没写的（强调色、圆角、字体）沿用浅色
  const tokens = scheme === "dark" ? { ...theme.tokens, ...theme.darkTokens } : { ...theme.tokens };
  const vars = {};
  for (const [k, v] of Object.entries(TOKEN_VARS)) if (typeof tokens[k] === "string") vars[v] = tokens[k];
  if (typeof tokens.radius === "number") vars["--radius"] = `${tokens.radius}px`;
  (Array.isArray(tokens.palette) ? tokens.palette : []).slice(0, 8).forEach((c, i) => { vars[`--palette-${i + 1}`] = c; });
  // 强调色：自选的颜色 > 跟随系统（读得到时）> 主题包自带的
  const accent = prefs.accent === "system" ? system.accent : prefs.accent;
  if (isHex(accent)) vars["--accent"] = accent;
  // 强调色和底色几乎分不出来（对比不到 2:1，例如深色界面配深蓝的 Windows 强调色）：往墨色方向调，直到看得见。
  // 强调色只用在装饰上（选中投影、标志、底座光晕），不是正文，所以不要求正文的 3:1
  if (isHex(vars["--accent"]) && isHex(vars["--paper"]) && isHex(vars["--ink"])) vars["--accent"] = legible(vars["--accent"], vars["--paper"], vars["--ink"]);
  if (vars["--accent"]) vars["--on-accent"] = onColor(vars["--accent"]);
  // 3D 模型的材质颜色和界面配色分开：深色界面里鼠标仍是石墨黑，不会跟着「墨色」变成白色
  Object.assign(vars, MODEL_COLORS);
  return { scheme, vars };
}

/** 3D 模型的机身、按键 / 滚轮、键帽颜色，深浅色下都一样。 */
const MODEL_COLORS = { "--model-body": "#2a2930", "--model-trim": "#7b7781", "--model-cap": "#f6f4ef" };

const isHex = (c) => typeof c === "string" && /^#[0-9a-f]{6}$/i.test(c);

const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const hex = (c) => "#" + c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("");

/** 相对亮度（WCAG 2 公式）。 */
function luminance(h) {
  const [r, g, b] = rgb(h).map((v) => v / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

const contrast = (a, b) => { const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };

/** 颜色在底色上对比不到 2:1 时，每次往墨色混 10%，直到看得见（最多混到 90%）。 */
function legible(color, paper, ink) {
  const [c, k] = [rgb(color), rgb(ink)];
  for (let t = 0; t <= 0.9001; t += 0.1) {
    const mixed = hex(c.map((v, i) => v + (k[i] - v) * t));
    if (contrast(mixed, paper) >= 2) return mixed;
  }
  return hex(c.map((v, i) => v + (k[i] - v) * 0.9));
}

/** 放在这个颜色上的文字用黑还是白：亮的配黑字。 */
const onColor = (h) => (luminance(h) > 0.4 ? "#111111" : "#ffffff");
