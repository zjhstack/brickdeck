// 自动日报 —— 一键把「这段时间赚了多少、花了多少、值不值」汇总出来
//
// ★ 为什么做这个：
//   数据散在六个页签里（收益在账号健康、成本在成本页、时长在计时、
//   完成率在打卡、异常在复核）。要回答"这周到底值不值"得自己翻六处再手算，
//   多数人算两次就不算了。这里把口径固定下来，一键出结果。
//
// ★ 口径说明（避免不同页签算出两个数）：
//   - 收益/时长：全部来自 account_health_daily（后端 revenue_history 一次聚合）
//   - 日均成本：来自 cost_items 启用项，按 period 摊到每天（与「成本时薪」同口径）
//   - 净收益 = 收益 − 日均成本 × 天数。成本为 0 时净收益=收益，不编造数字
//   - 没有数据的日子**不填 0**，直接不出现 —— 空白比假 0 诚实
//
// ⚠️ 本页只做本地已记录数据的汇总与导出，不产生任何游戏操作。

import { downloadBlob } from '../../design/feedback';
import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Bar, Btn, Card, Empty, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { toast } from '../../design/toast';
import { fmtLocalDate } from '../../design/tokens';

type Row = [string, number, number]; // date, revenue_cents, active_minutes

type Overview = {
  today: string;
  income_cents: number;
  cost_cents: number;
  net_cents: number;
  hourly_cents: number | null;
  minutes: number;
  tasks_done: number;
  tasks_total: number;
  accounts_total: number;
  accounts_active: number;
  characters_total: number;
  stale_count: number;
  events_soon: number;
  pending_outliers: number;
};

const RANGES = [
  { key: '1', label: '今日', days: 1 },
  { key: '7', label: '近 7 天', days: 7 },
  { key: '30', label: '近 30 天', days: 30 },
] as const;

const yuan = (cents: number | null | undefined) =>
  cents == null ? '—' : `¥${(cents / 100).toFixed(2)}`;

function shiftDays(n: number): string {
  const d = new Date();
  d.setDate(d.getDate() - n);
  return fmtLocalDate(d);
}

function humanMin(min: number): string {
  if (min <= 0) return '—';
  const h = Math.floor(min / 60);
  const m = Math.round(min % 60);
  if (h === 0) return `${m} 分`;
  if (m === 0) return `${h} 小时`;
  return `${h} 小时 ${m} 分`;
}

export function ReportPanel() {
  const [range, setRange] = useState<'1' | '7' | '30'>('7');
  const [rows, setRows] = useState<Row[]>([]);
  const [ov, setOv] = useState<Overview | null>(null);
  const [loading, setLoading] = useState(true);

  const days = RANGES.find((r) => r.key === range)?.days ?? 7;
  const today = fmtLocalDate();
  const from = shiftDays(days - 1);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      // 两个请求并行：日收益序列 + 今日总览（今日总览提供成本与任务口径）
      const [h, o] = await Promise.all([
        invoke<Row[]>('revenue_history', { fromDate: from, toDate: today, gameId: null }),
        invoke<Overview>('overview_cmd', { today }),
      ]);
      setRows(h ?? []);
      setOv(o ?? null);
    } catch (e) {
      toast.err(`汇总失败：${String(e)}`);
    } finally {
      setLoading(false);
    }
  }, [from, today]);

  useEffect(() => { void load(); }, [load]);

  const sum = useMemo(() => {
    const income = rows.reduce((a, r) => a + r[1], 0);
    const minutes = rows.reduce((a, r) => a + r[2], 0);
    const dailyCost = ov?.cost_cents ?? 0;
    const cost = dailyCost * days;
    const net = income - cost;
    const hourly = minutes > 0 ? (net * 60) / minutes : null;
    const activeDays = rows.filter((r) => r[1] !== 0 || r[2] !== 0).length;
    const best = rows.reduce<Row | null>(
      (a, r) => (!a || r[1] > a[1] ? r : a), null,
    );
    return { income, minutes, cost, net, hourly, activeDays, best };
  }, [rows, ov, days]);

  const maxRev = Math.max(1, ...rows.map((r) => r[1]));

  /** 导出 Markdown —— 可直接贴进日报/群聊 */
  const md = useMemo(() => {
    const title = range === '1' ? `BrickDeck 日报 ${today}` : `BrickDeck 周报 ${from} ~ ${today}`;
    const lines: string[] = [
      `# ${title}`,
      '',
      '| 指标 | 数值 |',
      '|---|---|',
      `| 区间 | ${from} ~ ${today}（${days} 天）|`,
      `| 有记录天数 | ${sum.activeDays} 天 |`,
      `| 总收入 | ${yuan(sum.income)} |`,
      `| 总成本（摊） | ${yuan(sum.cost)} |`,
      `| 净收益 | ${yuan(sum.net)} |`,
      `| 总时长 | ${humanMin(sum.minutes)} |`,
      `| 平均时薪 | ${sum.hourly == null ? '未记录时长' : yuan(sum.hourly)} |`,
      `| 最佳单日 | ${sum.best ? `${sum.best[0]} · ${yuan(sum.best[1])}` : '—'} |`,
      '',
      '## 每日明细',
      '',
      '| 日期 | 收益 | 时长 | 当日时薪 |',
      '|---|---|---|---|',
    ];
    for (const [d, c, m] of rows) {
      const h = m > 0 && c !== 0 ? yuan((c * 60) / m) : '—';
      lines.push(`| ${d} | ${yuan(c)} | ${humanMin(m)} | ${h} |`);
    }
    lines.push('');
    lines.push('> 数据来自本机 BrickDeck 记录，仅供参考，请以游戏内实际为准。');
    return lines.join('\n');
  }, [rows, sum, range, today, from, days]);

  const csv = useMemo(() => {
    const head = 'date,revenue_cents,minutes,hourly_cents\n';
    const body = rows
      .map(([d, c, m]) => `${d},${c},${m},${m > 0 ? Math.round((c * 60) / m) : ''}`)
      .join('\n');
    return head + body;
  }, [rows]);

  const download = (name: string, text: string) => {
    try {
      const blob = new Blob([text], { type: 'text/plain;charset=utf-8' });
      downloadBlob(blob, name);
      toast.ok(`已导出 ${name}`);
    } catch {
      // 某些环境禁止下载，退化为复制到剪贴板
      void navigator.clipboard?.writeText(text).then(
        () => toast.ok('已复制到剪贴板'),
        () => toast.err('导出失败，请手动复制下方文本'),
      );
    }
  };

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="固定口径 · 一键汇总 · 可导出 Markdown / CSV"
        right={
          <div className="rp-ops">
            <Btn onClick={() => void load()}>重新汇总</Btn>
            <Btn kind="ghost" onClick={() => void navigator.clipboard?.writeText(md)
              .then(() => toast.ok('Markdown 已复制'), () => toast.err('复制失败'))}>
              复制
            </Btn>
            <Btn kind="primary" onClick={() => download(`brickdeck-${today}.md`, md)}>
              导出日报
            </Btn>
          </div>
        }
      >
        自动日报
      </SectionTitle>

      <Card>
        <div className="th-h">① 选择区间</div>
        <div className="rp-ranges">
          {RANGES.map((r) => (
            <button
              key={r.key}
              type="button"
              className={range === r.key ? 'rp-r on' : 'rp-r'}
              onClick={() => setRange(r.key)}
            >
              {r.label}
            </button>
          ))}
          <span className="rp-range-hint">{from} ~ {today}</span>
        </div>
      </Card>

      {/* ② 汇总 */}
      <Card>
        <div className="th-h">② {range === '1' ? '今日' : `近 ${days} 天`}汇总</div>
        {loading && <div className="tb-hint">汇总中…</div>}
        {!loading && rows.length === 0 && (
          <Empty
            icon="📊"
            title="这段时间还没有记录"
            desc="收益与时长来自「账号健康」的每日录入和「场次计时」的时长记录。先去录入一天，这里就会出数。"
          />
        )}
        {!loading && rows.length > 0 && (
          <>
            <div className="se-stats">
              <Stat label="有记录天数" value={`${sum.activeDays} / ${days}`} />
              <Stat label="总收入" value={yuan(sum.income)} />
              <Stat label="总成本（摊）" value={yuan(sum.cost)} />
              <Stat
                label="净收益"
                value={yuan(sum.net)}
                color={sum.net >= 0 ? 'var(--green)' : 'var(--red)'}
                big
              />
              <Stat label="总时长" value={humanMin(sum.minutes)} />
              <Stat
                label="平均时薪"
                value={sum.hourly == null ? '—' : yuan(sum.hourly)}
                color={sum.hourly == null ? undefined : sum.hourly > 0 ? 'var(--green)' : 'var(--red)'}
                big
              />
            </div>
            <div className="rp-tags">
              {sum.best && <Tag color="var(--cyan)">最佳 {sum.best[0]} · {yuan(sum.best[1])}</Tag>}
              {ov?.pending_outliers ? <Tag color="var(--orange)">待复核异常 {ov.pending_outliers}</Tag> : null}
              {ov?.events_soon ? <Tag color="var(--orange)">7 日内到期事件 {ov.events_soon}</Tag> : null}
              {ov?.stale_count ? <Tag color="var(--dim2)">待核实数据 {ov.stale_count}</Tag> : null}
            </div>
          </>
        )}
      </Card>

      {/* ③ 每日明细 */}
      {rows.length > 0 && (
        <Card>
          <div className="th-h">③ 每日明细</div>
          <div className="rp-rows">
            {rows.map(([d, c, m]) => {
              const h = m > 0 && c !== 0 ? (c * 60) / m : null;
              return (
                <div key={d} className="rp-row">
                  <span className="rp-d">{d}</span>
                  <span className="rp-bar">
                    <Bar
                      value={c}
                      max={maxRev}
                      color={c > 0
                        ? 'linear-gradient(90deg,#34D399,#22D3EE)'
                        : 'rgba(255,255,255,.14)'}
                    />
                  </span>
                  <span className="rp-v">{yuan(c)}</span>
                  <span className="rp-m">{humanMin(m)}</span>
                  <span className="rp-h">{h == null ? '—' : yuan(h)}</span>
                </div>
              );
            })}
          </div>
          <div className="tb-hint" style={{ marginTop: 10 }}>
            当日时薪 = 当日收益 ÷ 当日时长。没有时长的日子显示「—」，不填 0。
          </div>
        </Card>
      )}

      {/* ④ 导出预览 */}
      {rows.length > 0 && (
        <Card>
          <div className="th-h">
            ④ 导出预览
            <span className="th-h-sub">
              <Btn kind="ghost" onClick={() => download(`brickdeck-${today}.csv`, csv)}>CSV</Btn>
            </span>
          </div>
          <textarea className="tb-textarea rp-md" readOnly value={md} />
        </Card>
      )}

      <Note>
        <b>口径</b>：收益与时长取 <code className="tb-code">account_health_daily</code>；
        成本取启用中的 <code className="tb-code">cost_items</code> 按周期摊到每天，
        与「成本时薪」页完全一致 —— 两处不会算出两个数。<br />
        <b>留白</b>：没记录的日子不出现在明细里，也不按 0 计入平均值。
      </Note>
    </div>
  );
}
