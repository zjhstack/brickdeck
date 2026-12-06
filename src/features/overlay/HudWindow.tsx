// 桌面浮窗（HUD）—— 独立窗口里的只读提醒面板
//
// ★ 入口：主窗口点「弹出到桌面」→ `invoke('hud_open')`
//   → Rust 侧 `ipc::hud::open` 建一个**独立窗口**（透明 + 无边框 + 置顶 + 不在任务栏
//     + **点击穿透**），URL 是 `index.html#/hud`；`main.tsx` 看到这个 hash 就只渲染本组件。
//
// ⚠️ 铁律（这个窗口最容易越线，所以写死在代码里）：
//   - **纯只读展示**：只订阅 `reminder` 事件，不查库、不写库、不发任何指令。
//   - **点击穿透**：窗口开启 `set_ignore_cursor_events(true)`，
//     鼠标事件直接落到底下（游戏），本窗口永远不吃点击 ——
//     所以这里**不放任何按钮**，关闭只能从主窗口点「收回桌面浮窗」。
//   - 不注册任何全局热键、不读取游戏任何信息（红线 R1/R2/R3 全守）。

import { FOOT_TEXT, ReminderList, hudFs, useReminderFeed } from './ReminderFeed';

export function HudWindow() {
  const items = useReminderFeed();

  return (
    // 背景全透明：窗口本身是 transparent 的，只有下面这块面板可见
    <div
      style={{
        position: 'fixed',
        inset: 0,
        background: 'transparent',
        overflow: 'hidden',
      }}
    >
      <div
        style={{
          position: 'absolute',
          inset: 0,
          background: 'rgba(16,23,37,0.92)',
          border: '1px solid rgba(255,255,255,0.16)',
          borderRadius: 10,
          color: '#E6EDF7',
          padding: 10,
          fontSize: hudFs(13),
          display: 'flex',
          flexDirection: 'column',
          gap: 8,
        }}
      >
        <div style={{ fontWeight: 600, display: 'flex', justifyContent: 'space-between' }}>
          <span>提醒 · 桌面浮窗</span>
          <span style={{ opacity: 0.5, fontWeight: 400, fontSize: hudFs(10) }}>
            只读 · 点击穿透
          </span>
        </div>

        <div style={{ flex: 1, overflowY: 'auto' }}>
          <ReminderList items={items} />
        </div>

        <div style={{ opacity: 0.5, fontSize: hudFs(10), lineHeight: 1.4 }}>
          {FOOT_TEXT}
          <br />
          关闭：在主窗口「提醒 · 只读浮窗」里点「收回桌面浮窗」。
        </div>
      </div>
    </div>
  );
}
