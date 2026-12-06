// 只读浮窗（HUD，窗口内版本）—— 消费调度器发出的 reminder 事件
//
// ★ 为什么需要它：
//   调度器（core/scheduler.rs）每 5 分钟评估一次并发 "reminder" 事件，
//   ReminderHost 已经把它转成 toast 一闪而过。但 toast 会消失 ——
//   用户切回来时已经错过了。这里常驻一块小面板，把最近发生的提醒留下来。
//
// ★ 与桌面浮窗（`HudWindow.tsx`）的关系：
//   两者显示**同一份事实**（都只订阅 reminder 事件），条目渲染也共用
//   `ReminderFeed.tsx`，区别只是宿主：本组件画在应用窗口内，
//   `HudWindow` 画在一个独立的透明穿透窗口里（`ipc::hud` 创建）。
//
// ⚠️ 铁律：纯**只读展示**。不发指令、不操作游戏、不改任何数据。
//   只是把调度器已经算好的结果显示出来（红线 R1/R2/R3 全守）。

import { EMPTY_TEXT, FOOT_TEXT, ReminderList, hudFs, useReminderFeed } from './ReminderFeed';

export function ReadOnlyHud({
  open,
  onClose,
  desktopOpen,
  onToggleDesktop,
}: {
  open: boolean;
  onClose: () => void;
  /** 桌面浮窗（独立穿透窗口）是否已弹出 */
  desktopOpen?: boolean;
  /** 弹出 / 收回桌面浮窗 */
  onToggleDesktop?: () => void;
}) {
  const items = useReminderFeed();

  if (!open) return null;

  return (
    <div
      style={{
        position: 'fixed',
        right: 16,
        bottom: 64,
        width: 300,
        zIndex: 60,
        background: 'rgba(16,23,37,0.94)',
        color: '#E6EDF7',
        borderRadius: 10,
        border: '1px solid rgba(255,255,255,0.14)',
        boxShadow: '0 8px 28px rgba(0,0,0,0.45)',
        padding: 12,
        fontSize: hudFs(13),
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          marginBottom: 8,
        }}
      >
        <span style={{ fontWeight: 600 }}>提醒 · 只读浮窗</span>
        <span style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
          {onToggleDesktop && (
            <button
              type="button"
              onClick={onToggleDesktop}
              title={
                desktopOpen
                  ? '收回桌面浮窗（关掉那个独立小窗）'
                  : '弹出为桌面浮窗：独立小窗 + 点击穿透，可以一直挂在游戏旁边'
              }
              style={{
                background: 'transparent',
                border: '1px solid rgba(255,255,255,0.22)',
                borderRadius: 6,
                color: 'inherit',
                cursor: 'pointer',
                fontSize: hudFs(11),
                padding: '2px 6px',
                whiteSpace: 'nowrap',
              }}
            >
              {desktopOpen ? '收回桌面浮窗' : '弹出到桌面'}
            </button>
          )}
          <button
            type="button"
            onClick={onClose}
            title="关闭"
            style={{
              background: 'transparent',
              border: 'none',
              color: 'inherit',
              cursor: 'pointer',
              fontSize: hudFs(14),
              lineHeight: 1,
            }}
          >
            ✕
          </button>
        </span>
      </div>

      <ReminderList items={items} />

      <div style={{ marginTop: 8, opacity: 0.55, fontSize: hudFs(11) }}>{FOOT_TEXT}</div>
    </div>
  );
}

// EMPTY_TEXT 由 ReminderFeed 统一提供，这里 re-export 只是为了保持旧引用可用
export { EMPTY_TEXT };
