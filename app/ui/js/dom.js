// 小型 DOM 工具：h("div.a.b", { onclick, part: "battery" }, 子节点...)
// part / state 会写成 data-part / data-state，这是主题可以依赖的公开钩子。

export function h(sel, attrs = {}, ...kids) {
  const [tag, ...cls] = sel.split(".");
  const el = document.createElement(tag || "div");
  if (cls.length) el.className = cls.join(" ");
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "style") {
      for (const [p, x] of Object.entries(v)) p.startsWith("--") ? el.style.setProperty(p, x) : (el.style[p] = x);
    } else if (k === "html") el.innerHTML = v;
    else if (k === "part") el.dataset.part = v;
    else if (k === "state") el.dataset.state = Array.isArray(v) ? v.filter(Boolean).join(" ") : v;
    else if (k.startsWith("aria-")) el.setAttribute(k, String(v));
    else el.setAttribute(k, v === true ? "" : v);
  }
  append(el, kids);
  return el;
}

function append(el, kids) {
  for (const k of kids.flat(Infinity)) if (k != null && k !== false) el.append(k.nodeType ? k : document.createTextNode(String(k)));
}

/** 替换子节点，自动跳过 null / false。 */
export function put(el, ...kids) {
  el.replaceChildren();
  append(el, kids);
  return el;
}

/** 同一个 key 的调用在 ms 内只执行最后一次。 */
const timers = new Map();
export function debounce(key, ms, fn) {
  clearTimeout(timers.get(key));
  timers.set(key, setTimeout(() => { timers.delete(key); fn(); }, ms));
}

let toastTimer;
export function toast(msg, isError = false) {
  let el = document.querySelector("[data-part=toast]");
  if (!el) document.body.append((el = h("div.toast", { part: "toast", role: "status" })));
  el.textContent = msg;
  el.dataset.state = isError ? "error" : "";
  el.classList.remove("show"); void el.offsetWidth; el.classList.add("show");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.remove("show"), 2200);
}
