// v3 Phase1 残余：ROI / 盈亏平衡
// 收益/成本口径与总览一致（account_health_daily.revenue_cents + cost_items）。
// ROI = 收益 ÷ 初始投入；回本进度 = 收益 ÷ 初始投入。初始投入可逐账号编辑（存 roi_baseline）。
// 盈亏平衡线（T-A10 标题里的"线"）：以「初始投入合计」为阈值，在净收益进度条上画出该线；
//   净收益越过线 → 已回本（绿），未越过 → 显示还差多少（红）。每账号回本格内同样画出盈亏平衡线。
import { invoke } from '@tauri-apps/api/core';
import { useEffect, useState } from 'react';
import { accountStatusCn } from '../../design/accountStatus';
import { Empty, LoadFailed, Note, SectionTitle } from '../../design/ui';

interface RoiRow {
  account_id: number;
  label: string;
  /** active | idle | warn | banned */
  status: string;
  income_cents: number;
  minutes: number;
  tasks_done: number;
  base_cents: number;
}
interface RoiReport {
  period: string;
  days: number;
  rows: RoiRow[];
  // 全部账号（含 idle/warn/banned）
  total_income: number;
  total_minutes: number;
  total_cost: number;
  total_tasks: number;
  // 口径披露（见下）
  active_accounts: number;
  non_active_accounts: number;
  non_active_income: number;
  non_active_minutes: number;
}
interface Props {
  gameId: number;
}

const fmtY = (c: number) => `¥${(c / 100).toFixed(2)}`;
const fmtH = (m: number) => (m / 60).toFixed(1);
const PERIODS = [
  { k: '7d', label: '近 7 天' },
  { k: '30d', label: '近 30 天' },
  { k: 'all', label: '全部' },
];

/** status 是四态，界面上要说人话。
 *  ★ v4.61.1：映射已抽到 `design/accountStatus.ts`（唯一真源）——
 *    「账本快照」也要用到同一套中文名，各写一份迟早漂移。 */

// 单账号盈亏平衡条：蓝条=净收益，黄线=盈亏平衡线（初始投入位置）
function BreakEvenBar({ income, base }: { income: number; base: number }) {
  if (base <= 0) return <span className="roi-neg">未设投入</span>;
  const scale = Math.max(base, income, 1);
  const fillPct = Math.min(100, (income / scale) * 100);
  const linePct = (base / scale) * 100;
  const crossed = income >= base;
  return (
    <div
      style={{
        position: 'relative',
        height: 14,
        background: '#1e2230',
        borderRadius: 4,
        overflow: 'hidden',
        minWidth: 96,
      }}
    >
      <div
        style={{
          position: 'absolute',
          left: 0,
          top: 0,
          bottom: 0,
          width: `${fillPct}%`,
          background: crossed ? '#2e9e5b' : '#3b82f6',
        }}
      />
      <div
        style={{
          position: 'absolute',
          top: -2,
          bottom: -2,
          left: `calc(${linePct}% - 1px)`,
          width: 2,
          background: '#f5c542',
        }}
        title="盈亏平衡线"
      />
    </div>
  );
}

export function RoiPanel({ gameId }: Props) {
  const [period, setPeriod] = useState('30d');
  const [rep, setRep] = useState<RoiReport | null>(null);
  // ★ v4.48.0：读取失败要与「还没有账号」分开
  const [err, setErr] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [editing, setEditing] = useState<number | null>(null);
  const [draft, setDraft] = useState('');

  useEffect(() => {
    let alive = true;
    (async () => {
      setLoading(true);
      try {
        const r = await invoke<RoiReport>('roi_report', { gameId, period });
        if (alive) setRep(r);
      } catch (e) {
        // ★ v4.48.0：原来 `catch { setRep(null) }` —— roi_report 失败被显示成
        //   「该游戏下还没有账号」，用户会去建账号，而问题根本不在那里。
        if (alive) setErr(String(e));
      } finally {
        if (alive) setLoading(false);
      }
    })();
    return () => {
      alive = false;
    };
  }, [gameId, period]);

  const startEdit = (row: RoiRow) => {
    setEditing(row.account_id);
    setDraft(String(row.base_cents / 100));
  };
  const saveBase = async (row: RoiRow) => {
    const v = Math.max(0, Math.round(parseFloat(draft || '0') * 100));
    try {
      await invoke('set_roi_baseline', { accountId: row.account_id, baseCents: v });
    } catch {
      /* 忽略写入失败 */
    }
    setEditing(null);
    try {
      setRep(await invoke<RoiReport>('roi_report', { gameId, period }));
    } catch {
      /* 忽略刷新失败 */
    }
  };

  const net = rep ? rep.total_income - rep.total_cost : 0;
  const totalBase = rep ? rep.rows.reduce((s, r) => s + r.base_cents, 0) : 0;
  const overallRoi = totalBase > 0 ? (net / totalBase) * 100 : null;

  const beScale = Math.max(totalBase, net, 1);
  const beFill = Math.min(100, (net / beScale) * 100);
  const beLine = (totalBase / beScale) * 100;
  const beCrossed = net >= totalBase;

  return (
    <div className="ui-card">
      <SectionTitle sub="收益/成本口径同总览；ROI=收益÷初始投入，回本=收益÷初始投入">
        ROI / 盈亏平衡
      </SectionTitle>

      {/* ★ v4.2.0「T-CAL-02」：口径必须写在脸上。
          这些数字**不过滤**账号状态 —— 已闲置/告警/封禁的号，其投入是真实花掉的钱、
          历史收益是真实拿到手的钱。排除它们会让"把亏钱的号停掉"看起来像"回本变快了"。
          代价是单号均值会被不干活的号拖低，所以下面把被包含进来的那部分如实报出来。 */}
      <Note kind="info">
        <b>本页不过滤账号状态</b>：闲置 / 告警 / 封禁的账号，其投入与历史收益<b>都计入</b>上面的总额
        —— 那都是真实花掉和真实拿到的钱。排除它们会让「把亏钱的号停掉」看起来像「回本变快了」。
      </Note>

      <div className="roi-periods">
        {PERIODS.map((p) => (
          <button
            key={p.k}
            className={`roi-pbtn${period === p.k ? ' roi-on' : ''}`}
            onClick={() => setPeriod(p.k)}
          >
            {p.label}
          </button>
        ))}
        {rep && <span className="roi-days">覆盖 {rep.days} 天</span>}
      </div>

      {loading ? (
        <Note kind="info">加载中…</Note>
      ) : err ? (
        <LoadFailed what="ROI 分析" err={err} onRetry={() => { setErr(null); setLoading(true); }} />
      ) : !rep || rep.rows.length === 0 ? (
        <Empty
          title="该游戏下还没有账号，先在「账号健康」里加一个"
          // ★ v4.17.0（P1-4）：补上"这里为什么是空的 + 要怎么用"。
          //   原来只有一句"去加个账号"，用户不知道 ROI 到底靠什么算出来，
          //   也不知道加了账号之后还要做什么才会出数。
          desc="ROI = 累计净收益 ÷ 初始投入。「初始投入」在账号里登记（点卡 / 月卡 / 硬件折旧等），
                「累计净收益」来自账本里的产出与成本记录 —— 两边都有数之后这里才会算出回本周期。
                现在两边都还没有录入，所以是空的。"
        />
      ) : (
        <>
          <table className="roi-table">
            <thead>
              <tr>
                <th>账号</th>
                <th>收益</th>
                <th>时长(h)</th>
                <th>时薪</th>
                <th>初始投入</th>
                <th>ROI</th>
                <th>回本 / 盈亏平衡</th>
              </tr>
            </thead>
            <tbody>
              {rep.rows.map((r) => {
                const hourly = r.minutes > 0 ? Math.round(r.income_cents * 60 / r.minutes) : null;
                const roi = r.base_cents > 0 ? (r.income_cents / r.base_cents) * 100 : null;
                const payback = r.base_cents > 0 ? Math.round((r.income_cents / r.base_cents) * 100) : null;
                const off = r.status !== 'active';
                return (
                  <tr key={r.account_id} className={off ? 'roi-row-off' : undefined}>
                    <td className="roi-name">
                      {r.label}
                      {/* 非在用必须能一眼看出，否则"总额里含了谁"就只是句空话 */}
                      {off && (
                        <span className="bd bd-gray" title="该账号已非在用，但其投入与历史收益仍计入总额">
                          {accountStatusCn(r.status)}
                        </span>
                      )}
                    </td>
                    <td>{fmtY(r.income_cents)}</td>
                    <td>{fmtH(r.minutes)}</td>
                    <td>{hourly != null ? fmtY(hourly) : '—'}</td>
                    <td>
                      {editing === r.account_id ? (
                        <span className="roi-edit">
                          ¥
                          <input
                            className="roi-input"
                            value={draft}
                            onChange={(e) => setDraft(e.target.value)}
                            onKeyDown={(e) => e.key === 'Enter' && saveBase(r)}
                            autoFocus
                          />
                          <button className="roi-save" onClick={() => saveBase(r)}>
                            存
                          </button>
                        </span>
                      ) : (
                        <button className="roi-base-btn" onClick={() => startEdit(r)}>
                          {fmtY(r.base_cents)} ✎
                        </button>
                      )}
                    </td>
                    <td>{roi != null ? `${roi.toFixed(0)}%` : '—'}</td>
                    <td>
                      {payback != null ? (
                        <div className="roi-be-cell">
                          <BreakEvenBar income={r.income_cents} base={r.base_cents} />
                          <span className={r.income_cents >= r.base_cents ? 'roi-pos' : ''}>
                            {payback}%
                          </span>
                        </div>
                      ) : (
                        '—'
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>

          <div className="ls-sub">盈亏平衡线（整体）</div>
          {totalBase > 0 ? (
            <div className="roi-be-wrap">
              <div
                style={{
                  position: 'relative',
                  height: 22,
                  background: '#1e2230',
                  borderRadius: 6,
                  overflow: 'hidden',
                }}
              >
                <div
                  style={{
                    position: 'absolute',
                    left: 0,
                    top: 0,
                    bottom: 0,
                    width: `${beFill}%`,
                    background: beCrossed ? '#2e9e5b' : '#3b82f6',
                  }}
                />
                <div
                  style={{
                    position: 'absolute',
                    top: -3,
                    bottom: -3,
                    left: `calc(${beLine}% - 1px)`,
                    width: 2,
                    background: '#f5c542',
                  }}
                  title="盈亏平衡线（初始投入合计）"
                />
              </div>
              <div className="roi-be-legend">
                <span>
                  <i style={{ background: '#3b82f6' }} />净收益 {fmtY(net)}
                </span>
                <span>
                  <i style={{ background: '#f5c542' }} />盈亏平衡 {fmtY(totalBase)}
                </span>
                <span className={beCrossed ? 'roi-pos' : 'roi-neg'}>
                  {beCrossed ? `已回本 ${fmtY(net - totalBase)}` : `还差 ${fmtY(totalBase - net)} 回本`}
                </span>
              </div>
            </div>
          ) : (
            <Note kind="info">设置任意账号的「初始投入」后，此处显示整体盈亏平衡线。</Note>
          )}

          <div className="roi-summary">
            <span>
              总收益 <b>{fmtY(rep.total_income)}</b>
            </span>
            <span>
              总成本 <b>{fmtY(rep.total_cost)}</b>
            </span>
            <span>
              净收益 <b className={net >= 0 ? 'roi-pos' : 'roi-neg'}>{fmtY(net)}</b>
            </span>
            <span>
              初始投入合计 <b>{fmtY(totalBase)}</b>
            </span>
            <span>
              整体 ROI <b>{overallRoi != null ? `${overallRoi.toFixed(0)}%` : '—'}</b>
            </span>
            <span>
              账号 <b>{rep.active_accounts} 在用</b>
              {rep.non_active_accounts > 0 && <> / {rep.non_active_accounts} 非在用</>}
            </span>
          </div>

          {rep.non_active_accounts > 0 && (
            <Note kind="info">
              上面的总额里含 <b>{rep.non_active_accounts}</b> 个<b>非在用</b>账号：
              收益 <b>{fmtY(rep.non_active_income)}</b>、时长 <b>{fmtH(rep.non_active_minutes)}h</b>。
              这部分是真实花掉/拿到的钱，所以计入总额；但<b>不要</b>拿总额去除以在用账号数
              当「单号产出」—— 那样会被不干活的号拖低。
            </Note>
          )}
        </>
      )}

      <Note kind="info">
        「初始投入」为各账号游戏本体/点卡等一次性成本，点击数字可编辑（存于本地库）。ROI 与回本进度均基于此；
        黄线为盈亏平衡线，净收益越过即回本。
      </Note>
    </div>
  );
}
