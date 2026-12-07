// 主题系统。内置主题和用户主题用同一种清单格式（docs/THEMES.md）。
// 主题只能提供数据（theme.json）和样式（theme.css）+ 包内图片，不执行任何脚本。
import * as api from "./api.js";
import { setThemeImages } from "./images.js";
import { resolveAppearance } from "./appearance.js";

export const API_VERSION = 1;
// 内置只有「素白」。原来的「拼贴」（band）已删除，存过它的偏好会自动回到第一个主题。
const BUILTIN = ["plain"];

function validate(m) {
  if (!m || m.apiVersion !== API_VERSION) throw new Error(`apiVersion 应为 ${API_VERSION}`);
  if (typeof m.id !== "string" || !/^[a-z0-9][a-z0-9-]{1,40}$/.test(m.id)) throw new Error("id 只能用小写字母、数字和连字符");
  if (typeof m.name !== "string" || !m.name) throw new Error("缺少 name");
  return m;
}

/** 处理用户主题的 CSS：去掉 @import，url() 只允许包内相对路径和 data:，其余一律删掉。 */
function sanitizeCss(css, dir) {
  return css
    .replace(/@import[^;]*;?/gi, "")
    .replace(/url\(\s*(['"]?)([^'")]+)\1\s*\)/gi, (_, __, u) => {
      u = u.trim();
      if (u.startsWith("data:")) return `url("${u}")`;
      if (/^[a-z]+:|^\/\//i.test(u) || u.startsWith("/") || u.split(/[\\/]/).includes("..")) return "none";
      return `url("${api.fileUrl(`${dir}/${u}`)}")`;
    });
}

/** 读取全部可用主题：内置的 + 主题文件夹里的。坏掉的主题跳过并记下原因。 */
export async function loadThemes() {
  const themes = [], errors = [];
  for (const id of BUILTIN) {
    const m = await fetch(`themes/${id}/theme.json`).then((r) => r.json());
    themes.push({ ...m, builtin: true, cssHref: m.css ? `themes/${id}/${m.css}` : null, baseDir: `themes/${id}` });
  }
  for (const t of await api.listUserThemes()) {
    try {
      const m = validate(JSON.parse(t.manifest));
      if (themes.some((x) => x.id === m.id)) throw new Error(`id「${m.id}」和已有主题重复`);
      const images = Object.fromEntries(Object.entries(m.images ?? {})
        .filter(([, p]) => typeof p === "string" && !p.includes(".."))
        .map(([k, p]) => [k, api.fileUrl(`${t.dir}/${p}`)]));
      themes.push({ ...m, images, builtin: false, cssText: t.css ? sanitizeCss(t.css, t.dir) : "", baseDir: t.dir });
    } catch (e) {
      errors.push(`${t.dir.split(/[\\/]/).pop()}：${e.message}`);
    }
  }
  return { themes, errors };
}

/**
 * 套用外观：按外观设置、系统状态和主题包算出颜色变量（appearance.js），写到页面上，换主题包的样式表和设备图。
 * 返回这次的结果：scheme 是实际用的浅色 / 深色（主题包没写深色配色时，选深色也是浅色）。
 */
export function applyAppearance(t, prefs, system) {
  const root = document.documentElement;
  const { scheme, vars } = resolveAppearance(prefs, system, t);
  // 先清掉上一次写的变量
  for (const name of [...root.style]) if (name.startsWith("--")) root.style.removeProperty(name);
  for (const [k, v] of Object.entries(vars)) root.style.setProperty(k, v);
  root.style.colorScheme = scheme; // 滚动条、输入框等系统控件跟着深浅色
  root.dataset.scheme = scheme;

  if (document.body.dataset.theme !== t.id) {
    document.getElementById("theme-css")?.remove();
    if (t.cssHref) document.head.append(Object.assign(document.createElement("link"), { id: "theme-css", rel: "stylesheet", href: t.cssHref }));
    else if (t.cssText) document.head.append(Object.assign(document.createElement("style"), { id: "theme-css", textContent: t.cssText }));
    document.body.dataset.theme = t.id;
  }
  setThemeImages(t.images);
  return { scheme };
}

/** 主题的配色（给灯光取色、设备代表色用）。 */
export function palette(t) {
  return t.tokens?.palette?.length ? t.tokens.palette : ["#ec9bbd", "#f2c84b", "#4f8fd1", "#df5a5e", "#5fae9e"];
}
