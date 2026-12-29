// 软件更新卡片（设置页）：当前版本、有没有新版本、下载进度、「接收预发布版本」。
// 状态由后端给（src-tauri/src/update.rs 的 Status），这里只决定显示什么。
import { h } from "./dom.js";

/** 有新版本可以提示（齿轮上的圆点用）。 */
export const hasUpdate = (s) => !!s?.found;

/** 上次检查的时间：今天的只写时刻，更早的写日期。 */
export function checkedAt(sec, now = new Date()) {
  const t = new Date(sec * 1000);
  const hm = `${String(t.getHours()).padStart(2, "0")}:${String(t.getMinutes()).padStart(2, "0")}`;
  return t.toDateString() === now.toDateString() ? `今天 ${hm}` : `${t.getMonth() + 1}月${t.getDate()}日 ${hm}`;
}

/** 状态 → 要显示的文字和按钮。按钮的 act 是 check / install / page。出错时文字就是出错原因（不另起一行，设置页才放得下）。 */
export function updateView(s, now = new Date()) {
  const name = s.found ? `${s.found.version}${s.found.prerelease ? "（预发布）" : ""}` : "";
  const busy = (text, percent) => ({ text, percent, error: false, buttons: [], busy: true });
  if (s.phase === "checking") return busy("正在检查…");
  if (s.phase === "downloading") return busy(`正在下载 ${name}${s.percent == null ? "…" : ` ${s.percent}%`}`, s.percent ?? 0);
  if (s.phase === "installing") return busy("正在安装，完成后会重新打开星枢", 100);
  const page = { act: "page", label: s.installable ? "更新说明" : "打开下载页面" };
  if (s.found) return { text: s.error ?? `有新版本 ${name}`, error: !!s.error, busy: false,
    buttons: s.installable ? [{ act: "install", label: "更新并重启", primary: true }, page] : [page] };
  return { text: s.error ?? (s.checked_at ? `已是最新版本（${checkedAt(s.checked_at, now)} 检查）` : "还没有检查过更新"), error: !!s.error, busy: false,
    buttons: [{ act: "check", label: "检查更新" }] };
}

/** 卡片内容。u：{ status, prerelease, onCheck, onInstall, onPage, onPrerelease }。 */
export function updateBody(u) {
  const v = updateView(u.status);
  const on = { check: u.onCheck, install: u.onInstall, page: u.onPage };
  return h("div.st-update", { part: "update", "aria-busy": v.busy },
    h("div.row.spread", {},
      h("span", { role: "status", state: v.error ? "error" : null }, v.text),
      h("div.row", {}, v.buttons.map((b) => h(`button.btn.small${b.primary ? ".primary" : ""}`, { type: "button", part: "button", onclick: on[b.act] }, b.label)))),
    v.percent == null ? null : h("div.st-progress", { style: { "--done": `${v.percent}%` }, "aria-hidden": "true" }),
    h("label.st-check", {},
      h("input", { type: "checkbox", checked: u.prerelease, disabled: v.busy, onchange: (e) => u.onPrerelease(e.target.checked) }), "接收预发布版本"));
}
