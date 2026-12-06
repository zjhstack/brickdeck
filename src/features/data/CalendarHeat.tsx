// 收益日历热力图 —— 一眼看出这个月哪几天赚得多
//
// ★ 为什么要有这个：
//   折线图看趋势，但看不出"休息日 vs 工作日""周几产出高"。
//   日历把每一天摊开，能发现折线图发现不了的模式：
//   比如"周末金价低不值得刷""周三维护后产出翻倍"。
//
// ★ 数据来源：`revenue_history` 一次查询取回整段区间。
//
//   ⚠️ 早期版本这里是对每一天循环调用 `scan_health`，理由是
//   "加 Rust 命令要重新编译 5~15 分钟，30 次 IPC 只要几百毫秒"。
//   这个估算是**错的**：`scan_health` = `scan_all` = 对 25 个账号逐个
//   `scan_one`（每账号数次 SQL）。30 天 × 25 账号 ≈ 数千次查询，
//   实测是【秒级】卡顿，不是几百毫秒。
//   现在改成后端一条 GROUP BY，30/60 天都是 1 次查询。
//
// ⚠️ 本组件只读数据，不涉及任何游戏操作。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, Skeleton, SectionTitle } from '../../design/ui';
import { C } from '../../design/tokens';
import { useLatestAsync } from '../../design/useLatestAsync';

type DayCell = {
  date: string;
  /** 该日收益（分） */
  cents: number;
  /** 该日时长（分钟） */
  minutes: number;
  hasData: boolean;
};

function ymd(d: Date): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

/** 分 → 元。保留 2 位但去掉多余的 .00 */
function yuan(cents: number): string {
  const v = cents / 100;
  return v.toFixed(2).replace(/\.00$/, '');
}

export function CalendarHeat() {
  const [cells, setCells] = useState<DayCell[]>([]);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  /** 显示多少天：30 = 近一个月，60 = 两个月 */
  const [days, setDays] = useState<30 | 60>(30);

  const run = useLatestAsync();

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const today = new Date();
    const from = new Date(today);
    from.setDate(from.getDate() - (days - 1));

    // ★ 一次查询取回整段区间（后端 GROUP BY），不再按天循环
    const res = await run(
      () =>
        invoke<[string, number, number][]>('revenue_history', {
          fromDate: ymd(from),
          toDate: ymd(today),
          gameId: null,
        }),
      (rows) => {
        // 后端只返回「有快照」的日期，这里补齐空白日，保证日历格子连续
        const m = new Map(rows.map(([d, c, mi]) => [d, { cents: c, minutes: mi }]));
        const out: DayCell[] = [];
        for (let i = days - 1; i >= 0; i--) {
          const d = new Date(today);
          d.setDate(d.getDate() - i);
          const ds = ymd(d);
          const hit = m.get(ds);
          const cents = hit?.cents ?? 0;
          const minutes = hit?.minutes ?? 0;
          out.push({ date: ds, cents, minutes, hasData: cents > 0 || minutes > 0 });
        }
        setCells(out);
      },
    );
    if (res === 'stale') return;
    if (res === 'error') setErr('读取收益历史失败');
    setLoading(false);
  }, [days, run]);

  useEffect(() => { load(); }, [load]);

  /**
   * 色阶：按最大值归一化。
   * ★ 刻意的处理：全 0 时不画任何颜色。
   *   如果全 0 还画成"最浅色"，看着像有数据只是很少，那是假象。
   */
  const { max, total, activeDays, best } = useMemo(() => {
    const m = Math.max(0, ...cells.map((c) => c.cents));
    const t = cells.reduce((s, c) => s + c.cents, 0);
    const ad = cells.filter((c) => c.hasData).length;
    const b = cells.reduce<DayCell | null>(
      (acc, c) => (!acc || c.cents > acc.cents ? c : acc), null);
    return { max: m, total: t, activeDays: ad, best: b };
  }, [cells]);

  /** 周一为一周起点，前面补空格 */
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
    const r = c.cents / max;
    // 青 → 绿 → 橙：低产青，高产橙。alpha 随强度增加
    if (r < 0.34) return `rgba(34,211,238,${0.18 + r * 1.2})`;
    if (r < 0.67) return `rgba(52,211,153,${0.25 + (r - 0.34) * 1.1})`;
    return `rgba(251,146,60,${0.35 + (r - 0.67) * 1.6})`;
  };

  return (
    <Card>
      <SectionTitle
        sub="摊开每一天，看折线图看不出的模式"
        right={
          <div className="cl-ops">
            <button className={days === 30 ? 'cl-b on' : 'cl-b'} onClick={() => setDays(30)}>近 30 天</button>
            <button className={days === 60 ? 'cl-b on' : 'cl-b'} onClick={() => setDays(60)}>近 60 天</button>
            <button className="cl-b" onClick={load}>刷新</button>
          </div>
        }
      >
        收益日历
      </SectionTitle>

      {loading ? (
        <Skeleton h={150} />
      ) : err ? (
        <div className="tb-err">读取失败：{err}</div>
      ) : (
        <>
          <div className="cl-stats">
            <span>合计 <b>¥{yuan(total)}</b></span>
            <span>有记录 <b>{activeDays}</b> 天</span>
            {best && best.cents > 0 && (
              <span>最高 <b>{best.date.slice(5)}</b> ¥{yuan(best.cents)}</span>
            )}
            {activeDays > 0 && (
              <span>日均 <b>¥{yuan(Math.round(total / activeDays))}</b></span>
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
                          ? `${c.date} · ¥${yuan(c.cents)} · ${c.minutes} 分钟`
                          : `${c.date} · 无记录`)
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
                background: r < 0.34 ? `rgba(34,211,238,${0.18 + r * 1.2})`
                  : r < 0.67 ? `rgba(52,211,153,${0.25 + (r - 0.34) * 1.1})`
                  : `rgba(251,146,60,${0.35 + (r - 0.67) * 1.6})`,
              }} />
            ))}
            <span>多</span>
          </div>

          <div className="tb-hint" style={{ marginTop: 10 }}>
            灰色 = 那天没有记录。数据来自「账号健康」的每日快照，
            需要先在总览或补记里记过收益才有颜色。
            {max <= 0 && (
              <b style={{ color: C.orange }}> 目前还没有任何收益记录。</b>
            )}
          </div>
        </>
      )}
    </Card>
  );
}
