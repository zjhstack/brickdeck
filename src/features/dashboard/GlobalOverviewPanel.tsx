// 全局总览 —— 跨游戏横向对照（v4.29.0）
//
// ★ 为什么需要它：
//   全站是「单游戏视角」——顶部选一款游戏，所有面板都绑 game_id。
//   13 款游戏下，用户没有一个「跨游戏横向对比 / 今天该主攻哪款」的视图。
//   本面板把每款游戏的账号数、今日完成、近 7 天收益、汇率状态并列出来。
//
// ★ 诚实纪律：
//   - 没有数据就是 0 / "—"，绝不为了好看填假数字；
//   - 收益来源与「今日总览」同一口径（account_health_daily），不在前端另算；
//   - 汇率只显示"已登记 / 未登记 / 多久没更新"，不做任何行情推断。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, SectionTitle, Stat, Empty, Btn, Bar } from '../../design/ui';
import { C } from '../../design/tokens';

interface GameOverview {
  game_id: number;
  code: string;
  name_cn: string;
  risk_level: string;
  base_currency: string;
  accounts: number;
  tasks_total: number;
  done_today: number;
  revenue_cents_7d: number;
  active_minutes_7d: number;
  last_revenue_date: string | null;
  has_rate: boolean;
  rate_age_days: number | null;
  quota_used: number | null;
  quota_limit: number | null;
  has_activity: boolean;
}

interface GlobalOverview {
  today: string;
  from_date: string;
  games: GameOverview[];
  total_revenue_cents_7d: number;
  games_with_activity: number;
  games_idle: number;
}

const RISK: Record<string, { cls: string; text: string }> = {
  low: { cls: 'bd-gray', text: '宽松' },
  medium: { cls: 'bd-cyan', text: '中等' },
  high: { cls: 'bd-amber', text: '严格' },
  critical: { cls: 'bd-red', text: '极严' },
};

function todayStr(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

function yuan(cents: number): string {
  return `¥${(cents / 100).toFixed(2)}`;
}

export function GlobalOverviewPanel({
  onGo,
  onPickGame,
}: {
  onGo: (tab: string) => void;
  onPickGame: (gameId: number, tab?: string) => void;
}) {
  const [data, setData] = useState<GlobalOverview | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [onlyActive, setOnlyActive] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    try {
      setData(await invoke<GlobalOverview>('global_overview_cmd', { today: todayStr() }));
    } catch (e) {
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;
  if (err) {
    return (
      <div className="tb-err">
        出错了：{err}
        <div style={{ marginTop: 10 }}>
          <Btn onClick={load}>重试</Btn>
        </div>
      </div>
    );
  }
  if (!data) return null;

  const games = onlyActive ? data.games.filter((g) => g.has_activity) : data.games;
  const rateOk = data.games.filter((g) => g.has_rate).length;
  const doneTotal = data.games.reduce((s, g) => s + g.done_today, 0);
  const taskTotal = data.games.reduce((s, g) => s + g.tasks_total, 0);
  const maxRev = Math.max(1, ...data.games.map((g) => g.revenue_cents_7d));

  return (
    <div className="go-wrap">
      <SectionTitle
        sub={`${data.games.length} 款游戏横向对照 · 统计窗口 ${data.from_date} ~ ${data.today}`}
        right={
          <span style={{ display: 'flex', gap: 8 }}>
            <Btn kind={onlyActive ? 'primary' : 'plain'} onClick={() => setOnlyActive((v) => !v)}>
              {onlyActive ? '显示全部' : '只看有活动'}
            </Btn>
            <Btn onClick={load}>刷新</Btn>
          </span>
        }
      >
        全局总览
      </SectionTitle>

      <div className="go-stats">
        <Stat
          label="近 7 天总收益"
          value={data.total_revenue_cents_7d > 0 ? yuan(data.total_revenue_cents_7d) : '—'}
          sub={`${data.games_with_activity} 款有活动 · ${data.games_idle} 款未动`}
          color={data.total_revenue_cents_7d > 0 ? C.green : undefined}
          big
        />
        <Stat label="今日已完成日常" value={doneTotal > 0 ? String(doneTotal) : '—'} sub={`在册任务 ${taskTotal} 项`} />
        <Stat
          label="汇率已登记"
          value={`${rateOk} / ${data.games.length}`}
          sub={rateOk === 0 ? '未登记汇率 → 收益折不成钱' : '基准通货已进汇率台账'}
          color={rateOk === 0 ? C.orange : undefined}
        />
        <Stat
          label="未动过的游戏"
          value={String(data.games_idle)}
          sub={data.games_idle > 0 ? '近 7 天无收益/时长' : '全部有记录'}
        />
      </div>

      {games.length === 0 ? (
        <Empty
          icon="◌"
          title={onlyActive ? '近 7 天没有任何游戏有活动' : '还没有游戏数据'}
          desc={onlyActive ? '点右上角「显示全部」看完整 13 款。' : '先到「打卡」记一笔，或到「汇率到手」录入汇率。'}
          action={<Btn kind="primary" onClick={() => onGo('check')}>去打卡</Btn>}
        />
      ) : (
        <div className="go-grid">
          {games.map((g) => {
            const risk = RISK[g.risk_level] ?? RISK.medium;
            const quotaPct =
              g.quota_limit && g.quota_limit > 0
                ? Math.min(100, Math.round(((g.quota_used ?? 0) / g.quota_limit) * 100))
                : null;
            return (
              <Card key={g.game_id} pad={14} style={{ opacity: g.has_activity ? 1 : 0.72 }}>
                <div className="go-card-hd">
                  <div className="go-card-name">
                    {g.name_cn}
                    <span className={`bd ${risk.cls}`}>{risk.text}</span>
                  </div>
                  {/* ★ v4.61.0：原目标 'dashboard' 驾驶舱已并入 'overview' 今日总览。
                      这里必须同步改 —— 跳一个已不存在的页签不会报错，
                      main 区只是**什么都不渲染**（空白），属最难查的一类缺陷。 */}
                  <Btn kind="ghost" onClick={() => onPickGame(g.game_id, 'overview')}>
                    进入 →
                  </Btn>
                </div>

                <div className="go-card-metrics">
                  <div className="go-m">
                    <span className="go-m-l">账号</span>
                    <span className="go-m-v">{g.accounts}</span>
                  </div>
                  <div className="go-m">
                    <span className="go-m-l">今日完成</span>
                    <span className="go-m-v">
                      {g.done_today}
                      <span className="go-m-d">/{g.tasks_total}</span>
                    </span>
                  </div>
                  <div className="go-m">
                    <span className="go-m-l">近 7 天收益</span>
                    <span
                      className="go-m-v"
                      style={{ color: g.revenue_cents_7d > 0 ? C.green : C.dim }}
                    >
                      {g.revenue_cents_7d > 0 ? yuan(g.revenue_cents_7d) : '—'}
                    </span>
                  </div>
                </div>

                <div className="go-bars">
                  <Bar value={g.done_today} max={Math.max(1, g.tasks_total)} color={C.cyan} h={6} />
                  {g.revenue_cents_7d > 0 && (
                    <Bar value={g.revenue_cents_7d} max={maxRev} color={C.green} h={6} />
                  )}
                </div>

                <div className="go-card-ft">
                  <span className={g.has_rate ? 'go-ok' : 'go-warn'}>
                    {g.has_rate
                      ? g.rate_age_days != null
                        ? `汇率已登记 · ${g.rate_age_days} 天前`
                        : '汇率已登记'
                      : '未登记汇率'}
                  </span>
                  {quotaPct != null && (
                    <span className={quotaPct >= 90 ? 'go-warn' : 'go-dim'}>额度 {quotaPct}%</span>
                  )}
                  <span className="go-dim">
                    {g.last_revenue_date ? `最近收益 ${g.last_revenue_date}` : '无收益记录'}
                  </span>
                </div>
              </Card>
            );
          })}
        </div>
      )}

      <div className="go-note">
        <b>口径</b>：收益全部来自打卡记录折算（与「今日总览」同源，不在本页另算）；汇率只显示登记情况，
        不预测行情；某款游戏显示 "—" 表示<u>没有数据</u>，不是 0 收益——这正是"界面不说谎"。
        点「进入」会切换到该游戏的「驾驶舱」。
      </div>
    </div>
  );
}
