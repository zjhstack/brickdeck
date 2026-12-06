// T-TASK-05 事件倒计时（公告驱动）
// ⚠️ 未公布时间的事件显示「待官方公布」，不显示倒计时，不按「每周X」假设推算。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, LoadFailed } from '../../design/ui';

interface Countdown {
  id: number;
  name: string;
  event_type: string;
  event_label: string;
  target_at: number | null;
  delta_ms: number | null;
  confidence: string;
  passed: boolean;
  claim_end_at: number | null;
  claim_delta_ms: number | null;
  client_version: string | null;
  source_url: string | null;
  source_type: string | null;
  pending_hint: string | null;
}

const TYPE_ICON: Record<string, string> = {
  maintenance: '⏸',
  season_start: '▶',
  season_end: '■',
  activity: '★',
  milestone: '◆',
  launch: '🚀',
  announcement: 'ℹ',
};

// ★ v4.66.0：事件来源等级（与 game_updates / guide_entries 同源，词汇见 core/guide.rs::SOURCE_TYPES）。
//   颜色与 GuideLibraryPanel::sourceColor / TagsCloudPanel::SRC_COLOR 完全一致，确保三处显示统一。
const SRC_TIER: Record<string, { label: string; color: string }> = {
  official: { label: '官方公告', color: '#4ADE80' },
  wiki: { label: '资料站/Wiki', color: '#22D3EE' },
  media: { label: '权威媒体', color: '#3B82F6' },
  community: { label: '社区经验', color: '#A78BFA' },
  ai_unverified: { label: 'AI 整理·未核实', color: '#FBBF24' },
};

const CONF: Record<string, { cls: string; text: string }> = {
  confirmed: { cls: 'bd-ok', text: '确定' },
  estimate: { cls: 'bd-warn', text: '估算' },
  unconfirmed: { cls: 'bd-gray', text: '未确认' },
};

function humanize(ms: number): string {
  const abs = Math.abs(ms);
  const d = Math.floor(abs / 86_400_000);
  const h = Math.floor((abs % 86_400_000) / 3_600_000);
  const m = Math.floor((abs % 3_600_000) / 60_000);
  const body = d > 0 ? `${d} 天 ${h} 小时` : h > 0 ? `${h} 小时 ${m} 分` : `${m} 分钟`;
  return ms >= 0 ? `还有 ${body}` : `已过 ${body}`;
}

export function EventCountdown({ gameId, onGo }: { gameId: number; onGo?: (tab: string) => void }) {
  const [items, setItems] = useState<Countdown[]>([]);
  const [alerts, setAlerts] = useState<string[]>([]);
  const [loading, setLoading] = useState(true);
  // ★ 已过期事件默认折叠：106 个角色天天用，屏幕上要留位置给未来的事
  const [showPassed, setShowPassed] = useState(false);
  const [raw, setRaw] = useState<any[]>([]);
  const [showRaw, setShowRaw] = useState(false);
  /**
   * ★ v4.60.2：读取失败要与「官方没公布事件」分开。
   *   以前 catch 只 console.error，于是 items 保持空数组，界面直接落到
   *   「暂无已公布事件 / 官方尚未发布可核实的…」——把**请求失败**伪装成了
   *   **确实没有**，用户会以为这款游戏官方真的没发过时间表。
   *   现在失败走独立错误态 + 重试入口。
   */
  const [err, setErr] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      // ★ 用 upcoming_countdowns 而非 list_events：
      //   前者在后端按时间排序并带 limit，后者只按 id 返回、已过期的混在前面。
      const [r, a, rawList] = await Promise.all([
        invoke<Countdown[]>('upcoming_countdowns', {
          // gameId <= 0 视为「全部游戏」
          gameId: gameId > 0 ? gameId : null,
          limit: 30,
          includePassed: showPassed,
        }),
        invoke<string[]>('clearance_alerts'),
        // ★ v4.2.0：这里原来是 `gameId > 0 ? gameId : 1` —— 没选游戏时
        //   硬编码查 1 号游戏，而下面标题写着「全部事件原始记录」。
        //   后端 `list_events` 已改为接受 null = 全部游戏，这里如实传。
        invoke<any[]>('list_events', { gameId: gameId > 0 ? gameId : null }).catch(() => []),
      ]);
      setItems(r);
      setRaw(rawList ?? []);
      setAlerts(a);
      setErr(null);
    } catch (e) {
      console.error(e);
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  }, [gameId, showPassed]);

  useEffect(() => { void load(); }, [load]);

  // ★ v4.73.4：倒计时改为本地实时计算（target_at - Date.now()），每 30s 走一次 tick。
  //   原来直接显示后端返回的 delta_ms（加载那一刻的快照），挂着不动就永远不变。
  //   显示精度只到分钟，30s 刷新足够且成本极低。
  const [, setTick] = useState(0);
  useEffect(() => {
    const t = window.setInterval(() => setTick((v) => v + 1), 30_000);
    return () => window.clearInterval(t);
  }, []);

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;

  // 失败必须给出独立错误态 + 重试入口，不能只留一行字让用户去重启软件
  if (err) return <LoadFailed what="事件倒计时" err={err} onRetry={() => void load()} />;

  const active = items.filter((i) => !i.passed);
  const passed = items.filter((i) => i.passed);
  const shown = showPassed ? items : active;

  // ★ 清仓提醒独立展示：赛季末是搬砖收益窗口期，漏了就少赚一轮
  const clearance = (
    alerts.length > 0 ? (
      <div className="ev-clearance">
        <div className="ev-cl-hd">◈ 赛季清仓提醒</div>
        {alerts.map((a, i) => (
          <div key={i} className="ev-cl-item">{a}</div>
        ))}
        <div className="ev-cl-note">
          清仓 = 赛季结束前处理掉无法带到下赛季的物资。错过即损失。
        </div>
      </div>
    ) : null
  );

  if (active.length === 0 && passed.length === 0) {
    return (
      <div className="tb-empty">
        <div className="tb-empty-icon">◈</div>
        <div className="tb-empty-title">暂无已公布事件</div>
        <div className="tb-empty-desc">
          该游戏官方尚未发布可核实的版本、赛季或维护时间表。
        </div>
        <div className="tb-empty-note">
          不做周期假设——官方没公布的，不会按「每周X」推算出来。
        </div>
        {/* ★ 候选6：I01 已覆盖「说没有」，这里补「引导」——
            事件只来自官方公告与攻略库，不在本软件内手工新建、也不会编造。
            给一个真实可点的入口（公告流），而不是一个永远写不进库的假「新建」按钮。 */}
        <div className="tb-empty-note">
          事件数据只读：新公告进「公告流」核实后会自动进入倒计时，这里不手工造活动。
        </div>
        {onGo && (
          <div className="tb-row" style={{ marginTop: 8 }}>
            <Btn kind="plain" onClick={() => onGo('ann')}>看公告流</Btn>
          </div>
        )}
      </div>
    );
  }

  return (
    <div className="ev">
      {clearance}

      {passed.length > 0 && (
        <div className="ev-toggle">
          <button className="hb-f" onClick={() => setShowPassed(!showPassed)}>
            {showPassed ? '隐藏' : '显示'}已过期（{passed.length}）
          </button>
        </div>
      )}

      {shown.map((e) => {
        const c = CONF[e.confidence] ?? CONF.unconfirmed;
        return (
          <div key={e.id} className={e.passed ? 'ev-card passed' : 'ev-card'}>
            <div className="ev-icon">{TYPE_ICON[e.event_type] ?? '★'}</div>
            <div className="ev-body">
              <div className="ev-name">
                {e.name}
                <span className={`bd ${c.cls}`}>{c.text}</span>
                <span className="bd bd-gray">{e.event_label}</span>
              </div>

              {e.target_at === null ? (
                <div className="ev-pending">
                  {e.pending_hint ?? '待官方公布'}
                </div>
              ) : (
                <div className="ev-time">
                  <span className={e.passed ? 'ev-delta passed' : 'ev-delta'}>
                    {humanize((e.target_at ?? 0) - Date.now())}
                  </span>
                  <span className="ev-abs">
                    {new Date(e.target_at).toLocaleString('zh-CN')}
                  </span>
                </div>
              )}

              {e.claim_end_at !== null && (
                <div className="ev-claim">
                  ⚠ 奖励领取截止：{new Date(e.claim_end_at).toLocaleString('zh-CN')}
                  （{humanize((e.claim_end_at ?? 0) - Date.now())}）
                  <span className="ev-claim-note">活动结束 ≠ 领取截止</span>
                </div>
              )}

              {e.client_version && (
                <div className="ev-ver">客户端版本 {e.client_version}</div>
              )}
            </div>
          </div>
        );
      })}

      {raw.length > 0 && (
        <div className="ev-raw">
          <button className="hb-f" onClick={() => setShowRaw(!showRaw)}>
            {showRaw ? '隐藏' : '显示'}全部事件原始记录（{raw.length}）
          </button>
          {showRaw && (
            <div className="af-list" style={{ marginTop: 8 }}>
              {raw.map((e: any) => (
                <div key={e.id ?? e.name} className="af-card">
                  <div className="af-hd">
                    <span className="af-sname">{e.name}</span>
                    <span className="bd bd-gray">{e.event_type}</span>
                    <span className="bd bd-gray">{e.confidence}</span>
                  </div>
                  <div className="af-note">
                    开始：{e.start_at ? new Date(e.start_at).toLocaleString('zh-CN') : '未公布'}
                    {' · '}结束：{e.end_at ? new Date(e.end_at).toLocaleString('zh-CN') : '未公布'}
                  </div>
                  {e.claim_end_at && (
                    <div className="af-note">
                      领取截止：{new Date(e.claim_end_at).toLocaleString('zh-CN')}
                    </div>
                  )}
                  {e.source_url && (
                    <div className="af-note" style={{ opacity: .6, wordBreak: 'break-all' }}>
                      {e.source_type && SRC_TIER[e.source_type] ? (
                        <span
                          style={{
                            color: SRC_TIER[e.source_type].color,
                            fontWeight: 600,
                            opacity: 1,
                            marginRight: 6,
                          }}
                        >
                          {SRC_TIER[e.source_type].label}
                        </span>
                      ) : null}
                      来源：{e.source_url}
                    </div>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
