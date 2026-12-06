// 趋势与报表
//
// ★ 数据来源的诚实说明：
//   本页**只显示当前数据库里真实存在的序列**，不生成任何推算曲线。
//   - 汇率走势：来自 rates 表，每条都有 observed_at —— 真实历史
//   - 账号对比：来自 scan_health 当前快照 —— 横向对比，不是时间序列
//   - 收益趋势：需要 account_health_daily 的历史积累，
//     **数据不足时明确显示"还差 N 天"而不是画 0 值线**
//
// ★ 为什么不画 0 值线：
//   没有数据 ≠ 收益为 0。画一条贴底的线会被误读成"这几天白干了"。
//   这是本项目反复强调的原则：**缺数据要留白，不要编**。

import { downloadBlob } from '../../design/feedback';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { BarChart, LineChart, Ring } from '../../design/chart';
import { Bar, Btn, Card, Empty, LoadFailed, Note, SectionTitle, Skeleton, Stat, Tag } from '../../design/ui';
import { toast } from '../../design/toast';
import { CalendarHeat } from './CalendarHeat';
import { CheckinCalendar } from './CheckinCalendar';
import { EfficiencyRank } from './EfficiencyRank';
import { XingyuanPanel } from './XingyuanPanel';
import { PeriodCompareCards } from './PeriodCompareCards';
import { ReconcileAudit } from './ReconcileAudit';
import {C, fmtDur, fmt, fmtLocalDate } from '../../design/tokens';
import { useLatestAsync } from '../../design/useLatestAsync';

type Rate = {
  id: number;
  currency_code: string;
  cents_per_unit: number;
  units_per_yuan: number;
  fee_permille: number;
  platform?: string | null;
  source: string;
  confidence: string;
  observed_at: number;
  game_id?: number;
  game_name?: string;
};

type Health = {
  account_id: number;
  account_label: string;
  game_code: string;
  game_name: string;
  today_minutes: number;
  today_done: number;
  today_total: number;
  today_revenue_cents: number;
  avg7_cents?: number;
};

// ── v3.2.0 净收益 / 回本趋势（后端 net_trend）──
type TrendPoint = {
  date: string;
  revenue_cents: number;
  minutes: number;
  cost_cents: number;
  net_cents: number;
  cum_net_cents: number;
};

type Payback = {
  baseline_cents: number;
  has_baseline: boolean;
  progress_pct: number;
  remaining_cents: number;
  payback_date: string | null;
  payback_days: number | null;
  reached: boolean;
};

type NetTrend = {
  from: string;
  to: string;
  days: number;
  window_days: number;
  points: TrendPoint[];
  daily_cost_cents: number;
  total_revenue_cents: number;
  total_cost_cents: number;
  total_net_cents: number;
  has_cost: boolean;
  payback: Payback;
};

// ── 近 7 天任务完成率（后端 completion_trend）──
type CompletionDay = {
  date: string;
  done: number;
  total: number;
  rate: number; // 0~100
};

type CompletionTrend = {
  from: string;
  to: string;
  days: number;
  window_days: number;
  points: CompletionDay[];
  has_data: boolean;
};

const CNY = (cents: number) => cents / 100;

const mdShort = (d: string) => {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(d);
  return m ? `${Number(m[2])}/${Number(m[3])}` : d;
};

export function TrendPanel() {
  const [rates, setRates] = useState<Rate[]>([]);
  /** ★ v4.0.0：哪些游戏的币种探测**失败**了（≠ 没有汇率样本）。
   *  不区分这两件事，用户就会以为"这款游戏没汇率数据"，而其实是请求挂了。 */
  const [probeFailed, setProbeFailed] = useState<string[]>([]);
  const [health, setHealth] = useState<Health[]>([]);
  const [loading, setLoading] = useState(true);
  const [cur, setCur] = useState('');
  const [range, setRange] = useState<7 | 30 | 0>(30); // 0 = 全部
  // ── v3.2.0：净收益 / 回本曲线 ──
  const [trend, setTrend] = useState<NetTrend | null>(null);
  // ★ v4.48.0：读取失败要与「真的没数据」分开（原来只有 console.error）
  const [err, setErr] = useState<string | null>(null);
  const [tDays, setTDays] = useState<7 | 30 | 90 | 0>(30);
  const [tGame, setTGame] = useState<number | 0>(0); // 0 = 全部游戏
  const [games, setGames] = useState<{ id: number; code: string; name_cn: string }[]>([]);
  // ── 近 7 天任务完成率柱状图 ──
  const [completion, setCompletion] = useState<CompletionTrend | null>(null);

  const run = useLatestAsync();

  const load = useCallback(async () => {
    setLoading(true);
    // ★ scan_health 需要 today（YYYY-MM-DD），不是无参；且必须是本地日期
    const ds = fmtLocalDate();
    const res = await run(() => invoke<Health[]>('scan_health', { today: ds }), setHealth);
    if (res === 'stale') return;
    if (res === 'error') { console.error('scan_health 失败'); setHealth([]); }
    setLoading(false);
  }, [run]);

  // ★ v4.0.0：币种不再由前端"猜"。
  //
  // 旧实现：硬编码 `['gold','金币','meso','银两']` 四个别名，对 7 款游戏挨个试，
  //   命中一个就 break → 最多 28 次**串行** IPC。两处实打实的损失：
  //     1) 漏币种：梦幻西游的「梦幻币」、流放之路 2 的「chaos」、火炬之光的「ember」、
  //        永恒之塔 2 的「kinah」都不在别名表里 → 这些游戏在这一页**永远空白**，
  //        而界面只会说"没有数据"。这与项目铁律冲突：「不产出」≠「取不到」。
  //     2) 7 个游戏 × 4 个别名串行等待，网格机器上首次进入明显卡。
  // 现在：先问后端「这款游戏在汇率表里**真出现过**哪些币种」（一次 GROUP BY），
  //   再按真实币种取序列。既不会漏，也只剩 1 + N 次请求（N = 真实币种数，通常是 1）。
  const loadRates = useCallback(async () => {
    try {
      const gs = await invoke<{ id: number; code: string; name_cn: string }[]>('list_games');
      setGames(gs ?? []);
      const all: Rate[] = [];
      const missing: string[] = [];
      for (const g of gs) {
        let codes: { currency_code: string }[] = [];
        try {
          codes = await invoke<{ currency_code: string }[]>('list_rate_currencies', {
            gameId: g.id,
          });
        } catch (e) {
          // 探测失败要留下痕迹：静默当作"这款游戏没有汇率"就是把手坏说成没数据
          console.error('list_rate_currencies', g.code, e);
          missing.push(g.name_cn);
          continue;
        }
        for (const c of codes) {
          try {
            const rs = await invoke<Rate[]>('list_rates', {
              gameId: g.id, currencyCode: c.currency_code, limit: 90,
            });
            for (const r of rs) all.push({ ...r, game_id: g.id, game_name: g.name_cn } as any);
          } catch { /* 该币种单独取失败，跳过；不影响其他币种 */ }
        }
      }
      setProbeFailed(missing);
      // 去重（同一条记录只可能来自一个币种，但保险起见）
      const seen = new Set<number>();
      setRates(all.filter((r) => (seen.has(r.id) ? false : (seen.add(r.id), true))));
    } catch (e) {
      // ★ v4.48.0：同上，原来只有 console.error
      setErr(String(e));
      setRates([]);
    }
  }, []);

  useEffect(() => { load(); loadRates(); }, [load, loadRates]);

  // ★ v3.2.0：净收益 / 回本曲线。★ 只读命令，窗口天数 <=0 表示全部历史
  const loadTrend = useCallback(async () => {
    try {
      const r = await invoke<NetTrend>('net_trend', {
        gameId: tGame === 0 ? null : tGame,
        days: tDays,
      });
      setTrend(r ?? null);
    } catch (e) {
      // ★ v4.48.0：原来只有 console.error —— 用户什么都看不到，
      //   页面显示成"没有趋势数据"，他会以为是自己没录收益。
      setErr(String(e));
      setTrend(null);
    }
  }, [tGame, tDays]);

  useEffect(() => { void loadTrend(); }, [loadTrend]);

  // ★ 近 7 天任务完成率（柱状图）。固定 7 天窗口，复用 tGame 过滤；只读命令
  const loadCompletion = useCallback(async () => {
    try {
      const r = await invoke<CompletionTrend>('completion_trend', {
        gameId: tGame === 0 ? null : tGame,
        days: 7,
      });
      setCompletion(r ?? null);
    } catch {
      // 读取失败与"真的没数据"分开：这里只清掉，页面用 Empty 诚实留白
      setCompletion(null);
    }
  }, [tGame]);

  useEffect(() => { void loadCompletion(); }, [loadCompletion]);

  // 币种列表
  const currencies = useMemo(
    () => Array.from(new Set(rates.map((r) => r.currency_code))).sort(),
    [rates],
  );
  const activeCur = cur || currencies[0] || '';

  // 汇率序列（按时间升序）
  const rateSeries = useMemo(() => {
    const now = Date.now();
    let arr = rates
      .filter((r) => r.currency_code === activeCur && r.observed_at)
      .sort((a, b) => (a.observed_at || 0) - (b.observed_at || 0));
    if (range > 0) {
      const from = now - range * 86400000;
      arr = arr.filter((r) => (r.observed_at || 0) >= from);
    }
    return arr.map((r) => ({
      x: r.observed_at || 0,
      y: r.units_per_yuan,
      label: new Date(r.observed_at || 0).toLocaleDateString('zh-CN', { month: 'numeric', day: 'numeric' }),
    }));
  }, [rates, activeCur, range]);

  // 账号对比（按今日收益降序）
  const cmp = useMemo(
    () => [...health].sort((a, b) => b.today_revenue_cents - a.today_revenue_cents),
    [health],
  );

  const totalToday = health.reduce((s, h) => s + h.today_revenue_cents, 0);
  const totalMin = health.reduce((s, h) => s + h.today_minutes, 0);
  const totalDone = health.reduce((s, h) => s + h.today_done, 0);
  const totalAll = health.reduce((s, h) => s + h.today_total, 0);

  // ── v3.2.0 净收益 / 回本序列 ──
  // ★ 数据点只来自数据库里真实存在的日期（后端已保证不补 0），这里不做任何补全。
  //   Pt.x 是数值型（LineChart 按数组下标定位，x 仅作携带值），日期放在 label 里。
  const netSeries = useMemo(
    () =>
      (trend?.points ?? []).map((p, i) => ({
        x: i,
        y: p.net_cents / 100,
        label: mdShort(p.date),
      })),
    [trend],
  );
  const cumSeries = useMemo(
    () =>
      (trend?.points ?? []).map((p, i) => ({
        x: i,
        y: p.cum_net_cents / 100,
        label: mdShort(p.date),
      })),
    [trend],
  );
  // ── 近 7 天完成率柱状图序列：x 是数组下标，rate 作柱高，label 是月/日 ──
  const completionSeries = useMemo(
    () =>
      (completion?.points ?? []).map((p, i) => ({
        x: i,
        y: p.rate,
        label: mdShort(p.date),
      })),
    [completion],
  );
  const pb = trend?.payback;
  // 进度条只吃 0~100，负进度（还倒亏）单独用文字讲清楚
  const pbPct = pb && pb.has_baseline ? Math.max(0, Math.min(100, pb.progress_pct)) : 0;

  // 导出报表（Markdown）
  const [period, setPeriod] = useState<'day' | 'week' | 'month'>('day');
  const PERIOD_LABEL = { day: '日报', week: '周报', month: '月报' } as const;

  // ★ v4.76.2 (A)：周报/月报时按周期聚合「分账号完成率」；日报沿用今日快照即可
  const exportReport = async () => {
    const now = new Date();
    let from = '';
    let to = '';
    let pComp: { account_label: string; done: number; total: number; rate: number }[] = [];
    if (period !== 'day') {
      const end = new Date();
      const start = new Date();
      start.setDate(start.getDate() - (period === 'month' ? 29 : 6));
      const ymd = (x: Date) =>
        `${x.getFullYear()}-${String(x.getMonth() + 1).padStart(2, '0')}-${String(x.getDate()).padStart(2, '0')}`;
      from = ymd(start);
      to = ymd(end);
      try {
        const r = await invoke<{ account_label: string; done: number; total: number; rate: number }[]>(
          'account_completion_period',
          { gameId: tGame, from, to },
        );
        pComp.push(...(r ?? []));
      } catch {
        pComp = [];
      }
    }
    const lines: string[] = [];
    lines.push(`# BrickDeck 搬砖${PERIOD_LABEL[period]}`);
    lines.push('');
    lines.push(`生成时间：${now.toLocaleString('zh-CN')}`);
    lines.push(`统计周期：${PERIOD_LABEL[period]}`);
    lines.push('');
    lines.push('## 汇总');
    lines.push('');
    lines.push(`- 统计周期：${PERIOD_LABEL[period]}`);
    lines.push(`- 活跃账号：${health.length}`);
    lines.push(`- 今日收益：¥${CNY(totalToday).toFixed(2)}`);
    lines.push(`- 今日时长：${fmtDur(totalMin)}`);
    lines.push(`- 任务完成：${totalDone} / ${totalAll}`);
    lines.push('');
    lines.push('## 分账号明细');
    lines.push('');
    lines.push('| 游戏 | 账号 | 今日收益 | 7日均 | 时长 | 完成 |');
    lines.push('|---|---|---|---|---|---|');
    for (const h of cmp) {
      lines.push(
        `| ${h.game_name} | ${h.account_label} | ¥${CNY(h.today_revenue_cents).toFixed(2)} | ` +
          `¥${CNY(h.avg7_cents || 0).toFixed(2)} | ${fmtDur(h.today_minutes)} | ${h.today_done}/${h.today_total} |`,
      );
    }
    // ★ v4.76.2 (A)：分账号周期完成率（仅周报/月报出现；无数据整段留白）
    if (pComp.length) {
      lines.push('');
      lines.push(`## 分账号周期完成率（${from} ~ ${to}）`);
      lines.push('');
      lines.push('| 账号 | 完成 | 总数 | 完成率 |');
      lines.push('|---|---|---|---|');
      for (const p of pComp) {
        // ★ 没有体检快照的账号显示「—」而不是 0 —— 没有数据 ≠ 未完成
        if (p.total === 0) {
          lines.push(`| ${p.account_label} | — | — | — |`);
        } else {
          lines.push(`| ${p.account_label} | ${p.done} | ${p.total} | ${p.rate}% |`);
        }
      }
      if (pComp.some((p) => p.total === 0)) {
        lines.push('');
        lines.push('> 完成率列「—」= 该账号在此区间没有体检快照；**没有数据 ≠ 未完成**。');
      }
    }
    if (rateSeries.length) {
      lines.push('');
      lines.push(`## 汇率走势（${activeCur}）`);
      lines.push('');
      lines.push('| 日期 | 元/单位 |');
      lines.push('|---|---|');
      for (const p of rateSeries) {
        lines.push(`| ${new Date(p.x).toLocaleDateString('zh-CN')} | ${p.y.toFixed(2)} |`);
      }
    }
    // ★ v4.76.2 (B)：近 7 天任务完成率（completion_trend 已在页面展示，现补进导出报表）
    if (completion?.points?.length) {
      lines.push('');
      lines.push('## 近 7 天任务完成率');
      lines.push('');
      lines.push('| 日期 | 完成 | 总数 | 完成率 |');
      lines.push('|---|---|---|---|');
      for (const p of completion.points) {
        lines.push(`| ${mdShort(p.date)} | ${p.done} | ${p.total} | ${p.rate}% |`);
      }
    }
    lines.push('');
    lines.push('---');
    lines.push('');
    lines.push('> 数据仅供参考，数值随版本与服务器波动，请以游戏内实际为准。');

    const md = lines.join('\n');
    const blob = new Blob([md], { type: 'text/markdown;charset=utf-8' });
    // ★ v4.137.0：统一走共享下载（延后释放 ObjectURL，避免 WebView2 里「提示成功却没文件」）
    downloadBlob(blob, `BrickDeck${PERIOD_LABEL[period]}_${now.toISOString().slice(0, 10)}.md`);
    toast.ok(`${PERIOD_LABEL[period]}已导出`);
  };

  // 导出 CSV
  const exportCsv = () => {
    const rows = [
      ['游戏', '账号', '今日收益(元)', '7日均(元)', '今日时长(分)', '完成', '总数'],
      ...cmp.map((h) => [
        h.game_name,
        h.account_label,
        CNY(h.today_revenue_cents).toFixed(2),
        CNY(h.avg7_cents || 0).toFixed(2),
        String(h.today_minutes),
        String(h.today_done),
        String(h.today_total),
      ]),
    ];
    // BOM 让 Excel 正确识别 UTF-8
    const csv = '\uFEFF' + rows.map((r) => r.map((c) => `"${c}"`).join(',')).join('\r\n');
    const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' });
    downloadBlob(blob, `BrickDeck明细_${new Date().toISOString().slice(0, 10)}.csv`);
    toast.ok('明细 CSV 已导出');
  };

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>趋势与报表</SectionTitle>
        <Card><Skeleton rows={4} /></Card>
      </div>
    );
  }

  // ★ v4.48.0：如实报读取失败（原来只有 console.error，页面会显示成"没数据"）
  if (err) return (
    <LoadFailed what="趋势报表" err={err} onRetry={() => { setErr(null); void load(); void loadTrend(); }} />
  );

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="只显示数据库里真实存在的序列 —— 数据不足时留白，不画 0 值线"
        right={
          <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
            <select
              className="tb-in"
              style={{ width: 84 }}
              value={period}
              onChange={(e) => setPeriod(e.target.value as typeof period)}
              title="选择报表周期"
            >
              <option value="day">日报</option>
              <option value="week">周报</option>
              <option value="month">月报</option>
            </select>
            <Btn onClick={exportReport} kind="primary">导出报表 (MD)</Btn>
            <Btn onClick={exportCsv}>导出明细 (CSV)</Btn>
            <Btn onClick={load}>刷新</Btn>
          </div>
        }
      >
        趋势与报表
      </SectionTitle>

      {/* ★ v4.0.0：把"探测失败"和"确实没有样本"分开说 —— 混在一起就是拿故障当结论 */}
      {probeFailed.length > 0 && (
        <div className="ern-hint" style={{ marginBottom: 10 }}>
          ⚠️ 有 {probeFailed.length} 款游戏的币种探测失败（{probeFailed.join('、')}），
          它们的汇率<b>未被统计</b>。这不等于这些游戏没有汇率数据 —— 请点右上角「刷新」重试。
        </div>
      )}

      {/* 汇总条 */}
      <div className="tr-stats">
        <Stat label="今日总收益" value={`¥${CNY(totalToday).toFixed(2)}`} big color={C.cyan} />
        <Stat label="今日总时长" value={fmtDur(totalMin)} />
        <Stat label="任务完成" value={`${totalDone} / ${totalAll}`} sub={totalAll ? `${Math.round((totalDone / totalAll) * 100)}%` : '—'} />
        <Stat label="活跃账号" value={fmt(health.length)} />
        <Stat
          label="真实时薪"
          value={totalMin > 0 ? `¥${(CNY(totalToday) / (totalMin / 60)).toFixed(1)}` : '—'}
          sub={totalMin > 0 ? '' : '还没记时长'}
          color={totalMin > 0 ? C.green : undefined}
        />
      </div>

      {/* 完成率环 */}
      {totalAll > 0 && (
        <Card>
          <div className="tr-ring-row">
            <Ring
              value={totalDone}
              max={totalAll}
              size={86}
              color={totalDone >= totalAll ? C.green : C.cyan}
              label={`${Math.round((totalDone / totalAll) * 100)}%`}
            />
            <div className="tr-ring-txt">
              <div className="tr-ring-h">今日任务完成率</div>
              <div className="tr-ring-d">
                {totalDone} / {totalAll} 项已完成
                {totalDone >= totalAll && totalAll > 0 ? ' · 全部清空 ✓' : ` · 还剩 ${totalAll - totalDone} 项`}
              </div>
              <div className="tr-ring-n">
                注：完成率按账号汇总，不区分任务难度。
              </div>
            </div>
          </div>
        </Card>
      )}

      {/* ── 近 7 天任务完成率柱状图 ── */}
      <Card>
        <div className="tr-h">
          <span>近 7 天任务完成率</span>
          {tGame !== 0 && (
            <Tag color={C.green}>{games.find((g) => g.id === tGame)?.name_cn ?? '游戏'}</Tag>
          )}
        </div>

        {!completion || completionSeries.length === 0 ? (
          <Empty
            icon="◠"
            title="还没有攒够完成率历史"
            desc="完成率来自「账号健康」的每日录入。先去录几天打卡，这里就会出现按日期的柱状图。"
          />
        ) : (
          <>
            <div className="tr-stats">
              <Stat
                label="有记录的天数"
                value={`${completion.days}${completion.window_days > 0 ? ` / ${completion.window_days}` : ''}`}
                sub="只算真实记录过的日子"
              />
              <Stat
                label="最近一天完成率"
                value={`${completionSeries[completionSeries.length - 1].y.toFixed(0)}%`}
                color={C.green}
                big
              />
            </div>

            <BarChart
              data={completionSeries}
              h={170}
              color={C.green}
              fmtY={(v) => `${v.toFixed(0)}%`}
            />

            <div className="tr-delta">
              {completion.days < completion.window_days && completion.window_days > 0 && (
                <span className="tr-delta-n">
                  这 {completion.window_days} 天里只有 {completion.days} 天有记录 —— 没记录的日子<b>不按 0 计入</b>，
                  也不补成 0 值柱（补 0 会被误读成「那天没干活」）。
                </span>
              )}
              <span className="tr-delta-n">
                完成率 = 当日各账号已完成任务数之和 ÷ 任务总数之和。total 为 0 的那天不计入（完成率无意义）。
              </span>
            </div>
          </>
        )}
      </Card>

      {/* ── v4.121.0 周 / 月环比对比（本周 vs 上周、本月 vs 上月）──
          ★ 与「账本快照」的 ledger_compare 分工不同：那是滚动 N 天且没有完成率，
            这是日历对齐的周/月且含完成率。两者并存，别互相替换。 */}
      <PeriodCompareCards gameId={tGame} />

      {/* ── v4.122.0 日收益对账中心 ──
          ★ 补的是「为什么日收益是 0」这一段：真库 545 条打卡、最近 7 天收益全 0、
            exchange_rates 0 条 —— 三类不同的 0 混在一起显示就是撒谎。
            本卡片把它们分开，只对真能靠重算解决的两类给按钮。 */}
      <ReconcileAudit gameId={tGame} />

      {/* ── v3.2.0 净收益曲线 ── */}
      <Card>
        <div className="tr-h">
          <span>净收益曲线</span>
          <div className="tr-h-r">
            <select
              className="tb-in"
              style={{ width: 116 }}
              value={tGame}
              onChange={(e) => setTGame(Number(e.target.value))}
              title="选择游戏"
            >
              <option value={0}>全部游戏</option>
              {games.map((g) => (
                <option key={g.id} value={g.id}>{g.name_cn}</option>
              ))}
            </select>
            {[
              { k: 7 as const, t: '7天' },
              { k: 30 as const, t: '30天' },
              { k: 90 as const, t: '90天' },
              { k: 0 as const, t: '全部' },
            ].map((r) => (
              <button
                key={r.k}
                className={tDays === r.k ? 'hb-f on' : 'hb-f'}
                onClick={() => setTDays(r.k)}
              >
                {r.t}
              </button>
            ))}
          </div>
        </div>

        {!trend || netSeries.length === 0 ? (
          <Empty
            icon="◠"
            title="这个区间还没有收益记录"
            desc="净收益来自「账号健康」的每日录入。先去录一天，这里就会出现曲线。"
          />
        ) : (
          <>
            <div className="tr-stats">
              <Stat label="总收益" value={`¥${CNY(trend.total_revenue_cents).toFixed(2)}`} />
              <Stat
                label="总成本（按有记录的天摊）"
                value={`¥${CNY(trend.total_cost_cents).toFixed(2)}`}
                sub={trend.has_cost ? `每日 ¥${CNY(trend.daily_cost_cents).toFixed(2)}` : '未录入成本项'}
              />
              <Stat
                label="净收益"
                value={`¥${CNY(trend.total_net_cents).toFixed(2)}`}
                color={trend.total_net_cents >= 0 ? C.green : C.red}
                big
              />
              <Stat
                label="有记录的天数"
                value={`${trend.days}${trend.window_days > 0 ? ` / ${trend.window_days}` : ''}`}
                sub="只算真实记录过的日子"
              />
            </div>

            <LineChart
              data={netSeries}
              h={190}
              color={trend.total_net_cents >= 0 ? C.green : C.red}
              fmtY={(v) => `¥${v.toFixed(0)}`}
              yLabel="每日净收益（元）"
            />

            <div className="tr-delta">
              {trend.days < trend.window_days && trend.window_days > 0 && (
                <span className="tr-delta-n">
                  这 {trend.window_days} 天里只有 {trend.days} 天有记录 —— 没记录的日子<b>不按 0 计入</b>，
                  也不补成 0 值点（补 0 会被误读成「那天白干了」）。
                </span>
              )}
              <span className="tr-delta-n">
                成本口径与「ROI / 盈亏平衡」页完全一致（同一条归一逻辑），两页不会算出两个数。
              </span>
            </div>
          </>
        )}
      </Card>

      {/* ── v3.2.0 回本曲线 ── */}
      <Card>
        <div className="tr-h">
          <span>回本曲线</span>
          {pb?.has_baseline && (
            <Tag color={pb.reached ? C.green : C.orange}>
              {pb.reached ? '已回本' : '未回本'}
            </Tag>
          )}
        </div>

        {/* ★ 没设初始投入 → 留白并指路，绝不用 0 当分母编一个"100% 回本" */}
        {!pb || !pb.has_baseline ? (
          <Empty
            icon="◎"
            title="还没设初始投入"
            desc="回本需要知道「你到底投了多少」。去「ROI / 盈亏平衡」页给账号填上初始投入（游戏本体 / 点卡等），这里就会出现回本曲线。"
          />
        ) : cumSeries.length === 0 ? (
          <Empty icon="◠" title="这个区间还没有收益记录" desc="先记几天收益，再看回本进度。" />
        ) : (
          <>
            <div className="tr-stats">
              <Stat label="初始投入" value={`¥${CNY(pb.baseline_cents).toFixed(2)}`} />
              <Stat
                label="累计净收益"
                value={`¥${CNY(trend?.total_net_cents ?? 0).toFixed(2)}`}
                color={(trend?.total_net_cents ?? 0) >= 0 ? C.green : C.red}
              />
              <Stat
                label="回本进度"
                value={`${pb.progress_pct.toFixed(1)}%`}
                color={pb.reached ? C.green : pb.progress_pct < 0 ? C.red : C.orange}
                big
              />
              <Stat
                label="还差"
                value={pb.reached ? '已回本' : `¥${CNY(pb.remaining_cents).toFixed(2)}`}
                sub={pb.reached ? `${pb.payback_days ?? '—'} 天回本` : '按当前节奏继续'}
              />
            </div>

            <div style={{ marginTop: 4, marginBottom: 14 }}>
              <Bar
                value={pbPct}
                max={100}
                h={8}
                color={pb.reached
                  ? 'linear-gradient(90deg,#34D399,#22D3EE)'
                  : 'linear-gradient(90deg,#FB923C,#F87171)'}
              />
            </div>

            <LineChart
              data={cumSeries}
              h={200}
              color={pb.reached ? C.green : C.orange}
              fmtY={(v) => `¥${v.toFixed(0)}`}
              yLabel="累计净收益（元）"
              refY={CNY(pb.baseline_cents)}
              refLabel={`回本线 ¥${CNY(pb.baseline_cents).toFixed(0)}`}
            />

            <div className="tr-delta">
              {pb.reached ? (
                <>
                  已于 <b style={{ color: C.green }}>{pb.payback_date}</b> 跨过回本线
                  （第 <b style={{ color: C.green }}>{pb.payback_days}</b> 个有记录的日子）。
                  <span className="tr-delta-n">
                    回本之后每多赚一元都是净利 —— 但别忘了把钱真提现才算落袋。
                  </span>
                </>
              ) : pb.progress_pct < 0 ? (
                <>
                  当前累计净收益是<b style={{ color: C.red }}>负的</b>（成本还没赚回来）。
                  <span className="tr-delta-n">
                    进度显示 {pb.progress_pct.toFixed(1)}% 而不是 0% —— 倒亏就是倒亏，不粉饰。
                  </span>
                </>
              ) : (
                <>
                  离回本还差 <b style={{ color: C.orange }}>¥{CNY(pb.remaining_cents).toFixed(2)}</b>。
                  <span className="tr-delta-n">
                    曲线上的橙色虚线是回本线（初始投入），累计净收益碰到它就回本了。
                  </span>
                </>
              )}
              <span className="tr-delta-n">
                口径：收益与初始投入都<b>不按账号状态过滤</b> —— 停用账号的投入是花过的钱、
                历史收益是拿到手的钱，排除它们会让「把亏钱的号停掉」看起来像回本变快。
              </span>
            </div>
          </>
        )}
      </Card>

      {/* ── v4.76.0 星元趋势（P1-1）── */}
      <XingyuanPanel games={games} tGame={tGame} />

      {/* 账号对比 */}
      <Card>
        <div className="tr-h">
          <span>账号收益对比（今日）</span>
          <Tag color={C.purple}>{cmp.length} 个账号</Tag>
        </div>
        {cmp.length === 0 ? (
          <Empty icon="▣" title="还没有账号数据" desc="先在角色名录里建账号，跑一天后就有了。" />
        ) : (
          <BarChart
            data={cmp.slice(0, 12).map((h) => ({
              x: h.account_id,
              y: CNY(h.today_revenue_cents),
              label: h.account_label.slice(0, 6),
            }))}
            h={170}
            color={C.purple}
            fmtY={(v) => `¥${v.toFixed(0)}`}
          />
        )}
        {cmp.length > 12 && (
          <div className="tr-more">仅显示前 12 个账号，完整数据见导出的 CSV</div>
        )}
      </Card>

      {/* 汇率走势 */}
      <Card>
        <div className="tr-h">
          <span>汇率走势</span>
          <div className="tr-h-r">
            {currencies.length > 0 ? (
              <select className="tb-in" style={{ width: 120 }} value={activeCur} onChange={(e) => setCur(e.target.value)}>
                {currencies.map((c) => {
                  const g = rates.find((r) => r.currency_code === c)?.game_name;
                  return <option key={c} value={c}>{c}{g ? ` · ${g}` : ''}</option>;
                })}
              </select>
            ) : null}
            {[
              { k: 7 as const, t: '7天' },
              { k: 30 as const, t: '30天' },
              { k: 0 as const, t: '全部' },
            ].map((r) => (
              <button
                key={r.k}
                className={range === r.k ? 'hb-f on' : 'hb-f'}
                onClick={() => setRange(r.k)}
              >
                {r.t}
              </button>
            ))}
          </div>
        </div>

        {rateSeries.length === 0 ? (
          <Empty
            icon="⇄"
            title="还没有汇率记录"
            desc="在「汇率到手」页记一笔成交，这里就会出现曲线。记 3 笔以上才画得出来。"
          />
        ) : (
          <LineChart
            data={rateSeries}
            h={180}
            color={C.cyan}
            fmtY={(v) => v.toFixed(1)}
            yLabel={`元 / ${activeCur}`}
          />
        )}

        {rateSeries.length >= 2 && (
          <div className="tr-delta">
            {(() => {
              const first = rateSeries[0].y;
              const last = rateSeries[rateSeries.length - 1].y;
              const d = last - first;
              const pct = first ? (d / first) * 100 : 0;
              const up = d > 0;
              return (
                <>
                  区间变化：
                  <b style={{ color: up ? C.green : C.red }}>
                    {up ? '+' : ''}{pct.toFixed(1)}%
                  </b>
                  <span className="tr-delta-n">
                    （{first.toFixed(2)} → {last.toFixed(2)}）
                    {up
                      ? ' · 同样的人民币能换到更多游戏币，金价在跌'
                      : ' · 同样的人民币换到的游戏币变少，金价在涨'}
                  </span>
                </>
              );
            })()}
          </div>
        )}
      </Card>

      {/* 明细表 */}
      <Card pad={0}>
        <div className="tr-h" style={{ padding: '14px 16px 10px' }}>
          <span>分账号明细</span>
        </div>
        {cmp.length === 0 ? (
          <div style={{ padding: 16 }}>
            /* ★ v4.47.0：补 desc（§8.11：空态必须带"下一步"，
               原来只有一句"暂无明细"，用户不知道该去哪儿录） */
            <Empty
              icon="◌"
              title="暂无明细"
              desc="所选区间内还没有按账号拆分的记录。先去「打卡」或「补记」录一次收益，这里就会按账号分列。"
            />
          </div>
        ) : (
          <div className="tr-tbl-wrap">
            <table className="tr-tbl">
              <thead>
                <tr>
                  <th>游戏</th>
                  <th>账号</th>
                  <th className="r">今日</th>
                  <th className="r">7日均</th>
                  <th className="r">时长</th>
                  <th className="r">完成</th>
                  <th>对比</th>
                </tr>
              </thead>
              <tbody>
                {cmp.map((h) => {
                  const avg = h.avg7_cents || 0;
                  const today = h.today_revenue_cents;
                  const delta = avg > 0 ? ((today - avg) / avg) * 100 : null;
                  return (
                    <tr key={h.account_id}>
                      <td className="dim">{h.game_name}</td>
                      <td>{h.account_label}</td>
                      <td className="r b">¥{CNY(today).toFixed(2)}</td>
                      <td className="r dim">¥{CNY(avg).toFixed(2)}</td>
                      <td className="r dim">{fmtDur(h.today_minutes)}</td>
                      <td className="r dim">{h.today_done}/{h.today_total}</td>
                      <td>
                        {delta === null ? (
                          <span className="dim">—</span>
                        ) : (
                          <span style={{ color: delta >= 0 ? C.green : C.red }}>
                            {delta >= 0 ? '▲' : '▼'} {Math.abs(delta).toFixed(0)}%
                          </span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </Card>

      <EfficiencyRank />

      <CheckinCalendar />

      <CalendarHeat />

      <Note kind="info">
        本页所有数字都来自你自己的记录，<b>没有估算、没有补全</b>。
        数据不足的地方直接留白 —— 画一条 0 值线会被误读成「这几天白干了」，那是假数据。
      </Note>
    </div>
  );
}
