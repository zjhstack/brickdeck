// ★ v4.121.0：周 / 月环比对比卡片（本周 vs 上周、本月 vs 上月）
//
// 与「账本快照」页的 `ledger_compare` 分工 —— 别重复、也别互相替换：
//   · ledger_compare = **滚动 N 天**窗口、只覆盖 收益/成本/净/时长、`game_id` 必填；
//   · 本组件       = **日历对齐**的周/月、覆盖 收益/时长/**完成率**、可跨游戏合计。
// 两者回答的问题不同（「最近 30 天 vs 前 30 天」vs「这一周 vs 上一周」），刻意并存。
//
// 诚实口径（后端已保证，前端必须照实显示、不许自作聪明换算）：
//   · 完成率分母为 0 → 显示「—」，**绝不显示 0%**（会被读成"那周全没干"）；
//   · 上期无基线（0）→ 环比显示「—」，**绝不显示 0.0%**（0% 会被读成"持平"，
//     真实含义是"无从比较"）；
//   · 完成率环比是**百分点**（pt）：50% → 75% 显示 **+25.0 pt**，不是 +50%
//     （把百分比再当基数除一遍会把变化翻倍夸大）；
//   · 两窗**等长对齐**：本周只到周三，就只比上周的周一~周三，不拿整周比半周。
//
// 配色沿用中国习惯：**涨红跌绿**（↑ 红 / ↓ 绿）。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, Skeleton, Stat } from '../../design/ui';
import { C, fmtDur } from '../../design/tokens';

type PeriodMetric = {
  income_cents: number;
  minutes: number;
  tasks_done: number;
  tasks_total: number;
  /** 完成率（0~100）；分母为 0 时为 null（不编造 0） */
  completion_rate: number | null;
  days_with_data: number;
};

type PeriodWindow = {
  label: string;
  start: string;
  end: string;
  m: PeriodMetric;
};

type PeriodDelta = {
  income_pct: number | null;
  minutes_pct: number | null;
  /** 完成率环比**百分点**差；任一窗口无完成率时为 null */
  completion_pt: number | null;
};

type PeriodCompare = {
  unit: string;
  current: PeriodWindow;
  previous: PeriodWindow;
  delta: PeriodDelta;
  prev_has_data: boolean;
};

const yuan = (cents: number) => `¥${(cents / 100).toFixed(2)}`;

/** 环比徽标。★ 无基线（null）一律显示「—」，绝不用 0 或 NaN 顶替 */
function DeltaBadge({ v, unit }: { v: number | null; unit: '%' | 'pt' }) {
  if (v === null) {
    return (
      <span className="tr-delta-n" title="上一周期没有可比基线（为 0 或没数据），不编造百分比">
        — 无对比基线
      </span>
    );
  }
  const up = v >= 0;
  // ★ 中国习惯：涨红跌绿
  const color = up ? C.red : C.green;
  const txt = unit === 'pt' ? `${Math.abs(v).toFixed(1)} pt` : `${Math.abs(v).toFixed(1)}%`;
  return (
    <span style={{ color, fontWeight: 600 }} title={`相比上一周期${up ? '增加' : '减少'}`}>
      {up ? '↑' : '↓'} {txt}
    </span>
  );
}

export function PeriodCompareCards({ gameId }: { gameId: number }) {
  const [unit, setUnit] = useState<'week' | 'month'>('week');
  const [data, setData] = useState<PeriodCompare | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    try {
      const r = await invoke<PeriodCompare>('period_compare', {
        gameId: gameId === 0 ? null : gameId,
        unit,
      });
      setData(r ?? null);
    } catch (e) {
      // ★ 读取失败 ≠ 真的没数据：就地记错，不落进空态分支
      setErr(String(e));
      setData(null);
    } finally {
      setLoading(false);
    }
  }, [gameId, unit]);

  useEffect(() => {
    void load();
  }, [load]);

  const cur = data?.current;
  const prev = data?.previous;
  const noData = !cur || (cur.m.days_with_data === 0 && !prev?.m.days_with_data);

  return (
    <Card>
      <div className="tr-h">
        <span>周 / 月环比对比</span>
        <div style={{ display: 'flex', gap: 6 }}>
          <Btn onClick={() => setUnit('week')} kind={unit === 'week' ? 'primary' : undefined}>
            本周 vs 上周
          </Btn>
          <Btn onClick={() => setUnit('month')} kind={unit === 'month' ? 'primary' : undefined}>
            本月 vs 上月
          </Btn>
        </div>
      </div>

      {err ? (
        <Empty
          icon="!"
          title="读取环比失败"
          desc={`${err}。这不是「没有数据」，是读取出错 —— 可重试。`}
        />
      ) : loading && !data ? (
        <Skeleton rows={3} />
      ) : noData ? (
        <Empty
          icon="◠"
          title={`${cur?.label ?? '本期'}还没有任何记录`}
          desc="环比需要「账号健康」里的每日录入。先去录几天，这里就会出现本周/本月的对比。"
        />
      ) : (
        data &&
        cur &&
        prev && (
          <>
            <div className="tr-stats">
              <Stat
                label={`${cur.label}收益`}
                value={yuan(cur.m.income_cents)}
                sub={`${prev.label} ${yuan(prev.m.income_cents)}`}
                big
              />
              <Stat
                label={`${cur.label}时长`}
                value={fmtDur(cur.m.minutes)}
                sub={`${prev.label} ${fmtDur(prev.m.minutes)}`}
                big
              />
              <Stat
                label={`${cur.label}完成率`}
                value={
                  cur.m.completion_rate === null
                    ? '—'
                    : `${cur.m.completion_rate.toFixed(1)}%`
                }
                sub={
                  prev.m.completion_rate === null
                    ? `${prev.label} —`
                    : `${prev.label} ${prev.m.completion_rate.toFixed(1)}%`
                }
                color={cur.m.completion_rate === null ? C.dim : C.green}
                big
              />
            </div>

            <div className="tr-delta">
              <span className="tr-delta-n">
                <b>环比：</b>
                收益 <DeltaBadge v={data.delta.income_pct} unit="%" /> · 时长{' '}
                <DeltaBadge v={data.delta.minutes_pct} unit="%" /> · 完成率{' '}
                <DeltaBadge v={data.delta.completion_pt} unit="pt" />
              </span>
              <span className="tr-delta-n">
                对比区间：{cur.label} {cur.start} ~ {cur.end}；{prev.label} {prev.start} ~{' '}
                {prev.end}。两窗<b>等长对齐</b> —— {cur.label}只过了几天，{prev.label}
                就只比同样的天数，绝不拿整周/整月比半周。
              </span>
              <span className="tr-delta-n">
                完成率环比用<b>百分点（pt）</b>：50% → 75% 记为 +25.0 pt，不是 +50%。
                「—」表示<b>没有可比基线</b>（分母为 0 或上期无数据），不是 0。
              </span>
              {!data.prev_has_data && (
                <span className="tr-delta-n">
                  ⚠️ {prev.label}没有任何记录，环比暂时无从比较 —— 上面只显示{cur.label}
                  的绝对值，不编造增减。
                </span>
              )}
            </div>
          </>
        )
      )}
    </Card>
  );
}
