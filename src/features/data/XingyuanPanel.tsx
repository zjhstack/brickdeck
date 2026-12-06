// ★ v4.76.0 星元趋势（P1-1）
//
// 这一块挂进「趋势与报表」页，作为其中的一个 Card 区块：
//   ① 折线图：累计 / 日增 可切换（共用后端 XingyuanTrend 一个序列，切字段）
//   ② 手动录入：账号 + 日期 + 数量（覆盖语义，后写覆盖先写）
//   ③ 一次性导入：CSV/JSON 文本 → 预览 → 提交（overwrite / skip 两种模式）
//
// ⚠️ 全部只基于本地已记录数据，不探测、不编星元值。
//   点数不足 3 个时 LineChart 自动留白「还差 N 个数据点」，绝不画 0 值线。

import { downloadBlob } from '../../design/feedback';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { LineChart, MultiLineChart } from '../../design/chart';
import { Card, Empty, Btn, Stat, Tag } from '../../design/ui';
import { toast } from '../../design/toast';
import { C, fmtLocalDate } from '../../design/tokens';

type XingyuanPoint = { date: string; daily: number; cumulative: number };
/** ★ v4.119.0：单账号序列，对齐到 trend.points 的日期轴；null = 当天无记录（断点） */
type XingyuanAccountSeries = {
  account_id: number;
  account_label: string;
  daily: (number | null)[];
  cumulative: (number | null)[];
};
type XingyuanTrend = {
  from: string;
  to: string;
  days: number;
  window_days: number;
  points: XingyuanPoint[];
  total_amount: number;
  has_data: boolean;
  /** ★ v4.119.0：按账号拆分的序列，用于「分账号对比」视图 */
  accounts: XingyuanAccountSeries[];
};
type XingyuanImportLine = { account_id: number; account_label: string; date: string; amount: number };
type XingyuanImportPreview = { rows: XingyuanImportLine[]; skipped: string[] };
type XingyuanCommitResult = { written: number; skipped_existing: number; skipped: string[] };
/** 导出的一行台账（字段与导入格式对齐，所以导出的文件能原样再导回去） */
type XingyuanExportRow = {
  account_id: number;
  account_label: string;
  date: string;
  amount: number;
  source: string;
  note: string | null;
};
type XingyuanExport = {
  from: string;
  to: string;
  rows: XingyuanExportRow[];
  count: number;
  total_amount: number;
};
type Acct = { id: number; label: string; game_id: number };

const mdShort = (d: string) => {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(d);
  return m ? `${Number(m[2])}/${Number(m[3])}` : d;
};

// ★ v4.119.0：分账号对比的配色（按账号在序列里的固定下标取色，隐藏/恢复时颜色不乱跳）
const PALETTE = [
  '#22D3EE', '#34D399', '#A78BFA', '#FB923C', '#F87171',
  '#60A5FA', '#F472B6', '#FBBF24', '#4ADE80', '#E879F9',
];

const SAMPLE =
  '1001 · 白银区, 2026-01-01, 120\n' +
  '7, 2026-01-01, 88\n' +
  '[{"account_label":"1001 · 白银区","date":"2026-01-02","amount":95}]';

export function XingyuanPanel({
  games,
  tGame,
}: {
  /** 与趋势报表同一页的游戏列表，复用其「全部/某游戏」过滤 */
  games: { id: number; code: string; name_cn: string }[];
  /** 0 = 全部游戏；否则按该游戏过滤账号与聚合 */
  tGame: number;
}) {
  const gameId: number | null = tGame === 0 ? null : tGame;

  const [accounts, setAccounts] = useState<Acct[]>([]);
  const [trend, setTrend] = useState<XingyuanTrend | null>(null);
  const [err, setErr] = useState<string | null>(null);
  // ★ v4.148.0：账号列表加载失败不再静默——区分「读取失败」与「确实没有账号」
  const [acctErr, setAcctErr] = useState<string | null>(null);
  const [days, setDays] = useState<7 | 30 | 90 | 0>(30);

  // —— 视图切换：累计 / 日增 ——
  const [view, setView] = useState<'cumulative' | 'daily'>('cumulative');

  // —— 视角：汇总（单条聚合线）/ 分账号（每账号一条线叠加对比） ——
  const [by, setBy] = useState<'total' | 'account'>('total');
  // 分账号视图下被隐藏的账号 id（点击图例切换显隐，便于对比）
  const [hidden, setHidden] = useState<Set<number>>(new Set());

  // —— 手动录入 ——
  const [selAcct, setSelAcct] = useState<number | ''>('');
  const [date, setDate] = useState(fmtLocalDate());
  const [amount, setAmount] = useState('');
  const [note, setNote] = useState('');
  const [entryBusy, setEntryBusy] = useState(false);
  const [entryOk, setEntryOk] = useState<string | null>(null);

  // —— 导入 ——
  const [impText, setImpText] = useState('');
  const [impPreview, setImpPreview] = useState<XingyuanImportPreview | null>(null);
  const [impResult, setImpResult] = useState<XingyuanCommitResult | null>(null);
  const [impMode, setImpMode] = useState<'overwrite' | 'skip'>('skip');
  const [impErr, setImpErr] = useState<string | null>(null);
  const [impBusy, setImpBusy] = useState(false);

  // 账号列表（可重试）：★ v4.148.0 失败时记录 acctErr，不再静默用空列表渲染
  const loadAccounts = useCallback(() => {
    invoke<Acct[]>('list_accounts')
      .then((r) => { setAccounts(r); setAcctErr(null); })
      .catch((e) => { setAcctErr(String(e)); setAccounts([]); });
  }, []);
  useEffect(() => { loadAccounts(); }, [loadAccounts]);

  // 趋势（随游戏过滤 / 窗口变化重载）
  const loadTrend = useCallback(async () => {
    setErr(null);
    try {
      const r = await invoke<XingyuanTrend>('xingyuan_trend', { gameId, days });
      setTrend(r ?? null);
    } catch (e) {
      setErr(String(e));
      setTrend(null);
    }
  }, [gameId, days]);

  useEffect(() => {
    void loadTrend();
  }, [loadTrend]);

  // 录入用的账号下拉：按当前游戏过滤
  const acctOptions = useMemo(
    () => (gameId == null ? accounts : accounts.filter((a) => a.game_id === gameId)),
    [accounts, gameId],
  );

  const series = useMemo(
    () =>
      (trend?.points ?? []).map((p, i) => ({
        x: i,
        y: view === 'cumulative' ? p.cumulative : p.daily,
        label: mdShort(p.date),
      })),
    [trend, view],
  );

  // —— 分账号对比：共享 X 轴标签（与 trend.points 对齐） ——
  const xLabels = useMemo(
    () => (trend?.points ?? []).map((p) => mdShort(p.date)),
    [trend],
  );

  // —— 分账号对比：每条账号线（颜色按账号在原始序列里的固定下标取，隐藏后颜色不乱跳） ——
  const accountSeries = useMemo(() => {
    const accs = trend?.accounts ?? [];
    return accs
      .map((s, i) => ({ s, i }))
      .filter(({ s }) => !hidden.has(s.account_id))
      .map(({ s, i }) => ({
        label: s.account_label,
        color: PALETTE[i % PALETTE.length],
        values: view === 'cumulative' ? s.cumulative : s.daily,
      }));
  }, [trend, view, hidden]);

  // 点击图例 → 隐藏/恢复某账号
  const toggleAcct = (id: number) => {
    setHidden((prev) => {
      const n = new Set(prev);
      if (n.has(id)) n.delete(id);
      else n.add(id);
      return n;
    });
  };

  // —— 手动录入提交 ——
  const doEntry = async () => {
    if (selAcct === '' || !date || !amount.trim()) {
      toast.warn('请填全：账号 / 日期 / 数量');
      return;
    }
    const amt = Number(amount);
    if (!Number.isFinite(amt)) {
      toast.warn('数量必须是数字');
      return;
    }
    if (amt < 0) {
      toast.warn('数量不能为负');
      return;
    }
    setEntryBusy(true);
    setEntryOk(null);
    try {
      await invoke('upsert_xingyuan', {
        req: {
          account_id: Number(selAcct),
          date,
          amount: amt,
          source: 'manual',
          note: note.trim() || null,
        },
      });
      const label = accounts.find((a) => a.id === Number(selAcct))?.label ?? '';
      setEntryOk(`已记录 ${label} ${date} 星元 ${amt}`);
      setAmount('');
      setNote('');
      toast.ok('星元已录入');
      void loadTrend();
    } catch (e) {
      toast.err(String(e));
    } finally {
      setEntryBusy(false);
    }
  };

  // —— 删除某账号某天的星元记录（录入录错了就删掉）——
  const doDelete = async () => {
    if (selAcct === '' || !date) {
      toast.warn('请先选账号、填日期，再删除那天的记录');
      return;
    }
    const label = accounts.find((a) => a.id === Number(selAcct))?.label ?? '';
    if (!window.confirm(`删除 ${label} ${date} 的星元记录？`)) return;
    setEntryBusy(true);
    try {
      const n = await invoke<number>('delete_xingyuan', {
        accountId: Number(selAcct),
        date,
      });
      setEntryOk(n > 0 ? `已删除 ${date} 的记录` : `${date} 本来就没有记录`);
      void loadTrend();
    } catch (e) {
      toast.err(String(e));
    } finally {
      setEntryBusy(false);
    }
  };
  const doPreview = async () => {
    if (!impText.trim()) return;
    setImpBusy(true);
    setImpErr(null);
    setImpResult(null);
    try {
      const r = await invoke<XingyuanImportPreview>('preview_xingyuan_import', {
        gameId,
        text: impText,
      });
      setImpPreview(r);
    } catch (e) {
      setImpErr(String(e));
      setImpPreview(null);
    } finally {
      setImpBusy(false);
    }
  };

  // —— 导入：提交 ——
  const doCommit = async () => {
    if (!impPreview) return;
    setImpBusy(true);
    setImpErr(null);
    try {
      const r = await invoke<XingyuanCommitResult>('commit_xingyuan_import', {
        gameId,
        text: impText,
        mode: impMode,
      });
      setImpResult(r);
      setImpPreview(null);
      toast.ok(`导入完成：写入 ${r.written} 条`);
      void loadTrend();
    } catch (e) {
      setImpErr(String(e));
    } finally {
      setImpBusy(false);
    }
  };

  const closeImport = () => {
    setImpText('');
    setImpPreview(null);
    setImpResult(null);
    setImpErr(null);
  };

  /**
   * ★ v4.86.0 导出台账（导入通道的另一半）
   * 只做导入不做导出的话，用户录了半年的日台账**拿不回来**。
   * 导出的 CSV 列与导入格式一致（账号标识, 日期, 数量），所以能原样再导回去。
   */
  const doExport = async (fmt: 'csv' | 'json') => {
    try {
      // 导出用 days=0（全部历史）：备份就该是完整的，不该被当前窗口切一刀
      const r = await invoke<XingyuanExport>('xingyuan_export', { gameId, days: 0 });
      if (!r || r.count === 0) {
        toast.warn('当前还没有星元记录，没什么可导出的');
        return;
      }
      const scope = gameTag ? `_${gameTag}` : '';
      let body: string;
      let ext: string;
      if (fmt === 'json') {
        body = JSON.stringify(r.rows, null, 2);
        ext = 'json';
      } else {
        const cell = (c: string) => `"${(c ?? '').replace(/"/g, '""')}"`;
        const head = ['account_label', 'date', 'amount', 'account_id', 'source', 'note'];
        body =
          '\uFEFF' +
          [head, ...r.rows.map((x) => [
            x.account_label, x.date, String(x.amount),
            String(x.account_id), x.source, x.note ?? '',
          ])]
            .map((row) => row.map(cell).join(','))
            .join('\r\n');
        ext = 'csv';
      }
      const blob = new Blob([body], {
        type: fmt === 'json' ? 'application/json;charset=utf-8' : 'text/csv;charset=utf-8',
      });
      downloadBlob(blob, `BrickDeck星元台账${scope}_${r.from}_${r.to === '9999-12-31' ? '全部' : r.to}.${ext}`);
      toast.ok(`已导出 ${r.count} 条（合计 ${fmtLocal(r.total_amount)} 星元）`);
    } catch (e) {
      toast.err('导出失败：' + String(e));
    }
  };

  const gameTag = tGame !== 0 ? games.find((g) => g.id === tGame)?.name_cn : null;

  return (
    <Card>
      <div className="tr-h">
        <span>星元趋势</span>
        <div className="tr-h-r">
          {gameTag && <Tag color={C.green}>{gameTag}</Tag>}
          {([
            { k: 7 as const, t: '7天' },
            { k: 30 as const, t: '30天' },
            { k: 90 as const, t: '90天' },
            { k: 0 as const, t: '全部' },
          ]).map((r) => (
            <button
              key={r.k}
              className={days === r.k ? 'hb-f on' : 'hb-f'}
              onClick={() => setDays(r.k)}
            >
              {r.t}
            </button>
          ))}
        </div>
      </div>

      {err ? (
        <Empty icon="⚠" title="星元趋势读取失败" desc={err} />
      ) : !trend || series.length === 0 ? (
        <Empty
          icon="◠"
          title="这个区间还没有星元记录"
          desc="星元来自你自己的录入 / 导入。先在下方「手动录入」记一天，或粘贴 CSV/JSON 一次性导入，攒够 3 天这里就会出现曲线。"
        />
      ) : (
        <>
          <div className="tr-stats">
            <Stat
              label={view === 'cumulative' ? '累计星元' : '本区间星元合计'}
              value={fmtLocal(trend.total_amount)}
              sub={view === 'cumulative' ? '截至最新一天' : `近 ${trend.days} 天有记录`}
              color={C.cyan}
              big
            />
            <Stat
              label="有记录的天数"
              value={`${trend.days}${trend.window_days > 0 ? ` / ${trend.window_days}` : ''}`}
              sub="只算真实记录过的日子"
            />
            <Stat
              label="最近一天"
              value={mdShort(trend.to)}
            />
          </div>

          <div className="tr-h-r" style={{ marginBottom: 6 }}>
            <span style={{ fontSize: 12, color: 'var(--dim)' }}>视角</span>
            <button
              className={by === 'total' ? 'hb-f on' : 'hb-f'}
              onClick={() => setBy('total')}
            >
              汇总
            </button>
            <button
              className={by === 'account' ? 'hb-f on' : 'hb-f'}
              onClick={() => setBy('account')}
            >
              分账号
            </button>
          </div>

          <div className="tr-h-r" style={{ marginBottom: 6 }}>
            <span style={{ fontSize: 12, color: 'var(--dim)' }}>
              {view === 'cumulative' ? '当前：累计星元' : '当前：每日星元（日增）'}
            </span>
            <button
              className={view === 'cumulative' ? 'hb-f on' : 'hb-f'}
              onClick={() => setView('cumulative')}
            >
              累计
            </button>
            <button
              className={view === 'daily' ? 'hb-f on' : 'hb-f'}
              onClick={() => setView('daily')}
            >
              日增
            </button>
          </div>

          {by === 'total' ? (
            <LineChart
              data={series}
              h={190}
              color={C.cyan}
              fmtY={(v) => fmtLocal(v)}
              yLabel={view === 'cumulative' ? '累计星元' : '当日星元'}
            />
          ) : (
            <>
              <MultiLineChart
                series={accountSeries}
                xLabels={xLabels}
                h={210}
                fmtY={(v) => fmtLocal(v)}
                yLabel={view === 'cumulative' ? '累计星元' : '当日星元'}
              />
              {/* ★ 图例：点击隐藏/恢复某账号，便于对比（如屏蔽摸鱼号看主力号） */}
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, marginTop: 8 }}>
                {(trend?.accounts ?? []).map((s, i) => {
                  const off = hidden.has(s.account_id);
                  return (
                    <button
                      key={s.account_id}
                      onClick={() => toggleAcct(s.account_id)}
                      title="点击隐藏 / 显示该账号"
                      style={{
                        display: 'inline-flex', alignItems: 'center', gap: 6, cursor: 'pointer',
                        background: 'transparent', border: '1px solid rgba(255,255,255,.12)',
                        borderRadius: 6, padding: '3px 8px', fontSize: 12,
                        color: off ? 'var(--dim2)' : 'var(--fg)',
                        textDecoration: off ? 'line-through' : 'none',
                      }}
                    >
                      <span
                        style={{
                          width: 10, height: 10, borderRadius: 2, display: 'inline-block',
                          background: off ? 'var(--dim2)' : PALETTE[i % PALETTE.length],
                        }}
                      />
                      {s.account_label}
                    </button>
                  );
                })}
              </div>
            </>
          )}

          <div className="tr-delta">
            {trend.days < trend.window_days && trend.window_days > 0 && (
              <span className="tr-delta-n">
                这 {trend.window_days} 天里只有 {trend.days} 天有记录 —— 没记录的日子<b>不按 0 计入</b>，
                也不补成 0 值点（补 0 会被误读成「那天没产出星元」）。
              </span>
            )}
            <span className="tr-delta-n">
              累计视图看总量增长，日增视图看每天的产出波动。两条线用同一份真实日期数据切换，不会算出两个数。
            </span>
          </div>
        </>
      )}

      {/* —— 手动录入 —— */}
      <div className="tb-panel" style={{ marginTop: 12 }}>
        <div className="imp-hd">手动录入（账号 · 日期 · 数量；同一天重复录入会覆盖）</div>
        <div className="tb-row" style={{ flexWrap: 'wrap' }}>
          <select
            className="tb-in"
            style={{ width: 200 }}
            value={selAcct}
            onChange={(e) => setSelAcct(e.target.value === '' ? '' : Number(e.target.value))}
            title="选择账号"
          >
            <option value="">选择账号…</option>
            {acctOptions.map((a) => (
              <option key={a.id} value={a.id}>{a.label}</option>
            ))}
          </select>
          {acctErr && (
            <span style={{ color: '#ffb4b4', fontSize: 12 }} title={acctErr}>
              账号列表加载失败
              <button className="tb-btn" style={{ marginLeft: 6 }} onClick={loadAccounts}>重试</button>
            </span>
          )}
          <input
            className="tb-in"
            style={{ width: 150 }}
            type="date"
            value={date}
            onChange={(e) => setDate(e.target.value)}
            title="选择日期"
          />
          <input
            className="tb-in"
            style={{ width: 120 }}
            inputMode="numeric"
            placeholder="星元数量"
            value={amount}
            onChange={(e) => setAmount(e.target.value)}
          />
          <input
            className="tb-in"
            style={{ width: 200 }}
            placeholder="备注·选填"
            value={note}
            onChange={(e) => setNote(e.target.value)}
          />
          <Btn kind="primary" onClick={doEntry} disabled={entryBusy}>
            {entryBusy ? '录入中…' : '录入'}
          </Btn>
          <Btn onClick={doDelete} disabled={entryBusy} title="删除上方所选账号 + 日期那天的星元记录">
            删除该日
          </Btn>
        </div>
        {entryOk && <div className="tb-ok" style={{ marginTop: 8 }}>{entryOk}</div>}
      </div>

      {/* —— 一次性导入 —— */}
      <div className="tb-panel" style={{ marginTop: 12 }}>
        <div className="tb-hint" style={{ marginBottom: 8 }}>
          粘贴 CSV 或 JSON，批量导入。格式：<br />
          <code className="tb-code">账号标识, 日期(YYYY-MM-DD), 星元数量</code>（账号标识 = 数字 id 或精确匹配的账号标签；分隔符容忍逗号 / 制表符 / 空格 / 中文逗号）<br />
          JSON：<code className="tb-code">[{'{'} "account_label":"…","date":"…","amount":100 {'}'}]</code><br />
          <b>解析不出 / 账号匹配不到的行会原样列出，绝不静默丢弃。</b>
        </div>
        <textarea
          className="tb-textarea"
          rows={5}
          placeholder={SAMPLE}
          value={impText}
          onChange={(e) => {
            setImpText(e.target.value);
            setImpPreview(null);
            setImpResult(null);
          }}
        />
        <div className="tb-row" style={{ marginTop: 8, flexWrap: 'wrap' }}>
          <select
            className="tb-in"
            style={{ width: 150 }}
            value={impMode}
            onChange={(e) => setImpMode(e.target.value as 'overwrite' | 'skip')}
            title="导入模式"
          >
            <option value="skip">模式：跳过已存在</option>
            <option value="overwrite">模式：覆盖已存在</option>
          </select>
          <Btn kind="primary" onClick={doPreview} disabled={impBusy || !impText.trim()}>
            预览解析
          </Btn>
          {impPreview && (
            <Btn onClick={doCommit} disabled={impBusy}>
              确认导入（{impPreview.rows.length} 行）
            </Btn>
          )}
          {impText && (
            <Btn onClick={closeImport}>清空</Btn>
          )}
        </div>

        {impErr && <div className="tb-err">解析失败：{impErr}</div>}

        {impPreview && (
          <div className="imp-prev">
            <div className="imp-hd">
              解析结果：{impPreview.rows.length} 行可导入
            </div>
            {impPreview.rows.map((l, i) => (
              <div key={i} className="imp-line">
                <span className="imp-acc">{l.account_label}</span>
                <span className="imp-chars">{l.date} · 星元 {l.amount}</span>
              </div>
            ))}
            {impPreview.skipped.length > 0 && (
              <div className="imp-skip">
                无法导入 {impPreview.skipped.length} 行：
                {impPreview.skipped.slice(0, 5).map((s, i) => (
                  <div key={i}>· {s}</div>
                ))}
                {impPreview.skipped.length > 5 && <div>… 其余 {impPreview.skipped.length - 5} 行省略</div>}
              </div>
            )}
          </div>
        )}

        {impResult && (
          <div className="imp-done">
            导入完成：写入 <b>{impResult.written}</b> 条
            {impResult.skipped_existing > 0 && ` · 跳过已存在 ${impResult.skipped_existing} 条`}
            {impResult.skipped.length > 0 && ` · 无法导入 ${impResult.skipped.length} 行`}
          </div>
        )}
      </div>

      {/* —— 导出（导入的另一半） —— */}
      <div className="tb-panel" style={{ marginTop: 12 }}>
        <div className="imp-hd">导出台账（备份 · 可再导回）</div>
        <div className="tb-hint" style={{ marginBottom: 8 }}>
          导出<b>全部历史</b>（不受上方窗口按钮影响 —— 备份就该是完整的）。
          CSV 的前三列就是导入格式（<code className="tb-code">账号标识, 日期, 数量</code>），
          所以这个文件能原样再导回去；<code className="tb-code">source</code> 与
          <code className="tb-code">note</code> 是导出才有的附加列，导入时忽略。
          {gameTag && <> 当前按「{gameTag}」过滤导出。</>}
        </div>
        <div className="tb-row" style={{ flexWrap: 'wrap' }}>
          <Btn onClick={() => void doExport('csv')}>导出 CSV</Btn>
          <Btn onClick={() => void doExport('json')}>导出 JSON</Btn>
        </div>
      </div>
    </Card>
  );
}

// 千分位（避免引入额外依赖；与 tokens.fmt 行为一致，但这里只处理整数星元）
function fmtLocal(n: number): string {
  if (!Number.isFinite(n)) return '—';
  return Math.round(n).toLocaleString('zh-CN');
}
