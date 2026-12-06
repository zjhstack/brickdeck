// 场次计时 —— 半自动记录「这一场搬了多久、赚了多少」
//
// ★ 为什么做这个：
//   「成本时薪」页算时薪用的是**用户手填的时长**。手填会忘、会估、会四舍五入，
//   最后算出来的时薪不可信。这个页签让计时这件事变成点一下开始、点一下结束，
//   时长由系统记，人只需要填赚了多少 —— 这就是"半自动"：
//   自动的部分（计时、归属账号、算时薪）交给程序，
//   判断的部分（赚了多少、要不要补备注）留给人。
//
// ★ 红线边界：本页**不监听任何游戏进程、不读焦点、不判断你是否在游戏里**。
//   启停完全由用户手动点击（或以后接的全局热键）。
//   这是刻意的 —— 一旦自动判断"你是不是在搬砖"，就要去探测游戏，越界。
//
// ⚠️ 本页只做记录与统计，不产生任何游戏操作。

import { invoke } from '@tauri-apps/api/core';
import { memo, useCallback, useEffect, useRef, useState } from 'react';
import { Bar, Btn, Card, Empty, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { toast } from '../../design/toast';
import { fmtDur, fmtLocalDate } from '../../design/tokens';
import { usePoll } from '../../design/usePoll';

type Character = { id: number; name: string };

type Running = {
  session_id: number;
  account_id: number;
  character_id: number | null;
  account_label: string;
  character_name: string;
  started_at: number;
  elapsed_ms: number;
  elapsed_min: number;
  elapsed_sec: number;
  source: string;
};

type Session = {
  session_id: number;
  account_id: number;
  character_id: number | null;
  account_label: string;
  character_name: string;
  started_at: number;
  ended_at: number;
  duration_min: number | null;
  revenue_cents: number | null;
  source: string;
  note: string | null;
};

const yuan = (cents: number | null | undefined) =>
  cents == null ? '—' : `¥${(cents / 100).toFixed(2)}`;

/** 北京时间 HH:MM */
function hhmm(ms: number): string {
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${p(d.getHours())}:${p(d.getMinutes())}`;
}

/** 毫秒 → HH:MM:SS */
function hms(ms: number): string {
  const p = (n: number) => String(n).padStart(2, '0');
  return `${p(Math.floor(ms / 3600000))}:${p(Math.floor((ms % 3600000) / 60000))}:${p(
    Math.floor((ms % 60000) / 1000),
  )}`;
}

function dayLabel(ms: number): string {
  return fmtLocalDate(new Date(ms));
}

/**
 * ★ v4.73.4：运行时钟。
 * 自带每秒 setTick，只渲染那一行 HH:MM:SS；父组件 SessionPanel 不再因走字而每秒重渲染，
 * 历史补录输入框（受控 input）与汇总统计因此与走字隔离，输入不再被每秒重绘打断。
 * props 仅 running —— 引用稳定（mount 后不变），memo 让它在父级其它 state 变化时不重渲染。
 */
const RunningClock = memo(function RunningClock({ running }: { running: Running | null }) {
  const [, setTick] = useState(0);
  useEffect(() => {
    if (!running) return;
    const t = window.setInterval(() => setTick((v) => v + 1), 1000);
    return () => window.clearInterval(t);
  }, [running]);
  const elapsedMs = running ? Math.max(0, Date.now() - running.started_at) : 0;
  return <div className="se-clock-t">{running ? hms(elapsedMs) : '—'}</div>;
});

export function SessionPanel({ accountId }: { accountId: number }) {
  const [running, setRunning] = useState<Running | null>(null);
  const [chars, setChars] = useState<Character[]>([]);
  const [charId, setCharId] = useState<number | null>(null);
  const [history, setHistory] = useState<Session[]>([]);
  const [busy, setBusy] = useState(false);
  const [loaded, setLoaded] = useState(false);
  // 补录收益的输入：按 session_id 存
  const [revIn, setRevIn] = useState<Record<number, string>>({});
  const [noteIn, setNoteIn] = useState<Record<number, string>>({});
  const alive = useRef(true);
  useEffect(() => () => { alive.current = false; }, []);

  const refresh = useCallback(async () => {
    try {
      const [cur, list, cs] = await Promise.all([
        invoke<Running | null>('get_current_session'),
        invoke<Session[]>('list_sessions', { limit: 30 }),
        invoke<Character[]>('list_characters', { accountId }).catch(() => [] as Character[]),
      ]);
      if (!alive.current) return;
      setRunning(cur);
      setHistory(list ?? []);
      setChars(cs ?? []);
    } catch (e) {
      if (alive.current) console.error(e);
    } finally {
      if (alive.current) setLoaded(true);
    }
  }, [accountId]);

  useEffect(() => { void refresh(); }, [refresh]);

  // ★ 进行中才轮询。没在计时时不发请求 —— 每秒一次 IPC 是纯浪费。
  //   轮询间隔从 5s 拉长到 15s（与中央调度器其他轮询同量级，桌面端足够实时）。
  usePoll('sessionpanel-refresh', refresh, {
    intervalMs: 15000,
    immediate: true,
    enabled: running != null,
  });

  // ★ v4.73.4：走秒的 tick 已抽进 RunningClock（memo 子组件），
  //   这里不再 setTick，整个 SessionPanel 只在真实数据变化时重渲染，
  //   历史补录输入框与汇总统计不会被每秒一次的走字打断/重算。

  const start = async () => {
    setBusy(true);
    try {
      await invoke('start_session', {
        accountId,
        characterId: charId,
        source: 'manual',
      });
      toast.ok('已开始计时');
      await refresh();
    } catch (e) { toast.err(String(e)); }
    setBusy(false);
  };

  const stop = async () => {
    setBusy(true);
    try {
      const r = await invoke<{ stopped_count: number }>('stop_session', {
        sessionId: running?.session_id ?? null,
      });
      toast.ok(`已结束 ${r?.stopped_count ?? 0} 场`);
      await refresh();
    } catch (e) { toast.err(String(e)); }
    setBusy(false);
  };

  const save = async (s: Session) => {
    const raw = revIn[s.session_id] ?? '';
    // ★ 空字符串 = 用户没填 = 保持原样，不要写成 0。
    //   写成 0 会让"这场白干了"变成假事实。
    const cents = raw.trim() === ''
      ? s.revenue_cents
      : Math.round(Number(raw) * 100);
    if (raw.trim() !== '' && !Number.isFinite(Number(raw))) {
      toast.err('收益要填数字');
      return;
    }
    try {
      await invoke('update_session', {
        sessionId: s.session_id,
        revenueCents: cents,
        note: noteIn[s.session_id] ?? s.note ?? null,
      });
      toast.ok('已保存');
      await refresh();
    } catch (e) { toast.err(String(e)); }
  };

  const delSession = async (s: Session) => {
    if (!window.confirm(`删除 ${dayLabel(s.started_at)} 这场记录？删除后那天收益会重算。`)) return;
    try {
      await invoke('delete_session', { id: s.session_id });
      toast.ok('已删除');
      await refresh();
    } catch (e) { toast.err(String(e)); }
  };

  // 今日汇总：自动算，不用人手点
  const todayKey = fmtLocalDate();
  const todayDone = history.filter(
    (s) => s.ended_at && dayLabel(s.ended_at) === todayKey,
  );
  const todayMin = todayDone.reduce((a, s) => a + (s.duration_min ?? 0), 0);
  const todayCents = todayDone.reduce((a, s) => a + (s.revenue_cents ?? 0), 0);
  const todayHourly = todayMin > 0 ? (todayCents * 60) / todayMin : null;

  const recorded = history.filter((s) => s.revenue_cents != null && (s.duration_min ?? 0) > 0);
  const avgHourly = recorded.length
    ? recorded.reduce((a, s) => a + ((s.revenue_cents ?? 0) * 60) / (s.duration_min ?? 1), 0)
      / recorded.length
    : null;

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="点一下开始，点一下结束 · 时长自动记，收益自己填"
        right={<Btn onClick={() => void refresh()}>刷新</Btn>}
      >
        场次计时
      </SectionTitle>

      {/* ① 当前场次 */}
      <Card>
        <div className="se-hero">
          <div className="se-clock">
            <RunningClock running={running} />
            <div className="se-clock-l">
              {running ? '进行中' : '未在计时'}
            </div>
          </div>
          <div className="se-hero-info">
            {running ? (
              <>
                <div className="se-who">
                  {running.account_label}
                  {running.character_name ? ` · ${running.character_name}` : ''}
                </div>
                <div className="se-sub">
                  开始于 {hhmm(running.started_at)} · 已 {running.elapsed_min} 分钟
                </div>
              </>
            ) : (
              <div className="se-sub">
                选好账号（顶栏）后点「开始」，系统自动记录时长与归属。
              </div>
            )}
            <div className="se-ops">
              {!running && (
                <label className="se-pick">
                  <span>角色</span>
                  <select
                    className="tb-sel"
                    value={charId ?? ''}
                    onChange={(e) => setCharId(e.target.value ? Number(e.target.value) : null)}
                  >
                    <option value="">不指定</option>
                    {chars.map((c) => <option key={c.id} value={c.id}>{c.name}</option>)}
                  </select>
                </label>
              )}
              {running
                ? <Btn kind="primary" disabled={busy} onClick={() => void stop()}>结束并记录</Btn>
                : <Btn kind="primary" disabled={busy} onClick={() => void start()}>开始计时</Btn>}
            </div>
          </div>
        </div>
      </Card>

      {/* ② 今日自动汇总 */}
      <Card>
        <div className="th-h">② 今日自动汇总</div>
        <div className="se-stats">
          <Stat label="已完成场次" value={todayDone.length} />
          <Stat label="累计时长" value={fmtDur(todayMin)} />
          <Stat label="已填收益" value={yuan(todayCents)} />
          <Stat
            label="今日时薪"
            value={todayHourly == null ? '—' : `¥${(todayHourly / 100).toFixed(1)}`}
            color={todayHourly == null ? undefined : todayHourly > 0 ? 'var(--green)' : undefined}
            big
          />
        </div>
        <div className="tb-hint" style={{ marginTop: 10 }}>
          时薪 = 已填收益 ÷ 已记时长。没填收益的场次不参与 —— 填上才会算进去。
        </div>
        {avgHourly != null && (
          <div className="tb-hint" style={{ marginTop: 6 }}>
            近 {recorded.length} 场平均时薪：
            <b style={{ color: '#fff' }}>¥{(avgHourly / 100).toFixed(1)}/时</b>
          </div>
        )}
      </Card>

      {/* ③ 历史与补录 */}
      <Card>
        <div className="th-h">③ 历史场次 · 补录收益</div>
        {!loaded && <div className="tb-loading" role="status">加载中…</div>}
        {loaded && history.length === 0 && (
          <Empty
            icon="⏱"
            title="还没有已结束的场次"
            desc="点「开始计时」搬一场，结束后这里就会出现一条记录，可以补上收益和备注。"
          />
        )}
        {history.length > 0 && (
          <div className="se-list">
            {history.map((s) => {
              const h = s.duration_min && s.duration_min > 0 && s.revenue_cents != null
                ? (s.revenue_cents * 60) / s.duration_min
                : null;
              return (
                <div key={s.session_id} className="se-i">
                  <div className="se-i-hd">
                    <span className="se-i-day">{dayLabel(s.started_at)}</span>
                    <span className="se-i-time">
                      {hhmm(s.started_at)}–{hhmm(s.ended_at)}
                    </span>
                    <span className="se-i-who">{s.account_label}</span>
                    {s.character_name && <Tag>{s.character_name}</Tag>}
                    <span className="se-i-dur">{fmtDur(s.duration_min)}</span>
                    {h != null && <Tag color="var(--green)">¥{(h / 100).toFixed(1)}/时</Tag>}
                    {s.revenue_cents == null && <Tag color="var(--dim2)">待补收益</Tag>}
                  </div>
                  <div className="se-i-edit">
                    <input
                      className="tb-in se-in"
                      inputMode="decimal"
                      placeholder="收益（元），留空=不改"
                      value={revIn[s.session_id] ?? ''}
                      onChange={(e) => setRevIn((m) => ({ ...m, [s.session_id]: e.target.value }))}
                    />
                    <input
                      className="tb-in se-in"
                      placeholder="备注（可选）"
                      value={noteIn[s.session_id] ?? (s.note ?? '')}
                      onChange={(e) => setNoteIn((m) => ({ ...m, [s.session_id]: e.target.value }))}
                    />
                    <Btn onClick={() => void save(s)}>保存</Btn>
                    <Btn onClick={() => void delSession(s)}>删除</Btn>
                  </div>
                  {s.revenue_cents != null && (
                    <div className="se-i-bar">
                      <Bar
                        value={Math.min(100, (s.revenue_cents ?? 0) / 100)}
                        max={Math.max(100, todayCents / 100 || 100)}
                        color="linear-gradient(90deg,#22D3EE,#34D399)"
                      />
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </Card>

      <Note>
        <b>为什么不做自动启停</b>：要根据"你是否在游戏里"自动开始/结束，
        就必须去探测游戏进程或前台窗口 —— 那是本产品的红线，不做。
        计时由你点一下开始，换来的是这份记录任何时候都干净、可解释。
      </Note>
    </div>
  );
}
