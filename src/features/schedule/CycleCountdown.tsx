// T-TASK-10 每日/每周/每月 周期重置倒计时
//
// ★ 与 EventCountdown（一次性事件）分工：
//   EventCountdown  赛季上线 / 停机维护 / 开服 —— 公告驱动，一次性
//   CycleCountdown  每日 06:00 / 每周X / 每月1日 —— 用户配置，循环
//
// ⚠️ 硬约束：未配置的周期显示「未设置」，不显示倒计时。
//    绝不默认成「每周一」——官方重置日并不固定。
//
// ★ v4.75.0：同周期可配**多条**规则（迁移 0045 去掉了 UNIQUE(game_id, cycle)）。
//   真实形态：DNF 周本周一/二/四/六都重置、有的游戏一天重置两次。
//   每条规则各自一张卡、各自一个倒计时；编辑/删除按 uuid 定位单条。
//   用户原话依据：「将任务事件重置时间改为可自由配置，支持用户自定义设置重置时间和规则」。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
// ★ v4.48.0：读不到周期倒计时时要如实说（原来只有 console.error，用户看不到）
import { LoadFailed } from '../../design/ui';

interface CycleCountdown {
  uuid: string;
  cycle: string;
  label: string;
  next_reset_at: number | null;
  delta_ms: number | null;
  confidence: string;
  humanize: string | null;
  pending_hint: string | null;
  rule_desc: string | null;
  note: string | null;
  source_url: string | null;
  // ★ v4.75.0：原始配置值，编辑器回填用（rule_desc 是展示串，反解析太脆）
  reset_time: string | null;
  reset_weekday: number | null;
  reset_day: number | null;
}

/**
 * ★ v4.0.0：把剩余时间在**本地**算出来。
 *
 * 原来页面里有个"每分钟刷新一次倒计时"的定时器，靠 setTick 触发重渲染 ——
 * 但它显示的 `it.humanize` 是**后端取数那一刻算好的一个字符串**，
 * 重渲染并不会让它变。也就是说那行"倒计时"实际是坏的：
 * 页面开着不动，数字会一直停在加载时的那一刻（用户很难发现，
 * 因为切走再切回来会触发重新加载，数字又"对"了 —— 典型的一次性错）。
 * 这里改成按 next_reset_at 现算，每分钟真的会动。
 */
function humanizeRemain(ms: number): string {
  if (!Number.isFinite(ms)) return '—';
  if (ms <= 0) return '已重置';
  const s = Math.floor(ms / 1000);
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d} 天 ${h} 小时`;
  if (h > 0) return `${h} 小时 ${m} 分`;
  return `${m} 分`;
}

const CYCLE_ICON: Record<string, string> = {
  daily: '☀',
  weekly: '◑',
  monthly: '◔',
};

const CYCLE_LABEL: Record<string, string> = {
  daily: '每日',
  weekly: '每周',
  monthly: '每月',
};

// 没有任何规则时卡片上显示的话（后端对 enabled=0 的行也会给 pending_hint，
// 这里是「整条周期一行都没有」的空态）
const EMPTY_HINT: Record<string, string> = {
  daily: '未设置每日重置时间',
  weekly: '未设置每周重置日（官方重置日不固定，不预设）',
  monthly: '未设置每月重置日',
};

const CONF: Record<string, { cls: string; text: string }> = {
  confirmed: { cls: 'bd-ok', text: '确定' },
  estimate: { cls: 'bd-warn', text: '估算' },
  unconfirmed: { cls: 'bd-gray', text: '未确认' },
};

const WEEKDAYS = ['周一', '周二', '周三', '周四', '周五', '周六', '周日'];

interface Props {
  gameId: number;
  gameName: string;
}

export function CycleCountdown({ gameId, gameName }: Props) {
  const [items, setItems] = useState<CycleCountdown[]>([]);
  // ★ v4.48.0：读取失败要与「确实没有周期倒计时」分开
  const [err, setErr] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  // ★ v4.75.0：editing 带 cycle + 可选 rule（rule 存在 = 编辑该条；不存在 = 新增）
  const [editing, setEditing] = useState<{ cycle: string; rule?: CycleCountdown } | null>(null);
  const [tick, setTick] = useState(0);

  const load = useCallback(async () => {
    try {
      const r = await invoke<CycleCountdown[]>('cycle_countdowns', { gameId });
      setItems(r);
    } catch (e) {
      // ★ v4.48.0：原来只有 `console.error(e)` —— 用户什么都看不到，
      //   页面显示"没有周期倒计时"，他会以为游戏没有周期重置这回事。
      setErr(String(e));
      setItems([]);
    } finally {
      setLoading(false);
    }
  }, [gameId]);

  useEffect(() => { load(); }, [load]);

  // 每分钟刷新一次倒计时
  // ★ v4.0.0 修：原来是 `}, [tick])` —— 依赖里放着自己 setTick 的那个值，
  //   等于每分钟把定时器拆掉再建一个新的。功能上"看起来能用"，
  //   但组件每次挂载/卸载都多一轮 effect 清理与重建，而且这个自我触发
  //   一旦被别处改成更短的间隔就会变成高频重渲染。
  //   改成空依赖：只在挂载时建一次，卸载时清掉。
  useEffect(() => {
    const t = setInterval(() => setTick((v) => v + 1), 60_000);
    return () => clearInterval(t);
  }, []);

  // ★ v4.75.0：删除单条规则（清除配置 → 回到「未设置」）。
  //   删完必须重算历史周期键（后端 delete_cycle_rule 内部做），
  //   否则「删了规则，昨天的打卡显示没打」。
  const removeRule = useCallback(async (cycle: string, r: CycleCountdown) => {
    const what = r.rule_desc ?? CYCLE_LABEL[cycle] ?? cycle;
    if (!window.confirm(
      `删除「${what}」这条重置规则？\n\n删除后该周期回到「未设置」（不产生倒计时），` +
      `历史打卡记录的周期键会按新规则重算。`,
    )) return;
    try {
      await invoke('delete_cycle_rule', { gameId, cycle, uuid: r.uuid });
      await load();
    } catch (e) {
      alert('删除失败：' + e);
    }
  }, [gameId, load]);

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;

  // ★ v4.48.0：失败不是「没有周期倒计时」—— 那会让用户以为游戏没这回事。
  if (err) {
    return (
      <div className="cy">
        <LoadFailed what="周期倒计时" err={err} onRetry={() => { setErr(null); setLoading(true); load(); }} />
      </div>
    );
  }

  return (
    <div className="cy">
      <div className="cy-note">
        周期重置时间需在设置中配置。官方未公布或历史上不固定的（如冒险岛 9/10 周三、
        9/15 周二、9/16 周三均停机），<b>不做默认假设</b>。
        <br />
        v4.75.0 起：同一个周期可以配<b>多条</b>重置规则（如周本周一/二/四/六都重置），
        每条各自倒计时。
      </div>

      {(['daily', 'weekly', 'monthly'] as const).map((cyc) => {
        const rules = items.filter((i) => i.cycle === cyc);
        const label = rules[0]?.label ?? CYCLE_LABEL[cyc];

        return (
          <div key={cyc} className="cy-group">
            <div className="cy-group-hd">
              <span className="cy-icon">{CYCLE_ICON[cyc]}</span>
              <span className="cy-glabel">{label}重置</span>
              {rules.length > 0 && <span className="cy-cnt">{rules.length} 条</span>}
              <button className="cy-add" onClick={() => setEditing({ cycle: cyc })}>
                ＋ 添加规则
              </button>
            </div>

            {rules.length === 0 ? (
              <div className="cy-card">
                <div className="cy-pending">
                  {EMPTY_HINT[cyc] ?? '未设置'}
                  <div className="cy-pending-sub">
                    未配置不产生倒计时——不用默认值推算。点右上角「＋ 添加规则」自己配。
                  </div>
                </div>
              </div>
            ) : (
              <div className="cy-grid">
                {rules.map((r) => {
                  const conf = CONF[r.confidence] ?? CONF.unconfirmed;
                  const configured = r.delta_ms !== null;
                  return (
                    <div key={r.uuid} className={configured ? 'cy-card on' : 'cy-card'}>
                      <div className="cy-hd">
                        <span className="cy-icon">{CYCLE_ICON[cyc]}</span>
                        <span className="cy-label">{r.rule_desc ?? label}</span>
                        {configured && <span className={`bd ${conf.cls}`}>{conf.text}</span>}
                        <span className="cy-ops">
                          <button
                            className="cd-op"
                            onClick={() => setEditing({ cycle: cyc, rule: r })}
                          >
                            编辑
                          </button>
                          <button
                            className="cd-op danger"
                            onClick={() => removeRule(cyc, r)}
                          >
                            删除
                          </button>
                        </span>
                      </div>

                      {configured ? (
                        <>
                          {/* ★ v4.0.0：本地现算，页面上真的会跳动（原来用的是后端一次性算好的字符串） */}
                          <div className="cy-delta">
                            {r.next_reset_at != null
                              ? humanizeRemain(r.next_reset_at - Date.now())
                              : (r.humanize ?? '—')}
                            {/* tick 只是重渲染触发器；用它参与 key 让 React 一定重画这一格 */}
                            <span hidden>{tick}</span>
                          </div>
                          <div className="cy-when">
                            {new Date(r.next_reset_at!).toLocaleString('zh-CN')}
                          </div>
                          {r.note && <div className="cy-meta"><b>备注</b>{r.note}</div>}
                          {r.source_url && (
                            <a
                              className="cy-src"
                              href={r.source_url}
                              target="_blank"
                              rel="noreferrer"
                            >
                              出处链接
                            </a>
                          )}
                        </>
                      ) : (
                        <div className="cy-pending">
                          {r.pending_hint ?? '配置不完整'}
                          <div className="cy-pending-sub">
                            编辑以补全，或删除回到「未设置」
                          </div>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        );
      })}

      {editing && (
        <RuleEditor
          gameId={gameId}
          gameName={gameName}
          cycle={editing.cycle}
          rule={editing.rule}
          onClose={() => setEditing(null)}
          onSaved={() => { setEditing(null); load(); }}
        />
      )}
    </div>
  );
}

function RuleEditor({
  gameId, gameName, cycle, rule, onClose, onSaved,
}: {
  gameId: number; gameName: string; cycle: string;
  rule?: CycleCountdown; onClose: () => void; onSaved: () => void;
}) {
  // ★ v4.75.0：编辑时按 uuid 回填原始配置值（新增则给默认值）
  const [time, setTime] = useState(rule?.reset_time ?? '06:00');
  const [weekday, setWeekday] = useState(rule?.reset_weekday ?? 1);
  const [day, setDay] = useState(rule?.reset_day ?? 1);
  const [confidence, setConfidence] = useState(rule?.confidence ?? 'unconfirmed');
  const [note, setNote] = useState(rule?.note ?? '');
  const [sourceUrl, setSourceUrl] = useState(rule?.source_url ?? '');
  const [saving, setSaving] = useState(false);
  const [deleting, setDeleting] = useState(false);

  const isEdit = !!rule;
  const label = rule?.label ?? CYCLE_LABEL[cycle] ?? cycle;

  const save = async () => {
    setSaving(true);
    try {
      await invoke('save_cycle_rule', {
        rule: {
          game_id: gameId,
          cycle,
          // Some = 编辑这一条；None = 新增（后端靠它决定 UPDATE 还是 INSERT）
          uuid: rule?.uuid ?? null,
          reset_time: time,
          reset_weekday: cycle === 'weekly' ? weekday : null,
          reset_day: cycle === 'monthly' ? day : null,
          confidence,
          note: note.trim() || null,
          source_url: sourceUrl.trim() || null,
        },
      });
      onSaved();
    } catch (e) {
      console.error(e);
      alert('保存失败：' + e);
    } finally {
      setSaving(false);
    }
  };

  const del = async () => {
    if (!rule) return;
    if (!window.confirm(`删除「${rule.rule_desc ?? label}」这条重置规则？删除后回到「未设置」。`)) return;
    setDeleting(true);
    try {
      await invoke('delete_cycle_rule', { gameId, cycle, uuid: rule.uuid });
      onSaved();
    } catch (e) {
      console.error(e);
      alert('删除失败：' + e);
    } finally {
      setDeleting(false);
    }
  };

  return (
    <div className="cd-mask" onClick={onClose}>
      <div className="cd" onClick={(e) => e.stopPropagation()}>
        <div className="cd-title">
          {gameName} · {isEdit ? '编辑' : '添加'}{label}重置规则
        </div>
        <div className="cd-sub">
          按你游戏内的实际情况填写。填错不影响安全，只影响倒计时准确性。
          {cycle === 'weekly' && ' 官方重置日不固定时，请到游戏内确认后再填。'}
        </div>

        <div className="cd-list">
          <div className="cd-row cf-custom">
            <div className="cd-item"><span className="cd-iname">重置时间</span></div>
            <input
              className="cd-input"
              type="time"
              value={time}
              onChange={(e) => setTime(e.target.value)}
            />
            <div className="cd-badge">24 小时制，北京时间</div>
          </div>

          {cycle === 'weekly' && (
            <div className="cd-row cf-custom">
              <div className="cd-item"><span className="cd-iname">重置星期</span></div>
              <select
                className="cd-input"
                value={weekday}
                onChange={(e) => setWeekday(Number(e.target.value))}
              >
                {WEEKDAYS.map((w, i) => (
                  <option key={w} value={i + 1}>{w}</option>
                ))}
              </select>
              <div className="cd-badge">一周可以配多天 —— 保存后点「＋ 添加规则」继续加</div>
            </div>
          )}

          {cycle === 'monthly' && (
            <div className="cd-row cf-custom">
              <div className="cd-item"><span className="cd-iname">重置日期</span></div>
              <select
                className="cd-input"
                value={day}
                onChange={(e) => setDay(Number(e.target.value))}
              >
                {Array.from({ length: 28 }, (_, i) => i + 1).map((d) => (
                  <option key={d} value={d}>{d} 日</option>
                ))}
              </select>
              <div className="cd-badge">仅限 1–28 日（避免跨月缺失）</div>
            </div>
          )}

          <div className="cd-row cf-custom">
            <div className="cd-item"><span className="cd-iname">置信度</span></div>
            <select
              className="cd-input"
              value={confidence}
              onChange={(e) => setConfidence(e.target.value)}
            >
              <option value="unconfirmed">未确认（自己估的）</option>
              <option value="estimate">估算（有旁证）</option>
              <option value="confirmed">确定（官方公告/实测）</option>
            </select>
            <div className="cd-badge">有官方出处的选「确定」，并填下面两栏</div>
          </div>

          <div className="cd-row cf-custom">
            <div className="cd-item"><span className="cd-iname">备注</span></div>
            <input
              className="cd-input"
              type="text"
              value={note}
              maxLength={120}
              placeholder="如：官方公告 9/9 7:30 维护"
              onChange={(e) => setNote(e.target.value)}
            />
            <div className="cd-badge">可留空</div>
          </div>

          <div className="cd-row cf-custom">
            <div className="cd-item"><span className="cd-iname">出处链接</span></div>
            <input
              className="cd-input"
              type="url"
              value={sourceUrl}
              maxLength={300}
              placeholder="https://…"
              onChange={(e) => setSourceUrl(e.target.value)}
            />
            <div className="cd-badge">官方公告页优先；没有就留空，不编</div>
          </div>
        </div>

        <div className="cd-actions">
          {isEdit && (
            <button className="cd-btn danger" onClick={del} disabled={deleting || saving}>
              {deleting ? '删除中…' : '删除'}
            </button>
          )}
          <button className="cd-btn" onClick={onClose}>取消</button>
          <button className="cd-btn primary" onClick={save} disabled={saving || deleting}>
            {saving ? '保存中…' : '保存'}
          </button>
        </div>
      </div>
    </div>
  );
}
