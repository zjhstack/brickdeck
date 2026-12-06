// ★ v4.122.0：日收益对账中心 —— 回答「为什么我打了卡，日收益还是 0」
//
// 真库探针（2026-10-29）：task_completions 545 条打卡，account_health_daily 314 行，
// 但最近 7 天 revenue_cents 全是 0，exchange_rates 0 条。
// 「0 元」至少有三种完全不同的真相，混在一起显示就是撒谎：
//   · 快照缺这一天（打卡的钱压根没进汇总）  → 可修
//   · 快照是旧值（补过汇率后没人再算一遍）  → 可修
//   · 缺汇率（折不出钱，重算也变不出钱）    → 不可修，去金价页补汇率
//   · 打卡没带产出 / 产出没单价              → 不可修，去补产出/单价
//
// 前端纪律（与后端口径一一对应，不许自作聪明）：
//   · 没打卡的日子后端**根本不扫** —— 那是真实的 0，不是缺口，别当成"漏了什么"；
//   · `fixable=false` 的行**禁用重算按钮**并原样展示后端给的原因（不给假希望）；
//   · 重算只走后端唯一真源，前端不自己算钱、不自己改数字；
//   · 读取失败 ≠ 空态：就地报错 + 重试，绝不落进「没有缺口」的分支。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, Skeleton } from '../../design/ui';
import { C } from '../../design/tokens';

type Gap = {
  account_id: number;
  account_label: string;
  game_id: number;
  game_name: string;
  date: string;
  checkins: number;
  output_lines: number;
  /** 快照里现在的值；null = 没有这一天的行 */
  current_cents: number | null;
  /** 当天打卡能折出的钱（缺汇率时为 0） */
  checkin_cents: number;
  kind: string;
  kind_label: string;
  fixable: boolean;
  reason: string;
  missing_currencies: string[];
};

type KindCount = { kind: string; label: string; count: number };

type Audit = {
  from: string;
  to: string;
  days: number;
  scanned: number;
  gaps: Gap[];
  counts: KindCount[];
  fixable_count: number;
};

type FixResultItem = {
  account_id: number;
  date: string;
  before: number | null;
  after: number;
  changed: boolean;
  error: string | null;
};

type FixReport = {
  ok: number;
  failed: number;
  changed: number;
  items: FixResultItem[];
};

const yuan = (cents: number) => `¥${(cents / 100).toFixed(2)}`;

/** 缺口类型配色：能修的用暖色（要动手），不能修的用冷色（要补数据） */
function kindColor(kind: string, fixable: boolean): string {
  if (!fixable) return C.dim2;
  switch (kind) {
    case 'missing_row':
      return C.red;
    case 'stale':
      return C.orange;
    default:
      return C.cyan;
  }
}

function money(v: number | null): string {
  return v === null ? '—' : yuan(v);
}

export function ReconcileAudit({ gameId }: { gameId: number }) {
  const [days, setDays] = useState<number>(7);
  const [data, setData] = useState<Audit | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<FixReport | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    try {
      const r = await invoke<Audit>('reconcile_audit', {
        gameId: gameId === 0 ? null : gameId,
        days,
      });
      setData(r ?? null);
    } catch (e) {
      // ★ 读取失败 ≠ 没有缺口：就地记错，不落进空态分支
      setErr(String(e));
      setData(null);
    } finally {
      setLoading(false);
    }
  }, [gameId, days]);

  useEffect(() => {
    void load();
  }, [load]);

  const runFix = async (items: { account_id: number; date: string }[]) => {
    if (items.length === 0) return;
    setBusy(true);
    setErr(null);
    try {
      const r = await invoke<FixReport>('reconcile_fix', { items });
      setReport(r ?? null);
      // ★ 修完必须回扫：只看后端返回的报告等于让后端自己证明自己
      await load();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  };

  const fixable = data?.gaps.filter((g) => g.fixable) ?? [];

  return (
    <Card>
      <div className="tr-h">
        <span>日收益对账</span>
        <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
          {[7, 30].map((d) => (
            <Btn key={d} onClick={() => setDays(d)} kind={days === d ? 'primary' : undefined}>
              近 {d} 天
            </Btn>
          ))}
          <Btn
            onClick={() => void runFix(fixable.map((g) => ({ account_id: g.account_id, date: g.date })))}
            disabled={busy || fixable.length === 0}
            kind="primary"
          >
            {busy ? '重算中…' : `重算全部可修的（${fixable.length}）`}
          </Btn>
        </div>
      </div>

      {err ? (
        <Empty icon="!" title="读取对账结果失败" desc={`${err}。这不是「没有缺口」，是读取出错 —— 可重试。`} />
      ) : loading && !data ? (
        <Skeleton rows={3} />
      ) : !data || data.scanned === 0 ? (
        <Empty
          icon="◠"
          title="这段时间没有打卡记录"
          desc="对账只扫「有打卡」的日子 —— 没打卡就没有收益，那是真实事实，不算缺口。"
        />
      ) : data.gaps.length === 0 ? (
        <Empty
          icon="✓"
          title="没有发现对账缺口"
          desc={`近 ${data.days} 天里有打卡的 ${data.scanned} 个「账号·日」都对得上 —— 打卡折出的钱已经在日收益里了。`}
        />
      ) : (
        <>
          <div className="tr-delta">
            <span className="tr-delta-n">
              扫了 <b>{data.scanned}</b> 个「账号·日」（{data.from} ~ {data.to}），发现{' '}
              <b>{data.gaps.length}</b> 个对账缺口，其中 <b>{data.fixable_count}</b> 个能靠重算解决。
            </span>
            <span className="tr-delta-n">
              {data.counts.map((c) => (
                <span key={c.kind} style={{ marginRight: 12, color: kindColor(c.kind, true) }}>
                  {c.label} {c.count}
                </span>
              ))}
            </span>
            <span className="tr-delta-n">
              ★「缺汇率 / 没产出 / 没单价」这三类<b>重算也变不出钱</b> —— 得先补汇率或单价，
              所以不给重算按钮，不拿假动作糊弄。
            </span>
          </div>

          <div className="tr-tbl-wrap">
            <table className="tr-tbl">
              <thead>
                <tr>
                  <th>日期</th>
                  <th>账号</th>
                  <th className="r">打卡</th>
                  <th className="r">当前快照</th>
                  <th className="r">打卡折算</th>
                  <th>原因</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {data.gaps.map((g) => (
                  <tr key={`${g.account_id}-${g.date}`}>
                    <td className="b">{g.date}</td>
                    <td>
                      {g.account_label}
                      {g.game_name ? <span className="dim"> · {g.game_name}</span> : null}
                    </td>
                    <td className="r">{g.checkins} 次</td>
                    <td className="r">{money(g.current_cents)}</td>
                    <td className="r">{money(g.checkin_cents)}</td>
                    <td style={{ whiteSpace: 'normal', color: kindColor(g.kind, g.fixable) }}>
                      {g.reason}
                    </td>
                    <td>
                      {g.fixable ? (
                        <Btn
                          onClick={() => void runFix([{ account_id: g.account_id, date: g.date }])}
                          disabled={busy}
                        >
                          重算
                        </Btn>
                      ) : (
                        <span className="dim" title={g.reason}>
                          不可重算
                        </span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          {report ? (
            <div className="tr-delta">
              <span className="tr-delta-n">
                上次重算：<b>{report.ok}</b> 条成功、<b>{report.changed}</b> 条金额真的变了
                {report.failed > 0 ? <> 、<b style={{ color: C.red }}>{report.failed}</b> 条失败</> : null}。
              </span>
              {report.items
                .filter((it) => it.changed || it.error)
                .slice(0, 8)
                .map((it) => (
                  <span key={`${it.account_id}-${it.date}`} className="tr-delta-n">
                    {it.date}：{money(it.before)} → <b>{money(it.after)}</b>
                    {it.error ? <span style={{ color: C.red }}> · 失败：{it.error}</span> : null}
                  </span>
                ))}
              <span className="tr-delta-n">
                ★ 金额一律以<b>回读库里真值</b>为准，不用预期值冒充结果。
              </span>
            </div>
          ) : null}
        </>
      )}
    </Card>
  );
}
