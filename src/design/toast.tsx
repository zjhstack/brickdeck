// 全局 Toast —— 操作反馈
//
// ★ 为什么需要：
//   此前所有操作（保存、导入、删除）要么没反馈，要么只在角落里改一行字。
//   100 个角色连续录入时，你根本不知道刚才那次到底存没存上。
//
// ★ 设计：
//   - 挂载在最外层，任何地方 `toast.ok('已保存')` 即可
//   - 自动消失，可手动关
//   - 同时最多 4 条，超出挤掉最旧的

import { useEffect, useRef, useState } from 'react';

export type ToastKind = 'ok' | 'err' | 'info' | 'warn';

type Item = { id: number; kind: ToastKind; text: string; ms: number };

let seq = 0;
let push: ((k: ToastKind, t: string, ms?: number) => void) | null = null;

/** 任何模块直接调用，无需 Context */
export const toast = {
  ok: (t: string, ms?: number) => push?.('ok', t, ms),
  err: (t: string, ms?: number) => push?.('err', t, ms ?? 5000),
  info: (t: string, ms?: number) => push?.('info', t, ms),
  warn: (t: string, ms?: number) => push?.('warn', t, ms ?? 4200),
};

const ICON: Record<ToastKind, string> = { ok: '✓', err: '✕', info: 'ℹ', warn: '⚠' };

export function ToastHost() {
  const [items, setItems] = useState<Item[]>([]);
  const timers = useRef<Map<number, number>>(new Map());

  const remove = (id: number) => {
    setItems((s) => s.filter((i) => i.id !== id));
    const t = timers.current.get(id);
    if (t) { clearTimeout(t); timers.current.delete(id); }
  };

  useEffect(() => {
    push = (kind, text, ms) => {
      const id = ++seq;
      const dur = ms ?? (kind === 'err' ? 5000 : 2800);
      setItems((s) => [...s, { id, kind, text, ms: dur }].slice(-4));
      const t = window.setTimeout(() => remove(id), dur);
      timers.current.set(id, t);
    };
    return () => {
      push = null;
      timers.current.forEach((t) => clearTimeout(t));
      timers.current.clear();
    };
  }, []);

  if (items.length === 0) return null;

  return (
    <div className="toast-host">
      {items.map((i) => (
        <div key={i.id} className={`toast ${i.kind}`} onClick={() => remove(i.id)}>
          <span className="toast-i">{ICON[i.kind]}</span>
          <span className="toast-t">{i.text}</span>
        </div>
      ))}
    </div>
  );
}
