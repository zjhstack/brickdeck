// 打卡完成日历 + 连击 —— 一眼看出"我坚持打卡了吗"
//
// ★ 为什么要有这个：
//   用户每天真正在做的是「打卡」（task_completions 里有几百条真实记录），
//   但之前只有收益日历、没有「打卡完成日历」。收益看的是钱，这个看的是「坚持」。
//   连续打卡天数（GitHub 式连击）是搬砖日常最有用的反馈之一。
//
// ★ 数据来源：`checkin_calendar` 一次查询取回整段区间（后端 GROUP BY）。
//
// ⚠️ 本组件只读数据，不涉及任何游戏操作。
// ⚠️ 诚实口径：没打卡的那天留灰格，绝不画 0 值线、绝不补 0；
//    连击遇断点即重置，不会为了好看把空档"连"起来。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, Skeleton, SectionTitle } from '../../design/ui';
import { C } from '../../design/tokens';
import { useLatestAsync } from '../../design/useLatestAsync';

type CheckinCalendarResult = {
  days: { date: string; count: number }[];
  total_checkins: number;
  active_days: number;
  current_streak: number;
  longest_streak: number;
  best: [string, number] | null;
};

type DayCell = {
  date: string;
  count: number;
  hasData: boolean;
};

type StreakMeta = {
  currentStreak: number;
  longestStreak: number;
  best: [string, number] | null;
};

const EMPTY_META: StreakMeta = { currentStreak: 0, longestStreak: 0, best: null };

function ymd(d: Date): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

export function CheckinCalendar() {
  const [cells, setCells] = useState<DayCell[]>([]);
  const [meta, setMeta] = useState<StreakMeta>(EMPTY_META);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  /** 显示多少天：180 = 近半年，365 = 近一年 */
  const [days, setDays] = useState<180 | 365>(180);

  const run = useLatestAsync();

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const today = new Date();
    const from = new Date(today);
    from.setDate(from.getDate() - (days - 1));

    const res = await run(
      () =>
        invoke<CheckinCalendarResult>('checkin_calendar', {
          fromDate: ymd(from),
          toDate: ymd(today),
          gameId: null,
        }),
      (rows) => {
        // 后端只返回「有打卡」的日期，这里补齐空白日，保证日历格子连续
        const m = new Map(rows.days.map((d) => [d.date, d.count]));
        const out: DayCell[] = [];
        for (let i = days - 1; i >= 0; i--) {
          const d = new Date(today);
          d.setDate(d.getDate() - i);
          const ds = ymd(d);
          const count = m.get(ds) ?? 0;
          out.push({ date: ds, count, hasData: count > 0 });
        }
        setCells(out);
        setMeta({
          currentStreak: rows.current_streak,
          longestStreak: rows.longest_streak,
          best: rows.best,
        });
      },
    );
    if (res === 'stale') return;
    if (res === 'error') setErr('读取打卡日历失败');
    setLoading(false);
  }, [days, run]);

  useEffect(() => { load(); }, [load]);

  // 窗口内的统计（本区间），连击则是后台基于全量历史的累计值
  const { max, total, activeDays } = useMemo(() => {
    const mx = Math.max(0, ...cells.map((c) => c.count));
    const t = cells.reduce((s, c) => s + c.count, 0);
    const ad = cells.filter((c) => c.hasData).length;
    return { max: mx, total: t, activeDays: ad };
  }, [cells]);

  // 周一为一周起点，前面补空格
  const weeks = useMemo(() => {
    if (cells.length === 0) return [];
    const first = new Date(cells[0].date + 'T00:00:00');
    // JS getDay(): 0=周日。转成 0=周一
    const lead = (first.getDay() + 6) % 7;
    const arr: (DayCell | null)[] = new Array(lead).fill(null);
    arr.push(...cells);
    while (arr.length % 7 !== 0) arr.push(null);
    const out: (DayCell | null)[][] = [];
    for (let i = 0; i < arr.length; i += 7) out.push(arr.slice(i, i + 7));
    return out;
  }, [cells]);

  const colorOf = (c: DayCell | null): string => {
    if (!c) return 'transparent';
    if (!c.hasData) return 'rgba(255,255,255,.045)';
    if (max <= 0) return 'rgba(255,255,255,.045)';
    const r = c.count / max;
    // 绿阶：打卡越多越深
    return `rgba(52,211,153,${0.22 + Math.min(1, r) * 0.6})`;
  };

  return (
    <Card>
      <SectionTitle
        sub="坚持本身就有价值 —— 看你的打卡连击"
        right={
          <div className="cl-ops">
            <button className={days === 180 ? 'cl-b on' : 'cl-b'} onClick={() => setDays(180)}>近半年</button>
            <button className={days === 365 ? 'cl-b on' : 'cl-b'} onClick={() => setDays(365)}>近一年</button>
            <button className="cl-b" onClick={load}>刷新</button>
          </div>
        }
      >
        打卡完成日历
      </SectionTitle>

      {loading ? (
        <Skeleton h={150} />
      ) : err ? (
        <div className="tb-err">读取失败：{err}</div>
      ) : (
        <>
          <div className="cl-stats">
            <span>当前连击 <b style={{ color: meta.currentStreak > 0 ? C.green : undefined }}>🔥 {meta.currentStreak} 天</b></span>
            <span>最长连击 <b>{meta.longestStreak} 天</b></span>
            <span>本区间 <b>{total}</b> 次打卡</span>
            <span>有打卡 <b>{activeDays}</b> 天</span>
            {meta.best && (
              <span>最忙 <b>{meta.best[0].slice(5)}</b> {meta.best[1]} 次</span>
            )}
          </div>

          <div className="cl-wrap">
            <div className="cl-wd">
              {['一','二','三','四','五','六','日'].map((d) => (
                <div key={d} className="cl-wd-i">{d}</div>
              ))}
            </div>
            <div className="cl-body">
              {weeks.map((w, wi) => (
                <div key={wi} className="cl-wk">
                  {w.map((c, di) => (
                    <div
                      key={di}
                      className="cl-d"
                      style={{ background: colorOf(c) }}
                      title={c
                        ? (c.hasData
                          ? `${c.date} · 打卡 ${c.count} 次`
                          : `${c.date} · 没打卡`)
                        : ''}
                    >
                      {c && <span className="cl-d-n">{Number(c.date.slice(8))}</span>}
                    </div>
                  ))}
                </div>
              ))}
            </div>
          </div>

          <div className="cl-legend">
            <span>少</span>
            {[0.1, 0.35, 0.6, 0.85, 1].map((r) => (
              <i key={r} className="cl-lg" style={{
                background: `rgba(52,211,153,${0.22 + Math.min(1, r) * 0.6})`,
              }} />
            ))}
            <span>多</span>
          </div>

          <div className="tb-hint" style={{ marginTop: 10 }}>
            绿格 = 那天打过卡，颜色越深打卡越多；灰格 = 那天没打卡。
            数据来自本地打卡记录（task_completions），不依赖收益、不碰任何游戏。
            {activeDays === 0 && (
              <b style={{ color: C.orange }}> 这个区间还没有任何打卡记录。</b>
            )}
          </div>
        </>
      )}
    </Card>
  );
}
