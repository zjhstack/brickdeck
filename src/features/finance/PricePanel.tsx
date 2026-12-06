// 物价台账 —— 什么时候出货、什么时候囤
//
// ⚠️ 只做手工记录。不自动抓价 —— 爬第三方站有法律风险，读游戏违反红线 R1，
//    两条路都不走。你在游戏里看到什么价就记什么价。
//
// ★ 为什么需要：
//   收益 = 产出 × 单价 − 成本。同一个材料赛季初和赛季末能差几倍。
//   "现在该不该出手"靠的是价格走势，不是单次记忆。
//
// ★ 一个刻意的设计：observed_at（你看到价格的时间）与 created_at（录入时间）分开。
//   你可能今天补录上周的价格 —— 那时录入时间是今天、观察时间是上周。
//   混为一谈会让走势图整体右移，读出错误的趋势。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, LoadFailed, Modal, Note, SectionTitle, Stat, Tag } from '../../design/ui';
// ★ v4.61.0：行情分析（跨区比价 + 涨跌告警）并入本页第二个视图
import { PriceAnalysisPanel } from './PriceAnalysisPanel';
import { LineChart } from '../../design/chart';
import { C, fmt } from '../../design/tokens';
import { toast } from '../../design/toast';
import { useLatestAsync } from '../../design/useLatestAsync';

type PriceItem = {
  item_code: string;
  item_name: string;
  latest_price: number;
  count: number;
  last_at: number;
};

/**
 * ★ v4.26.0 A2：编号表里的候选道具。
 *
 * 为什么要它：录入框是自由文本时，今天写「宝图」明天写「藏宝图」，物价就又碎片化了 ——
 * 这正是 A1 在任务数据里根治的那类问题的翻版。所以下拉只给登记过的**规范编号**，
 * 选中即写入规范 code，收益汇总（按规范编号查物价）才对得上号。
 *
 * `priceable=false` 的项（泛称 / 积分 / 外观 / 账绑）界面要明说"登记为不可折钱"，
 * 不能让人以为录了价就一定会出现在收益里。
 */
type CatalogItem = {
  code: string;
  name_cn: string;
  category: string | null;
  priceable: boolean;
  is_currency: boolean;
  note: string | null;
  latest_price: number | null;
  price_count: number;
  last_at: number | null;
};

const CAT_LABEL: Record<string, string> = {
  currency: '通货',
  container: '容器',
  material: '材料',
  equip: '装备',
  ticket: '门票',
  resource: '资源',
  score: '积分',
  cosmetic: '外观',
  aggregate: '泛称',
  cost: '开销',
};

type PriceRow = {
  id: number;
  price: number;
  unit: string | null;
  server_name: string | null;
  note: string | null;
  observed_at: number;
  change_pct: number | null;
};

function fmtDate(ms: number): string {
  const d = new Date(ms);
  return `${d.getMonth() + 1}/${d.getDate()}`;
}

export function PricePanel({ gameId }: { gameId: number }) {
  const [items, setItems] = useState<PriceItem[]>([]);
  // ★ v4.46.0：加载失败要留在主区域（否则 items 保持 [] 会永久显示「还没有记录任何价格」）
  const [err, setErr] = useState<string | null>(null);
  const [catalog, setCatalog] = useState<CatalogItem[]>([]);
  const [history, setHistory] = useState<PriceRow[]>([]);
  const [cur, setCur] = useState<string>('');
  const [loading, setLoading] = useState(true);
  const [showAdd, setShowAdd] = useState(false);
  // ★ v4.61.0：原「行情分析」是独立页签，但它读的就是本页的手工台账
  //   （price_records）做的派生聚合 —— 同源数据拆成两个入口，属职责不清。
  //   现并为本页的第二个视图，入口唯一，数据不动。
  const [view, setView] = useState<'ledger' | 'analysis'>('ledger');
  const [form, setForm] = useState({
    item_code: '',
    item_name: '',
    price: '',
    unit: '',
    server_name: '',
    note: '',
    observed_at: '',
  });

  const run = useLatestAsync();

  const loadItems = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const res = await run(() => invoke<PriceItem[]>('list_price_items', { gameId }), setItems);
    if (res === 'stale') return;
    // ★ v4.46.0：失败不只靠 toast（一闪而过）—— items 会保持 []，
    //   主区域就永久显示「还没有记录任何价格」，把读取失败说成了没录入。
    if (res === 'error') setErr('list_price_items 命令没有返回数据。');
    // ★ A2：候选清单来自编号表。加载失败**不打断**录入 ——
    //   下拉没了还能手填，但若因此整页报错，用户会以为功能坏了。
    try {
      setCatalog(await invoke<CatalogItem[]>('list_price_catalog', { gameId }));
    } catch {
      setCatalog([]);
    }
    setLoading(false);
  }, [gameId, run]);

  useEffect(() => { loadItems(); }, [loadItems]);

  const loadHistory = useCallback(async (code: string) => {
    setCur(code);
    if (!code) { setHistory([]); return; }
    try {
      setHistory(await invoke<PriceRow[]>('list_prices', { gameId, itemCode: code }));
    } catch (e) {
      toast.err(String(e));
    }
  }, [gameId]);

  const curItem = items.find((i) => i.item_code === cur) || null;

  const trend = useMemo(() => {
    if (history.length < 2) return null;
    const first = history[0].price;
    const last = history[history.length - 1].price;
    if (first <= 0) return null;
    return ((last - first) / first) * 100;
  }, [history]);

  const hi = useMemo(() => (history.length ? Math.max(...history.map((h) => h.price)) : 0), [history]);
  const lo = useMemo(() => (history.length ? Math.min(...history.map((h) => h.price)) : 0), [history]);

  const save = async () => {
    if (!form.item_name.trim()) { toast.warn('物品名不能为空'); return; }
    const p = Number(form.price);
    if (!Number.isFinite(p) || p < 0) { toast.warn('价格要是 ≥ 0 的数字'); return; }
    const code = form.item_code.trim() || form.item_name.trim();
    try {
      await invoke('add_price', {
        req: {
          game_id: gameId,
          item_code: code,
          item_name: form.item_name.trim(),
          price: Math.round(p),
          unit: form.unit.trim() || null,
          server_name: form.server_name.trim() || null,
          note: form.note.trim() || null,
          observed_at: form.observed_at ? new Date(form.observed_at).getTime() : null,
        },
      });
      toast.ok(`已记录 ${form.item_name.trim()} ${Math.round(p)}`);
      setShowAdd(false);
      setForm({ item_code: '', item_name: '', price: '', unit: '', server_name: '', note: '', observed_at: '' });
      loadItems();
      if (cur === code) loadHistory(code);
    } catch (e) { toast.err(String(e)); }
  };

  const del = async (id: number) => {
    try {
      await invoke('delete_price', { id });
      toast.ok('已删除');
      loadItems();
      if (cur) loadHistory(cur);
    } catch (e) { toast.err(String(e)); }
  };

  const edit = async (h: { id: number; price: number }) => {
    const raw = window.prompt('改成多少（游戏币单价）？', String(h.price));
    if (raw === null) return;
    const p = Number(raw);
    if (!Number.isFinite(p) || p < 0) { toast.err('要填非负数字'); return; }
    try {
      await invoke('update_price', { id: h.id, req: { price: Math.round(p) } });
      toast.ok('已更新');
      if (cur) loadHistory(cur);
    } catch (e) { toast.err(String(e)); }
  };

  const pick = (i: PriceItem) => {
    loadHistory(i.item_code);
    setForm({
      item_code: i.item_code, item_name: i.item_name, price: '',
      unit: '', server_name: '', note: '', observed_at: '',
    });
  };

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>物价台账</SectionTitle>
        <div className="tb-loading" role="status">加载中…</div>
      </div>
    );
  }

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="你在游戏里看到什么价就记什么价 —— 本工具不自动抓价"
        right={
          <>
            {/* 视图切换：台账 / 比价告警 */}
            <div className="seg" role="tablist">
              <button
                className={view === 'ledger' ? 'seg-i on' : 'seg-i'}
                type="button"
                onClick={() => setView('ledger')}
              >
                台账
              </button>
              <button
                className={view === 'analysis' ? 'seg-i on' : 'seg-i'}
                type="button"
                onClick={() => setView('analysis')}
              >
                比价告警
              </button>
            </div>
            <Btn onClick={loadItems}>刷新</Btn>
            <Btn kind="primary" onClick={() => { setForm({ item_code: '', item_name: '', price: '', unit: '', server_name: '', note: '', observed_at: '' }); setShowAdd(true); }}>
              ＋ 记一笔
            </Btn>
          </>
        }
      >
        物价台账
      </SectionTitle>

      <Note kind="warn">
        <b>不自动抓价。</b> 爬第三方站有法律风险，读游戏客户端违反红线 R1，两条路都不走。
        你在游戏里看到什么价，就在这里记什么价 —— 记够几次，走势自然出来。
      </Note>

      {/* ★ v4.61.0：view=analysis 走「行情分析」视图（原独立页签并入）；
          view=ledger 仍是原来的台账 + 走势。两个视图共用同一份 price_records。 */}
      {view === 'analysis' ? (
        <PriceAnalysisPanel gameId={gameId} />
      ) : err ? (
        <LoadFailed what="物价台账" err={err} onRetry={() => void loadItems()} />
      ) : items.length === 0 ? (
        <Empty
          icon="💰"
          title="还没有记录任何价格"
          desc="点「＋ 记一笔」开始。比如记下今天金币兑换比例、某个材料的单价。
                记满 3 次以上，这里就能看出涨跌，帮你判断该出货还是该囤。"
          action={<Btn kind="primary" onClick={() => setShowAdd(true)}>＋ 记一笔</Btn>}
        />
      ) : (
        <>
          <div className="tr-stats">
            <Stat label="已记录物品" value={fmt(items.length)} />
            <Stat label="总记录数" value={fmt(items.reduce((s, i) => s + i.count, 0))} />
            {curItem && <Stat label="当前最新价" value={fmt(curItem.latest_price)} color={C.cyan} />}
            {trend !== null && (
              <Stat
                label="首末涨跌"
                value={`${trend >= 0 ? '+' : ''}${trend.toFixed(1)}%`}
                color={trend >= 0 ? C.green : C.red}
              />
            )}
          </div>

          <div className="pr-wrap">
            {/* 左：物品列表 */}
            <div className="pr-list">
              {items.map((i) => (
                <button
                  key={i.item_code}
                  className={cur === i.item_code ? 'pr-i on' : 'pr-i'}
                  onClick={() => pick(i)}
                >
                  <span className="pr-i-n">{i.item_name}</span>
                  <span className="pr-i-p">{fmt(i.latest_price)}</span>
                  <span className="pr-i-c">{i.count} 条</span>
                </button>
              ))}
            </div>

            {/* 右：走势 */}
            <div className="pr-detail">
              {!cur ? (
                <div className="pr-empty">← 左边选一个物品看走势</div>
              ) : history.length < 2 ? (
                <div className="pr-empty">
                  只有 {history.length} 条记录，还画不出走势。
                  <div style={{ marginTop: 8 }}>
                    <Btn kind="primary" onClick={() => setShowAdd(true)}>再记一笔</Btn>
                  </div>
                </div>
              ) : (
                <Card>
                  <div className="pr-hd">
                    <span className="pr-hd-n">{curItem?.item_name}</span>
                    <div className="pr-hd-s">
                      <Tag color={C.green}>最高 {fmt(hi)}</Tag>
                      <Tag color={C.red}>最低 {fmt(lo)}</Tag>
                    </div>
                  </div>

                  <LineChart
                    data={history.map((h) => ({ x: h.observed_at, y: h.price }))}
                    color={trend !== null && trend >= 0 ? C.green : C.red}
                    h={140}
                    minPts={2}
                    fmtY={(v) => fmt(v)}
                  />

                  <div className="pr-xaxis">
                    <span>{fmtDate(history[0].observed_at)}</span>
                    <span>{fmtDate(history[history.length - 1].observed_at)}</span>
                  </div>

                  <div className="pr-hist">
                    {[...history].reverse().map((h) => (
                      <div key={h.id} className="pr-h">
                        <span className="pr-h-d">{fmtDate(h.observed_at)}</span>
                        <span className="pr-h-p">{fmt(h.price)}</span>
                        {h.change_pct !== null && (
                          <span
                            className="pr-h-c"
                            style={{ color: h.change_pct >= 0 ? C.green : C.red }}
                          >
                            {h.change_pct >= 0 ? '▲' : '▼'} {Math.abs(h.change_pct).toFixed(1)}%
                          </span>
                        )}
                        {h.note && <span className="pr-h-note">{h.note}</span>}
                        <button className="cd-op" onClick={() => edit(h)} title="就地改正这条记录">改</button>
                        <button className="cd-op danger" onClick={() => del(h.id)}>删</button>
                      </div>
                    ))}
                  </div>
                </Card>
              )}
            </div>
          </div>
        </>
      )}

      {showAdd && (
        <Modal
          title="记一笔价格"
          onClose={() => setShowAdd(false)}
          width={460}
          footer={
            <>
              <Btn onClick={() => setShowAdd(false)}>取消</Btn>
              <Btn kind="primary" onClick={save}>保存</Btn>
            </>
          }
        >
          <div className="qa">
            {catalog.length > 0 && (
              <label className="qa-row">
                <span className="qa-l">从编号表选</span>
                <select
                  className="tb-in"
                  value={form.item_code}
                  onChange={(e) => {
                    const it = catalog.find((x) => x.code === e.target.value) || null;
                    setForm({
                      ...form,
                      item_code: it ? it.code : '',
                      item_name: it ? it.name_cn : '',
                      unit: it && !it.is_currency ? '个' : form.unit,
                    });
                  }}
                >
                  <option value="">（不选，手写）</option>
                  {catalog.map((c) => (
                    <option key={c.code} value={c.code}>
                      {c.name_cn}（{CAT_LABEL[c.category ?? ''] ?? c.category ?? '未分类'}）
                      {c.priceable ? '' : ' · 不可折钱'}
                      {c.price_count > 0 ? ` · 已录 ${c.price_count} 条` : ''}
                    </option>
                  ))}
                </select>
              </label>
            )}
            {catalog.length > 0 && form.item_code && (
              <div className="qa-foot">
                {(() => {
                  const it = catalog.find((x) => x.code === form.item_code);
                  if (!it) return null;
                  return it.priceable
                    ? `已选规范编号 \`${it.code}\` —— 收益汇总会按这个编号查单价。`
                    : `⚠️ 编号表把它登记为「不可折钱」（${CAT_LABEL[it.category ?? ''] ?? it.category ?? '未分类'}）` +
                      `${it.note ? `：${it.note}` : ''}。录了价也不会自动计入收益金额 —— ` +
                      `如果你确认它可交易，应先把编号表里的 priceable 改成 true。`;
                })()}
              </div>
            )}
            <label className="qa-row">
              <span className="qa-l">物品名</span>
              <input
                className="tb-in"
                placeholder="如：金币 / 黑暗母矿 / 混沌石"
                value={form.item_name}
                onChange={(e) => setForm({ ...form, item_name: e.target.value })}
                autoFocus
              />
            </label>
            <div className="qa-grid">
              <label className="qa-row">
                <span className="qa-l">价格</span>
                <input
                  className="tb-in"
                  placeholder="0"
                  value={form.price}
                  onChange={(e) => setForm({ ...form, price: e.target.value })}
                  inputMode="numeric"
                />
              </label>
              <label className="qa-row">
                <span className="qa-l">单位</span>
                <input
                  className="tb-in"
                  placeholder="个 / 万 / 组"
                  value={form.unit}
                  onChange={(e) => setForm({ ...form, unit: e.target.value })}
                />
              </label>
            </div>
            <div className="qa-grid">
              <label className="qa-row">
                <span className="qa-l">区服</span>
                <input
                  className="tb-in"
                  placeholder="可留空"
                  value={form.server_name}
                  onChange={(e) => setForm({ ...form, server_name: e.target.value })}
                />
              </label>
              <label className="qa-row">
                <span className="qa-l">看到的时间</span>
                <input
                  className="tb-in"
                  type="date"
                  value={form.observed_at}
                  onChange={(e) => setForm({ ...form, observed_at: e.target.value })}
                  title="留空 = 现在。补录旧价格时填实际看到的那天"
                />
              </label>
            </div>
            <label className="qa-row">
              <span className="qa-l">备注</span>
              <input
                className="tb-in"
                placeholder="如：赛季末，出货窗口"
                value={form.note}
                onChange={(e) => setForm({ ...form, note: e.target.value })}
              />
            </label>
            <div className="qa-foot">
              「看到的时间」和「录入时间」是分开记的 —— 你今天补录上周的价格时，
              填上周那天的日期，走势才不会整体右移。
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
