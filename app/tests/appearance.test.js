// 外观解析：外观设置 + 系统状态 + 主题包 → 界面用的颜色变量。
import { test } from "node:test";
import assert from "node:assert/strict";
import { resolveAppearance } from "../ui/js/appearance.js";

// 素白主题包（内置），只取测试用得到的部分
const plain = {
  tokens: { paper: "#f4f5f7", ink: "#1f2328", muted: "#6b7280", line: "#e3e6ea", panel: "#ffffff", accent: "#e98fb4", radius: 12 },
  darkTokens: { paper: "#17191d", ink: "#e8eaed", muted: "#9aa0a6", line: "#2c3036", panel: "#202328" },
};
const lightSystem = { dark: false, accent: null };

test("浅色：用主题包的浅色配色", () => {
  const a = resolveAppearance({ mode: "light", accent: null }, lightSystem, plain);
  assert.equal(a.scheme, "light");
  assert.equal(a.vars["--paper"], "#f4f5f7");
  assert.equal(a.vars["--ink"], "#1f2328");
  assert.equal(a.vars["--accent"], "#e98fb4");
  assert.equal(a.vars["--radius"], "12px");
});

test("跟随系统：系统深色就深色，系统浅色就浅色", () => {
  assert.equal(resolveAppearance({ mode: "system", accent: null }, { dark: true, accent: null }, plain).scheme, "dark");
  assert.equal(resolveAppearance({ mode: "system", accent: null }, { dark: false, accent: null }, plain).scheme, "light");
});

test("主题包没写深色配色：选深色也保持浅色，不硬造颜色", () => {
  const lightOnly = { tokens: plain.tokens };
  const a = resolveAppearance({ mode: "dark", accent: null }, lightSystem, lightOnly);
  assert.equal(a.scheme, "light");
  assert.equal(a.vars["--paper"], "#f4f5f7");
});

test("自选强调色覆盖主题包的强调色，并配上看得清的文字颜色", () => {
  // 亮黄放在深色界面里（浅色底上它几乎看不见，会被下面那条规则调暗）
  const yellow = resolveAppearance({ mode: "dark", accent: "#ffd400" }, lightSystem, plain);
  assert.equal(yellow.vars["--accent"], "#ffd400");
  assert.equal(yellow.vars["--on-accent"], "#111111");
  const navy = resolveAppearance({ mode: "light", accent: "#1d4ed8" }, lightSystem, plain);
  assert.equal(navy.vars["--accent"], "#1d4ed8");
  assert.equal(navy.vars["--on-accent"], "#ffffff");
});

test("强调色跟随系统：用系统的强调色，读不到时退回主题包的", () => {
  const follow = { mode: "light", accent: "system" };
  assert.equal(resolveAppearance(follow, { dark: false, accent: "#0078d4" }, plain).vars["--accent"], "#0078d4");
  assert.equal(resolveAppearance(follow, { dark: false, accent: null }, plain).vars["--accent"], "#e98fb4");
});

test("3D 模型的颜色不跟着深浅色变：深色界面里鼠标仍是石墨黑", () => {
  for (const mode of ["light", "dark"]) {
    const v = resolveAppearance({ mode, accent: null }, lightSystem, plain).vars;
    assert.equal(v["--model-body"], "#2a2930");
    assert.equal(v["--model-trim"], "#7b7781");
    assert.equal(v["--model-cap"], "#f6f4ef");
  }
});

test("主题包的配色板变成 --palette-1…，最多 8 种", () => {
  const many = { tokens: { ...plain.tokens, palette: ["#000001", "#000002", "#000003", "#000004", "#000005", "#000006", "#000007", "#000008", "#000009"] } };
  const v = resolveAppearance({ mode: "light", accent: null }, lightSystem, many).vars;
  assert.equal(v["--palette-1"], "#000001");
  assert.equal(v["--palette-8"], "#000008");
  assert.equal(v["--palette-9"], undefined);
});

// WCAG 2 对比度（独立实现，用来核对结果，不调用被测代码）
const lum = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
  .map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
  .reduce((s, c, i) => s + c * [0.2126, 0.7152, 0.0722][i], 0);
const contrast = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05); };

// 强调色只用在选中投影、标志、底座光晕这类装饰上，不是正文：要求「明显看得见」（2:1），不是正文的 3:1，
// 否则素白自己的樱粉（浅色底上约 2.1:1）也会被改掉
test("强调色和底色几乎分不出来（深色界面里的深蓝强调色）：自动调到看得见，至少 2:1", () => {
  const dark = resolveAppearance({ mode: "dark", accent: "#121d38" }, lightSystem, plain).vars;
  assert.ok(contrast(dark["--accent"], dark["--paper"]) >= 2, `${dark["--accent"]} 在 ${dark["--paper"]} 上看不清`);
  const light = resolveAppearance({ mode: "light", accent: "#fff3b0" }, lightSystem, plain).vars;
  assert.ok(contrast(light["--accent"], light["--paper"]) >= 2, `${light["--accent"]} 在 ${light["--paper"]} 上看不清`);
  // 本来就看得见的不动，包括素白自己的樱粉
  assert.equal(resolveAppearance({ mode: "light", accent: "#0078d4" }, lightSystem, plain).vars["--accent"], "#0078d4");
  assert.equal(resolveAppearance({ mode: "light", accent: null }, lightSystem, plain).vars["--accent"], "#e98fb4");
});

test("深色：深色配色盖在浅色配色上，没写的（强调色、圆角）沿用浅色", () => {
  const a = resolveAppearance({ mode: "dark", accent: null }, lightSystem, plain);
  assert.equal(a.scheme, "dark");
  assert.equal(a.vars["--paper"], "#17191d");
  assert.equal(a.vars["--ink"], "#e8eaed");
  assert.equal(a.vars["--accent"], "#e98fb4");
  assert.equal(a.vars["--radius"], "12px");
});
