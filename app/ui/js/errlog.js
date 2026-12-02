// 在 main.js 之前加载（非模块脚本）：把页面错误和启动进度转发到后端日志，方便排查白屏。
(function () {
  const T = window.__TAURI__;
  const log = (m) => { try { T && T.core.invoke("ui_log", { msg: String(m) }); } catch (e) {} };
  window.__uiLog = log;
  window.addEventListener("error", (e) => log(`error: ${e.message} @ ${e.filename}:${e.lineno}`));
  window.addEventListener("unhandledrejection", (e) => log(`rejection: ${e.reason && (e.reason.stack || e.reason)}`));
  document.addEventListener("securitypolicyviolation", (e) => log(`csp: ${e.violatedDirective} ${e.blockedURI}`));
  log("errlog loaded, tauri=" + !!T);
})();
