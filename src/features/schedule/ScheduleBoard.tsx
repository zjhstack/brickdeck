// T-SCHED-01 多角色日程排班（含「时间轴」视图）
//
// 场景：106 个角色谁今天该干什么
// ⚠️ 只输出建议 + 记录完成，不产生任何游戏操作。
//
// ★ v4.61.0 合并：原「时间表」是独立页签，但它与本页面**同调 `build_schedule`**
//   （其文件头注释原文「数据来源只有一个：build_schedule（与「日程排班」页同款调用）」），
//   只是把同一份排班按时段摊开。两个入口、一份数据，属职责不清。
//   现将时间表收为本页第二个视图，入口唯一，数据与完成逻辑均无改动。
//
// ★ v2.13.3 修复了一个导致本页「永远停在加载中」的真 bug：
//   本页的 useEffect 依赖数组里含 `run`（来自 useLatestAsync）。
//   而 useLatestAsync 当时把 run 写成了每次 render 都新建的函数 →
//   依赖每次都"变了" → effect 反复重跑 → 请求风暴 + loading 永远关不掉。
//   根因已在该 hook 内修掉（改用 useCallback 固定引用），
//   本页同时补上「失败不得伪装成已清空」的错误态。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useLatestAsync } from '../../design/useLatestAsync';
import { toast } from '../../design/toast';
// ★ v4.61.0：原「时间表」页签并入本页第二个视图
import { TimetablePanel } from './TimetablePanel';

interface ScheduleItem {
  character_id: number | null;
  character_label: string;
  account_id: number;
  account_label: string;
  template_id: number;
  task_name: string;
  cycle: string;
  priority: number;
  reason: string;
  used: number;
  max_times: number | null;
  blocked_reason: string | null;
  estimated_minutes: number | null;
}

const CYCLE_LABEL: Record<string, string> = {
  daily: '每日', weekly: '每周', monthly: '每月', seasonal: '赛季',
};

/** 预计耗时未知时的兜底（用于累计，不写回数据） */
const FALLBACK_MIN = 15;

export function ScheduleBoard({ gameId, accountId }: { gameId: number; accountId: number }) {
  const [items, setItems] = useState<ScheduleItem[]>([]);
  const [budget, setBudget] = useState<number | null>(120);
  const [loading, setLoading] = useState(true);
  /** ★ 失败必须显式暴露：原先失败只 setItems([])，界面会显示"今日排班已清空"，
   *   把"加载失败"伪装成"全都做完了"——那是最糟的假象。 */
  const [err, setErr] = useState<string | null>(null);
  // ★ 范围：all = 本游戏全部账号（106 个角色一次看全）；account = 仅当前账号
  const [scope, setScope] = useState<'all' | 'account'>('all');
  const [grouped, setGrouped] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  // ★ v4.61.0：list = 原排班清单（默认）；timeline = 原「时间表」页签
  const [view, setView] = useState<'list' | 'timeline'>('list');

  const run = useLatestAsync();

  // ★ v4.76.4 silent：动后回读不闪加载态。
  //   非 silent 时 `if (loading) return 加载中…` 会把整页换成一行文字 →
  //   滚动容器高度塌陷 → scrollTop 被钳回 0 → 每点一次打卡都跳回顶部。
  const load = useCallback(async (opts?: { silent?: boolean }) => {
    if (!opts?.silent) { setLoading(true); setErr(null); }
    // ★ 只有「最后一次」请求的结果会被采纳，避免快速切换时旧数据覆盖新数据
    const res = await run(
      () =>
        invoke<ScheduleItem[]>('build_schedule', {
          req: {
            game_id: gameId,
            // 空数组 = 后端取该游戏全部账号
            account_ids: scope === 'all' ? [] : [accountId],
            budget_minutes: budget,
          },
          profiles: null,
        }),
      setItems,
    );
    if (res === 'stale') return; // 已被更新的请求接管，loading 交给它
    // ★ silent 失败时不清 items：保留界面现状，等下次正常加载纠正
    if (res === 'error' && !opts?.silent) { setErr('排班数据加载失败'); setItems([]); }
    if (!opts?.silent) setLoading(false);
  }, [gameId, accountId, budget, scope, run]);

  useEffect(() => { void load(); }, [load]);

  const active = useMemo(() => items.filter((i) => !i.blocked_reason), [items]);
  const blocked = useMemo(() => items.filter((i) => i.blocked_reason), [items]);
  const totalMin = active.reduce((s, i) => s + (i.estimated_minutes ?? FALLBACK_MIN), 0);

  /** 按账号分组（scope=all 时最有用：先看清每个号还欠多少） */
  const groups = useMemo(() => {
    const m = new Map<number, { label: string; rows: ScheduleItem[]; minutes: number }>();
    for (const it of active) {
      if (!m.has(it.account_id)) m.set(it.account_id, { label: it.account_label, rows: [], minutes: 0 });
      const g = m.get(it.account_id)!;
      g.rows.push(it);
      g.minutes += it.estimated_minutes ?? FALLBACK_MIN;
    }
    return [...m.entries()].map(([id, g]) => ({ account_id: id, ...g }));
  }, [active]);

  /** 就地把一项标记完成 —— 省得为了打卡再切一次页签 */
  const markDone = async (it: ScheduleItem) => {
    const key = `${it.template_id}-${it.character_id ?? 0}`;
    setBusy(key);
    try {
      // ★ 阶段四：改走批量记账命令（这里就是 1 条）。
      //   旧写法传 `prefilled: []` → 记为完成但**产出为空**，收益统计不到。
      const r = await invoke<{
        written: number; no_data: number; need_confirm: number;
        earnings: { item_code: string; qty: number }[];
      }>('record_completion_batch', {
        req: {
          cycle: it.cycle,
          targets: [{
            template_id: it.template_id,
            account_id: it.account_id,
            character_id: it.character_id,
          }],
        },
      });
      const extra = r.earnings.length > 0
        ? ' · ' + r.earnings.slice(0, 2)
            .map((e) => `${e.item_code} +${e.qty.toLocaleString('zh-CN')}`)
            .join(' · ')
        : '';
      toast.ok(`已记录：${it.character_label} · ${it.task_name}${extra}`);
      await load({ silent: true });
    } catch (e) { toast.err(String(e)); }
    setBusy(null);
  };

  /** 复制清单：贴到别处对照执行（纯本地文本，不外发） */
  const copyList = async () => {
    const lines = active.map((it, i) => {
      const cyc = CYCLE_LABEL[it.cycle] ?? it.cycle;
      const who = it.character_label + (it.character_label === it.account_label ? '' : `（${it.account_label}）`);
      const min = it.estimated_minutes !== null ? `约 ${it.estimated_minutes} 分` : '耗时未知';
      return `${i + 1}. [${cyc}] ${it.task_name} · ${who} · ${min}${it.reason ? ` · ${it.reason}` : ''}`;
    });
    const head = `今日排班（预计 ${totalMin} 分钟 / 共 ${active.length} 项）`;
    const text = [head, '', ...lines].join('\n');
    try {
      await navigator.clipboard.writeText(text);
      toast.ok(`已复制 ${active.length} 项排班`);
    } catch {
      toast.warn('复制失败：系统剪贴板不可用');
    }
  };

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;

  if (err) {
    return (
      <div className="sch">
        <div className="tb-err sch-err">
          <b>{err}</b>
          <div className="sch-err-desc">
            这通常意味着后端命令报错或数据库暂不可用。已停在当前界面，不会自动跳转。
          </div>
          <button className="hb-f" onClick={() => void load()}>重试</button>
        </div>
      </div>
    );
  }

  return (
    <div className="sch">
      <div className="sch-bar">
        {/* 视图切换：排班清单 / 时间轴 */}
        <div className="seg" role="tablist">
          <button
            className={view === 'list' ? 'seg-i on' : 'seg-i'}
            type="button"
            onClick={() => setView('list')}
          >
            排班清单
          </button>
          <button
            className={view === 'timeline' ? 'seg-i on' : 'seg-i'}
            type="button"
            onClick={() => setView('timeline')}
          >
            时间轴
          </button>
        </div>
        <label className="sch-label">
          时间预算
          <select
            className="sch-select"
            value={budget ?? ''}
            onChange={(e) => setBudget(e.target.value ? Number(e.target.value) : null)}
          >
            <option value="60">60 分钟</option>
            <option value="120">120 分钟</option>
            <option value="240">240 分钟</option>
            <option value="">不限</option>
          </select>
        </label>
        <div className="hb-filters">
          <button className={scope === 'all' ? 'hb-f on' : 'hb-f'} onClick={() => setScope('all')}>
            全部账号
          </button>
          <button className={scope === 'account' ? 'hb-f on' : 'hb-f'} onClick={() => setScope('account')}>
            当前账号
          </button>
        </div>
        <div className="sch-sum">
          共 <b>{active.length}</b> 项 · 预计 <b>{totalMin}</b> 分钟
          {blocked.length > 0 && <span className="sch-blocked">{blocked.length} 项门槛不足</span>}
        </div>
      </div>

      {view === 'timeline' ? (
        <TimetablePanel gameId={gameId} />
      ) : (
      <>
      <div className="sch-tools">
        <button className="hb-f" onClick={() => void load()}>刷新</button>
        <button className="hb-f" onClick={copyList} disabled={active.length === 0}>
          复制清单
        </button>
        {scope === 'all' && (
          <button className={grouped ? 'hb-f on' : 'hb-f'} onClick={() => setGrouped((v) => !v)}>
            按账号分组
          </button>
        )}
        <span className="sch-hint">点每项右侧「完成」= 直接记入今日打卡，不用再切页签</span>
      </div>

      {active.length === 0 ? (
        <div className="tb-empty">
          <div className="tb-empty-icon">✓</div>
          <div className="tb-empty-title">今日排班已清空</div>
          <div className="tb-empty-desc">
            {scope === 'all'
              ? '该游戏下所有账号在当前周期内的可排任务都已完成。'
              : '该账号在当前周期内的可排任务都已完成。'}
          </div>
        </div>
      ) : grouped && scope === 'all' ? (
        <div className="sch-grps">
          {groups.map((g) => (
            <section key={g.account_id} className="sch-grp">
              <header className="sch-grp-hd">
                <span className="sch-grp-n">{g.label}</span>
                <span className="sch-grp-c">{g.rows.length} 项 · 约 {g.minutes} 分</span>
              </header>
              <ItemList rows={g.rows} busy={busy} onDone={markDone} showAccount={false} />
            </section>
          ))}
        </div>
      ) : (
        <ItemList rows={active} busy={busy} onDone={markDone} showAccount={scope === 'all'} />
      )}

      {blocked.length > 0 && (
        <div className="sch-blockedsec">
          <div className="sch-blockedhd">门槛不满足（未排入）</div>
          <ul className="sch-blockedlist">
            {blocked.map((it, idx) => (
              <li key={`b-${it.template_id}-${idx}`}>
                <span className="sch-bname">{it.task_name}</span>
                <span className="sch-bwhy">{it.blocked_reason}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
      </>
      )}
    </div>
  );
}

/** 排班条目列表（分组/平铺共用） */
function ItemList({
  rows,
  busy,
  onDone,
  showAccount,
}: {
  rows: ScheduleItem[];
  busy: string | null;
  onDone: (it: ScheduleItem) => void;
  showAccount: boolean;
}) {
  return (
    <ol className="sch-list">
      {rows.map((it, idx) => {
        const key = `${it.template_id}-${it.character_id ?? 0}`;
        return (
          <li key={`${key}-${idx}`} className="sch-item">
            <span className="sch-idx">{idx + 1}</span>
            <div className="sch-main">
              <div className="sch-task">
                {it.task_name}
                <span className="bd bd-gray">{CYCLE_LABEL[it.cycle] ?? it.cycle}</span>
                {it.max_times !== null && (
                  <span className="bd bd-gray">
                    {it.used}/{it.max_times}
                  </span>
                )}
              </div>
              <div className="sch-why">{it.reason || '按周期排入'}</div>
            </div>
            <div className="sch-right">
              <span className="sch-who">{it.character_label}</span>
              {showAccount && (
                <span className="sch-acc" title={it.account_label}>
                  {it.account_label}
                </span>
              )}
              <span className="sch-min">
                {it.estimated_minutes !== null ? `约 ${it.estimated_minutes} 分` : '耗时未知'}
              </span>
            </div>
            <button
              className="sch-done"
              onClick={() => onDone(it)}
              disabled={busy === key}
              title="标记完成并记入今日打卡（可去打卡页撤销）"
            >
              {busy === key ? '…' : '完成'}
            </button>
          </li>
        );
      })}
    </ol>
  );
}
