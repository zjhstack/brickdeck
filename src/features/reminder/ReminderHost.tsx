// Phase 0：提醒宿主（后台监听器，无可见 UI）
//
// ★ 只做一件事：监听后端 emit 的 "reminder" 事件，转成 toast。
//   自身渲染 null —— 它不是一个页面，而是常驻的事件接收器。
//
// ⚠️ 红线：只把"提醒"展示出来，绝不根据提醒做任何游戏操作。

import { useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { toast } from '../../design/toast';

type ReminderPayload = {
  key: string;
  level: 'info' | 'warn' | string;
  title: string;
  body: string;
};

export function ReminderHost() {
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    listen<ReminderPayload>('reminder', (e) => {
      const p = e.payload;
      const text = p.title ? `${p.title}：${p.body}` : p.body;
      // 映射到现有 toast 等级（warn / info 均有对应样式）
      if (p.level === 'warn') {
        toast.warn(text);
      } else {
        toast.info(text);
      }
    })
      .then((fn) => {
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        /* 监听失败静默：不影响主界面 */
      });
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  return null;
}
