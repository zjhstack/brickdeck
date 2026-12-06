// v4.33.0 M-E4 · 个人待办面板 —— 「人自己的待办」，与排班引擎互补
//
// 排班管的是「游戏里的日常/周常」（节奏由官方周期重置决定，改不了）；
// 这里管的是「今天要交电费 / 副号换绑 / 装备该卖了 / 下周请假」——
// 没有游戏周期、不随版本重置、也不该出现在「今日该打哪些本」里。
//
// ★ 诚实纪律：
//   · 后端报错（空标题 / 不是合法日期 / 挂了不存在的游戏 / 优先级不认识）
//     **原样弹到界面上**，绝不静默入库、也绝不把它画成一条正常待办。
//   · 一条都没有就明说「还没有待办」，不塞示例数据、不补几条假行。
//   · 「今天 / 逾期」两个角标由**后端**按本机时区算，前端不用 Date 自己拼——
//     两边时区不一致会让角标和列表差一天（界面在说谎）。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, Note, SectionTitle, Tag } from '../../design/ui';
import { C } from '../../design/tokens';

export interface TodoItem {
  id: number;
  title: string;
  note: string | null;
  game_id: number | null;
  game_name: string | null;
  due_date: string | null;
  priority: string;
  status: string;
  created_at: number;
  done_at: number | null;
}

export interface DueSoon {
  today: number;
  overdue: number;
}

const PRIORITIES = [
  { key: 'high', label: '高' },
  { key: 'normal', label: '中' },
  { key: 'low', label: '低' },
];

function priorityLabel(p: string) {
  return PRIORITIES.find((x) => x.key === p)?.label ?? p;
}
function priorityColor(p: string) {
  if (p === 'high') return C.red;
  if (p === 'low') return C.dim ?? '#8b93a7';
  return C.yellow;
}

export function TodoPanel() {
  const [items, setItems] = useState<TodoItem[]>([]);
  const [due, setDue] = useState<DueSoon | null>(null);
  const [games, setGames] = useState<{ id: number; name_cn: string }[]>([]);
  const [showDone, setShowDone] = useState(false);
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState('');

  // 新增表单
  const [title, setTitle] = useState('');
  const [note, setNote] = useState('');
  const [gameId, setGameId] = useState<number | null>(null);
  const [dueDate, setDueDate] = useState('');
  const [priority, setPriority] = useState('normal');
  const [adding, setAdding] = useState(false);

  const load = useCallback(() => {
    setLoading(true);
    Promise.all([
      invoke<TodoItem[]>('todo_list', { gameId: null, showDone }),
      invoke<DueSoon>('todo_due_soon'),
    ])
      .then(([list, d]) => {
        setItems(list ?? []);
        setDue(d ?? null);
      })
      .catch((e) => setErr(String(e)))
      .finally(() => setLoading(false));
  }, [showDone]);

  useEffect(() => {
    load();
    invoke<{ id: number; name_cn: string }[]>('list_games')
      .then((g) => setGames(g ?? []))
      // ★ v4.158.0：原为静默置空，失败被显示成「没有游戏」。
      .catch((e) => { setGames([]); setErr(`游戏列表读取失败：${e}（待办仍可添加，不按游戏筛选）`); });
  }, [load]);

  const doAdd = useCallback(() => {
    const t = title.trim();
    if (!t) {
      setErr('先写点什么，哪怕三个字');
      return;
    }
    setErr('');
    setAdding(true);
    invoke<TodoItem>('todo_add', {
      title: t,
      note: note.trim() || null,
      gameId: gameId,
      dueDate: dueDate.trim() || null,
      priority,
    })
      .then((created) => {
        setTitle('');
        setNote('');
        setDueDate('');
        setGameId(null);
        setPriority('normal');
        setItems((prev) => [created, ...prev]);
        return invoke<DueSoon>('todo_due_soon');
      })
      .then((d) => d && setDue(d))
      .catch((e) => setErr(String(e)))
      .finally(() => setAdding(false));
  }, [title, note, gameId, dueDate, priority]);

  const toggle = useCallback((it: TodoItem) => {
    setItems((prev) => prev.map((x) => (x.id === it.id ? { ...x, status: it.status === 'done' ? 'open' : 'done' } : x)));
    invoke<TodoItem>('todo_set_done', { id: it.id, done: it.status !== 'done' })
      .then(() => invoke<DueSoon>('todo_due_soon'))
      .then((d) => d && setDue(d))
      .catch((e) => {
        setErr(String(e));
        load();
      });
  }, [load]);

  const del = useCallback((id: number) => {
    invoke<boolean>('todo_remove', { id })
      .then((ok) => {
        if (!ok) {
          setErr('这条待办已经不在了（可能已被清掉）');
          return;
        }
        setItems((prev) => prev.filter((x) => x.id !== id));
      })
      .catch((e) => setErr(String(e)));
  }, []);

  const clearDone = useCallback(() => {
    invoke<number>('todo_clear_done')
      .then((n) => {
        setItems((prev) => prev.filter((x) => x.status !== 'done'));
        if (n > 0) setErr('');
      })
      .catch((e) => setErr(String(e)));
  }, []);

  const todayStr = useMemo(() => {
    const d = new Date();
    const p = (n: number) => String(n).padStart(2, '0');
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
  }, []);

  const openItems = items.filter((x) => x.status !== 'done');
  const doneItems = items.filter((x) => x.status === 'done');

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <SectionTitle sub="人自己的待办：生活琐事、账号与装备处理，不进排班引擎的周期清单">
        个人待办
      </SectionTitle>

      <Card>
        <div style={{ display: 'flex', gap: 18, alignItems: 'center', flexWrap: 'wrap' }}>
          <div>
            <div style={{ fontSize: 22, fontWeight: 700, color: C.txt }}>{due?.today ?? '—'}</div>
            <div style={{ fontSize: 12, color: C.dim }}>今天到期</div>
          </div>
          <div>
            <div style={{ fontSize: 22, fontWeight: 700, color: (due?.overdue ?? 0) > 0 ? '#e5484d' : C.txt }}>
              {due?.overdue ?? '—'}
            </div>
            <div style={{ fontSize: 12, color: C.dim }}>已逾期</div>
          </div>
          <div>
            <div style={{ fontSize: 22, fontWeight: 700, color: C.txt }}>{openItems.length}</div>
            <div style={{ fontSize: 12, color: C.dim }}>未完成</div>
          </div>
          <div>
            <div style={{ fontSize: 22, fontWeight: 700, color: C.dim }}>{doneItems.length}</div>
            <div style={{ fontSize: 12, color: C.dim }}>已完成</div>
          </div>
        </div>
      </Card>

      {err && <Note kind="bad">{err}</Note>}
      {!err && due && due.overdue > 0 && (
        <Note kind="warn">
          有 <b>{due.overdue}</b> 条待办是 <b>{todayStr}</b> 之前就该办完的，一直挂着没勾掉。
        </Note>
      )}

      <Card>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <input
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') doAdd();
            }}
            placeholder="待办是什么？例如：把 DNF 蓝装挂拍卖"
            style={{
              flex: 1,
              minWidth: 220,
              background: 'rgba(255,255,255,.04)',
              border: `1px solid ${C.line}`,
              borderRadius: 8,
              color: C.txt,
              padding: '8px 10px',
            }}
          />
          <input
            type="date"
            value={dueDate}
            onChange={(e) => setDueDate(e.target.value)}
            style={{
              background: 'rgba(255,255,255,.04)',
              border: `1px solid ${C.line}`,
              borderRadius: 8,
              color: C.txt,
              padding: '8px 10px',
            }}
          />
          <select
            value={gameId ?? ''}
            onChange={(e) => setGameId(e.target.value === '' ? null : Number(e.target.value))}
            style={{
              background: 'rgba(255,255,255,.04)',
              border: `1px solid ${C.line}`,
              borderRadius: 8,
              color: C.txt,
              padding: '8px 10px',
            }}
          >
            <option value="">不关联游戏</option>
            {games.map((g) => (
              <option key={g.id} value={g.id}>
                {g.name_cn}
              </option>
            ))}
          </select>
          <Btn kind="primary" onClick={doAdd} disabled={adding || !title.trim()}>
            {adding ? '记下中…' : '＋ 添加'}
          </Btn>
        </div>

        <div style={{ display: 'flex', gap: 8, marginTop: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <select
            value={priority}
            onChange={(e) => setPriority(e.target.value)}
            style={{
              background: 'rgba(255,255,255,.04)',
              border: `1px solid ${C.line}`,
              borderRadius: 8,
              color: C.txt,
              padding: '6px 8px',
            }}
          >
            {PRIORITIES.map((p) => (
              <option key={p.key} value={p.key}>
                优先级 {p.label}
              </option>
            ))}
          </select>
          <input
            value={note}
            onChange={(e) => setNote(e.target.value)}
            placeholder="备注（可选）"
            style={{
              flex: 1,
              minWidth: 160,
              background: 'rgba(255,255,255,.04)',
              border: `1px solid ${C.line}`,
              borderRadius: 8,
              color: C.txt,
              padding: '6px 8px',
            }}
          />
        </div>
      </Card>

      <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
        <Btn kind="ghost" onClick={() => setShowDone((v) => !v)}>
          {showDone ? '只看未完成' : `显示已完成（${doneItems.length}）`}
        </Btn>
        {showDone && doneItems.length > 0 && (
          <Btn kind="ghost" onClick={clearDone}>
            清空已完成
          </Btn>
        )}
        <span style={{ fontSize: 12, color: C.dim }}>{loading ? '刷新中…' : ''}</span>
      </div>

      {items.length === 0 ? (
        <Empty
          title="还没有待办"
          desc="记下第一件要办的事 —— 存在本机库里，重启软件也在"
        />
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {openItems.map((it) => {
            const overdue = !!it.due_date && it.due_date < todayStr;
            return (
              <Card key={it.id}>
                <div style={{ display: 'flex', gap: 10, alignItems: 'flex-start' }}>
                  <input
                    type="checkbox"
                    checked={false}
                    onChange={() => toggle(it)}
                    style={{ marginTop: 3 }}
                    aria-label={`完成 ${it.title}`}
                  />
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                      <b style={{ color: C.txt }}>{it.title}</b>
                      <Tag color={priorityColor(it.priority)}>优先级 {priorityLabel(it.priority)}</Tag>
                      {it.game_name && <Tag color={C.cyan}>{it.game_name}</Tag>}
                      {it.due_date && (
                        <Tag color={overdue ? '#e5484d' : C.dim}>
                          {it.due_date}
                          {overdue ? '（已逾期）' : ''}
                        </Tag>
                      )}
                    </div>
                    {it.note && (
                      <div style={{ fontSize: 12, color: C.dim, marginTop: 4, whiteSpace: 'pre-wrap' }}>
                        {it.note}
                      </div>
                    )}
                  </div>
                  <button
                    type="button"
                    onClick={() => del(it.id)}
                    style={{ background: 'none', border: 0, color: C.dim, cursor: 'pointer', fontSize: 12 }}
                  >
                    删除
                  </button>
                </div>
              </Card>
            );
          })}
          {showDone &&
            doneItems.map((it) => (
              <Card key={it.id}>
                <div
                  style={{
                    display: 'flex',
                    gap: 10,
                    alignItems: 'flex-start',
                    opacity: 0.6,
                  }}
                >
                  <input
                    type="checkbox"
                    checked
                    onChange={() => toggle(it)}
                    style={{ marginTop: 3 }}
                    aria-label={`重开 ${it.title}`}
                  />
                  <div style={{ flex: 1, minWidth: 0 }}>
                    <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                      <b style={{ color: C.txt, textDecoration: 'line-through' }}>{it.title}</b>
                      <Tag color={C.dim}>已完成</Tag>
                      {it.due_date && <Tag color={C.dim}>{it.due_date}</Tag>}
                    </div>
                  </div>
                  <button
                    type="button"
                    onClick={() => del(it.id)}
                    style={{ background: 'none', border: 0, color: C.dim, cursor: 'pointer', fontSize: 12 }}
                  >
                    删除
                  </button>
                </div>
              </Card>
            ))}
        </div>
      )}

      <Note kind="info">
        待办只存在你自己的本机库里，不联网、不上传；「今天 / 逾期」按你这台机器的日期算。
      </Note>
    </div>
  );
}
