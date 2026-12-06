// v3 / T-C05 系统级提醒中心（纯前端，只提醒不操作）
//
// ══════════════════════════════════════════════════════════════════
// ★ v4.3.1 事故：**进这个页签必崩，整窗空白且不可交互**
//
// 用户报的现象：启动后点「系统提醒」→ 界面完全点不动、内容几乎不可见；
// 关掉重启后**还是进同一个异常界面**。
//
// 根因（两层，缺一不可）：
//   ① 这里把 `overview_cmd` 的 `events_soon` 声明成了**数组** `EvSoon[]`，
//      并对它调 `.map()`；而后端一直返回**计数**（i64）。
//      于是 `events.map is not a function` —— 抛在 useEffect 里，谁也拦不住。
//      仓库当时**没有 ErrorBoundary** → React 卸载整棵树 → 内容没了、按钮全失效。
//      ★ 前端自己写一个 interface 当"契约"是最危险的写法：它只是**声称**，
//        后端不同意也不会有任何提示。三个消费方（ReportPanel / OverviewPanel /
//        MiniBar）都按数字用，只有这里按数组用 —— 说明这是孤立的人为笔误。
//   ② `brickdeck.prefs.v1` 里存着 `tab:"sysreminder"`，启动时**原样恢复**，
//      于是每次重启都自动回到这个必崩的页签 —— 这就是"重启还是同一个异常界面"。
//      修复见 `App.tsx` 的启动防呆 + `design/ErrorBoundary.tsx`。
//
// v4.3.1 本版同时删掉了 WebView 的 `Notification.requestPermission()` /
// `new Notification()`：Tauri 的桌面 WebView 并不支持宿主级通知，向用户索要
// 「通知权限」会弹出系统权限框、且拿不到可靠结果；提醒只保留**声音**与**应用内悬浮条**
// 两个真实生效的通道，界面上不再摆一个点了没用的开关。
//
// ══════════════════════════════════════════════════════════════════
// ★ v4.36.0（M-E2）：**系统通知通道加回来了**，而且这次是真能弹的
//
//   老版本那次删掉的前提是"前端弹不出系统通知"——这个判断本身没错，
//   但它把"系统通知"整条路堵死了。真正的解法不是放弃，是换发件人：
//   通知应该由**后端进程**发，而不是由 WebView 发。
//
//   现在的链路：Rust → PowerShell → Windows Toast（WinRT ToastNotificationManager）
//   → 系统通知中心。跟页面渲染完全无关，**窗口最小化、被游戏盖满都收得到**。
//
//   另外加了提示音通道（SoundPlayer 播 Windows 自带 notify.wav，离线零依赖）。
//
//   ⚠️ 开关状态现在**存在后端 SQLite 的 settings 表**，界面只调用不另存一份：
//      真弹通知的是后端进程，前端那份 localStorage 后端根本读不到，
//      两边各留一份就会出现"界面显示开、其实从来没弹过"（界面在说谎）。
// ══════════════════════════════════════════════════════════════════

import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Btn, Note, SectionTitle, Tag } from '../../design/ui';

/**
 * ★ 与后端 `ipc::ui::overview_json` 一一对应。
 * `events_soon` 是"7 天内到期的事件**条数**"（数字），不是列表 ——
 * 这条契约由 Rust 侧 `总览的每个字段都是标量或明确的容器_events_soon必须是数字` 钉住。
 */
interface OverviewOut {
  events_soon?: number;
}

/**
 * ★ v4.36.0：与后端 `core::notifier::NotifySettings` 一一对应。
 *   ⚠️ 不要在这里自己"声明"一个字段就算契约 —— 后端不返回会被 UI 过滤掉，
 *   这里按**真实存在的键**取值（见上面 `typeof s.enabled === 'boolean'` 的写法）。
 */
interface NotifySettings {
  enabled?: boolean;
  sound?: boolean;
}

/**
 * ★ v4.36.0（M-E2）三个通道，来源分两类，别混：
 *   - `system`（系统通知）／`sound`（提示音）：**后端真源**，走
 *     `notifier_get` / `notifier_set`，存 SQLite 的 settings 表。
 *     原因见文件头：真正弹通知的是后端进程，前端存的那份它读不到。
 *   - `banner`（应用内悬浮条）：只在前端用，存 localStorage。
 */
interface Chans {
  system: boolean;
  sound: boolean;
  banner: boolean;
}
const LS_KEY = 'brickdeck.reminder.channels';

const todayStr = () => {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
};

/**
 * 把后端回包收敛成"非负整数"。
 *
 * ★ 这不是多余的防御：这次事故就是"类型和实际不符"造成的。
 *   一个页面的崩溃代价是**整窗空白**，所以宁可在边界上多写一行，
 *   也不能让 `undefined`/`null`/`[]` 这种值悄悄流进渲染逻辑。
 */
function asCount(v: unknown): number {
  const n = typeof v === 'number' ? v : Number(v);
  return Number.isFinite(n) && n > 0 ? Math.floor(n) : 0;
}

export function SystemReminderPanel() {
  const [chans, setChans] = useState<Chans>({ system: true, sound: true, banner: true });
  /** 7 天内到期的事件条数。null = 取不到（**不等于** 0 条） */
  const [soon, setSoon] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);

  /** v4.36.0：后端符号还没拿回来时的中间态 */
  const [cfgLoading, setCfgLoading] = useState(true);
  /** v4.36.0：写开关失败时要让用户知道，别让开关"看起来点了、其实没存住" */
  const [cfgErr, setCfgErr] = useState<string | null>(null);
  /** v4.36.0：通道自检回执（中文、多行） */
  const [pingOut, setPingOut] = useState<string | null>(null);
  const [pinging, setPinging] = useState(false);

  /** 已经为哪个条数响过铃 —— 避免来回切页签时反复响 */
  const rangFor = useRef<number | null>(null);

  // ① 前端通道（应用内悬浮条）：localStorage，跨会话保留。
  //    ★ 旧版本存的对象里有 `notify` 字段，这里**只取认识的键**，
  //      不整个 JSON.parse 覆盖 state —— 否则废弃字段会跟着复活。
  useEffect(() => {
    try {
      const raw = localStorage.getItem(LS_KEY);
      if (!raw) return;
      const o = JSON.parse(raw) as Partial<Record<string, unknown>>;
      setChans((prev) => ({
        system: typeof o.system === 'boolean' ? o.system : prev.system,
        sound: typeof o.sound === 'boolean' ? o.sound : prev.sound,
        banner: typeof o.banner === 'boolean' ? o.banner : prev.banner,
      }));
    } catch {
      /* 忽略损坏数据：坏掉的偏好不该挡住页面 */
    }
  }, []);

  // ② 后端通道（系统通知 / 提示音）：读后端 settings 表，界面只如实显示。
  useEffect(() => {
    let alive = true;
    void invoke<NotifySettings>('notifier_get')
      .then((s) => {
        if (!alive || !s) return;
        setChans((prev) => ({
          system: typeof s.enabled === 'boolean' ? s.enabled : prev.system,
          sound: typeof s.sound === 'boolean' ? s.sound : prev.sound,
          banner: prev.banner,
        }));
      })
      .catch((e) => {
        if (alive) setCfgErr(String(e));
      })
      .finally(() => {
        if (alive) setCfgLoading(false);
      });
    return () => {
      alive = false;
    };
  }, []);

  const toggle = (k: keyof Chans) => {
    const n = { ...chans, [k]: !chans[k] };
    setChans(n);
    // 前端通道直接落地，不等后端
    if (k === 'banner') {
      try {
        localStorage.setItem(LS_KEY, JSON.stringify(n));
      } catch {
        /* 忽略写入失败 */
      }
      return;
    }
    // ★ 后端通道：存成功前界面**先动**（乐观更新），但失败要立刻翻回来并报错，
    //   绝不能"点了没反应"—— 那正是本项目反复踩的"界面在说谎"。
    setCfgErr(null);
    void invoke<NotifySettings>('notifier_set', { enabled: n.system, sound: n.sound })
      .then(() => {
        /* 存住了 */
      })
      .catch((e) => {
        setChans((prev) => ({ ...prev, [k]: !n[k] }));
        setCfgErr(`保存失败，已改回原状态：${String(e)}`);
      });
  };

  /** v4.36.0：立刻弹一条系统通知做通道自检（按当前开关值，但**弹不弹都被允许看**） */
  const doPing = async () => {
    setPinging(true);
    setPingOut(null);
    setCfgErr(null);
    try {
      const s = await invoke<string>('notifier_test', { enabled: chans.system, sound: chans.sound });
      setPingOut(typeof s === 'string' && s.trim() ? s : '自检已执行，但后端没有回执（说明通道没真正触发）。');
    } catch (e) {
      setCfgErr(`自检失败：${String(e)}`);
    } finally {
      setPinging(false);
    }
  };

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    try {
      const o = await invoke<OverviewOut>('overview_cmd', { today: todayStr() });
      setSoon(asCount(o?.events_soon));
    } catch (e) {
      // ★ 取不到就明说「取不到」，不写 0 —— 写 0 等于告诉用户"没有提醒"。
      setSoon(null);
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  /**
   * 到点响铃（声音 / 悬浮条）。
   * ★ 只在"第一次拿到这个条数"时触发，且**不申请任何浏览器权限**。
   */
  useEffect(() => {
    if (loading || soon === null || soon <= 0) return;
    if (rangFor.current === soon) return;
    rangFor.current = soon;

    if (chans.sound) {
      try {
        const Ctx = window.AudioContext;
        if (Ctx) {
          const ctx = new Ctx();
          const osc = ctx.createOscillator();
          osc.frequency.value = 880;
          osc.connect(ctx.destination);
          osc.start();
          setTimeout(() => {
            try {
              osc.stop();
              void ctx.close();
            } catch {
              /* 关不掉就算了，别让它再抛一次 */
            }
          }, 200);
        }
      } catch {
        /* 音频被系统策略挡住则跳过：这只是提示音，不该影响页面 */
      }
    }
  }, [loading, soon, chans.sound]);

  const hasEvents = soon !== null && soon > 0;

  return (
    <div className="ui-card">
      <SectionTitle sub="v4.36.0：系统通知 / 声音 / 悬浮条三通道可配，只提醒不操作">
        系统提醒
      </SectionTitle>

      {/* ★ v4.36.0：保存中给一个可见态，免得点了像没反应 */}
      {cfgLoading ? (
        <Note kind="info">读取提醒通道设置…</Note>
      ) : (
        <div className="sr-chans">
          {(['system', 'sound', 'banner'] as (keyof Chans)[]).map((k) => (
            <button
              key={k}
              type="button"
              className={`sr-toggle${chans[k] ? ' sr-on' : ''}`}
              onClick={() => toggle(k)}
            >
              {k === 'system' ? '系统通知' : k === 'sound' ? '提示音' : '悬浮条'}
              <span className="sr-state">{chans[k] ? '开' : '关'}</span>
            </button>
          ))}
        </div>
      )}

      {/* ★ v4.36.0：写后端失败时单独摆出来。这不是" Minor 提示"，
          它是"你以为存住了、其实没有"，必须和别的信息区分开。 */}
      {cfgErr && (
        <div className="sr-err" role="alert">
          <b>提醒通道设置没保存成功</b>
          <div className="sr-err-d">{cfgErr}</div>
        </div>
      )}

      {/* ★ v4.36.0：自检按钮 —— 新通道最怕"开关摆着但从来没弹过" */}
      <div className="sr-ping">
        <Btn kind="primary" disabled={pinging || cfgLoading} onClick={() => void doPing()}>
          {pinging ? '自检中…' : '立即测试系统通知'}
        </Btn>
        <span className="sr-ping-hint">照当前开关立刻弹一条系统通知 + 响一声，用来验证「最小化也收得到」</span>
      </div>
      {pingOut && <pre className="sr-ping-out">{pingOut}</pre>}

      {/* ★ 取不到时的独立错误态：和"0 条提醒"是两件相反的事，不能同一张脸 */}
      {err ? (
        <div className="sr-err" role="alert">
          <b>提醒数据取不到</b>
          <div className="sr-err-d">{err}</div>
          <Btn kind="primary" onClick={() => void load()}>
            重试
          </Btn>
        </div>
      ) : loading ? (
        <Note kind="info">加载中…</Note>
      ) : (
        <>
          {chans.banner && hasEvents && (
            <div className="sr-banner">
              ⏰ 有 {soon} 条将在 7 天内结束 / 截止领取的事件
            </div>
          )}
          {hasEvents ? (
            <div className="sr-count">
              <span className="sr-count-n">{soon}</span>
              <span className="sr-count-t">
                条活动 / 事件将在 7 天内结束或截止领取
                <br />
                <span className="sr-count-d">
                  明细（结束时间、领取截止、确认状态）在左侧「事件倒计时」页；
                  本页只做提醒通道开关。
                </span>
              </span>
            </div>
          ) : (
            <Note kind="info">当前没有 7 天内结束 / 截止领取的事件。</Note>
          )}
        </>
      )}

      <Note kind="info">
        提醒来源为本地聚合的即将到来事件（活动 / 重置等），仅作提示；本功能绝不触发任何游戏内操作。
        <br />
        <b>系统通知</b>由程序本体（不是网页）直接弹到 Windows 通知中心，窗口最小化、被游戏盖满都收得到；
        <b>悬浮条</b>只在页面里飘，开着窗口才看得见。
        <br />
        提示音用的是 Windows 自带音效，离线、不联网、不占额外空间。
        若系统里关掉了 BrickDeck 的通知权限（设置 → 系统 → 通知），通知会弹不出来，
        但界面内的提醒与提示音不受影响。
      </Note>

      {hasEvents && (
        <div className="sr-hint">
          想让提醒更容易被看到：把「系统通知」和「提示音」打开，再去点一次上面的「立即测试系统通知」确认弹得出来。
        </div>
      )}

      {soon !== null && <Tag color="var(--dim2)">数据来自 overview_cmd · {todayStr()}</Tag>}
    </div>
  );
}
