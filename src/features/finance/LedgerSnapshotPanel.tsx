// v3 Phase1 残余：账本快照
// 只读聚合 account_health_daily + cost_items；导出为 JSON 复制到剪贴板，零新依赖。
// T-A11 补齐：在「当前快照」之上增加「同比 / 环比」对比（ledger_compare）。
//
// ★ v4.61.1「T-CAL-02 收口」：总额与按账号明细统一为**不过滤账号状态**，
//   并把被计入的非在用账号显式披露出来（口径与「ROI 分析」完全一致）。
import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { accountStatusCn, isNonActive } from '../../design/accountStatus';
import { LoadFailed, Note, SectionTitle } from '../../design/ui';
import { RevenueEntry } from '../ledger/RevenueEntry';

interface SnapAccount {
  account_id: number;
  label: string;
  /** active | idle | warn | banned */
  status: string;
  income_cents: number;
  minutes: number;
  tasks_done: number;
}
interface SnapRecent {
  date: string;
  account: string;
  revenue_cents: number;
  minutes: number;
}
interface LedgerSnapshot {
  generated_at: number;
  game_id: number;
  total_income: number;
  total_cost: number;
  total_net: number;
  total_minutes: number;
  /** ★ v4.61.1：总额里含的非在用账号数与其贡献（计入是对的，但必须说出来） */
  non_active_accounts: number;
  non_active_income: number;
  non_active_minutes: number;
  accounts: SnapAccount[];
  recent: SnapRecent[];
}

interface LedgerPeriod {
  start: string;
  end: string;
  income_cents: number;
  cost_cents: number;
  net_cents: number;
  minutes: number;
  days_with_data: number;
}
interface LedgerDelta {
  income_pct: number;
  cost_pct: number;
  net_pct: number;
  minutes_pct: number;
}
interface LedgerCompare {
  game_id: number;
  days: number;
  current: LedgerPeriod;
  previous: LedgerPeriod;
  year_ago: LedgerPeriod;
  mom: LedgerDelta; // 环比：current vs previous
  yoy: LedgerDelta; // 同比：current vs year_ago
}

interface Props {
  gameId: number;
}

const fmtY = (c: number) => `¥${(c / 100).toFixed(2)}`;
const fmtH = (m: number) => (m / 60).toFixed(1);

type Fmt = (n: number) => string;

function pctStyle(v: number, invert: boolean): React.CSSProperties {
  if (v === 0) return { color: 'var(--dim)' };
  const up = v > 0;
  const good = invert ? !up : up;
  return { color: good ? '#2e9e5b' : '#d9534f', fontWeight: 600 };
}

function Pct({ v, invert }: { v: number; invert?: boolean }) {
  if (v === 0) return <span style={{ color: 'var(--dim)' }}>—</span>;
  const up = v > 0;
  return (
    <span style={pctStyle(v, !!invert)}>
      {up ? '▲' : '▼'} {Math.abs(v).toFixed(1)}%
    </span>
  );
}

function CmpRow({
  label, cur, mom, yoy, fmt, invert,
}: {
  label: string;
  cur: number;
  mom: number;
  yoy: number;
  fmt: Fmt;
  invert?: boolean;
}) {
  return (
    <tr>
      <td>{label}</td>
      <td>{fmt(cur)}</td>
      <td><Pct v={mom} invert={invert} /></td>
      <td><Pct v={yoy} invert={invert} /></td>
    </tr>
  );
}

export function LedgerSnapshotPanel({ gameId }: Props) {
  const [snap, setSnap] = useState<LedgerSnapshot | null>(null);
  // ★ v4.47.0：读取失败要与「确实没有账本」分开
  const [err, setErr] = useState<string | null>(null);
  const [cmp, setCmp] = useState<LedgerCompare | null>(null);
  const [win, setWin] = useState(30);
  const [loading, setLoading] = useState(true);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    let alive = true;
    (async () => {
      setLoading(true);
      setErr(null);
      try {
        const s = await invoke<LedgerSnapshot>('ledger_snapshot', { gameId });
        if (alive) setSnap(s);
      } catch (e) {
        /* ★ v4.47.0：原来这里 `setSnap(null)` —— 把**读取失败**显式转成
           「暂无账本数据」。那比"忘了写错误态"更露骨：它是**故意**把失败
           伪装成没数据。现在留错误信息，由 LoadFailed 如实显示。 */
        if (alive) setErr(String(e));
      } finally {
        if (alive) setLoading(false);
      }
    })();
    return () => {
      alive = false;
    };
  }, [gameId]);

  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const c = await invoke<LedgerCompare>('ledger_compare', { gameId, days: win });
        if (alive) setCmp(c);
      } catch {
        if (alive) setCmp(null);
      }
    })();
    return () => {
      alive = false;
    };
  }, [gameId, win]);

  const copy = async () => {
    if (!snap) return;
    try {
      await navigator.clipboard.writeText(JSON.stringify(snap, null, 2));
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      /* 剪贴板不可用时忽略 */
    }
  };

  if (loading) return <div className="ui-card"><Note kind="info">加载中…</Note></div>;
  /* ★ v4.47.0：这不是「暂无账本数据」，是**读取失败**（可重试）。
     旧版把 ledger_snapshot 命令失败显示成「你还没有账本」，
     用户会去翻账本页找问题，而问题根本不在那里。 */
  if (err) {
    return (
      <div className="ui-card">
        <LoadFailed
          what="账本快照"
          err={err}
          onRetry={() => { setSnap(null); setErr(null); setLoading(true); }}
        />
      </div>
    );
  }
  if (!snap) return <div className="ui-card"><LoadFailed what="账本快照" /></div>;

  return (
    <div className="ui-card">
      {/* ★ v4.20.0 收益录入闭环：把补录入口直接放进账本页，录入即见数 */}
      <RevenueEntry gameId={gameId} />

      <SectionTitle sub="聚合 account_health_daily 与 cost_items，可导出 JSON 快照">账本快照</SectionTitle>

      <div className="ls-summary">
        <span>总收益 <b>{fmtY(snap.total_income)}</b></span>
        <span>总成本 <b>{fmtY(snap.total_cost)}</b></span>
        <span>净收益 <b className={snap.total_net >= 0 ? 'roi-pos' : 'roi-neg'}>{fmtY(snap.total_net)}</b></span>
        <span>总时长 <b>{fmtH(snap.total_minutes)}h</b></span>
      </div>

      {/* ★ v4.61.1：口径披露。非在用账号的投入与历史收益是真实花掉/拿到的钱，
          所以计入总额；但不说出来，用户会拿总额除以在用账号数当「单号产出」，
          被不干活的号拖低还不明所以。文案口径与「ROI 分析」页一致。 */}
      {snap.non_active_accounts > 0 && (
        <Note kind="info">
          上面的总额里含 <b>{snap.non_active_accounts}</b> 个<b>非在用</b>账号：
          收益 <b>{fmtY(snap.non_active_income)}</b>、时长 <b>{fmtH(snap.non_active_minutes)}h</b>。
          这部分是真实花掉/拿到的钱，所以计入总额；但<b>不要</b>拿总额去除以在用账号数
          当「单号产出」—— 那样会被不干活的号拖低。
        </Note>
      )}

      <button className="roi-pbtn" onClick={copy}>{copied ? '已复制 ✓' : '复制 JSON'}</button>

      <div className="ls-sub">
        同比 / 环比
        <select
          className="ls-win"
          value={win}
          onChange={(e) => setWin(Number(e.target.value))}
        >
          <option value={7}>近 7 天</option>
          <option value={30}>近 30 天</option>
          <option value={90}>近 90 天</option>
        </select>
      </div>
      {cmp ? (
        <>
          <table className="roi-table">
            <thead>
              <tr>
                <th>指标</th>
                <th>当前(近{cmp.days}天)</th>
                <th>环比 上一周期</th>
                <th>同比 去年同期</th>
              </tr>
            </thead>
            <tbody>
              <CmpRow label="收益" cur={cmp.current.income_cents} mom={cmp.mom.income_pct} yoy={cmp.yoy.income_pct} fmt={fmtY} />
              <CmpRow label="成本" cur={cmp.current.cost_cents} mom={cmp.mom.cost_pct} yoy={cmp.yoy.cost_pct} fmt={fmtY} invert />
              <CmpRow label="净收益" cur={cmp.current.net_cents} mom={cmp.mom.net_pct} yoy={cmp.yoy.net_pct} fmt={fmtY} />
              <CmpRow label="时长" cur={cmp.current.minutes} mom={cmp.mom.minutes_pct} yoy={cmp.yoy.minutes_pct} fmt={(m) => `${fmtH(m)}h`} />
            </tbody>
          </table>
          <Note kind="info">
            环比：{cmp.previous.start} ~ {cmp.previous.end}；同比：{cmp.year_ago.start} ~ {cmp.year_ago.end}。
            成本口径与总览一致（启用成本项每日归一 × 有数据天数）。
          </Note>
        </>
      ) : (
        <Note kind="info">对比数据加载中…</Note>
      )}

      <div className="ls-sub">按账号</div>
      <table className="roi-table">
        <thead>
          <tr>
            <th>账号</th>
            <th>状态</th>
            <th>收益</th>
            <th>时长(h)</th>
            <th>任务数</th>
          </tr>
        </thead>
        <tbody>
          {snap.accounts.map((a) => {
            const off = isNonActive(a.status);
            return (
              <tr key={a.account_id} className={off ? 'roi-row-off' : undefined}>
                <td className="roi-name">{a.label}</td>
                <td>
                  {/* ★ v4.61.1：非在用必须一眼看得出，否则「总额里含了谁」只是句空话 */}
                  {off ? (
                    <span className="bd bd-gray" title="该账号已非在用，但其投入与历史收益仍计入总额">
                      {accountStatusCn(a.status)}
                    </span>
                  ) : (
                    <span className="bd bd-ok">{accountStatusCn(a.status)}</span>
                  )}
                </td>
                <td>{fmtY(a.income_cents)}</td>
                <td>{fmtH(a.minutes)}</td>
                <td>{a.tasks_done}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <Note kind="info">
        本表明细与上方总额<b>同口径</b>（都不过滤账号状态），把收益那一列加起来即等于「总收益」。
      </Note>

      <div className="ls-sub">最近 20 条记录</div>
      <ul className="ls-recent">
        {snap.recent.map((r, i) => (
          <li key={i}>
            <span className="ls-date">{r.date}</span>
            <span className="ls-acc">{r.account}</span>
            <span className="ls-rev">{fmtY(r.revenue_cents)}</span>
            <span className="ls-min">{fmtH(r.minutes)}h</span>
          </li>
        ))}
      </ul>

      <Note kind="info">快照为只读聚合；复制后可在外部工具留存或跨期比对（收益/成本口径与总览一致）。</Note>
    </div>
  );
}
