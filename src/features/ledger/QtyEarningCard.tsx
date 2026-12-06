// ★ v4.67.0：收益「按数量 × 单价」录入卡片
//
// ★ 为什么要有它（而不是让用户自己心算好人民币金额填进上面的「收益补录」）：
//   搬砖现场能直接数出来的是**数量**（挖到 3 个天级材料、开出 2 个灵珠袋），
//   金额是"数量 × 当时单价"的**派生量**，而单价随区服、随赛季浮动。
//   让用户每次心算 = 把易变量固化成常量：记多了账对不上，回头想改价也无从改起
//   （原始的"几个"已经丢了）。
//
//   所以这里只收 (物品, 数量)，单价取自**物价台账**（用户可改、可看走势），
//   折钱算法与「打卡产出」那一路**完全相同**（都走 `earnings::price_qty_rows`），
//   保证"同一款游戏同一个物品，在哪儿录出来的钱都一样"。
//
// ⚠️ 诚实口径（与项目其余部分一致）：
//   · 台账里没单价 → 那一行**折不出钱**，界面显示原因，**不显示 0 元**；
//   · 台账里没汇率 → 同上（有游戏币总额，但折不成人民币）；
//   · 只要有一行折不出钱 → **整批不入账**，避免当日收益变成"说不清怎么来的"数字。

import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { fmtAgo, fmtLocalDate } from '../../design/tokens';
import { toast } from '../../design/toast';
import { SectionTitle } from '../../design/ui';

interface Acct {
  id: number;
  label: string;
  game_id: number;
}

/** 编号表里的一项（含最新单价与默认参考单价） */
interface CatalogItem {
  code: string;
  name_cn: string;
  category: string | null;
  priceable: boolean;
  is_currency: boolean;
  default_unit_price: number | null;
  note: string | null;
  latest_price: number | null;
  price_count: number;
  last_at: number | null;
}

/** 一行「物品 × 数量」的折算结果（后端算，前端不自己算钱） */
interface QtyLine {
  item_code: string;
  name_cn: string;
  qty: number;
  unit_price: number | null;
  in_game: number | null;
  net_cents: number | null;
  price_observed_at: number | null;
  reason: string | null;
  warn: string | null;
}

interface Row {
  id: number;
  code: string;
  unitPrice: string;
  qty: string;
}

/** ★ v4.72.0：一个物品的累计统计（后端按 0039 明细表汇总，跨该游戏全部账号） */
interface ItemStat {
  item_code: string;
  name_cn: string;
  total_qty: number;
  total_in_game: number;
  total_cents: number;
  entry_count: number;
  first_date: string | null;
  last_date: string | null;
}

/** ★ v4.72.0：当日已入账的一行明细（回答「今天这笔钱是哪些物品凑的」） */
interface DayLine {
  item_code: string;
  name_cn: string;
  qty: number;
  unit_price: number;
  net_cents: number;
  created_at: number;
}

/** 统计时间范围：0 = 全部 */
const RANGES: { d: number; label: string }[] = [
  { d: 1, label: '今日' },
  { d: 7, label: '近7天' },
  { d: 30, label: '近30天' },
  { d: 0, label: '全部' },
];

interface Props {
  gameId: number;
}

const yuan = (cents: number | null) =>
  cents === null ? '—' : `¥${(cents / 100).toFixed(2)}`;

export function QtyEarningCard({ gameId }: Props) {
  const [accounts, setAccounts] = useState<Acct[]>([]);
  const [accountId, setAccountId] = useState<number>(0);
  const [date, setDate] = useState(fmtLocalDate());
  const [catalog, setCatalog] = useState<CatalogItem[]>([]);
  const [rows, setRows] = useState<Row[]>([]);
  const [lines, setLines] = useState<QtyLine[]>([]);
  const [dayCents, setDayCents] = useState<number>(0);
  // ★ v4.72.0：按物品统计 + 当日明细（读 0039 明细表）
  const [range, setRange] = useState<number>(30);
  const [stats, setStats] = useState<ItemStat[]>([]);
  const [dayLines, setDayLines] = useState<DayLine[]>([]);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const seq = useRefSeq();

  // 账号列表
  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const all = await invoke<Acct[]>('list_accounts');
        const mine = all.filter((a) => a.game_id === gameId);
        if (!alive) return;
        setAccounts(mine);
        setAccountId((cur) => (cur && mine.some((a) => a.id === cur) ? cur : (mine[0]?.id ?? 0)));
      } catch (e) {
        if (alive) setErr(String(e));
      }
    })();
    return () => {
      alive = false;
    };
  }, [gameId]);

  // 候选物品清单（编号表，杜绝自由文本碎片化）
  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const c = await invoke<CatalogItem[]>('list_price_catalog', { gameId });
        if (alive) setCatalog(c);
      } catch (e) {
        if (alive) setErr(String(e));
      }
    })();
    return () => {
      alive = false;
    };
  }, [gameId]);

  const addRow = useCallback(() => {
    setRows((r) => [...r, { id: seq.next(), code: '', unitPrice: '', qty: '' }]);
  }, [seq]);

  const patch = useCallback((id: number, k: keyof Omit<Row, 'id'>, v: string) => {
    setRows((r) => r.map((x) => (x.id === id ? { ...x, [k]: v } : x)));
  }, []);

  const removeRow = useCallback((id: number) => {
    setRows((r) => r.filter((x) => x.id !== id));
  }, []);

  /** ★ v4.71.0：数量的 ±1 步进器。
   *  挖宝现场「每挖到一个点一下 ＋1」最顺手 —— 之前是纯文本输入框，
   *  要手动敲数字，边挖边记很容易漏。− 用于点错时回退。 */
  const stepQty = useCallback((id: number, delta: number) => {
    setRows((r) =>
      r.map((x) => {
        if (x.id !== id) return x;
        const cur = Number(x.qty);
        const base = Number.isFinite(cur) && cur > 0 ? Math.floor(cur) : 0;
        const next = Math.max(0, base + delta);
        return { ...x, qty: String(next) };
      }),
    );
  }, []);

  // ★ 单价初值：台账最新价 → 登记表默认参考单价 → 留空（等用户填，绝不猜）
  const pickItem = useCallback(
    (id: number, code: string) => {
      const it = catalog.find((c) => c.code === code);
      patch(id, 'code', code);
      const def =
        it?.latest_price !== null && it?.latest_price !== undefined
          ? String(it.latest_price)
          : it?.default_unit_price !== null && it?.default_unit_price !== undefined
            ? String(it.default_unit_price)
            : '';
      patch(id, 'unitPrice', def);
    },
    [catalog, patch],
  );

  // 已录入项的当日累计
  const refreshDay = useCallback(async () => {
    if (!accountId || !date.trim()) return;
    try {
      const v = await invoke<number>('get_qty_earning', { accountId, date });
      setDayCents(typeof v === 'number' ? v : 0);
    } catch {
      // 读累计失败不打断录入（辅助信息，不该有能力让主流程红）
    }
  }, [accountId, date]);

  useEffect(() => {
    void refreshDay();
  }, [refreshDay]);

  // ★ v4.72.0：按物品统计（切范围 / 换游戏 / 录入后都要刷新）
  const refreshStats = useCallback(async () => {
    try {
      const s = await invoke<ItemStat[]>('qty_item_stats', {
        gameId,
        days: range === 0 ? null : range,
      });
      setStats(Array.isArray(s) ? s : []);
    } catch {
      // 统计读失败不打断录入（辅助信息，不该有能力让主流程红）
    }
  }, [gameId, range]);

  useEffect(() => {
    void refreshStats();
  }, [refreshStats]);

  // ★ v4.72.0：当日明细（换账号 / 换日期 / 录入后刷新）
  const refreshDayLines = useCallback(async () => {
    if (!accountId || !date.trim()) return;
    try {
      const l = await invoke<DayLine[]>('list_qty_earning_lines', { accountId, date });
      setDayLines(Array.isArray(l) ? l : []);
    } catch {
      // 同上
    }
  }, [accountId, date]);

  useEffect(() => {
    void refreshDayLines();
  }, [refreshDayLines]);

  /**
   * 只算不写：让用户在按「计入」之前就看见能折出多少钱、哪一项折不出来
   *
   * ★ v4.73.3：这个 effect 以前是**每敲一个数字就发一次 IPC**。
   *   `payload` 由 rows 派生，rows 每敲一下变一次 → effect 重跑 →
   *   `preview_qty_earning` 过一趟 Tauri→Rust→SQLite 再回来。
   *   后果正是用户报的「点完签到输入数字时卡顿」：
   *     ① 连续快打时 IPC 排队，最后一个结果迟迟不回来，界面上的
   *        「能折出多少钱」比手上打的数字慢半拍；
   *     ② 每次返回都 setLines → 整卡重渲染；
   *     ③ 后发的请求先返回时虽然被 alive 挡掉，但 IPC 本身已经打满了。
   *
   *   改成**尾随防抖 220ms + 单飞**：
   *     · 防抖：停下来才发一次，连续输入期间一次 IPC 都不发；
   *     · 单飞：cleanup 里 alive=false + clearTimeout，
   *       在途的那次返回直接被丢弃，不会用旧结果覆盖新结果。
   *   ⚠️ 不改成「不发了」：实时预览是这个卡片的核心价值
   *      （看得见哪一项折不出价，才不会把脏数据记进账本），
   *      要优化的是发送时机，不是功能。
   */
  const payload = useMemo(
    () =>
      rows
        .filter((r) => r.code.trim() && Number(r.qty) > 0)
        .map((r) => ({
          item_code: r.code.trim(),
          qty: Math.floor(Number(r.qty)),
          unit_price: r.unitPrice.trim() ? Math.round(Number(r.unitPrice)) : null,
        })),
    [rows],
  );

  useEffect(() => {
    let alive = true;
    if (payload.length === 0) {
      setLines([]);
      return;
    }
    const t = window.setTimeout(() => {
      (async () => {
        try {
          const l = await invoke<QtyLine[]>('preview_qty_earning', { gameId, rows: payload });
          if (alive) setLines(l);
        } catch (e) {
          if (alive) setLines([]);
        }
      })();
    }, 220);
    return () => {
      alive = false;
      window.clearTimeout(t);
    };
  }, [gameId, payload]);

  const totalCents = useMemo(() => {
    const all = lines.every((l) => l.net_cents !== null) && lines.length > 0;
    if (!all) return null;
    return lines.reduce((a, l) => a + (l.net_cents ?? 0), 0);
  }, [lines]);

  const canPost = totalCents !== null && totalCents > 0 && !!accountId && !!date.trim();

  const post = async () => {
    if (!canPost) return;
    setBusy(true);
    try {
      const r = await invoke<{
        posted: boolean;
        posted_cents: number;
        day_qty_cents: number;
        note: string;
      }>('post_qty_earning', { req: { account_id: accountId, date, rows: payload } });
      if (r.posted) {
        toast.ok(`已计入 ${date}：${yuan(r.posted_cents)}（今日累计 ${yuan(r.day_qty_cents)}）`);
        setRows([]);
      } else {
        toast.err(r.note || '未入账');
      }
      setDayCents(r.day_qty_cents);
      void refreshStats();
      void refreshDayLines();
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(false);
  };

  const clear = async () => {
    if (!accountId || !date.trim()) return;
    setBusy(true);
    try {
      const v = await invoke<number>('clear_qty_earning', { accountId, date });
      setDayCents(typeof v === 'number' ? v : 0);
      void refreshStats();
      void refreshDayLines();
      toast.ok(`已清零 ${date} 的「按数量录入」收益`);
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(false);
  };

  // 只列出「能折钱」的项 —— 泛称 / 积分 / 外观 不出现在录入下拉里
  const options = useMemo(() => catalog.filter((c) => c.priceable), [catalog]);

  return (
    <div className="ui-card">
      <SectionTitle sub="只填「得到几个」，单价走物价台账，系统按同一口径折钱；录过的按物品累计统计">
        按数量 × 单价录入
      </SectionTitle>

      {err && <div className="re-note">读取失败：{err}</div>}

      {accounts.length === 0 ? (
        <div className="re-note">该游戏下还没有账号，先在「账号健康」里加一个。</div>
      ) : (
        <>
          <div className="re-row">
            <label className="re-f">
              <span className="re-l">账号</span>
              <select
                className="re-sel"
                value={accountId}
                onChange={(e) => setAccountId(Number(e.target.value))}
              >
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {a.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="re-f">
              <span className="re-l">日期</span>
              <input
                className="re-dt"
                type="date"
                value={date}
                onChange={(e) => setDate(e.target.value)}
              />
            </label>
          </div>

          <div className="qe-list">
            {rows.length === 0 && (
              <div className="re-prev">还没有行。点「＋ 添加一行」，选物品、填数量。</div>
            )}
            {rows.map((r) => {
              const line = lines.find((l) => l.item_code === r.code);
              const q = Number(r.qty);
              const up = Number(r.unitPrice);
              const sub =
                Number.isFinite(q) && q > 0 && Number.isFinite(up) && up >= 0
                  ? q * Math.floor(up)
                  : null;
              return (
                <div key={r.id} className="qe-row">
                  <select
                    className="re-sel"
                    value={r.code}
                    onChange={(e) => pickItem(r.id, e.target.value)}
                  >
                    <option value="">（选物品）</option>
                    {options.map((o) => (
                      <option key={o.code} value={o.code}>
                        {o.name_cn}
                      </option>
                    ))}
                  </select>
                  <input
                    className="re-in"
                    value={r.unitPrice}
                    placeholder="单价（游戏币）"
                    inputMode="numeric"
                    onChange={(e) => patch(r.id, 'unitPrice', e.target.value)}
                  />
                  <span className="qe-x">×</span>
                  <div className="qe-qty" title="数量：每挖到一个点「＋1」，点错用「−」回退">
                    <button
                      type="button"
                      className="qe-step"
                      onClick={() => stepQty(r.id, -1)}
                      disabled={busy}
                      aria-label="数量减一"
                    >
                      −
                    </button>
                    <input
                      className="re-in"
                      value={r.qty}
                      placeholder="数量"
                      inputMode="numeric"
                      onChange={(e) => patch(r.id, 'qty', e.target.value)}
                    />
                    <button
                      type="button"
                      className="qe-step qe-step-plus"
                      onClick={() => stepQty(r.id, +1)}
                      disabled={busy}
                      title="每挖到一个点一下 ＋1"
                    >
                      ＋
                    </button>
                  </div>
                  <span className="qe-sub">
                    {sub === null ? '—' : `${sub.toLocaleString('zh-CN')} 游戏币`}
                  </span>
                  {line?.net_cents !== null && line?.net_cents !== undefined && (
                    <span className="qe-cny">≈ {yuan(line.net_cents)}</span>
                  )}
                  {line?.warn && <span className="qe-warn">⚠ {line.warn}</span>}
                  {line?.reason && <span className="qe-warn">{line.reason}</span>}
                  <button className="cd-x" onClick={() => removeRow(r.id)} title="删除此行">
                    ×
                  </button>
                </div>
              );
            })}
          </div>

          <div className="re-actions">
            <button className="roi-pbtn" disabled={busy} onClick={addRow}>
              ＋ 添加一行
            </button>
            <button className="roi-pbtn roi-on" disabled={busy || !canPost} onClick={post}>
              计入当日收益
            </button>
            <button className="roi-pbtn" disabled={busy || !accountId} onClick={clear}>
              清零今日
            </button>
            <span className="re-prev">
              今日「按数量录入」累计 <b>{yuan(dayCents)}</b>
            </span>
          </div>

          {/* ★ v4.72.0：按物品统计 —— 「我这一共挖到几个天级挖宝材料」的答案在这里。
              ★ v4.73.4：抽成 QtyStatTable(memo)，行输入时不重渲染。 */}
          <QtyStatTable stats={stats} range={range} onRange={setRange} />

          {/* ★ v4.72.0：当日明细 —— 当日那笔「按数量」的钱是哪些物品凑的。
              ★ v4.73.4：抽成 QtyDayLines(memo)，行输入时不重渲染。 */}
          <QtyDayLines dayLines={dayLines} accounts={accounts} accountId={accountId} date={date} />

          <div className="re-note">
            口径与打卡产出完全一致：<b>数量 × 物价台账单价 → 游戏币总额 → 套基准通货汇率 → 净到手金额</b>。
            本路与「手工录入 / 场次收益 / 打卡折钱」三路<b>并列相加</b>，互不覆盖 ——
            所以你可以随时用上面的「写入收益」补其它来源的钱。
            <br />
            ⚠️ 单价来自你在「物价台账」记的成交价，随区服与赛季浮动；台账没记的行这里会明说「折不出钱」，
            <b>不会当 0 元</b>。缺汇率的同理，去「汇率台账」记一笔真实成交价即可。
          </div>
        </>
      )}
    </div>
  );
}

/**
 * ★ v4.73.4：物品累计统计表，抽成 memo。
 * 它只依赖 `stats` + `range`，与「用户正在敲的行输入（rows）」完全无关 ——
 * 但旧写法把它 inline 在主组件里，每行敲一个数字主组件重渲染就把整张表一起重绘。
 * 抽出来后，`rows` 变化不会让它重渲染，只有 `stats`（录入后刷新）/ `range`（切范围）变了才动。
 */
const QtyStatTable = memo(function QtyStatTable({
  stats,
  range,
  onRange,
}: {
  stats: ItemStat[];
  range: number;
  onRange: (d: number) => void;
}) {
  return (
    <div className="qe-block">
      <div className="qe-block-hd">
        <span className="qe-block-t">物品累计统计</span>
        <span className="qe-block-scope">本游戏全部账号</span>
        <span className="qe-range">
          {RANGES.map((r) => (
            <button
              key={r.d}
              type="button"
              className={range === r.d ? 'qe-rb qe-rb-on' : 'qe-rb'}
              onClick={() => onRange(r.d)}
            >
              {r.label}
            </button>
          ))}
        </span>
      </div>
      {stats.length === 0 ? (
        <div className="re-prev">这段时间还没有按数量录入的收益。录一笔后这里开始累计。</div>
      ) : (
        <div className="qe-tbl-wrap">
          <table className="qe-tbl">
            <thead>
              <tr>
                <th>物品</th>
                <th className="r">累计数量</th>
                <th className="r">游戏币</th>
                <th className="r">折合金额</th>
                <th className="r">笔数</th>
                <th className="r">最近录入</th>
              </tr>
            </thead>
            <tbody>
              {stats.map((s) => (
                <tr key={s.item_code}>
                  <td className="b">{s.name_cn}</td>
                  <td className="r b">{s.total_qty.toLocaleString('zh-CN')}</td>
                  <td className="r">{s.total_in_game.toLocaleString('zh-CN')}</td>
                  <td className="r qe-cny">{yuan(s.total_cents)}</td>
                  <td className="r dim">{s.entry_count}</td>
                  <td className="r dim">{s.last_date ? fmtAgo(Date.parse(`${s.last_date}T00:00:00`)) : '—'}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <div className="re-note">
        ⚠️ 统计自 v4.72.0 起：此前的数量录入只累计了金额、未留存单物品明细，无法回补 ——
        这里只统计有明细的日期，<b>不把查不到的历史显示成 0</b>。
      </div>
    </div>
  );
});

/**
 * ★ v4.73.4：当日明细列表，抽成 memo。同理只依赖 `dayLines` + 文案来源
 * （accounts/accountId/date，这些在行输入时不会变），敲行输入时不重渲染。
 */
const QtyDayLines = memo(function QtyDayLines({
  dayLines,
  accounts,
  accountId,
  date,
}: {
  dayLines: DayLine[];
  accounts: Acct[];
  accountId: number;
  date: string;
}) {
  return (
    <div className="qe-block">
      <div className="qe-block-hd">
        <span className="qe-block-t">当日明细</span>
        <span className="qe-block-scope">
          {date}
          {accountId ? ` · ${accounts.find((a) => a.id === accountId)?.label ?? ''}` : ''}
        </span>
      </div>
      {dayLines.length === 0 ? (
        <div className="re-prev">这一天还没有按数量录入的明细。</div>
      ) : (
        <div className="qe-day-list">
          {dayLines.map((l, i) => (
            <div key={`${l.item_code}-${l.created_at}-${i}`} className="qe-day-row">
              <span className="qe-day-name">{l.name_cn}</span>
              <span className="qe-x">×</span>
              <span className="qe-day-qty">{l.qty.toLocaleString('zh-CN')}</span>
              <span className="qe-sub">
                = {(l.qty * l.unit_price).toLocaleString('zh-CN')} 游戏币
              </span>
              <span className="qe-cny">≈ {yuan(l.net_cents)}</span>
              <span className="qe-sub">{fmtAgo(l.created_at)}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
});

/**
 * ★ v4.73.4：行自增 id 生成器 —— **必须用 useRef 保住计数**，否则每次 render
 *   都重建 `{ current: 1 }`，所有新行拿到同一个 id = 1，React 的 key 直接撞车
 *   （删除/步进点错行、甚至丢更新）。useRef 让计数器跨渲染存活，
 *   同时把 `next` 也固化成一个稳定引用，避免 `addRow` 的 useCallback 因 `seq` 换引用而失效。
 */
function useRefSeq() {
  const counter = useRef(1);
  const api = useRef<{ next: () => number } | null>(null);
  if (api.current === null) {
    api.current = { next: () => counter.current++ };
  }
  return api.current;
}
