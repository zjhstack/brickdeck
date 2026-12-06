// 提醒流：只读浮窗（窗口内 HUD）与桌面浮窗（独立窗口）**共用**的部分
//
// ★ 为什么要抽出来：同一份提醒要在两个地方显示（窗口内面板 + 桌面独立窗口）。
//   若各写一遍，"哪些提醒、最多留几条、级别颜色"就会在两处漂移 ——
//   而这两处显示的必须是**同一份事实**（都只消费调度器发出的 reminder 事件）。
//
// ⚠️ 铁律：纯**只读展示**。不发指令、不操作游戏、不改任何数据。
//   调度器（core/scheduler.rs）算好什么这里就显示什么，本组件不做任何二次计算。

import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';

export type Reminder = {
  key: string;
  level: string;
  title: string;
  body: string;
  at: number;
};

/** 最多保留多少条（调度器本身已按 24h 去重，这里只防界面堆叠） */
export const MAX_KEEP = 20;

/** 无提醒时的文案（两处必须一致，所以只有一份） */
export const EMPTY_TEXT =
  '暂无提醒。周期重置临近、数据过期或有待提醒事件时，这里会自动出现。';

/** 页脚免责说明（两处必须一致） */
export const FOOT_TEXT = '仅展示本程序已记录的提醒，不读取也不操作游戏。';

/** 字号走 --fs-scale，保证"字号偏好"对浮窗同样生效（不写裸 px） */
export const hudFs = (n: number) => `calc(${n}px * var(--fs-scale, 1))`;

/** 订阅 reminder 事件，返回最近若干条 */
export function useReminderFeed(): Reminder[] {
  const [items, setItems] = useState<Reminder[]>([]);

  useEffect(() => {
    let stop: (() => void) | null = null;
    void listen<Record<string, unknown>>('reminder', (e) => {
      const p = (e.payload ?? {}) as Record<string, unknown>;
      const r: Reminder = {
        key: String(p.key ?? ''),
        level: String(p.level ?? 'info'),
        title: String(p.title ?? '提醒'),
        body: String(p.body ?? ''),
        at: Date.now(),
      };
      setItems((prev) => [r, ...prev.filter((x) => x.key !== r.key)].slice(0, MAX_KEEP));
    }).then((un) => {
      stop = un;
    });
    return () => {
      if (stop) stop();
    };
  }, []);

  return items;
}

/** 提醒条目列表（只有这一份渲染实现，两处共用） */
export function ReminderList({ items }: { items: Reminder[] }) {
  if (items.length === 0) {
    return <div style={{ opacity: 0.7 }}>{EMPTY_TEXT}</div>;
  }
  return (
    <div style={{ display: 'grid', gap: 6 }}>
      {items.map((it) => (
        <div
          key={it.key ? `${it.key}-${it.at}` : String(it.at)}
          style={{
            borderLeft: `3px solid ${it.level === 'warn' ? '#f0a020' : '#4aa3ff'}`,
            paddingLeft: 8,
            paddingTop: 2,
            paddingBottom: 2,
          }}
        >
          <div>
            {it.level === 'warn' ? '⚠ ' : 'ℹ '}
            {it.title}
          </div>
          {it.body ? <div style={{ opacity: 0.75 }}>{it.body}</div> : null}
        </div>
      ))}
    </div>
  );
}
