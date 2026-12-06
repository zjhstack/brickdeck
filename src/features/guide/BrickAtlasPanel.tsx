// ★ v4.90.0 搬砖图鉴（BrickAtlasPanel）
//
// 回答一个此前只能翻 Markdown 才能回答的问题：**某款游戏到底怎么搬砖** ——
// 类型、搬砖方式、主要产出、流通货币、常见交易平台、参考价格区间、收益与风险、数据来源与更新时间。
//
// ★ 与相邻页签的分工（别做重复入口）：
//   - 「金价行情」gold：抓**实时**挂牌价（DD373），是行情不是档案。
//   - 「交易猫参考」jym：第三方参考价快照。
//   - 「攻略库」glib：长文本攻略条目。
//   - 本页：每款游戏的**结构化档案**，用于横向比较「哪款值得进场」。
//
// ★ 数据纪律（后端 core/brick.rs 与迁移 0047 已钉死，这里负责**显示层**那一半）：
//   ① price_is_example=1 的价格必须显示「示例值」徽标，绝不能让人当成报价。
//   ② price_unit 是量纲。**跨量纲排序毫无意义** —— 按价格排序时只在同一 price_unit 内排，
//      不同量纲的排在后面，并在界面上说明（不静默给一个看起来"排好了"的假结果）。
//   ③ 收益区间 monthly_* 是量级参考，一律带上口径说明，不承诺。
//   ④ sources 的 type 分 official/platform/media/community，媒体口径显示成「媒体」，不冒充官方。
//
// ★ 性能：31 条档案全量返回后在前端过滤（数量级没必要做服务端分页）。
//   搜索走 useDebouncedValue（v4.88.0 同款防抖），列表用 useMemo，卡片 memo 化。

import { memo, useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Empty, LoadFailed, Modal, Note, SectionTitle, Skeleton, Stat, Tag } from '../../design/ui';
import { useLatestAsync } from '../../design/useLatestAsync';
import { useDebouncedValue } from '../../design/useDebouncedValue';
import { toast } from '../../design/toast';

interface Src { name: string; url: string; type: string; checked_at: string }
interface Pl { name: string; kind: string; url: string; note: string }
interface Item { k: string; d: string }

interface Profile {
  id: number;
  game_id: number;
  game_code: string;
  game_name: string;
  risk_level: string;
  genre: string;
  platform_os: string;
  methods: Item[];
  outputs: Item[];
  currency_name: string;
  currency_code: string;
  platforms: Pl[];
  price_low: number | null;
  price_high: number | null;
  price_unit: string;
  price_basis: string;
  price_is_example: boolean;
  monthly_low: number | null;
  monthly_high: number | null;
  monthly_basis: string;
  risk_note: string;
  sources: Src[];
  data_updated_at: string | null;
  note: string | null;
}

interface Stats {
  games_total: number;
  profiles_total: number;
  profiles_missing: number;
  price_example: number;
  price_sourced: number;
}

const RISK_COLOR: Record<string, string> = {
  low: '#34D399',
  medium: '#FBBF24',
  high: '#FB923C',
  critical: '#F87171',
};
const RISK_LABEL: Record<string, string> = {
  low: '低风险',
  medium: '中风险',
  high: '高风险',
  critical: '极高风险',
};
const PLAT_KIND_LABEL: Record<string, string> = {
  official: '官方',
  steam: 'Steam 市场',
  third_party: '第三方平台',
  community: '社区',
};
const SRC_TYPE_LABEL: Record<string, string> = {
  official: '官方',
  platform: '平台',
  media: '媒体',
  community: '社区',
};

const fmtRange = (a: number | null, b: number | null, unit: string) => {
  if (a === null || b === null) return '未采集';
  const f = (n: number) => (n >= 100 ? String(Math.round(n)) : String(n));
  return `${f(a)} ~ ${f(b)} ${unit}`;
};

/** 价格排序键：★ 只在同一量纲内可比，不同量纲一律沉到最后（不制造假排序） */
function priceSortKey(p: Profile, unit: string): number {
  if (p.price_unit !== unit || p.price_high === null) return Number.NEGATIVE_INFINITY;
  return p.price_high;
}

const ProfileCard = memo(function ProfileCard({
  p,
  open,
  onToggle,
  onEdit,
  onDelete,
}: {
  p: Profile;
  open: boolean;
  onToggle: (id: number) => void;
  onEdit: (p: Profile) => void;
  onDelete: (p: Profile) => void;
}) {
  return (
    <div className={`ba-card${open ? ' ba-card-open' : ''}`}>
      <div className="ba-card-hd" onClick={() => onToggle(p.game_id)} role="button" tabIndex={0}
        onKeyDown={(e) => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); onToggle(p.game_id); } }}>
        <div className="ba-card-t">
          <span className="ba-name">{p.game_name}</span>
          <span className="ba-code">{p.game_code}</span>
        </div>
        <div className="ba-card-meta">
          <span className="ba-genre">{p.genre}</span>
          <Tag color={RISK_COLOR[p.risk_level]} title={`风险等级：${RISK_LABEL[p.risk_level] ?? p.risk_level}`}>
            {RISK_LABEL[p.risk_level] ?? p.risk_level}
          </Tag>
          <span className="ba-arrow">{open ? '▾' : '▸'}</span>
        </div>
      </div>

      <div className="ba-kv">
        <div className="ba-kv-r">
          <span className="ba-k">流通货币</span>
          <span className="ba-v">{p.currency_name || '—'}{p.currency_code ? `（${p.currency_code}）` : ''}</span>
        </div>
        <div className="ba-kv-r">
          <span className="ba-k">参考价格</span>
          <span className="ba-v">
            {fmtRange(p.price_low, p.price_high, p.price_unit)}
            {p.price_low !== null && (
              <Tag
                color={p.price_is_example ? '#FBBF24' : '#34D399'}
                title={p.price_basis}
              >
                {p.price_is_example ? '示例值' : '有来源'}
              </Tag>
            )}
          </span>
        </div>
        <div className="ba-kv-r">
          <span className="ba-k">月收益量级</span>
          <span className="ba-v">
            {p.monthly_low === null ? '未采集' : `${Math.round(p.monthly_low)} ~ ${Math.round(p.monthly_high ?? 0)} 元/月`}
          </span>
        </div>
      </div>

      {open && (
        <div className="ba-detail">
          <div className="ba-sec">
            <div className="ba-sec-t">搬砖方式</div>
            <div className="ba-chips">
              {p.methods.length === 0 && <span className="ba-dim">未采集</span>}
              {p.methods.map((m, i) => (
                <span key={i} className="ba-chip" title={m.d}>{m.k}</span>
              ))}
            </div>
            <ul className="ba-ul">
              {p.methods.map((m, i) => <li key={i}><b>{m.k}</b>：{m.d}</li>)}
            </ul>
          </div>

          <div className="ba-sec">
            <div className="ba-sec-t">主要产出</div>
            <ul className="ba-ul">
              {p.outputs.length === 0 && <li className="ba-dim">未采集</li>}
              {p.outputs.map((o, i) => <li key={i}><b>{o.k}</b>：{o.d}</li>)}
            </ul>
          </div>

          <div className="ba-sec">
            <div className="ba-sec-t">常见交易平台</div>
            <ul className="ba-ul">
              {p.platforms.length === 0 && <li className="ba-dim">未采集</li>}
              {p.platforms.map((pl, i) => (
                <li key={i}>
                  {pl.url ? (
                    <a className="ba-link" href={pl.url} target="_blank" rel="noreferrer">{pl.name}</a>
                  ) : (
                    <b>{pl.name}</b>
                  )}
                  <Tag color="#7DD3FC" title={pl.note}>{PLAT_KIND_LABEL[pl.kind] ?? pl.kind}</Tag>
                  {pl.note && <span className="ba-dim"> {pl.note}</span>}
                </li>
              ))}
            </ul>
          </div>

          {p.monthly_basis && (
            <div className="ba-sec">
              <div className="ba-sec-t">收益口径</div>
              <div className="ba-dim">{p.monthly_basis}</div>
            </div>
          )}

          <div className="ba-sec">
            <div className="ba-sec-t">风险提示</div>
            <div className="ba-risk">{p.risk_note || '（未评估）'}</div>
          </div>

          {p.price_basis && (
            <div className="ba-sec">
              <div className="ba-sec-t">价格口径</div>
              <div className="ba-dim">{p.price_basis}</div>
            </div>
          )}

          <div className="ba-sec">
            <div className="ba-sec-t">数据来源与核实时间</div>
            <ul className="ba-ul">
              {p.sources.map((s, i) => (
                <li key={i}>
                  <Tag color={s.type === 'official' ? '#34D399' : s.type === 'media' ? '#FBBF24' : '#7DD3FC'}>
                    {SRC_TYPE_LABEL[s.type] ?? s.type}
                  </Tag>{' '}
                  {s.url ? <a className="ba-link" href={s.url} target="_blank" rel="noreferrer">{s.name}</a> : s.name}
                  {s.checked_at && <span className="ba-dim"> · 核实于 {s.checked_at}</span>}
                </li>
              ))}
            </ul>
            <div className="ba-dim">档案更新：{p.data_updated_at || '—'}</div>
          </div>

          {p.note && <div className="ba-note">{p.note}</div>}

          <div className="ba-ops">
            <Btn onClick={() => onEdit(p)}>编辑档案</Btn>
            <Btn kind="danger" onClick={() => onDelete(p)}>删除档案</Btn>
          </div>
        </div>
      )}
    </div>
  );
});

export function BrickAtlasPanel() {
  const run = useLatestAsync();
  const [items, setItems] = useState<Profile[]>([]);
  const [stats, setStats] = useState<Stats | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);

  const [kw, setKw] = useState('');
  const dKw = useDebouncedValue(kw, 200);
  const [risk, setRisk] = useState('');
  const [platKind, setPlatKind] = useState('');
  const [priceKind, setPriceKind] = useState('');
  const [genre, setGenre] = useState('');
  const [sort, setSort] = useState<'name' | 'price' | 'monthly' | 'updated'>('name');
  const [open, setOpen] = useState<Set<number>>(new Set());

  const [editing, setEditing] = useState<Profile | null>(null);
  const [form, setForm] = useState<{
    price_low: string; price_high: string; price_unit: string; price_basis: string;
    price_is_example: boolean; monthly_low: string; monthly_high: string;
    monthly_basis: string; risk_note: string; note: string;
  } | null>(null);

  const load = useCallback(async () => {
    const r = await run(
      async () => {
        const [list, st] = await Promise.all([
          invoke<Profile[]>('list_brick_profiles'),
          invoke<Stats>('brick_profile_stats'),
        ]);
        return { list, st };
      },
      (v) => {
        setItems(v.list);
        setStats(v.st);
        setErr(null);
      },
      'brick:atlas',
    );
    if (r === 'stale') return;
    if (r === 'error') setErr('档案或统计命令返回失败');
    setLoading(false);
  }, [run]);

  useEffect(() => { void load(); }, [load]);

  // ── 筛选与排序（31 条量级，全部在前端做，不发 IPC）──
  const genres = useMemo(() => {
    const s = new Set<string>();
    items.forEach((p) => { if (p.genre) s.add(p.genre.split('（')[0]); });
    return [...s].sort();
  }, [items]);

  const view = useMemo(() => {
    const k = dKw.trim().toLowerCase();
    let out = items.filter((p) => {
      if (risk && p.risk_level !== risk) return false;
      if (platKind && !p.platforms.some((pl) => pl.kind === platKind)) return false;
      if (priceKind === 'example' && !p.price_is_example) return false;
      if (priceKind === 'sourced' && p.price_is_example) return false;
      if (genre && !p.genre.startsWith(genre)) return false;
      if (!k) return true;
      const hay = [
        p.game_name, p.game_code, p.genre, p.platform_os,
        p.currency_name, p.currency_code,
        ...p.methods.map((m) => `${m.k}${m.d}`),
        ...p.outputs.map((o) => `${o.k}${o.d}`),
        ...p.platforms.map((pl) => pl.name),
      ].join(' ').toLowerCase();
      return hay.includes(k);
    });

    const byName = (a: Profile, b: Profile) => a.game_name.localeCompare(b.game_name, 'zh-CN');
    if (sort === 'name') out = [...out].sort(byName);
    else if (sort === 'monthly') {
      out = [...out].sort((a, b) => (b.monthly_high ?? -1) - (a.monthly_high ?? -1));
    } else if (sort === 'updated') {
      out = [...out].sort((a, b) => (b.data_updated_at ?? '').localeCompare(a.data_updated_at ?? ''));
    } else {
      // ★ 价格排序：只在**同一量纲**内排（见文件头纪律 ②）
      const units = new Map<string, number>();
      out.forEach((p) => { if (p.price_unit) units.set(p.price_unit, (units.get(p.price_unit) ?? 0) + 1); });
      let mainUnit = '';
      let max = 0;
      units.forEach((n, u) => { if (n > max) { max = n; mainUnit = u; } });
      out = [...out].sort((a, b) => {
        const d = priceSortKey(b, mainUnit) - priceSortKey(a, mainUnit);
        return d !== 0 ? d : byName(a, b);
      });
    }
    return out;
  }, [items, dKw, risk, platKind, priceKind, genre, sort]);

  const toggle = useCallback((id: number) => {
    setOpen((prev) => {
      const n = new Set(prev);
      if (n.has(id)) n.delete(id); else n.add(id);
      return n;
    });
  }, []);

  const openEdit = useCallback(async (p: Profile) => {
    // 编辑前重新拉一次单条（get_brick_profile），避免拿着列表里的旧值改
    try {
      const fresh = await invoke<Profile | null>('get_brick_profile', { gameId: p.game_id });
      const t = fresh ?? p;
      setEditing(t);
      setForm({
        price_low: t.price_low === null ? '' : String(t.price_low),
        price_high: t.price_high === null ? '' : String(t.price_high),
        price_unit: t.price_unit,
        price_basis: t.price_basis,
        price_is_example: t.price_is_example,
        monthly_low: t.monthly_low === null ? '' : String(t.monthly_low),
        monthly_high: t.monthly_high === null ? '' : String(t.monthly_high),
        monthly_basis: t.monthly_basis,
        risk_note: t.risk_note,
        note: t.note ?? '',
      });
    } catch (e: any) {
      toast.err(typeof e === 'string' ? e : String(e));
    }
  }, []);

  const save = useCallback(async () => {
    if (!editing || !form) return;
    const num = (s: string) => (s.trim() === '' ? null : Number(s));
    try {
      await invoke<number>('upsert_brick_profile', {
        req: {
          game_id: editing.game_id,
          price_low: num(form.price_low),
          price_high: num(form.price_high),
          price_unit: form.price_unit,
          price_basis: form.price_basis,
          price_is_example: form.price_is_example,
          monthly_low: num(form.monthly_low),
          monthly_high: num(form.monthly_high),
          monthly_basis: form.monthly_basis,
          risk_note: form.risk_note,
          note: form.note,
          data_updated_at: new Date().toISOString().slice(0, 10),
        },
      });
      toast.ok('档案已保存');
      setEditing(null);
      setForm(null);
      await load();
    } catch (e: any) {
      toast.err(typeof e === 'string' ? e : String(e));
    }
  }, [editing, form, load]);

  const remove = useCallback(async (p: Profile) => {
    if (!confirm(`删除「${p.game_name}」的搬砖档案？（游戏本身不会被删除）`)) return;
    try {
      await invoke<boolean>('delete_brick_profile', { gameId: p.game_id });
      toast.ok('档案已删除');
      await load();
    } catch (e: any) {
      toast.err(typeof e === 'string' ? e : String(e));
    }
  }, [load]);

  if (err) return <LoadFailed what="搬砖图鉴" err={err} onRetry={() => void load()} />;

  return (
    <div className="ui-card">
      <SectionTitle
        sub={
          stats
            ? `共 ${stats.games_total} 款游戏 · 已建档 ${stats.profiles_total} 款（缺 ${stats.profiles_missing} 款）· 有来源价格 ${stats.price_sourced} 条 / 示例值 ${stats.price_example} 条`
            : '加载中…'
        }
        right={<span className="ui-tag">只读 · 可编辑档案</span>}
      >
        搬砖图鉴
      </SectionTitle>

      <Note kind="warn">
        <b>价格不是报价</b>：标「示例值」的区间是<b>没有实时来源</b>的量级参考，绝不能当成交价看；
        标「有来源」的来自媒体/社区公开口径（非官方报价）。实时金价请去「金价行情」页实抓。
        收益区间同理，是量级参考，<b>不是承诺</b>。
      </Note>

      {stats && (
        <div className="ui-stat ba-stats">
          <Stat label="游戏总数" value={stats.games_total} />
          <Stat label="已建档" value={stats.profiles_total} />
          <Stat label="待补档案" value={stats.profiles_missing} color={stats.profiles_missing > 0 ? '#FBBF24' : undefined} />
          <Stat label="有来源价格" value={stats.price_sourced} color="#34D399" />
          <Stat label="示例值价格" value={stats.price_example} color="#FBBF24" />
        </div>
      )}

      <div className="ba-bar">
        <input
          className="ba-input"
          placeholder="搜游戏名 / 类型 / 搬砖方式 / 产出 / 货币 / 平台"
          value={kw}
          onChange={(e) => setKw(e.target.value)}
          aria-label="搜索搬砖档案"
        />
        <select className="ba-sel" value={risk} onChange={(e) => setRisk(e.target.value)} aria-label="按风险筛选">
          <option value="">全部风险</option>
          <option value="low">低风险</option>
          <option value="medium">中风险</option>
          <option value="high">高风险</option>
          <option value="critical">极高风险</option>
        </select>
        <select className="ba-sel" value={platKind} onChange={(e) => setPlatKind(e.target.value)} aria-label="按平台类型筛选">
          <option value="">全部平台</option>
          <option value="official">官方渠道</option>
          <option value="steam">Steam 市场</option>
          <option value="third_party">第三方平台</option>
          <option value="community">社区站</option>
        </select>
        <select className="ba-sel" value={priceKind} onChange={(e) => setPriceKind(e.target.value)} aria-label="按价格口径筛选">
          <option value="">全部价格口径</option>
          <option value="sourced">有可核查来源</option>
          <option value="example">示例值</option>
        </select>
        <select className="ba-sel" value={genre} onChange={(e) => setGenre(e.target.value)} aria-label="按类型筛选">
          <option value="">全部类型</option>
          {genres.map((g) => <option key={g} value={g}>{g}</option>)}
        </select>
        <select className="ba-sel" value={sort} onChange={(e) => setSort(e.target.value as any)} aria-label="排序方式">
          <option value="name">按名称</option>
          <option value="price">按参考价格（同量纲）</option>
          <option value="monthly">按月收益量级</option>
          <option value="updated">按核实时间</option>
        </select>
      </div>
      <div className="ba-count">
        匹配 {view.length} / {items.length} 条
        {sort === 'price' && <span className="ba-dim"> · 价格只在同量纲内排序（跨量纲不可比）</span>}
      </div>

      {loading ? (
        <Skeleton rows={6} h={64} />
      ) : view.length === 0 ? (
        <Empty icon="◌" title="没有匹配的档案" desc="换个关键词，或把筛选条件清空试试" />
      ) : (
        <div className="ba-grid">
          {view.map((p) => (
            <ProfileCard
              key={p.game_id}
              p={p}
              open={open.has(p.game_id)}
              onToggle={toggle}
              onEdit={(x) => void openEdit(x)}
              onDelete={(x) => void remove(x)}
            />
          ))}
        </div>
      )}

      {editing && form && (
        <Modal
          title={`编辑档案 · ${editing.game_name}`}
          onClose={() => { setEditing(null); setForm(null); }}
          width={640}
          footer={
            <>
              <Btn onClick={() => { setEditing(null); setForm(null); }}>取消</Btn>
              <Btn kind="primary" onClick={() => void save()}>保存</Btn>
            </>
          }
        >
          <div className="ba-form">
            <label className="ba-fld">
              <span>参考价格下限</span>
              <input className="ba-input" value={form.price_low} onChange={(e) => setForm({ ...form, price_low: e.target.value })} inputMode="decimal" />
            </label>
            <label className="ba-fld">
              <span>参考价格上限</span>
              <input className="ba-input" value={form.price_high} onChange={(e) => setForm({ ...form, price_high: e.target.value })} inputMode="decimal" />
            </label>
            <label className="ba-fld">
              <span>量纲（必填，如 元/万金）</span>
              <input className="ba-input" value={form.price_unit} onChange={(e) => setForm({ ...form, price_unit: e.target.value })} />
            </label>
            <label className="ba-fld ba-fld-full">
              <span>价格口径（来源与时间）</span>
              <input className="ba-input" value={form.price_basis} onChange={(e) => setForm({ ...form, price_basis: e.target.value })} />
            </label>
            <label className="ba-fld">
              <span>月收益下限（元）</span>
              <input className="ba-input" value={form.monthly_low} onChange={(e) => setForm({ ...form, monthly_low: e.target.value })} inputMode="numeric" />
            </label>
            <label className="ba-fld">
              <span>月收益上限（元）</span>
              <input className="ba-input" value={form.monthly_high} onChange={(e) => setForm({ ...form, monthly_high: e.target.value })} inputMode="numeric" />
            </label>
            <label className="ba-fld ba-fld-full">
              <span>收益口径（兼职/全职/多开档位）</span>
              <input className="ba-input" value={form.monthly_basis} onChange={(e) => setForm({ ...form, monthly_basis: e.target.value })} />
            </label>
            <label className="ba-fld ba-fld-full">
              <span>风险提示</span>
              <textarea className="ba-input ba-ta" rows={3} value={form.risk_note} onChange={(e) => setForm({ ...form, risk_note: e.target.value })} />
            </label>
            <label className="ba-fld ba-fld-full">
              <span>备注</span>
              <textarea className="ba-input ba-ta" rows={2} value={form.note} onChange={(e) => setForm({ ...form, note: e.target.value })} />
            </label>
            <label className="ba-fld ba-fld-full ba-check">
              <input type="checkbox" checked={form.price_is_example} onChange={(e) => setForm({ ...form, price_is_example: e.target.checked })} />
              <span>价格是<b>示例值</b>（没有实时来源 —— 勾上后界面会显著标注，别为了好看取消勾选）</span>
            </label>
          </div>
          <div className="ba-dim">保存后「档案更新」日期自动写为今天；游戏主数据不会被改动。</div>
        </Modal>
      )}
    </div>
  );
}
