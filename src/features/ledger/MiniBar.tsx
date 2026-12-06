// 常驻底栏 —— 一秒钟启停计时、一秒钟记一笔
//
// ★ 与 QuickAdd（Ctrl+Q 弹窗）的分工：
//   QuickAdd 是"打开→填→关闭"的临时浮层，适合一次补多个字段。
//   MiniBar 永远在视野里，只做两件高频动作：启停计时、写入今日收益。
//
// ★ 为什么要做成常驻条：
//   搬砖过程中最常做的动作就这两个，但它们原本散在「计时」页签里，
//   每次都得切页签 → 找按钮 → 再切回去。高频动作不该有这么长的路径。
//
// ★ v2.13 改写说明：原版全部用内联样式，与项目「用 ui.tsx + 设计令牌」
//   的约定冲突，也无法被紧凑模式/字号偏好影响。这里改成 .mb-* 类。
//
// ⚠️ 本组件在 BrickDeck 窗口内，不是系统级悬浮窗；
//    系统级浮窗由 core/overlay.rs 单独管理，两者不共用代码。
//
// ⚠️ 红线：不产生游戏输入、不读游戏进程（R1/R2）。

import { memo, useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { fmt, fmtDur, fmtLocalDate } from '../../design/tokens';
import { toast } from '../../design/toast';
import {
  type CurrentSession, calcHourly, fmtElapsed,
  getCurrentSession, startSession, stopSession,
} from '../../lib/session';
import { onHotkey, loadHotkeyCombos, onHotkeysChanged, windowShortcutKeys } from '../../design/hotkeys';
import { usePoll } from '../../design/usePoll';

/**
 * ★ v4.73.3：展开后的「记一笔」录入区，抽成独立 memo 组件。
 *
 * 为什么：MiniBar 计时中有一个 1 秒定时器（`setTick`）用来刷新秒表。
 * 旧写法把收益输入框和秒表放在同一个组件里，于是**每秒整个底栏重渲染一次**，
 * 包括那个正在输入的数字框 —— 用户原话是「点完签到输入数字时卡顿」，
 * 一边计时一边录收益正是最常见的组合场景。
 *
 * 拆出来后秒表的 1Hz 重渲染只碰到 `<span className="mb-clock">`，
 * 输入框所在子树 props 不变（accountId 是数字、current 只在会话变化时变、
 * onSaved 是 useCallback 稳住的通知函数），memo 直接跳过。
 */
const MbQuickWrite = memo(function MbQuickWrite({
  accountId,
  current,
  onSaved,
}: {
  accountId: number;
  current: CurrentSession | null;
  onSaved: () => void;
}) {
  const [revenue, setRevenue] = useState('');
  const [busy, setBusy] = useState(false);

  const elapsedMs = current ? Math.max(0, Date.now() - current.started_at) : 0;
  const cents = revenue.trim() ? Math.round(Number(revenue) * 100) : NaN;
  const preview = current && Number.isFinite(cents) ? calcHourly(cents, elapsedMs) : null;

  /**
   * 写入今日收益。
   * ★ 明确写「覆盖」：update_health 是整行 upsert，不是累加。
   *   说成"记一笔"会让人以为是在原来的基础上加，那是错的。
   */
  const save = async () => {
    const v = Number(revenue);
    if (!revenue.trim() || !Number.isFinite(v)) return;
    setBusy(true);
    try {
      await invoke('update_health', {
        req: {
          account_id: accountId,
          date: fmtLocalDate(),
          revenue_cents: Math.round(v * 100),
          active_minutes: null,
          tasks_done: null,
          tasks_total: null,
          quota_used: null,
          quota_limit: null,
        },
      });
      toast.ok(`已写入今日收益 ¥${v.toFixed(2)}`);
      setRevenue('');
      await onSaved();
    } catch (e) { toast.err(String(e)); }
    setBusy(false);
  };

  return (
    <div className="mb-row mb-row2">
      <input
        className="tb-in mb-in"
        type="number"
        step="0.01"
        inputMode="decimal"
        autoComplete="off"
        value={revenue}
        autoFocus
        placeholder="今日收益（元）"
        onChange={(e) => setRevenue(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Enter') void save(); }}
      />
      <button
        type="button"
        className="mb-save"
        onClick={() => void save()}
        disabled={busy || !revenue.trim()}
      >
        写入
      </button>
      {preview != null && (
        <span className="mb-prev">时薪 {fmt(preview / 100, ' 元/时')}</span>
      )}
      <span className="mb-note">
        写入当前账号的今日收益（覆盖，不是累加）· Enter 提交
      </span>
    </div>
  );
});

export function MiniBar({ accountId }: { accountId: number }) {
  const [current, setCurrent] = useState<CurrentSession | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [tick, setTick] = useState(0);
  /** 计时启停的进行中标记。与「记一笔」的 busy 分开：
   *  两者是独立动作，合成一个会让点启停时写入按钮也被禁用（反过来同理）。 */
  const [toggleBusy, setToggleBusy] = useState(false);
  const [todayCents, setTodayCents] = useState<number | null>(null);

  // ★ 卸载后不再 setState：refresh 是 await 的，切走页签时若还有在途请求，
  //   回来时会往已卸载的组件写状态。定时器由下面的 useEffect 清理，
  //   但**在途的那一次**必须自己拦掉（与 SessionPanel 的 alive 写法一致）。
  const alive = useRef(true);
  useEffect(() => () => { alive.current = false; }, []);

  const refresh = useCallback(async () => {
    try {
      const cur = await getCurrentSession();
      if (!alive.current) return;
      setCurrent(cur);
    } catch (e) {
      // ⚠️ 这里**故意不弹 toast**：refresh 是 30 秒一次的轮询（见下方 setInterval），
      //    后端短暂不可用时弹提示会变成每半分钟一次的骚扰。
      //    失败的表现是「计时条不更新」，而真正需要反馈的用户操作
      //    （开始/结束计时）都在 toggle 里单独用 toast 提示。
      if (alive.current) console.error(e);
    }
    try {
      const ov = await invoke<{ income_cents: number }>('overview_cmd', {
        today: fmtLocalDate(),
      });
      if (!alive.current) return;
      setTodayCents(ov?.income_cents ?? null);
    } catch { /* 总览失败不影响计时 */ }
  }, []);

  // 后台轮询：30s 刷新一次（中央调度器统一驱动，页面隐藏时自动暂停）
  usePoll('minibar-refresh', refresh, { intervalMs: 30000, immediate: true });

  // 计时中才走秒；空闲时不跑定时器，也不打 IPC
  useEffect(() => {
    if (!current) { setTick(0); return; }
    const t = window.setInterval(() => setTick((v) => v + 1), 1000);
    return () => window.clearInterval(t);
  }, [current]);

  const toggle = useCallback(async () => {
    if (toggleBusy) return;
    setToggleBusy(true);
    try {
      if (current) {
        await stopSession(current.session_id);
        toast.ok(`已结束 · ${fmtDur(current.elapsed_min)}`);
      } else {
        if (!accountId) { toast.warn('请先在顶栏选一个账号'); setToggleBusy(false); return; }
        await startSession(accountId, undefined, 'manual');
        toast.ok('计时开始');
      }
      await refresh();
    } catch (e) { toast.err(String(e)); }
    setToggleBusy(false);
  }, [toggleBusy, current, accountId, refresh]);

  /**
   * 两个来源的启停：
   *  ★ v4.2.0：**只剩这一个来源**。
   *    hotkeys 表里的 `session_start` / `session_stop` 由 App 统一注册
   *    （系统级全局热键，游戏在前台也响应；插件不可用时降级为窗口内 keydown），
   *    按下后抛事件到这里。
   *
   *    以前这里**另有一个写死 F1 的窗口内监听**，号称是"全局热键没生效时兜底"。
   *    它有三个问题：
   *      1. 兜底条件是「插件没注册成功」，而插件失败时 `hotkeys.ts` 自己已经
   *         装了**窗口内 keydown 兜底**去匹配表里的组合 —— 于是按下 F1 会
   *         **触发两遍**（各自 invoke 一次 startSession），可能建出两条时段。
   *      2. F1 是写死的。用户把 session_start 改成别的键之后，
   *         按新键不走这里、按 F1 反而能启动 —— 与「设置」页显示的不一致。
   *      3. 一个动作两处真源，必然漂移（本项目已因此翻过几次车）。
   *    现在启停键的唯一真源就是 hotkeys 表；下表只负责**显示**它。
   */
  useEffect(() => onHotkey((action) => {
    if (action === 'session_start' && !current) void toggle();
    if (action === 'session_stop' && current) void toggle();
  }), [current, toggle]);

  /**
   * 启停键在界面上的显示值。
   * ★ 读不到就**不显示键名**，绝不退回写死的 F1/F2 ——
   *   那样用户会照着一个可能早已改掉的键去按（`loadHotkeyCombos` 的注释同此意）。
   */
  const [combos, setCombos] = useState<Record<string, string> | null>(null);

  useEffect(() => {
    const reload = () => { void loadHotkeyCombos().then(setCombos); };
    reload();
    return onHotkeysChanged(reload);
  }, []);

  const startKey = combos?.['session_start'] ?? null;
  const stopKey = combos?.['session_stop'] ?? null;
  // 补记键来自 WINDOW_SHORTCUTS，同样不写死
  const quickKey = windowShortcutKeys('quicklog');

  /**
   * 写入今日收益的逻辑已随输入区一起搬到 MbQuickWrite（见其注释）。
   * 这里只保留「写完通知我刷新一次今日累计」。
   */
  const notifySaved = useCallback(() => {
    void refresh();
  }, [refresh]);

  void tick;
  const elapsedMs = current ? Math.max(0, Date.now() - current.started_at) : 0;

  return (
    <div className={`mb${current ? ' on' : ''}`}>
      <div className="mb-row">
        <button
          type="button"
          className="mb-go"
          onClick={() => void toggle()}
          disabled={toggleBusy}
          title={current
            ? (stopKey ? `结束当前场次（${stopKey}）` : '结束当前场次')
            : (startKey ? `开始计时（${startKey}）` : '开始计时')}
        >
          {current ? '■' : '▶'}
        </button>
        <span className="mb-clock">
          {current ? fmtElapsed(elapsedMs) : '00:00'}
        </span>
        {current && (
          <span className="mb-who">
            {current.account_label}
            {current.character_name ? ` · ${current.character_name}` : ''}
          </span>
        )}
        <span className="mb-today">
          今日 {todayCents == null ? '—' : fmt(todayCents / 100, ' 元')}
        </span>
        <button
          type="button"
          className="mb-exp"
          onClick={() => setExpanded((v) => !v)}
          title={expanded ? '收起' : '展开快速写入'}
        >
          {expanded ? '▲ 收起' : '▼ 记一笔'}
        </button>
        {/* ★ v4.2.0：键名按「设置 · 热键」里的实际配置显示，不再写死 F1/F2。
            读不到表时（combos 为 null 或该动作为空）**不显示键名** —— 宁可不提，
            也不显示一个可能已经被改掉的键让用户白按。 */}
        <span className="mb-keys">
          {startKey ? <><kbd>{startKey}</kbd> 开始 · </> : null}
          {stopKey ? <><kbd>{stopKey}</kbd> 结束 · </> : null}
          {quickKey ? <><kbd>{quickKey}</kbd> 补记</> : null}
          {combos && !startKey && !stopKey && (
            <> · 启停热键未启用，可在「设置 · 热键」里开</>
          )}
        </span>
      </div>

      {expanded && (
        <MbQuickWrite accountId={accountId} current={current} onSaved={notifySaved} />
      )}
    </div>
  );
}
