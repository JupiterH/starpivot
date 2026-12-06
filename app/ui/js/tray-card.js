// 托盘卡片：鼠标停在通知区某台设备的电量图标上时弹出的小卡片。
// 窗口由后端建好、摆好位置（src-tauri/src/tray_win.rs），这里只画内容、报告鼠标进出、淡入淡出。
import { h, put } from "./dom.js";
import { fromBackend } from "./model.js";
import { battery, historyChart } from "./widgets.js";
import * as api from "./api.js";

const T = window.__TAURI__;
const card = document.getElementById("card");
// 曲线：过去 12 小时 + 未来 12 小时预测
const PAST_HOURS = 12;
const ctx = { loadHistory: (d) => api.deviceHistory(d.key, PAST_HOURS) };

function render({ device, name }) {
  const d = fromBackend(device, null);
  put(card,
    h("div.tc-head", {},
      h("span.tc-name", {}, name),
      d.conn ? h("span.tc-conn", {}, d.conn) : null),
    battery(d),
    historyChart(d, ctx, { pastHours: PAST_HOURS }));
  card.classList.add("shown");
}

if (T) {
  T.event.listen("tray-card", (e) => render(e.payload));
  T.event.listen("tray-card-fade", () => card.classList.remove("shown"));
  card.addEventListener("mouseenter", () => T.core.invoke("tray_card_hover", { inside: true }));
  card.addEventListener("mouseleave", () => T.core.invoke("tray_card_hover", { inside: false }));
  // 页面加载好之前错过的内容
  T.core.invoke("tray_card_current").then((p) => p && render(p));
}
