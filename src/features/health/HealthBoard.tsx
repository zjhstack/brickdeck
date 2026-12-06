// T-HEALTH-01 账号健康度看板
//
// 回答三个问题：
//   1. 哪个号今天没动？
//   2. 哪个号收益异常？
//   3. 哪个号接近额度红线？

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useLatestAsync } from '../../design/useLatestAsync';
import { fmtLocalDate } from '../../design/tokens';

interface Alert {
  level: string; label: string; css: string; title: string; detail: string;
}

interface AccountHealth {
  account_id: number; account_label: string;
  game_code: string; game_name: string;
  today_minutes: number; today_done: number; today_total: number;
  today_revenue_cents: number; avg7_cents: number; deviation: number;
  quota_used: number | null; quota_limit: number | null; quota_rate: number | null;
  alerts: Alert[]; status: string;
}

const yuan = (c: number) => (c / 100).toFixed(2);

const STATUS: Record<string, { cls: string; text: string }> = {
  ok: { cls: 'bd-ok', text: '正常' },
  info: { cls: 'bd-gray', text: '提示' },
  warn: { cls: 'bd-warn', text: '注意' },
  high: { cls: 'bd-warn', text: '警告' },
  critical: { cls: 'bd-red', text: '严重' },
};

/**
 * ★ v4.44.0：后端返回了**我认不出的状态**时的兜底。
 *
 * 刻意用**灰色「未知」而不是绿色「正常」**：
 * 兜底成 `ok` 意味着"后端拼写变了 / 新增了等级"这类改动会被**静默**翻译成
 * 「一切正常」—— 而那正是 §8.9 说的假绿。兜底必须是最保守的一档。
 */
const UNKNOWN_STATUS = { cls: 'bd-gray', text: '未知状态' };

export function HealthBoard() {
  const [items, setItems] = useState<AccountHealth[]>([]);
  const [loading, setLoading] = useState(true);
  const [filter, setFilter] = useState<'all' | 'alert'>('all');
  // ★ 手动录入：自动统计依赖「完成任务」记录，但用户可能先在游戏里做完
  //   才来补记，或者想直接填写今天的 summary。给一个入口。
  const [editing, setEditing] = useState<number | null>(null);
  const [fMin, setFMin] = useState('');
  const [fDone, setFDone] = useState('');
  const [fRev, setFRev] = useState('');
  // ★ v4.1.0：额度两栏。此前**全仓没有任何界面能写入这两列** ——
  //   `saveSnapshot` 硬传 `quota_used: null, quota_limit: null`，
  //   于是 `account_health_daily` 的这两列永远是 NULL，
  //   `core/health.rs` 的「③ 额度红线」分支**永不成立** → 告警永远不会出现。
  //   与 v4.0.0 修的「quota_status 后端全通、前端零接线」完全同类：已实现，但不生效，且不报错。
  //
  //   单位：后端存的是**金币整数**（分档表 `2_000_000_000` = 20 亿），
  //   展示侧一直在做 `/ 1e8`，所以这里让用户填「亿」，提交时 × 1e8。
  const [fQU, setFQU] = useState('');
  const [fQL, setFQL] = useState('');
  // 名望（选填）：填了就自动按 DNF 官方分档表算出上限，用户不用自己去查
  const [fFame, setFFame] = useState('');
  const [fMsg, setFMsg] = useState<string | null>(null);

  // ★ 必须用【本地日期】，不能用 toISOString()（那是 UTC）。
  //   UTC 日期会让北京时间 00:00–08:00 的记录算进【昨天】，
  //   与后端 completion::cycle_key 的北京时间口径对不上。
  const today = fmtLocalDate(new Date());

  const run = useLatestAsync();

  const load = useCallback(async () => {
    setLoading(true);
    const res = await run(() => invoke<AccountHealth[]>('scan_health', { today }), setItems);
    if (res === 'stale') return; // 已被更新的请求接管
    if (res === 'error') setItems([]);
    setLoading(false);
  }, [today, run]);

  useEffect(() => { load(); }, [load]);

  /** 「亿」→ 金币整数。空字符串算「不填」（= null，表示不改动已记录的值），不是 0。 */
  const yiToRaw = (s: string): number | null => {
    const t = s.trim();
    if (t === '') return null;
    const n = Number(t);
    return Number.isFinite(n) ? Math.round(n * 1e8) : null;
  };

  const saveSnapshot = async (a: AccountHealth) => {
    setFMsg(null);
    try {
      const quotaUsed = yiToRaw(fQU);
      let quotaLimit = yiToRaw(fQL);

      // 上限没填、但填了名望 → 用官方分档表自动算（复用「额度测算」页同一条命令，口径一致）
      if (quotaLimit === null && fFame.trim() !== '') {
        const fame = Number(fFame);
        if (!Number.isFinite(fame)) {
          setFMsg('保存失败：名望必须填数字');
          return;
        }
        const st = await invoke<{ monthly_quota: number }>('dnf_quota_status', {
          highestFame: Math.round(fame),
          used: quotaUsed ?? 0,
        });
        quotaLimit = st.monthly_quota;
      }

      await invoke('update_health', {
        req: {
          account_id: a.account_id,
          date: today,
          active_minutes: fMin ? Number(fMin) : null,
          tasks_done: fDone ? Number(fDone) : null,
          tasks_total: null,
          revenue_cents: fRev ? Math.round(Number(fRev) * 100) : null,
          // ★ 只在这一栏有输入时才传数字；传 null 的语义是
          //   「**不要改**这一列」（后端 SQL 是 COALESCE(excluded.x, 表.x)），
          //   不是「清零」。别把这里改成 `?? 0`。
          quota_used: quotaUsed,
          quota_limit: quotaLimit,
        },
      });
      setEditing(null);
      setFMin(''); setFDone(''); setFRev('');
      setFQU(''); setFQL(''); setFFame('');
      setFMsg(
        quotaUsed === null && quotaLimit === null
          ? '已保存今日快照'
          : '已保存今日快照（含额度）',
      );
      load();
    } catch (e) { setFMsg(`保存失败：${e}`); }
  };

  const shown = filter === 'all' ? items : items.filter((i) => i.alerts.length > 0);
  const alertCount = items.filter((i) => i.alerts.length > 0).length;
  const critical = items.filter((i) => i.status === 'critical').length;

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;

  return (
    <div className="hb">
      <div className="hb-bar">
        <div className="hb-sum">
          共 <b>{items.length}</b> 个账号
          {alertCount > 0 && <span className="hb-a">{alertCount} 个有告警</span>}
          {critical > 0 && <span className="hb-c">{critical} 个严重</span>}
        </div>
        <div className="hb-filters">
          <button className={filter === 'all' ? 'hb-f on' : 'hb-f'} onClick={() => setFilter('all')}>全部</button>
          <button className={filter === 'alert' ? 'hb-f on' : 'hb-f'} onClick={() => setFilter('alert')}>仅告警</button>
        </div>
      </div>

      {fMsg && (
        <div className={fMsg.includes('失败') ? 'tb-err' : 'imp-done'}>{fMsg}</div>
      )}

      {shown.length === 0 ? (
        <div className="tb-empty">
          <div className="tb-empty-icon">{filter === 'alert' ? '✓' : '○'}</div>
          <div className="tb-empty-title">
            {filter === 'alert' ? '没有告警' : '暂无账号'}
          </div>
          <div className="tb-empty-desc">
            {/* ★ v4.44.0：「所有账号今日状态正常」在**一个账号都没有**时是空真陈述。
                旧版不区分：账号为空也走这一支，显示绿色 ✓ +「所有账号今日状态正常」——
                读起来像"检查过了、没问题"，实际是**根本没有账号可检查**（§8.12 第三种形态）。
                现在按 shown 的真实长度分开说。 */}
            {filter === 'alert'
              ? (items.length === 0
                  ? '还没有录入账号，无从检查状态。先去「角色名录」把账号加进来。'
                  : `已检查 ${items.length} 个账号，均未发现告警。`)
              : '还没有账号，去「角色名录」新增账号与角色。'}
          </div>
        </div>
      ) : (
        <div className="hb-grid">
          {shown.map((a) => {
            /* ★ v4.44.0：未知 status 不许兜底成 `ok`（绿色「正常」）。
               `STATUS[a.status] ?? STATUS.ok` 的问题是**静默**：
               后端哪天改了拼写、或新增了一个等级，这里会悄悄显示成"一切正常"。
               兜底必须是**最保守**的那一档，并显式告诉用户"这个状态我认不出来"。 */
            const st = STATUS[a.status] ?? UNKNOWN_STATUS;
            return (
              <div key={a.account_id} className={`hb-card ${a.status}`}>
                <div className="hb-hd">
                  <span className="hb-g">{a.game_name}</span>
                  <span className="hb-n">{a.account_label}</span>
                  <span className={`bd ${st.cls}`}>{st.text}</span>
                </div>

                <div className="hb-metrics">
                  <div className="hb-m">
                    <span className="hb-mv">{a.today_minutes}</span>
                    <span className="hb-ml">今日分钟</span>
                  </div>
                  <div className="hb-m">
                    <span className="hb-mv">{a.today_done}/{a.today_total}</span>
                    <span className="hb-ml">任务</span>
                  </div>
                  <div className="hb-m">
                    <span className="hb-mv">{yuan(a.today_revenue_cents)}</span>
                    <span className="hb-ml">今日收益</span>
                  </div>
                  <div className="hb-m">
                    <span className="hb-mv">{yuan(a.avg7_cents)}</span>
                    <span className="hb-ml">7日均</span>
                  </div>
                </div>

                {a.quota_rate !== null && (
                  <div className="hb-quota">
                    <div className="hb-qbar">
                      <div
                        className="hb-qfill"
                        style={{
                          width: `${Math.min(100, a.quota_rate * 100).toFixed(0)}%`,
                        }}
                      />
                    </div>
                    <div className="hb-qt">
                      额度 {(a.quota_rate * 100).toFixed(0)}%
                      {a.quota_used !== null && a.quota_limit !== null && (
                        <span>
                          （{(a.quota_used / 1e8).toFixed(1)}亿 / {(a.quota_limit / 1e8).toFixed(1)}亿）
                        </span>
                      )}
                    </div>
                  </div>
                )}

                {editing === a.account_id ? (
                  <div className="hb-ops" style={{ flexWrap: 'wrap', gap: 6 }}>
                    <input className="tb-in" style={{ width: 80 }} placeholder="分钟" value={fMin} onChange={(e) => setFMin(e.target.value)} />
                    <input className="tb-in" style={{ width: 80 }} placeholder="任务数" value={fDone} onChange={(e) => setFDone(e.target.value)} />
                    <input className="tb-in" style={{ width: 100 }} placeholder="收益(元)" value={fRev} onChange={(e) => setFRev(e.target.value)} />
                    {a.game_code === 'dnf' && (
                      <>
                        <input className="tb-in" style={{ width: 110 }} placeholder="额度已用(亿)" value={fQU} onChange={(e) => setFQU(e.target.value)} />
                        <input className="tb-in" style={{ width: 110 }} placeholder="额度上限(亿)" value={fQL} onChange={(e) => setFQL(e.target.value)} />
                        <input className="tb-in" style={{ width: 130 }} placeholder="名望·自动算上限" value={fFame} onChange={(e) => setFFame(e.target.value)} />
                      </>
                    )}
                    <button className="hb-mini" onClick={() => void saveSnapshot(a)}>保存</button>
                    <button className="hb-mini" onClick={() => { setEditing(null); setFQU(''); setFQL(''); setFFame(''); }}>取消</button>
                  </div>
                ) : (
                  <div className="hb-ops">
                    <button
                      className="hb-mini"
                      onClick={() => {
                        setEditing(a.account_id);
                        setFMin(''); setFDone(''); setFRev('');
                        // 把已记录的值带出来，避免用户"再填一次"却把值填成别的数
                        setFQU(a.quota_used === null ? '' : String(a.quota_used / 1e8));
                        setFQL(a.quota_limit === null ? '' : String(a.quota_limit / 1e8));
                        setFFame('');
                      }}
                    >
                      记今日
                    </button>
                  </div>
                )}

                {a.alerts.map((al, i) => (
                  <div key={i} className="hb-alert">
                    <span className={`bd ${al.css}`}>{al.label}</span>
                    <span className="hb-at">{al.title}</span>
                    <div className="hb-ad">{al.detail}</div>
                  </div>
                ))}
              </div>
            );
          })}
        </div>
      )}

      <div className="cp-note">
        全部指标基于本地已记录的时长、任务与收益数据，<b>不做任何游戏探测</b>。
        额度使用率仅作提醒，不提供规避方案。
        <br />
        额度的单位是<b>亿</b>（后端按 DNF 官方名望分档表存金币整数）。
        <b>留空表示「不改动已记录的值」</b>，不是清零；只填名望时会按官方分档表自动算出上限。
      </div>
    </div>
  );
}
