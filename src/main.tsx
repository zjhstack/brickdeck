import React from 'react';
import ReactDOM from 'react-dom/client';
import { invoke } from '@tauri-apps/api/core';
import App from './App';
import { HudWindow } from './features/overlay/HudWindow';
import { ThemeProvider } from './design/ThemeProvider';
import './index.css';

// ★ 同一个前端包要服务两种宿主窗口（Tauri 只打一份 frontendDist）：
//   主窗口      → index.html            → 完整 App
//   桌面浮窗 HUD → 见 `ipc::hud::open`   → 只有只读提醒面板（透明底、无页签）
//   两个判据，命中任一：
//     ① 建窗时注入的 `window.__BRICKDECK_HUD__ = 1`（**主判据**，不受 URL 拼接影响）
//     ② URL 片段 `#/hud`（备用判据，方便在浏览器里手工打开调试）
declare global {
  interface Window {
    __BRICKDECK_HUD__?: number;
  }
}
const isHud =
  window.__BRICKDECK_HUD__ === 1
  || window.location.hash.replace(/^#\/?/, '').toLowerCase() === 'hud';

// ★ 前端留痕（诊断）：release 版没有控制台，JS 出错 / 页面压根没跑起来，
//   从外面看都只是"界面没反应"。把关键节点写进启动日志，前后端就串起来了。
//   只写日志、不返回数据，`ipc::diag::ui_log` 里不碰数据库和窗口。
//
// ⚠️ 这个函数必须**永不抛出、永不阻塞**：它在 `createRoot().render()` 之前就被调用，
//   若它抛错，整个入口模块会在渲染前中断 —— 那就成了"诊断代码把界面搞白"。
//   所以：同步异常 try/catch 吃掉、Promise 拒绝 `.catch()` 吃掉，两者都不放过。
const uiLog = (m: string) => {
  try {
    invoke('ui_log', { msg: m }).catch(() => { /* 日志写不进去不影响使用 */ });
  } catch { /* 同上：诊断通道绝不能影响启动 */ }
};
window.addEventListener('error', (e) => {
  uiLog(`JS 运行时错误: ${e.message} @ ${e.filename}:${e.lineno}`);
});
window.addEventListener('unhandledrejection', (e) => {
  uiLog(`未处理的 Promise 拒绝: ${String(e.reason)}`);
});
uiLog(`入口脚本开始执行（isHud=${isHud}）`);

// 浮窗宿主页要透明（否则整块黑底会挡住游戏）—— 开关只有这一个属性，
// 对应样式在 index.css 末尾的「T-INFRA-04 桌面浮窗宿主页」段。
if (isHud) document.documentElement.dataset.hud = '1';

// ThemeProvider 放在最外层：主题是全局的，任何页签都要能读到，
// 且换主题时只改 CSS 变量，不需要让整棵树重渲染。
ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <ThemeProvider>
      {isHud ? <HudWindow /> : <App />}
    </ThemeProvider>
  </React.StrictMode>,
);
uiLog('已提交渲染');

// ★ 无头自检（T-INFRA-04）：只有本次进程带了 `--selfcheck=hud` 才会有反应。
//   Rust 侧在 `setup` 里**不能**直接建窗（事件循环还没起来，会死锁），
//   所以那里只置标记，由这里走 IPC 触发 —— 这正是用户点「弹出到桌面」的同一条路径。
//   正常启动时远端返回 null，这里什么都不做。
if (!isHud) {
  uiLog('准备发起自检询问');
  void invoke<boolean | null>('hud_selfcheck')
    .then((ok) => {
      uiLog(`自检询问已返回：${ok === null || ok === undefined ? '本次无自检请求' : ok ? '成功' : '失败'}`);
      if (ok === null || ok === undefined) return undefined;
      return invoke('hud_selfcheck_done', { code: ok ? 0 : 3 });
    })
    .catch((e) => { uiLog(`自检询问失败：${String(e)}`); });
}
