// 攻略与搬砖方法库（v2.14.0）
// ══════════════════════════════════════════════════════════════
// 两个子页签：攻略条目 / 游戏更新
//
// ★ 本页最核心的设计：**每条资料都标可信度**。
//   种子内容由 AI 整理且未联网核实 → 全部是「AI整理·未核实」，
//   界面上显著标黄。用户核到官方/资料站来源后改成"已核实"，之后不会被覆盖
//   （seed 只在表为空时执行一次）。
//
//   为什么这么较真：搬砖攻略最怕"看起来权威但其实是错的"。
//   标错的代价是浪费几个小时甚至亏资源，留白反而安全。

import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useLatestAsync } from '../../design/useLatestAsync';
import { useDebouncedValue } from '../../design/useDebouncedValue';
import { toast } from '../../design/toast';
import { Btn, Card, Empty, Modal, SectionTitle, Stat, Tag } from '../../design/ui';

interface GuideRow {
  id: number;
  game_id: number;
  category: string;
  category_label: string;
  title: string;
  summary: string;
  body: string;
  location: string;
  source_url: string;
  source_type: string;
  source_label: string;
  confidence: string;
  tags: string;
  game_version: string;
  sort_order: number;
  created_at: number;
  updated_at: number;
}

interface UpdateRow {
  id: number;
  game_id: number;
  version: string;
  title: string;
  summary: string;
  body: string;
  impact: string;
  source_url: string;
  source_type: string;
  source_label: string;
  confidence: string;
  announced_at: number | null;
  recorded_at: number;
}

interface GuideStats {
  /** ★ v4.49.2：照抄后端口径 —— 这是**真实总数**（SQL COUNT(*)），不是列表长度。 */
  total: number;
  unverified: number;
  confirmed: number;
  /** 版本更新记录的**真实总数**。 */
  updates: number;
  /** 列表接口单次最多返回多少条；`total > list_limit` 时列表里只有一部分。 */
  list_limit: number;
}

interface CatView { code: string; label: string }

interface GuideDraft {
  id?: number;
  category: string;
  title: string;
  summary: string;
  body: string;
  location: string;
  source_url: string;
  source_type: string;
  confidence: string;
  tags: string;
  game_version: string;
}

interface UpdateDraft {
  id?: number;
  version: string;
  title: string;
  summary: string;
  body: string;
  impact: string;
  source_url: string;
  source_type: string;
  confidence: string;
  announced_at: string; // yyyy-mm-dd 或空
}


const EMPTY_GUIDE = (cat: string): GuideDraft => ({
  category: cat,
  title: '',
  summary: '',
  body: '',
  location: '',
  source_url: '',
  source_type: 'ai_unverified',
  confidence: 'unconfirmed',
  tags: '',
  game_version: '',
});

const EMPTY_UPDATE = (): UpdateDraft => ({
  version: '',
  title: '',
  summary: '',
  body: '',
  impact: '',
  source_url: '',
  source_type: 'ai_unverified',
  confidence: 'unconfirmed',
  announced_at: '',
});

/** 来源 → 颜色：未核实一律黄，已核实按来源分级 */
function sourceColor(code: string): string {
  if (code === 'ai_unverified') return '#FBBF24';
  if (code === 'official') return '#4ADE80';
  if (code === 'wiki') return '#22D3EE';
  if (code === 'media') return '#3B82F6';
  return '#A78BFA';
}

function fmtDate(ms: number | null): string {
  if (!ms) return '时间未确认';
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

/**
 * ★ v4.73.4：攻略条目列表抽成 memo 子组件。
 * 在上方搜索框（kw 受控 state）逐字输入时，GuideLibraryPanel 整体重渲染，
 * 但本列表只在 rows / expanded 变化时重渲染 —— 打字不会重绘几百张卡片。
 * 回调全部引用稳定（setExpanded / startEditGuide / removeGuide），memo 才有效。
 */
const GuideEntries = memo(function GuideEntries({
  rows,
  expanded,
  onToggleExpand,
  onEdit,
  onRemove,
}: {
  rows: GuideRow[];
  expanded: number | null;
  onToggleExpand: (id: number | null) => void;
  onEdit: (r: GuideRow) => void;
  onRemove: (id: number) => void;
}) {
  const grouped = useMemo(() => {
    const m = new Map<string, GuideRow[]>();
    for (const r of rows) {
      if (!m.has(r.category)) m.set(r.category, []);
      m.get(r.category)!.push(r);
    }
    return [...m.entries()];
  }, [rows]);

  return (
    <div className="gl-groups">
      {grouped.map(([c, list]) => (
        <section key={c} className="gl-group">
          <header className="gl-group-hd">
            <span className="gl-group-t">{list[0]?.category_label ?? c}</span>
            <span className="gl-group-n">{list.length} 条</span>
          </header>
          <div className="gl-cards">
            {list.map((r) => {
              const open = expanded === r.id;
              const unverified = r.confidence !== 'confirmed';
              return (
                <article key={r.id} className={unverified ? 'gl-card unverified' : 'gl-card'}>
                  <div className="gl-card-hd">
                    <h4 className="gl-title">{r.title}</h4>
                    <div className="gl-badges">
                      <Tag color={sourceColor(r.source_type)}>{r.source_label}</Tag>
                      {unverified && <Tag color="#FBBF24">待核实</Tag>}
                      {r.game_version && <Tag>{r.game_version}</Tag>}
                    </div>
                  </div>

                  {r.summary && <p className="gl-summary">{r.summary}</p>}

                  {r.location && (
                    <div className="gl-loc">
                      <span className="gl-loc-l">地点</span>
                      {r.location}
                    </div>
                  )}

                  {open && (
                    <>
                      {r.body && <div className="gl-body">{r.body}</div>}
                      {r.tags && (
                        <div className="gl-tags">
                          {r.tags.split(',').filter(Boolean).map((t) => (
                            <span key={t} className="gl-tag">{t.trim()}</span>
                          ))}
                        </div>
                      )}
                      {r.source_url ? (
                        <a className="gl-src" href={r.source_url} target="_blank" rel="noreferrer">
                          {r.source_url}
                        </a>
                      ) : (
                        <div className="gl-src none">这条没有来源链接 —— 记得核对后补上</div>
                      )}
                    </>
                  )}

                  <div className="gl-card-ops">
                    <button type="button" className="gl-op" onClick={() => onToggleExpand(open ? null : r.id)}>
                      {open ? '收起' : '展开详情'}
                    </button>
                    <button type="button" className="gl-op" onClick={() => onEdit(r)}>
                      编辑 / 标为已核实
                    </button>
                    <button type="button" className="gl-op danger" onClick={() => void onRemove(r.id)}>
                      删除
                    </button>
                  </div>
                </article>
              );
            })}
          </div>
        </section>
      ))}
    </div>
  );
});

/**
 * ★ v4.73.4：游戏更新列表同样抽成 memo 子组件（理由同上）。
 */
const UpdateList = memo(function UpdateList({
  updates,
  onEdit,
  onRemove,
}: {
  updates: UpdateRow[];
  onEdit: (u: UpdateRow) => void;
  onRemove: (id: number) => void;
}) {
  return (
    <div className="gl-upds">
      {updates.map((u) => (
        <article key={u.id} className={u.confidence !== 'confirmed' ? 'gl-upd unverified' : 'gl-upd'}>
          <div className="gl-upd-hd">
            <span className="gl-upd-date">{fmtDate(u.announced_at)}</span>
            <b className="gl-upd-title">{u.title}</b>
            {u.version && <Tag>{u.version}</Tag>}
            <Tag color={sourceColor(u.source_type)}>{u.source_label}</Tag>
          </div>
          {u.summary && <p className="gl-summary">{u.summary}</p>}
          {u.impact && (
            <div className="gl-impact">
              <span className="gl-impact-l">对搬砖的影响</span>
              {u.impact}
            </div>
          )}
          {u.body && <div className="gl-body">{u.body}</div>}
          <div className="gl-card-ops">
            <button type="button" className="gl-op" onClick={() => onEdit(u)}>
              编辑 / 补公布时间
            </button>
            <button type="button" className="gl-op danger" onClick={() => void onRemove(u.id)}>
              删除
            </button>
          </div>
        </article>
      ))}
    </div>
  );
});

export function GuideLibraryPanel({ gameId, gameName }: { gameId: number; gameName: string }) {
  const [sub, setSub] = useState<'entries' | 'updates'>('entries');
  const [cats, setCats] = useState<CatView[]>([]);
  const [srcs, setSrcs] = useState<CatView[]>([]);
  const [rows, setRows] = useState<GuideRow[]>([]);
  const [updates, setUpdates] = useState<UpdateRow[]>([]);
  const [stats, setStats] = useState<GuideStats | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);

  const [cat, setCat] = useState<string>('');
  const [conf, setConf] = useState<string>('');
  const [kw, setKw] = useState('');
  const [expanded, setExpanded] = useState<number | null>(null);

  const [guideDraft, setGuideDraft] = useState<GuideDraft | null>(null);
  const [updateDraft, setUpdateDraft] = useState<UpdateDraft | null>(null);
  const [saving, setSaving] = useState(false);

  const run = useLatestAsync();
  // ★ 防抖：kw 直接喂输入框（即时反馈），debouncedKw 才喂查询。
  //   否则每按一键就触发 list_guides + list_game_updates + guide_stats 三轮 IPC（详见 useDebouncedValue）。
  const debouncedKw = useDebouncedValue(kw, 250);
  // ★ v4.145.0：list_game_updates / guide_stats 的结果与搜索词无关，不该随 debouncedKw 重拉。
  //   记录上次拉 aux 的作用域，词变化但 gameId/cat/conf 没变时复用缓存数据。
  const auxScopeRef = useRef('');
  const auxCacheRef = useRef<{ updates: UpdateRow[]; stats: GuideStats | null }>({ updates: [], stats: null });

  const loadMeta = useCallback(async () => {
    try {
      const [c, s] = await invoke<[CatView[], CatView[]]>('guide_categories');
      setCats(c);
      setSrcs(s);
    } catch (e) {
      console.error(e);
      toast.err(`攻略分类与来源加载失败：${e}`);
    }
  }, []);

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const auxScope = `${gameId}|${cat}|${conf}`;
    const needAux = auxScopeRef.current !== auxScope;
    const res = await run(
      async () => {
        const guides = invoke<GuideRow[]>('list_guides', {
          gameId,
          category: cat || null,
          sourceType: null,
          confidence: conf || null,
          keyword: debouncedKw.trim() || null,
        });
        // ★ v4.145.0：与词无关的两路只在作用域变化时重拉；否则复用缓存（免去每键 3 路 IPC）。
        if (needAux) {
          const [g, u, st] = await Promise.all([
            guides,
            invoke<UpdateRow[]>('list_game_updates', { gameId, keyword: null }),
            invoke<GuideStats>('guide_stats', { gameId }),
          ]);
          auxScopeRef.current = auxScope;
          auxCacheRef.current = { updates: u, stats: st };
          return { g, u, st };
        }
        const g = await guides;
        return { g, u: auxCacheRef.current.updates, st: auxCacheRef.current.stats };
      },
      ({ g, u, st }) => {
        setRows(g);
        setUpdates(u);
        setStats(st);
      },
      // ★ v4.88.0：跨页签缓存键。切回攻略库页若在 60s 内，秒显上次结果再后台校正，
      //   消除切页签的 loading 闪烁。键含 gameId/cat/conf/关键词，口径与查询一致。
      `guide:${gameId}:${cat}:${conf}:${debouncedKw.trim()}`,
    );
    if (res === 'stale') return;
    if (res === 'error') {
      // ★ 显式错误态，绝不显示成"这个游戏没有攻略"
      setErr('攻略库加载失败');
      setRows([]);
      setUpdates([]);
      setStats(null);
      auxScopeRef.current = ''; // 失败后下次强制重拉 aux，不缓存错误
    }
    setLoading(false);
  }, [gameId, cat, conf, debouncedKw, run]);

  // ★ v4.73.4：用 ref 镜像最新的 load，让下方删除/编辑的回调能保持引用稳定（deps []），
  //   否则 load 随 kw 变化 → 回调引用跟着变 → 列表 memo 失效。
  const loadRef = useRef(load);
  loadRef.current = load;

  useEffect(() => { void loadMeta(); }, [loadMeta]);
  useEffect(() => { void load(); }, [load]);

  const saveGuide = async () => {
    if (!guideDraft) return;
    if (!guideDraft.title.trim()) {
      toast.warn('标题不能为空');
      return;
    }
    setSaving(true);
    try {
      await invoke('save_guide', { req: { ...guideDraft, game_id: gameId, sort_order: 0 } });
      toast.ok(guideDraft.id ? '已更新' : '已新增');
      setGuideDraft(null);
      await load();
    } catch (e) {
      toast.err(String(e));
    }
    setSaving(false);
  };

  const saveUpdate = async () => {
    if (!updateDraft) return;
    if (!updateDraft.title.trim()) {
      toast.warn('标题不能为空');
      return;
    }
    setSaving(true);
    try {
      // 日期转毫秒；留空就是 null —— 本项目不允许编造时间
      const at = updateDraft.announced_at.trim()
        ? new Date(`${updateDraft.announced_at.trim()}T00:00:00`).getTime()
        : null;
      await invoke('save_game_update', {
        req: {
          ...updateDraft,
          game_id: gameId,
          announced_at: at && !Number.isNaN(at) ? at : null,
        },
      });
      toast.ok(updateDraft.id ? '已更新' : '已记录');
      setUpdateDraft(null);
      await load();
    } catch (e) {
      toast.err(String(e));
    }
    setSaving(false);
  };

  /** 把一条攻略填进编辑弹窗（抽取出来，供列表 memo 复用稳定引用） */
  const startEditGuide = useCallback((r: GuideRow) => {
    setGuideDraft({
      id: r.id,
      category: r.category,
      title: r.title,
      summary: r.summary,
      body: r.body,
      location: r.location,
      source_url: r.source_url,
      source_type: r.source_type,
      confidence: r.confidence,
      tags: r.tags,
      game_version: r.game_version,
    });
  }, []);

  const removeGuide = useCallback(async (id: number) => {
    try {
      await invoke('delete_guide', { id });
      toast.ok('已删除');
      await loadRef.current();
    } catch (e) {
      toast.err(String(e));
    }
  }, []);

  const startEditUpdate = useCallback((u: UpdateRow) => {
    setUpdateDraft({
      id: u.id,
      version: u.version,
      title: u.title,
      summary: u.summary,
      body: u.body,
      impact: u.impact,
      source_url: u.source_url,
      source_type: u.source_type,
      confidence: u.confidence,
      announced_at: u.announced_at
        ? new Date(u.announced_at).toISOString().slice(0, 10)
        : '',
    });
  }, []);

  const removeUpdate = useCallback(async (id: number) => {
    try {
      await invoke('delete_game_update', { id });
      toast.ok('已删除');
      await loadRef.current();
    } catch (e) {
      toast.err(String(e));
    }
  }, []);


  const unverifiedRatio = stats && stats.total > 0 ? stats.unverified / stats.total : 0;
  /** ★ v4.22.0：已核实占比（0~100 的整数）。取整只为显示，进度条同样用它，避免文字与条对不上。 */
  const confirmedPct =
    stats && stats.total > 0 ? Math.round((stats.confirmed / stats.total) * 100) : 0;

  return (
    <div className="tb-wrap gl-wrap">
      <SectionTitle
        sub={`${gameName || '当前游戏'} · 装备搬取地点 / 获取途径 / 战力提升 / 搬砖方法 / 避坑`}
        right={
          <div className="ai-subtabs">
            <button type="button" className={sub === 'entries' ? 'ai-subtab on' : 'ai-subtab'} onClick={() => setSub('entries')}>
              攻略条目
            </button>
            <button type="button" className={sub === 'updates' ? 'ai-subtab on' : 'ai-subtab'} onClick={() => setSub('updates')}>
              游戏更新
            </button>
          </div>
        }
      >
        攻略库
      </SectionTitle>

      {stats && (
        <div className="tt-stats">
          {/*
            ★ v4.49.2：`条目总数` 现在取自 SQL COUNT(*)，是**真值**。
            此前它数的是列表长度，而列表自带 LIMIT 300 —— 超过上限时
            这里会永远显示 300，且上面「核实率」的分母也跟着错（字段名比含义大一圈）。
            另外：`total > list_limit` 时列表确实装不下，必须说清楚，
            否则用户会以为"总数 400、列表 300 条"是哪里算错了。
          */}
          <Stat
            label="条目总数"
            value={stats.total}
            sub={
              stats.total > stats.list_limit
                ? `列表单次最多列出 ${stats.list_limit} 条，超出的部分请用分类/关键词筛选`
                : undefined
            }
          />
          <Stat label="已核实" value={stats.confirmed} color="#4ADE80" />
          <Stat
            label="待核实"
            value={stats.unverified}
            color={stats.unverified > 0 ? '#FBBF24' : undefined}
            sub={unverifiedRatio > 0.5 ? '多数条目还没核对来源' : undefined}
          />
          <Stat label="更新记录" value={stats.updates} />
        </div>
      )}

      {/* ★ v4.22.0 美化 + 留白可见：把「核实进度」画出来。
          为什么要画：这个页面上「已核实 3 / 待核实 14」和「已核实 14 / 待核实 3」
          在纯数字上只是两个数字的位置换了一下，扫一眼很难区分；
          而这两块资料的可用度差着量级 —— 搬砖用的是"已核实"的那部分。
          进度条把「我现在能信多少」变成一眼可见的比例。 */}
      {stats && stats.total > 0 && (
        <div className="gl-cov">
          <div className="gl-cov-hd">
            <span className="gl-cov-t">资料核实进度</span>
            <span className="gl-cov-n">
              {stats.confirmed} / {stats.total}
              <em>{confirmedPct}%</em>
            </span>
          </div>
          <div className="gl-cov-track">
            <div className="gl-cov-fill" style={{ width: `${confirmedPct}%` }} />
          </div>
          <div className="gl-cov-ft">
            {confirmedPct === 0
              ? '还没有一条核对过来源 —— 全部按「待核实」对待。'
              : confirmedPct < 50
                ? '过半条目还没核对来源。用「编辑 / 标为已核实」逐条过一遍，比再看十篇攻略有用。'
                : confirmedPct < 100
                  ? '大部分已核对，剩下的多半是官方没公布的部分 —— 那部分留白是正常的。'
                  : '全部条目都已核对来源。'}
          </div>
        </div>
      )}

      {err && (
        <Card>
          <div className="tb-err">
            <b>{err}</b>
            <div className="gl-err-desc">已停在当前界面，不会自动跳转。</div>
            <Btn kind="primary" onClick={() => void load()}>重试</Btn>
          </div>
        </Card>
      )}

      {sub === 'entries' && (
        <>
          <Card>
            <div className="gl-toolbar">
              <div className="gl-cats">
                <button
                  type="button"
                  className={cat === '' ? 'gl-cat on' : 'gl-cat'}
                  onClick={() => setCat('')}
                >
                  全部
                </button>
                {cats.map((c) => (
                  <button
                    key={c.code}
                    type="button"
                    className={cat === c.code ? 'gl-cat on' : 'gl-cat'}
                    onClick={() => setCat(c.code)}
                  >
                    {c.label}
                  </button>
                ))}
              </div>
              <div className="gl-filters">
                <select value={conf} onChange={(e) => setConf(e.target.value)} title="按核实状态筛选">
                  <option value="">全部状态</option>
                  <option value="confirmed">只看已核实</option>
                  <option value="unconfirmed">只看待核实</option>
                </select>
                <input
                  className="gl-search"
                  placeholder="搜标题 / 地点 / 标签…"
                  value={kw}
                  onChange={(e) => setKw(e.target.value)}
                />
                <Btn kind="primary" onClick={() => setGuideDraft(EMPTY_GUIDE(cat || 'equip_spot'))}>
                  + 新增条目
                </Btn>
              </div>
            </div>
          </Card>

          {loading ? (
            <Card>正在读取攻略库…</Card>
          ) : rows.length === 0 ? (
            <Card>
              {/* ★ v4.22.0 留白可见：把「筛选筛空了」和「这块本来就还没补」分成两种说法。
                  以前两者共用同一句话，于是一个"因为搜索词打错而空"的界面
                  会被读成"这个游戏没资料"，反之亦然 —— 而这两种情况该做的事完全相反：
                  前者改筛选条件，后者要么自己补、要么承认"官方没公布"。
                  ★ 另外明确写一句"留白是允许的"：本项目的铁律是宁可留白也不编，
                    必须让用户知道"空"不等于"坏了"，否则下一个人会拿推测把它填满。 */}
              <Empty
                icon={err ? '⚠' : cat || conf || kw ? '⌕' : '◌'}
                title={
                  err
                    ? '没读到数据'
                    : cat || conf || kw
                      ? '这个筛选下没有条目'
                      : '这块资料还没补 —— 也可能是官方还没公布'
                }
                desc={
                  err
                    ? '先处理上面的错误。'
                    : cat || conf || kw
                      ? '换个分类、把状态选回"全部"，或清空搜索词试试。'
                      : '留白不一定是漏了：官方未发布清单（冒险岛怀旧服）、国服未上线（永恒之塔2）这类情况，' +
                        '我们会把原因写进「避坑与规则」分类，而不是拿推测值把它填满。' +
                        '若这款游戏确实有可核实的资料，就点下面的按钮自己加一条 —— 记得填来源链接。'
                }
                action={
                  <Btn kind="primary" onClick={() => setGuideDraft(EMPTY_GUIDE(cat || 'equip_spot'))}>
                    + 新增条目
                  </Btn>
                }
              />
            </Card>
          ) : (
            <GuideEntries
              rows={rows}
              expanded={expanded}
              onToggleExpand={setExpanded}
              onEdit={startEditGuide}
              onRemove={removeGuide}
            />
          )}
        </>
      )}

      {sub === 'updates' && (
        <>
          <Card>
            <div className="gl-toolbar">
              <div className="gl-upd-note">
                把「官方更新了什么」翻译成「对我搬砖有什么影响」。未确认公布时间的记录会排在最后，不会编个日期顶到前面。
              </div>
              <Btn kind="primary" onClick={() => setUpdateDraft(EMPTY_UPDATE())}>+ 记录更新</Btn>
            </div>
          </Card>

          {loading ? (
            <Card>正在读取…</Card>
          ) : updates.length === 0 ? (
            <Card>
              <Empty
                icon="◌"
                title="还没有更新记录"
                desc="每次大版本更新后记一条：改了什么、对产出有什么影响。半年后回头看，这是最有价值的部分。"
                action={<Btn kind="primary" onClick={() => setUpdateDraft(EMPTY_UPDATE())}>+ 记录更新</Btn>}
              />
            </Card>
          ) : (
            <UpdateList updates={updates} onEdit={startEditUpdate} onRemove={removeUpdate} />
          )}
        </>
      )}

      {/* ── 攻略编辑弹窗 ── */}
      {guideDraft && (
        <Modal
          title={guideDraft.id ? '编辑攻略条目' : '新增攻略条目'}
          onClose={() => setGuideDraft(null)}
          width={640}
          footer={
            <>
              <Btn kind="ghost" onClick={() => setGuideDraft(null)}>取消</Btn>
              <Btn kind="primary" disabled={saving} onClick={() => void saveGuide()}>
                {saving ? '保存中…' : '保存'}
              </Btn>
            </>
          }
        >
          <div className="gl-form">
            <label className="gl-f">
              <span>分类</span>
              <select value={guideDraft.category} onChange={(e) => setGuideDraft({ ...guideDraft, category: e.target.value })}>
                {cats.map((c) => <option key={c.code} value={c.code}>{c.label}</option>)}
              </select>
            </label>
            <label className="gl-f">
              <span>标题</span>
              <input value={guideDraft.title} onChange={(e) => setGuideDraft({ ...guideDraft, title: e.target.value })} placeholder="如：北荒战云日常产出与注意点" />
            </label>
            <label className="gl-f">
              <span>一句话结论</span>
              <input value={guideDraft.summary} onChange={(e) => setGuideDraft({ ...guideDraft, summary: e.target.value })} placeholder="列表页只显示这句话" />
            </label>
            <label className="gl-f">
              <span>具体地点</span>
              <input value={guideDraft.location} onChange={(e) => setGuideDraft({ ...guideDraft, location: e.target.value })} placeholder="地图 / 副本 / 活动名，没有就留空" />
            </label>
            <label className="gl-f">
              <span>详情</span>
              <textarea rows={6} value={guideDraft.body} onChange={(e) => setGuideDraft({ ...guideDraft, body: e.target.value })} placeholder="怎么做、注意什么。可以分行。" />
            </label>
            <div className="gl-f2">
              <label className="gl-f">
                <span>来源类型</span>
                <select value={guideDraft.source_type} onChange={(e) => setGuideDraft({ ...guideDraft, source_type: e.target.value })}>
                  {srcs.map((s) => <option key={s.code} value={s.code}>{s.label}</option>)}
                </select>
              </label>
              <label className="gl-f">
                <span>核实状态</span>
                <select value={guideDraft.confidence} onChange={(e) => setGuideDraft({ ...guideDraft, confidence: e.target.value })}>
                  <option value="unconfirmed">待核实</option>
                  <option value="confirmed">已核实</option>
                </select>
              </label>
            </div>
            <label className="gl-f">
              <span>来源链接</span>
              <input value={guideDraft.source_url} onChange={(e) => setGuideDraft({ ...guideDraft, source_url: e.target.value })} placeholder="https://…（核实用，没有就留空）" />
            </label>
            <div className="gl-f2">
              <label className="gl-f">
                <span>标签</span>
                <input value={guideDraft.tags} onChange={(e) => setGuideDraft({ ...guideDraft, tags: e.target.value })} placeholder="逗号分隔，如 装备,副本" />
              </label>
              <label className="gl-f">
                <span>对应版本</span>
                <input value={guideDraft.game_version} onChange={(e) => setGuideDraft({ ...guideDraft, game_version: e.target.value })} placeholder="可留空" />
              </label>
            </div>
            <div className="gl-form-tip">
              ★ 标记为「已核实」前请确实打开过来源 —— 界面会把待核实条目显著标黄，这是刻意设计：
              宁可让人看到"这条还没核实"，也不要让人以为它一定对。
            </div>
          </div>
        </Modal>
      )}

      {/* ── 更新记录弹窗 ── */}
      {updateDraft && (
        <Modal
          title={updateDraft.id ? '编辑更新记录' : '记录一次游戏更新'}
          onClose={() => setUpdateDraft(null)}
          width={640}
          footer={
            <>
              <Btn kind="ghost" onClick={() => setUpdateDraft(null)}>取消</Btn>
              <Btn kind="primary" disabled={saving} onClick={() => void saveUpdate()}>
                {saving ? '保存中…' : '保存'}
              </Btn>
            </>
          }
        >
          <div className="gl-form">
            <div className="gl-f2">
              <label className="gl-f">
                <span>版本号 / 资料片</span>
                <input value={updateDraft.version} onChange={(e) => setUpdateDraft({ ...updateDraft, version: e.target.value })} placeholder="可留空" />
              </label>
              <label className="gl-f">
                <span>公布/生效时间</span>
                <input type="date" value={updateDraft.announced_at} onChange={(e) => setUpdateDraft({ ...updateDraft, announced_at: e.target.value })} />
              </label>
            </div>
            <label className="gl-f">
              <span>标题</span>
              <input value={updateDraft.title} onChange={(e) => setUpdateDraft({ ...updateDraft, title: e.target.value })} placeholder="如：某副本掉落结构调整" />
            </label>
            <label className="gl-f">
              <span>一句话摘要</span>
              <input value={updateDraft.summary} onChange={(e) => setUpdateDraft({ ...updateDraft, summary: e.target.value })} />
            </label>
            <label className="gl-f">
              <span>★ 对搬砖的影响</span>
              <textarea rows={4} value={updateDraft.impact} onChange={(e) => setUpdateDraft({ ...updateDraft, impact: e.target.value })} placeholder="这条最重要：改完之后我该调整什么做法？" />
            </label>
            <label className="gl-f">
              <span>详细内容</span>
              <textarea rows={4} value={updateDraft.body} onChange={(e) => setUpdateDraft({ ...updateDraft, body: e.target.value })} />
            </label>
            <div className="gl-f2">
              <label className="gl-f">
                <span>来源类型</span>
                <select value={updateDraft.source_type} onChange={(e) => setUpdateDraft({ ...updateDraft, source_type: e.target.value })}>
                  {srcs.map((s) => <option key={s.code} value={s.code}>{s.label}</option>)}
                </select>
              </label>
              <label className="gl-f">
                <span>核实状态</span>
                <select value={updateDraft.confidence} onChange={(e) => setUpdateDraft({ ...updateDraft, confidence: e.target.value })}>
                  <option value="unconfirmed">待核实</option>
                  <option value="confirmed">已核实</option>
                </select>
              </label>
            </div>
            <label className="gl-f">
              <span>来源链接</span>
              <input value={updateDraft.source_url} onChange={(e) => setUpdateDraft({ ...updateDraft, source_url: e.target.value })} placeholder="https://…" />
            </label>
            <div className="gl-form-tip">
              ★ 公布时间不确定就留空 —— 留空会排到最后并显示「时间未确认」。
              编一个看起来合理的日期，比留空有害得多。
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
