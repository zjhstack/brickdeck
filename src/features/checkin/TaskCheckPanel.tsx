// 通用任务打卡栏（v4.158.0；v4.159.0 增完成率柱状图与周报）
//
// 与 cibar 的区别：不绑游戏板块、不要求角色名/账号。任务项完全由用户自定义，
// 适配学习 / 健身 / 开发 / 生活事务等任意按天打卡场景。
// 只做本地台账；不联网、不读内存、不向任何应用发送输入。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Empty, LoadFailed, Modal, Note, SectionTitle, Tag } from '../../design/ui';
import { toast } from '../../design/toast';
import { useSortable, sortableCls } from '../../design/useSortable';
import { BarChart } from '../../design/chart';
import { C } from '../../design/tokens';

type Item = {
  id: number;
  title: string;
  note: string | null;
  sort_order: number;
  archived: boolean;
  created_at: number;
};
type Board = {
  items: Item[];
  days: string[];
  matrix: Record<string, Record<string, boolean>>;
  stats: { today_done: number; today_total: number; rate: number; streak: number };
};

const isDone = (b: Board | null, id: number, day: string) =>
  !!b?.matrix[String(id)]?.[day];

function dayLabel(day: string, today: string): string {
  const [, m, d] = day.split('-');
  return `${Number(m)}/${Number(d)}${day === today ? ' 今' : ''}`;
}

/**
 * 纯函数：把一次取板的数据拼成可读周报。
 * ★ 不新增 IPC、不联网、不写库 —— 周报只是 board 的另一种视图。
 * ★ 口径与后端 stats 一致：完成率 = 当天已完成数 ÷ 当前进行中任务数。
 */
export function weeklyReport(b: Board): string {
  const active = b.items.filter((i) => !i.archived);
  const oldest = b.days[b.days.length - 1] ?? '';
  const today = b.days[0] ?? '';
  const lines: string[] = [
    `任务打卡周报（${oldest} ~ ${today}）`,
    `今日完成 ${b.stats.today_done}/${b.stats.today_total} · 近 ${b.days.length} 天完成率 ${b.stats.rate}% · 连续全勤 ${b.stats.streak} 天`,
  ];
  lines.push('', '每日完成率：');
  for (const d of b.days.slice().reverse()) {
    const done = active.filter((i) => isDone(b, i.id, d)).length;
    const pct = active.length ? Math.round((done / active.length) * 100) : 0;
    lines.push(`  ${d}  ${pct}%  (${done}/${active.length})`);
  }
  if (active.length) {
    lines.push('', '任务明细（近 7 天完成天数）：');
    for (const i of active) {
      const n = b.days.filter((d) => isDone(b, i.id, d)).length;
      lines.push(`  · ${i.title}  ${n}/${b.days.length}`);
    }
  }
  return lines.join('\n');
}

export function TaskCheckPanel() {
  const [board, setBoard] = useState<Board | null>(null);
  const [err, setErr] = useState('');
  const [loading, setLoading] = useState(true);
  const [draft, setDraft] = useState('');
  const [sorting, setSorting] = useState(false);
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editTitle, setEditTitle] = useState('');
  const [confirmDel, setConfirmDel] = useState<Item | null>(null);
  const [busy, setBusy] = useState(false);
  const [reportOpen, setReportOpen] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setErr('');
    try {
      const b = await invoke<Board>('task_check_board', { days: 7 });
      setBoard(b);
    } catch (e) {
      setErr(e instanceof Error ? e.message : String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => { void load(); }, [load]);

  const run = useCallback(async (job: () => Promise<unknown>, okMsg?: string) => {
    setBusy(true);
    try {
      await job();
      await load();
      if (okMsg) toast.ok(okMsg);
      return true;
    } catch (e) {
      toast.err(e instanceof Error ? e.message : String(e));
      return false;
    } finally {
      setBusy(false);
    }
  }, [load]);

  const add = useCallback(async () => {
    const title = draft.trim();
    if (!title) { toast.warn('先填写任务名称'); return; }
    const ok = await run(
      () => invoke('task_check_save', { req: { id: null, title, note: null, sort_order: 0, archived: false } }),
      '任务已添加',
    );
    if (ok) setDraft('');
  }, [draft, run]);

  const toggle = useCallback(async (item: Item, day: string) => {
    const next = !isDone(board, item.id, day);
    // 乐观更新：打卡是高频操作，不等 IPC 先给反馈；失败回滚并重读。
    const prev = board;
    setBoard((p) => {
      if (!p) return p;
      const m = { ...p.matrix };
      const row = { ...(m[String(item.id)] ?? {}) };
      if (next) row[day] = true; else delete row[day];
      m[String(item.id)] = row;
      const active = p.items.filter((i) => !i.archived);
      const done = active.filter((i) => (i.id === item.id ? next : isDone(p, i.id, day))).length;
      return { ...p, matrix: m, stats: { ...p.stats, today_done: day === p.days[0] ? done : p.stats.today_done } };
    });
    try {
      await invoke('task_check_toggle', { itemId: item.id, day, done: next });
    } catch (e) {
      setBoard(prev);
      toast.err(`打卡失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [board]);

  const items = board?.items ?? [];
  const active = items.filter((i) => !i.archived);
  const archived = items.filter((i) => i.archived);

  const srt = useSortable({
    items: active,
    enabled: sorting && active.length >= 2,
    ns: 'tk',
    onMove: (a, b) => {
      const next = [...active];
      const [m] = next.splice(a, 1);
      next.splice(b, 0, m);
      setBoard((p) => p ? { ...p, items: [...next, ...archived] } : p);
      void run(
        () => invoke('task_check_reorder', { ids: next.map((x) => x.id) }),
        '顺序已保存',
      );
    },
  });

  // ★ hooks 必须在 early return 之前：柱状图/周报都在这里派生，不在渲染分支里算。
  const todayKey = board?.days[0] ?? '';
  const barData = useMemo(() => {
    if (!board) return [];
    const act = board.items.filter((i) => !i.archived);
    if (!act.length) return []; // 没有进行中任务 → 不画「全 0」假柱
    return board.days.slice().reverse().map((d, i) => {
      const done = act.filter((x) => isDone(board, x.id, d)).length;
      return { x: i, y: Math.round((done / act.length) * 100), label: dayLabel(d, todayKey) };
    });
  }, [board, todayKey]);
  const reportText = useMemo(() => (board ? weeklyReport(board) : ''), [board]);
  const copyReport = useCallback(async () => {
    try {
      await navigator.clipboard.writeText(reportText);
      toast.ok('周报已复制到剪贴板');
    } catch (e) {
      toast.err(`复制失败，请手动选中文本：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [reportText]);

  if (loading) return <div className="tb-loading">加载任务打卡栏…</div>;
  if (err) return <LoadFailed what="任务打卡栏" err={err} onRetry={() => void load()} />;

  // 后端 days[0] = 今天，往前倒序；展示时反转成从左到右「旧 → 今」。
  const today = todayKey;
  const st = board?.stats ?? { today_done: 0, today_total: 0, rate: 0, streak: 0 };

  const row = (i: Item, idx: number) => {
    const cls = sortableCls(srt, idx, 'tk-row', 'srt-over-before', 'srt-over-after', 'srt-over-no');
    const doneToday = isDone(board, i.id, today);
    return (
      <div
        key={i.id}
        className={cls + (doneToday && !sorting ? ' tk-row-done' : '')}
        {...(sorting && idx >= 0 ? srt.attrs(idx) : {})}
      >
        {sorting && <span className="tk-handle" title="拖动排序">⠿</span>}
        <button
          type="button"
          className={doneToday ? 'tk-check on' : 'tk-check'}
          title={doneToday ? '取消今日打卡' : '标记今日完成'}
          disabled={sorting}
          onClick={() => void toggle(i, today)}
        >{doneToday ? '✓' : ''}</button>
        <div className="tk-main">
          {editingId === i.id ? (
            <div className="tk-edit">
              <input
                className="tb-in"
                value={editTitle}
                autoFocus
                maxLength={120}
                onChange={(e) => setEditTitle(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    void run(() => invoke('task_check_save', {
                      req: { id: i.id, title: editTitle, note: i.note, sort_order: i.sort_order, archived: i.archived },
                    }), '任务已更新').then((ok) => { if (ok) setEditingId(null); });
                  }
                  if (e.key === 'Escape') setEditingId(null);
                }}
              />
              <Btn kind="primary" disabled={busy} onClick={() => {
                void run(() => invoke('task_check_save', {
                  req: { id: i.id, title: editTitle, note: i.note, sort_order: i.sort_order, archived: i.archived },
                }), '任务已更新').then((ok) => { if (ok) setEditingId(null); });
              }}>保存</Btn>
              <Btn onClick={() => setEditingId(null)}>取消</Btn>
            </div>
          ) : (
            <>
              <div className="tk-title">{i.title}</div>
              {i.note && <div className="tk-note">{i.note}</div>}
            </>
          )}
        </div>
        {!sorting && (
          <div className="tk-week" title="点击格子补打或取消任意一天">
            {(board?.days ?? []).slice().reverse().map((d) => (
              <button
                type="button"
                key={d}
                className={isDone(board, i.id, d) ? 'tk-cell on' : 'tk-cell'}
                title={`${d}${isDone(board, i.id, d) ? ' · 已完成' : ' · 未完成'}`}
                onClick={() => void toggle(i, d)}
              >{dayLabel(d, today)}</button>
            ))}
          </div>
        )}
        {!sorting && (
          <div className="tk-ops">
            <button type="button" className="cibar-mini" onClick={() => { setEditingId(i.id); setEditTitle(i.title); }}>改</button>
            <button
              type="button"
              className="cibar-mini"
              onClick={() => void run(() => invoke('task_check_save', {
                req: { id: i.id, title: i.title, note: i.note, sort_order: i.sort_order, archived: !i.archived },
              }), i.archived ? '已恢复' : '已归档')}
            >{i.archived ? '恢复' : '归档'}</button>
            <button type="button" className="cibar-mini danger" onClick={() => setConfirmDel(i)}>删</button>
          </div>
        )}
      </div>
    );
  };

  return (
    <div className="tk-wrap">
      <SectionTitle sub="自由添加任务项，按天打卡；编辑、删除、拖拽排序和记录都保存在本机。">
        任务打卡
      </SectionTitle>

      <div className="tk-stats">
        <div className="tk-stat">
          <div className="tk-stat-k">今日完成</div>
          <div className="tk-stat-v">{st.today_done}<span> / {st.today_total}</span></div>
        </div>
        <div className="tk-stat">
          <div className="tk-stat-k">近 7 天完成率</div>
          <div className="tk-stat-v">{st.rate}<span>%</span></div>
        </div>
        <div className="tk-stat">
          <div className="tk-stat-k">连续全勤</div>
          <div className="tk-stat-v">{st.streak}<span> 天</span></div>
        </div>
      </div>

      {barData.length > 0 && (
        <div className="tk-chart">
          <div className="tk-chart-hd">
            <span>近 7 天完成率</span>
            <span>当日完成数 ÷ 进行中任务数 · 无任务的天不画假柱</span>
          </div>
          <BarChart data={barData} h={150} color={C.green} fmtY={(v) => `${v.toFixed(0)}%`} />
        </div>
      )}

      <form className="tk-add" onSubmit={(e) => { e.preventDefault(); void add(); }}>
        <input
          className="tb-in"
          value={draft}
          maxLength={120}
          placeholder="添加任务，如：读书 30 分钟 / 健身 / 提交日报"
          onChange={(e) => setDraft(e.target.value)}
        />
        <Btn kind="primary" disabled={busy} onClick={() => void add()}>添加任务</Btn>
        <Btn disabled={busy} onClick={() => setSorting((v) => !v)}>{sorting ? '完成排序' : '排序'}</Btn>
        <Btn disabled={busy || !board} onClick={() => setReportOpen(true)}>周报</Btn>
      </form>

      <Note kind="info">
        点左侧方框完成今日打卡；右侧日期格可补打或取消任意一天。任务只是本机台账，不会向任何游戏或应用发送操作。
      </Note>

      {sorting && <div className="tk-tip">拖动 ⠿ 调整顺序，松手即保存。</div>}

      {active.length === 0 && archived.length === 0 ? (
        <Empty title="还没有任务项" desc="在上方输入框添加第一个任务，之后即可按天打卡、看完成率柱状图和导出周报。" />
      ) : (
        <div className="tk-list">
          {active.map(row)}
          {active.length === 0 && <div className="tk-hint">当前没有进行中的任务。恢复下方的归档任务，或添加新任务。</div>}
        </div>
      )}

      {archived.length > 0 && (
        <div className="tk-archived">
          <div className="tk-arch-hd"><Tag>已归档 {archived.length}</Tag><span>保留打卡记录，不进今日清单</span></div>
          {archived.map((i) => row(i, -1))}
        </div>
      )}

      {reportOpen && board && (
        <Modal title="任务打卡周报" onClose={() => setReportOpen(false)}>
          <pre className="tk-report">{reportText}</pre>
          <div className="ui-modal-ft">
            <Btn onClick={() => setReportOpen(false)}>关闭</Btn>
            <Btn kind="primary" onClick={() => void copyReport()}>复制周报</Btn>
          </div>
        </Modal>
      )}

      {confirmDel && (
        <Modal title="删除任务" onClose={() => setConfirmDel(null)}>
          <div className="tk-del-tip">
            确定删除「{confirmDel.title}」？该任务的所有打卡记录会一并清除，无法恢复。
          </div>
          <div className="ui-modal-ft">
            <Btn onClick={() => setConfirmDel(null)}>取消</Btn>
            <Btn kind="primary" disabled={busy} onClick={() => {
              void run(() => invoke('task_check_delete', { id: confirmDel.id }), '任务已删除')
                .then((ok) => { if (ok) setConfirmDel(null); });
            }}>确认删除</Btn>
          </div>
        </Modal>
      )}
    </div>
  );
}
