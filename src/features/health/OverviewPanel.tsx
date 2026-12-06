// 今日总览 —— 打开软件第一眼就该知道的事
//
// 设计原则：
//   1. 最重要的数在最上面（今天净赚多少、时薪多少）
//   2. 算不出来的显示"还没记"，绝不显示 0 假装是零
//   3. 需要你行动的（提醒、待核实、即将到期）排在下面但醒目

import { useCallback, useEffect, useState } from 'react';
import { loadPrefs, savePrefs } from '../../design/prefs';
import { invoke } from '@tauri-apps/api/core';
import { Bar } from '../../design/ui';
import { QuickStartDialog } from '../task/QuickStartDialog';
import { LiveSection } from '../dashboard/LiveSection';
import { C, fmtDur } from '../../design/tokens';

interface Alert {
  skill_id: string;
  name: string;
  severity: string;
  metric: string;
  actual: number | null;
  threshold: number;
  advice: string;
}

interface Overview {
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
  running: { account: string; started_at: number; elapsed_min: number } | null;
  alerts: Alert[];
  stale_count: number;
  events_soon: number;
  pending_outliers: number;
}

/**
 * ★ v4.42.0 上手进度。
 *
 * 每一步的 `done` 都是后端**查真数据算出来**的（不是写死的），
 * `count` 一并带回来 —— 用户看得到"0 条"，才知道这一步到底做没做。
 * `all_done` 为真时前端**收起整张卡**（引导卡赖着不走就是噪音）。
 */
interface OnbStep {
  key: string; title: string; why: string;
  done: boolean; count: number; unit: string;
  go_tab: string; go_label: string;
}
interface Onboarding {
  steps: OnbStep[];
  done_count: number;
  total_count: number;
  all_done: boolean;
}

const SEV: Record<string, { cls: string; text: string }> = {
  critical: { cls: 'bd-red', text: '严重' },
  warn: { cls: 'bd-warn', text: '注意' },
  info: { cls: 'bd-gray', text: '提示' },
};

function todayStr(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

/**
 * 首页 —— 今日总览（唯一入口）
 *
 * ★ v4.61.0 合并：原「驾驶舱」页签与本页面**同调 `overview_cmd` 且核算口径一致**
 *   （原 DashboardPanel 内注释原文「口径与「今日总览」完全一致」），两个页签职责重叠。
 *   现将驾驶舱的**独占内容**收进本页下方「进行中作战区」：
 *     ① 进行中会话  ② 下一项待办  ③ 智能建议  ④ 核算口径明细
 *   原重复部分（今日净收益大数字、健康进度）不重复渲染，保留本页既有实现。
 */
export function OverviewPanel({
  gameId,
  accountId,
  onGo,
}: {
  gameId: number;
  accountId: number;
  onGo: (tab: string) => void;
}) {
  const [ov, setOv] = useState<Overview | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  // 首页卡片自定义：空数组 = 全部显示
  const [homeCards, setHomeCards] = useState<string[]>(loadPrefs().homeCards);
  const [showCfg, setShowCfg] = useState(false);

  // ★ v4.42.0：上手进度。真库实测 —— 用户建了 25 账号 39 角色，
  //   但 task_completions=0 / exchange_rates=0，日志里一次打卡都没有。
  //   ⇒ 首页不能只会说"你什么都没记"，得告诉他**下一步点哪**。
  const [ob, setOb] = useState<Onboarding | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setOv(await invoke<Overview>('overview_cmd', { today: todayStr() }));
    } catch (e) { setErr(String(e)); }
    finally { setLoading(false); }
  }, []);

  // 引导卡单独加载：它崩了不能连累首页主数据（后端已做 0 值降级，这里再兜一层）
  useEffect(() => {
    void (async () => {
      try {
        setOb(await invoke<Onboarding>('onboarding_status'));
      } catch {
        setOb(null);
      }
    })();
  }, []);

  // ★ v4.51.0：快速开始对话框的开关。
  //   引导卡上原来只有「跳转链接」—— 点过去落在的还是同一片空白页。
  //   这一版把「选任务 → 填产出 → 落库」收进一次对话，让 task_completions
  //   从 0 变成 1（这是 29 张空表里最要紧的那一张的根因）。
  const [quickOpen, setQuickOpen] = useState(false);
  // 引导卡上的当前周期：跟打卡页一致，默认每日
  const [obCycle, setObCycle] = useState('daily');
  const refreshOb = useCallback(async () => {
    try {
      setOb(await invoke<Onboarding>('onboarding_status'));
    } catch {
      setOb(null);
    }
  }, []);

  useEffect(() => { load(); }, [load]);

  if (loading) return <div className="tb-loading" role="status">加载中…</div>;
  if (err) return <div className="tb-err">出错了：{err}</div>;
  if (!ov) return null;

  const hasData = ov.minutes > 0 || ov.income_cents > 0 || ov.tasks_done > 0;

  const CARDS = [
      { k: 'hero', n: '今日净收益' },
      { k: 'cmp', n: '收支构成' },
      { k: 'progress', n: '任务进度' },
      { k: 'todo', n: '待处理事项' },
      { k: 'quick', n: '快捷入口' },
      { k: 'running', n: '运行中提示' },
    ];
    const on = (k: string) => homeCards.length === 0 || homeCards.includes(k);
    const toggleCard = (k: string) => {
      const base = homeCards.length === 0 ? CARDS.map((c) => c.k) : homeCards;
      const next = base.includes(k) ? base.filter((x) => x !== k) : [...base, k];
      setHomeCards(next);
      savePrefs({ homeCards: next });
    };

    return (
    <div className="ov">
      <div className="ov-cfg">
        <button className="cd-op" onClick={() => setShowCfg((v) => !v)}>
          {showCfg ? '收起' : '自定义首页'}
        </button>
        {showCfg && (
          <div className="ov-cfg-box">
            {CARDS.map((c) => (
              <button
                key={c.k}
                className={on(c.k) ? 'ov-cfg-i on' : 'ov-cfg-i'}
                onClick={() => toggleCard(c.k)}
              >
                {on(c.k) ? '✓ ' : '○ '}{c.n}
              </button>
            ))}
            <button
              className="ov-cfg-i reset"
              onClick={() => { setHomeCards([]); savePrefs({ homeCards: [] }); }}
            >
              恢复全部
            </button>
          </div>
        )}
      </div>
      {/* ── ★ v4.42.0 上手引导：没数据时告诉用户下一步点哪，而不是只会说"你什么都没记" ── */}
      {ob && !ob.all_done && (
        <div className="ov-onb">
          <div className="ov-onb-h">
            <b>先把软件用起来</b>
            <span className="ov-onb-p">
              {ob.done_count} / {ob.total_count} 步已完成
            </span>
          </div>
          <Bar value={ob.done_count} max={ob.total_count} color={C.green} />
          {ob.steps.map((s) => (
            <div key={s.key} className={s.done ? 'ov-onb-i done' : 'ov-onb-i'}>
              <span className="ov-onb-d">{s.done ? '✓' : '○'}</span>
              <div className="ov-onb-t">
                <b>{s.title}</b>
                <span className="ov-onb-c">
                  {s.count} {s.unit}
                </span>
                {!s.done && <span className="ov-onb-w">{s.why}</span>}
              </div>
              {!s.done && (
                <button className="af-btn sm" onClick={() => onGo(s.go_tab)}>
                  {s.go_label}
                </button>
              )}
            </div>
          ))}

          {/* ── ★ v4.51.0：不再只给跳转链接 —— 把「记第一笔」就地做完 ──
              上面每一步的按钮都是"去那个页面看看"，点过去面对的还是同一片空白。
              这一段是唯一能把 task_completions 从 0 变成 1 的入口：
              选一条今天能打的任务 → 填你实际打到的数 → 落库。 */}
          <div style={{ marginTop: 10, paddingTop: 10, borderTop: '1px solid rgba(255,255,255,.09)' }}>
            <div style={{ fontSize: 12, marginBottom: 6 }}>
              <b>没记过？先记一笔</b>
              <span style={{ color: 'rgba(255,255,255,.45)', marginLeft: 6 }}>
                软件不会替你编数据，产出数量得你填
              </span>
            </div>
            <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
              <select
                value={obCycle}
                onChange={(e) => setObCycle(e.target.value)}
                style={{
                  padding: '5px 8px',
                  background: 'rgba(255,255,255,.055)',
                  border: '1px solid rgba(255,255,255,.09)',
                  borderRadius: 6,
                  color: '#E6EDF7',
                  fontSize: 12,
                }}
              >
                <option value="daily">每日周期</option>
                <option value="weekly">每周周期</option>
              </select>
              <button
                className="af-btn primary"
                onClick={() => setQuickOpen(true)}
                style={{ marginLeft: 0 }}
              >
                记第一笔
              </button>
            </div>
          </div>
        </div>
      )}

      {quickOpen && (
        <QuickStartDialog
          cycle={obCycle}
          onClose={() => setQuickOpen(false)}
          onRecorded={() => {
            void refreshOb();
            void load();
          }}
        />
      )}

      {/* ── 顶部：进行中 ── */}
      {/* ★ v4.61.0：这张卡此前不受「自定义首页」控制 —— CARDS 里列了 `running`，
          但渲染处没用 on() 包裹，勾掉它毫无反应（界面在说谎）。现补上开关。 */}
      {on('running') && ov.running && (
        <div className="ov-running">
          <span className="ov-dot" />
          <b>{ov.running.account}</b> 进行中 · 已 {ov.running.elapsed_min} 分钟
          <button className="af-btn sm" onClick={() => onGo('health')}>去结束</button>
        </div>
      )}

      {/* ── 主数字 ── */}
      {on('hero') && (
      <div className="ov-hero">
        <div className="ov-hero-main">
          <div className="ov-big">
            {hasData ? `¥${(ov.net_cents / 100).toFixed(2)}` : '—'}
          </div>
          <div className="ov-big-l">今日净收益</div>
          {!hasData && (
            <div className="ov-big-note">
              今天还没有记录。去任务看板完成一次任务就会开始累计。
            </div>
          )}
        </div>
        <div className="ov-hero-side">
          <div className="ov-stat">
            <span className="ov-sv">
              {ov.hourly_cents !== null ? `¥${(ov.hourly_cents / 100).toFixed(1)}` : '还没记时长'}
            </span>
            <span className="ov-sl">真实时薪（扣成本）</span>
          </div>
          <div className="ov-stat">
            <span className="ov-sv">{ov.minutes > 0 ? fmtDur(ov.minutes) : '—'}</span>
            <span className="ov-sl">今日投入</span>
          </div>
          {/* ★ v4.61.0：`progress` 此前同样不受控（嵌在 hero 里，只能随 hero 一起显隐）。
              现独立出来，让它自己的勾选真正生效。 */}
          {on('progress') && (
          <div className="ov-stat">
            <span className="ov-sv">
              {ov.tasks_total > 0 ? `${ov.tasks_done} / ${ov.tasks_total}` : '—'}
            </span>
            {ov.tasks_total > 0 && (
              <span className="ov-sbar">
                <Bar
                  value={ov.tasks_done}
                  max={ov.tasks_total}
                  color={ov.tasks_done >= ov.tasks_total ? C.green : undefined}
                />
              </span>
            )}
            <span className="ov-sl">任务进度</span>
          </div>
          )}
        </div>
      </div>
      )}

      {/* ── 收支明细 ── */}
      <div className="ov-row">
        <button className="ov-card" onClick={() => onGo('cost')}>
          <span className="ov-cv">¥{(ov.income_cents / 100).toFixed(2)}</span>
          <span className="ov-cl">今日收入</span>
        </button>
        <button className="ov-card" onClick={() => onGo('cost')}>
          <span className="ov-cv">¥{(ov.cost_cents / 100).toFixed(2)}</span>
          <span className="ov-cl">今日成本（已摊）</span>
        </button>
        <button className="ov-card" onClick={() => onGo('chars')}>
          <span className="ov-cv">{ov.characters_total}</span>
          <span className="ov-cl">角色（{ov.accounts_total} 账号）</span>
        </button>
        <button className="ov-card" onClick={() => onGo('health')}>
          <span className="ov-cv">{ov.accounts_active}</span>
          <span className="ov-cl">今日有活动账号</span>
        </button>
      </div>

      {/* ── 收支对比 ── */}
      {on('cmp') && ov.income_cents > 0 && (
        <div className="ov-cmp">
          <div className="ov-cmp-h">收支构成</div>
          <div className="ov-cmp-bars">
            <div className="ov-cmp-row">
              <span className="ov-cmp-l">收入</span>
              <div className="ov-cmp-t">
                <Bar value={ov.income_cents} max={Math.max(ov.income_cents, ov.cost_cents)} color={C.green} h={8} />
              </div>
              <span className="ov-cmp-v">¥{(ov.income_cents / 100).toFixed(2)}</span>
            </div>
            {ov.cost_cents > 0 && (
              <div className="ov-cmp-row">
                <span className="ov-cmp-l">成本</span>
                <div className="ov-cmp-t">
                  <Bar value={ov.cost_cents} max={Math.max(ov.income_cents, ov.cost_cents)} color={C.orange} h={8} />
                </div>
                <span className="ov-cmp-v">¥{(ov.cost_cents / 100).toFixed(2)}</span>
              </div>
            )}
            <div className="ov-cmp-row net">
              <span className="ov-cmp-l">净额</span>
              <div className="ov-cmp-t" />
              <span className="ov-cmp-v" style={{ color: ov.net_cents >= 0 ? C.green : C.red }}>
                ¥{(ov.net_cents / 100).toFixed(2)}
              </span>
            </div>
          </div>
          {ov.income_cents > 0 && (
            <div className="ov-cmp-note">
              成本占收入 {((ov.cost_cents / ov.income_cents) * 100).toFixed(0)}%
              {ov.cost_cents > ov.income_cents && ' · ⚠ 成本已超过收入'}
            </div>
          )}
        </div>
      )}

      {/* ── 需要注意 ── */}
      {on('todo') && (
      <div className="ov-sec">
        <div className="ov-sec-t">需要注意</div>
        {ov.alerts.length === 0 && ov.stale_count === 0 &&
         ov.events_soon === 0 && ov.pending_outliers === 0 ? (
          <div className="ov-clean">
            <span className="ov-ok">✓</span> 没有待处理事项
          </div>
        ) : (
          <div className="ov-todo">
            {ov.alerts.map((a) => {
              const s = SEV[a.severity] ?? SEV.info;
              return (
                <button key={a.skill_id} className={`ov-todo-i ${a.severity}`}
                  onClick={() => onGo('skills')}>
                  <span className={`bd ${s.cls}`}>{s.text}</span>
                  <span className="ov-todo-n">{a.name}</span>
                  <span className="ov-todo-d">{a.advice}</span>
                </button>
              );
            })}
            {ov.stale_count > 0 && (
              <button className="ov-todo-i warn" onClick={() => onGo('stale')}>
                <span className="bd bd-warn">注意</span>
                <span className="ov-todo-n">{ov.stale_count} 条数据待核实</span>
                <span className="ov-todo-d">游戏更新或太久没核对，会让预计收益偏离实际</span>
              </button>
            )}
            {ov.events_soon > 0 && (
              <button className="ov-todo-i info" onClick={() => onGo('event')}>
                <span className="bd bd-gray">提示</span>
                <span className="ov-todo-n">{ov.events_soon} 个活动 7 天内到期</span>
                <span className="ov-todo-d">注意领取截止时间，有的活动结束了还能领</span>
              </button>
            )}
            {ov.pending_outliers > 0 && (
              <button className="ov-todo-i info" onClick={() => onGo('outlier')}>
                <span className="bd bd-gray">提示</span>
                <span className="ov-todo-n">{ov.pending_outliers} 条异常值待判定</span>
                <span className="ov-todo-d">判成"真爆了"或"手误"，守住院均值</span>
              </button>
            )}
          </div>
        )}
      </div>
      )}

      {/* ── 快捷入口 ── */}
      {/* ★ v4.61.0：`quick` 此前也不受控，同样补上。 */}
      {on('quick') && (
      <div className="ov-sec">
        <div className="ov-sec-t">常用操作</div>
      <div className="ov-quick">
          <button className="ov-q" onClick={() => onGo('task')}>记一笔</button>
          <button className="ov-q" onClick={() => onGo('schedule')}>看今日排班</button>
          <button className="ov-q" onClick={() => onGo('rate')}>汇率到手</button>
          <button className="ov-q" onClick={() => onGo('cost')}>成本时薪</button>
          <button className="ov-q" onClick={() => onGo('trend')}>趋势报表</button>
          <button className="ov-q" onClick={() => onGo('guide')}>攻略导航</button>
          <button className="ov-q" onClick={() => onGo('backup')}>备份数据</button>
          <button className="ov-q" onClick={() => onGo('devlog')}>开发日志</button>
        </div>
      </div>
      )}

      {/* ── 进行中作战区（原「驾驶舱」页签并入此处）── */}
      <LiveSection gameId={gameId} accountId={accountId} running={ov.running} onGo={onGo} />

      <div className="ov-foot">
        数值随版本与服务器波动，请以游戏内实际为准
      </div>
    </div>
  );
}
