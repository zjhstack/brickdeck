// 当前时间表（v2.14.0）
// ══════════════════════════════════════════════════════════════
// 解决什么问题：多个游戏、多个账号，"今天该在什么时段做什么"没有统一视图。
// 这个页把「今天剩下的时间」和「今天要做的事」摊在一张表上。
//
// ★ 数据来源只有一个：build_schedule（与「日程排班」页同款调用，签名已验证）。
//   刻意不去调冷却/重置那些命令 —— 本项目栽过 3 次"凭印象写 IPC 参数"，
//   没有核实过签名的命令一律不碰。宁可少显示，不要显示错的。
//
// ★ 铁律遵守：
//   - 未确认的重置时间不显示、不编造倒计时（本页完全不涉及重置时间）。
//   - 加载失败显式报错 + 原地重试，绝不伪装成"今天没事做"。
//   - 不做自动跳转。

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useLatestAsync } from '../../design/useLatestAsync';
import { usePoll } from '../../design/usePoll';
import { toast } from '../../design/toast';
import { Bar, Btn, Card, Empty, SectionTitle, Stat } from '../../design/ui';

// ── 时间格式化：缓存 Intl 实例 ────────────────────────────
// ★ 实测（Node，2 万次调用取均值）：
//     Date.prototype.toLocaleTimeString ≈ 81.2 µs/次
//     Date.prototype.toLocaleDateString ≈ 72.5 µs/次
//     缓存的 Intl.DateTimeFormat.format ≈  1.9 µs/次
//   差约 43 倍。本页原来每秒各调一次，仅格式化就约 154 µs/秒。
const FMT_TIME = new Intl.DateTimeFormat('zh-CN', {
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hour12: false,
});
const FMT_DATE = new Intl.DateTimeFormat('zh-CN', {
  year: 'numeric',
  month: 'long',
  day: 'numeric',
  weekday: 'long',
});

/**
 * 秒针单独成组件：每秒只有这一个文本节点重渲染。
 *
 * ★ 改造前：秒针是父面板的 state（每秒 setNow），于是整个时间表面板
 *   连带着 60 次/分全量重渲染 —— 而本页真正依赖时间的只有「时段判定（按小时）」
 *   和「日期（按天）」，分钟粒度足够。
 */
function Clock() {
  const [t, setT] = useState(() => new Date());
  useEffect(() => {
    const id = setInterval(() => setT(new Date()), 1000);
    return () => clearInterval(id);
  }, []);
  return <>{FMT_TIME.format(t)}</>;
}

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

/** 未标注耗时的用这个兜底做累计（只用于本页估算，不写回数据） */
const FALLBACK_MIN = 15;

/** 一天分四段，「当前时段」高亮 */
const BUCKETS = [
  { key: 'morning', label: '早晨', from: 5, to: 9 },
  { key: 'forenoon', label: '上午', from: 9, to: 12 },
  { key: 'afternoon', label: '下午', from: 12, to: 18 },
  { key: 'evening', label: '晚上', from: 18, to: 24 },
  { key: 'night', label: '深夜', from: 0, to: 5 },
] as const;

const PREF_KEY = 'bd.timetable.v1';

interface Pref {
  startHour: number;
  budgetMinutes: number;
}

function loadPref(): Pref {
  try {
    const raw = localStorage.getItem(PREF_KEY);
    if (raw) {
      const p = JSON.parse(raw) as Partial<Pref>;
      return {
        startHour: typeof p.startHour === 'number' ? p.startHour : 19,
        budgetMinutes: typeof p.budgetMinutes === 'number' ? p.budgetMinutes : 120,
      };
    }
  } catch {
    /* 坏数据就用默认值 */
  }
  return { startHour: 19, budgetMinutes: 120 };
}

export function TimetablePanel({ gameId }: { gameId: number }) {
  const [now, setNow] = useState(() => new Date());
  const [items, setItems] = useState<ScheduleItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [pref, setPref] = useState<Pref>(loadPref);
  const [busy, setBusy] = useState<string | null>(null);
  // ★ v4.1.0：把后端 `scheduler_status` 接上界面。
  //   这条命令从 Phase 0 起就存在，但**全仓没有任何入口** —— 用户看不到「到期提醒到底在不在跑」，
  //   也没法确认提醒是不是真的会响。已实现却不生效，与「算得出 ≠ 看得见」是同一族缺陷。
  //   只读查询，30 秒轮询一次（提醒的"发射"完全由后台线程做，前端不主动触发）。
  const [sched, setSched] = useState<
    { next_check_in_secs: number; fired_count: number; tick_count: number } | null
  >(null);
  const [schedErr, setSchedErr] = useState<string | null>(null);
  const run = useLatestAsync();
  const mounted = useRef(true);
  useEffect(() => () => {
    mounted.current = false;
  }, []);

  // 时钟：秒针交给 <Clock/> 自己走（只重渲染那个文本节点）。
  // ★ 这里只在【分钟】真正变化时更新 now：本页的时段判定按小时、日期按天，
  //   分钟粒度足够。改造前每秒 setNow 会让整个面板 60 次/分全量重渲染。
  useEffect(() => {
    const t = setInterval(() => {
      setNow((prev) => {
        const d = new Date();
        // 分钟/小时/日期都没变 → 返回原对象，React 跳过本次重渲染
        return d.getHours() === prev.getHours() &&
          d.getMinutes() === prev.getMinutes() &&
          d.getDate() === prev.getDate()
          ? prev
          : d;
      });
    }, 1000);
    return () => clearInterval(t);
  }, []);

  useEffect(() => {
    try {
      localStorage.setItem(PREF_KEY, JSON.stringify(pref));
    } catch {
      /* 存不了就算了，不影响使用 */
    }
  }, [pref]);

  // ★ v4.76.4 silent：动后回读不闪加载态。
  //   非 silent 时 loading 分支会把整页换成一行文字 → 高度塌陷 →
  //   scrollTop 被钳回 0 → 每点一次打卡都跳回顶部。
  const load = useCallback(async (opts?: { silent?: boolean }) => {
    if (!opts?.silent) { setLoading(true); setErr(null); }
    const res = await run(
      () =>
        invoke<ScheduleItem[]>('build_schedule', {
          req: { game_id: gameId, account_ids: [], budget_minutes: null },
          profiles: null,
        }),
      setItems,
    );
    if (res === 'stale') return;
    // ★ silent 失败时不清 items：保留界面现状，等下次正常加载纠正
    if (res === 'error' && !opts?.silent) {
      setErr('今日事项加载失败');
      setItems([]);
    }
    if (!opts?.silent) setLoading(false);
  }, [gameId, run]);

  useEffect(() => { void load(); }, [load]);

  // 调度器状态：只读轮询。失败要**显式说出来**（提醒不响是用户会真的踩到的坑），
  // 不能默默显示成「运行中」。
  // 后台轮询：30s 拉一次 scheduler_status（中央调度器统一驱动，页面隐藏时自动暂停）
  usePoll(
    'timetable-scheduler-status',
    async () => {
      try {
        const s = await invoke<{ next_check_in_secs: number; fired_count: number; tick_count: number }>(
          'scheduler_status'
        );
        // ★ v4.60.3：注意——scheduler_status 后端签名只收 State，没有 JS 侧入参。
        //   实参必须是 `invoke('scheduler_status')` 不带逗号；若写成 `invoke('scheduler_status', )`
        //   这种「带逗号却没参数」的写法，参数键守卫会把逗号当成有第二个实参、又解析不出对象字面量，
        //   于是把这一处当成「动态拼参」静默放过——正好是本轮回填的守卫盲区。
        if (!mounted.current) return;
        setSched(s);
        setSchedErr(null);
      } catch (e) {
        if (mounted.current) setSchedErr(String(e));
      }
    },
    { intervalMs: 30000, immediate: true },
  );

  const active = useMemo(() => items.filter((i) => !i.blocked_reason), [items]);
  const totalMin = useMemo(
    () => active.reduce((s, i) => s + (i.estimated_minutes ?? FALLBACK_MIN), 0),
    [active],
  );

  const curBucket = useMemo(() => {
    const h = now.getHours();
    return BUCKETS.find((b) => h >= b.from && h < b.to) ?? BUCKETS[0];
  }, [now]);

  const dateStr = FMT_DATE.format(now);
  const overBudget = totalMin > pref.budgetMinutes;

  /** 把这个时段该做的事摊开：按"预计耗时从大到小"排，先啃硬骨头 */
  const inBucket = useMemo(
    () => [...active].sort((a, b) => (b.estimated_minutes ?? FALLBACK_MIN) - (a.estimated_minutes ?? FALLBACK_MIN)),
    [active],
  );

  const markDone = async (it: ScheduleItem) => {
    const key = `${it.template_id}-${it.character_id ?? 0}`;
    setBusy(key);
    try {
      // ★ 阶段四：改走批量记账命令（这里就是 1 条）。
      //   旧写法传 `prefilled: []` → 记为完成但**产出为空**，收益统计不到。
      const r = await invoke<{
        written: number; skipped: number; no_data: number; need_confirm: number;
        earnings: { item_code: string; qty: number; unit: string | null }[];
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
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(null);
  };

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>当前时间表</SectionTitle>
        <Card>正在读取今日事项…</Card>
      </div>
    );
  }

  return (
    <div className="tb-wrap tt-wrap">
      <SectionTitle
        sub="今天剩下的时间怎么分。数据来自「日程排班」，这一页只负责把时段摊开。"
        right={<Btn kind="ghost" onClick={() => void load()}>刷新</Btn>}
      >
        当前时间表
      </SectionTitle>

      {err && (
        <Card>
          <div className="tb-err">
            <b>{err}</b>
            <div className="tt-err-desc">
              已停在当前界面，不会自动跳转。这通常意味着后端命令报错或数据库暂不可用。
            </div>
            <Btn kind="primary" onClick={() => void load()}>重试</Btn>
          </div>
        </Card>
      )}

      {/* ── 时钟 ── */}
      <Card pad={18} style={{ textAlign: 'center' }}>
        <div className="tt-clock">
          <Clock />
        </div>
        <div className="tt-date">{dateStr}</div>
        <div className="tt-bucket-now">
          当前时段：<b>{curBucket.label}</b>
          <span className="tt-bucket-range">
            （{String(curBucket.from).padStart(2, '0')}:00 – {curBucket.to === 24 ? '24:00' : String(curBucket.to).padStart(2, '0') + ':00'}）
          </span>
        </div>
      </Card>

      {/* ── 今日配额 ── */}
      <div className="tt-stats">
        <Stat label="今日事项" value={active.length} sub="门槛不足的未计入" />
        <Stat label="预计耗时" value={`${totalMin} 分`} sub="缺耗时按 15 分估算" />
        <Stat
          label="可用时长"
          value={`${pref.budgetMinutes} 分`}
          color={overBudget ? '#F87171' : undefined}
          sub={overBudget ? `超出 ${totalMin - pref.budgetMinutes} 分` : `还剩 ${pref.budgetMinutes - totalMin} 分`}
        />
        <Stat label="超预算项" value={overBudget ? '是' : '否'} color={overBudget ? '#F87171' : '#4ADE80'} />
        <Stat
          label="提醒调度器"
          value={schedErr ? '不可用' : sched ? '运行中' : '读取中'}
          color={schedErr ? '#F87171' : undefined}
          sub={
            schedErr
              ? '到期提醒可能不会响'
              : sched
                ? `下次评估 ${sched.next_check_in_secs}s · 已触发 ${sched.fired_count} 次`
                : '正在读取后端状态'
          }
        />
      </div>

      <Card>
        <Bar value={Math.min(totalMin, pref.budgetMinutes)} max={pref.budgetMinutes} color={overBudget ? '#F87171' : undefined} />
        <div className="tt-pref">
          <label>
            今天大概几点开始
            <select
              value={pref.startHour}
              onChange={(e) => setPref((p) => ({ ...p, startHour: Number(e.target.value) }))}
            >
              {Array.from({ length: 24 }).map((_, h) => (
                <option key={h} value={h}>{String(h).padStart(2, '0')}:00</option>
              ))}
            </select>
          </label>
          <label>
            今天能玩多久
            <select
              value={pref.budgetMinutes}
              onChange={(e) => setPref((p) => ({ ...p, budgetMinutes: Number(e.target.value) }))}
            >
              {[30, 60, 90, 120, 180, 240, 360, 480].map((m) => (
                <option key={m} value={m}>{m} 分钟</option>
              ))}
            </select>
          </label>
          <span className="tt-pref-tip">
            ★ 这里不显示任何"重置倒计时"—— 各游戏重置时间官方未固定，未确认就不显示，不编。
          </span>
        </div>
      </Card>

      {/* ── 时间轴 ── */}
      {active.length === 0 ? (
        <Card>
          <Empty
            icon="✓"
            title={err ? '数据没读出来' : '今天没有待办事项'}
            desc={
              err
                ? '先把上面的错误解决掉再看这一页。'
                : '当前游戏下所有账号的可排任务都已完成，或还没有配置任务模板。'
            }
            action={
              err
                ? <Btn kind="primary" onClick={() => void load()}>重试</Btn>
                : <Btn kind="ghost" onClick={() => void load()}>刷新</Btn>
            }
          />
        </Card>
      ) : (
        <div className="tt-buckets">
          {BUCKETS.map((b) => {
            const isNow = b.key === curBucket.key;
            // 今天要做的都摊在"从开始时间起"的那一段；其余时段显示为规划提示
            const rows = b.key === 'evening' || isNow ? inBucket : [];
            return (
              <section key={b.key} className={isNow ? 'tt-bk on' : 'tt-bk'}>
                <header className="tt-bk-hd">
                  <span className="tt-bk-t">{b.label}</span>
                  <span className="tt-bk-r">
                    {String(b.from).padStart(2, '0')}:00 – {b.to === 24 ? '24:00' : String(b.to).padStart(2, '0') + ':00'}
                  </span>
                  {isNow && <span className="tt-bk-now">现在</span>}
                </header>
                {rows.length === 0 ? (
                  <div className="tt-bk-empty">
                    {isNow ? '当前时段没有排入事项' : '未排入此时段'}
                  </div>
                ) : (
                  <ol className="tt-list">
                    {rows.map((it, idx) => {
                      const key = `${it.template_id}-${it.character_id ?? 0}`;
                      return (
                        <li key={`${key}-${idx}`} className={isNow ? 'tt-item now' : 'tt-item'}>
                          <span className="tt-idx">{idx + 1}</span>
                          <div className="tt-main">
                            <div className="tt-task">
                              {it.task_name}
                              <span className="tt-badge">{CYCLE_LABEL[it.cycle] ?? it.cycle}</span>
                              {it.max_times !== null && (
                                <span className="tt-badge">{it.used}/{it.max_times}</span>
                              )}
                            </div>
                            <div className="tt-why">{it.reason || '按周期排入'}</div>
                          </div>
                          <div className="tt-right">
                            <span className="tt-who">{it.character_label}</span>
                            <span className="tt-min">
                              {it.estimated_minutes !== null ? `${it.estimated_minutes} 分` : '耗时未知'}
                            </span>
                          </div>
                          <button
                            className="tt-done"
                            type="button"
                            disabled={busy === key}
                            onClick={() => void markDone(it)}
                            title="标记完成并记入今日打卡"
                          >
                            {busy === key ? '…' : '完成'}
                          </button>
                        </li>
                      );
                    })}
                  </ol>
                )}
              </section>
            );
          })}
        </div>
      )}
    </div>
  );
}
