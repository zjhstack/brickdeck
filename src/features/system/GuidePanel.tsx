// 攻略导航
//
// ★ 为什么不做 iframe 嵌入（用户原话："把网上的引导地图和工具镶入其中"）：
//
//   1. 技术上大多行不通。主流站点都设了 X-Frame-Options: SAMEORIGIN
//      或 CSP frame-ancestors，浏览器会**直接拒绝加载**。
//      这是对方主动禁止，不是我们偷懒——强行绕过属于违规。
//   2. 即使能嵌，合规也不干净。把别人的内容框进自己的界面，
//      视觉上像是本产品的功能，署名关系模糊。
//   3. 怀旧服周边第三方工具性质复杂（部分为私服配套），不宜内置。
//
// ★ 所以本页做的是两件正当的事：
//   (a) 收录检索中真实出现过的链接，并**标注来源权威性**——
//       营销号的收益数字一律提醒不可信，只有机制/流程部分可参考。
//   (b) **让你自己添加**。你常看的博主、地图站、工具，只有你知道。
//       本页本质是"攻略书签管理器"，链接存本地，不上传。
//
// ★ 打开方式：系统默认浏览器（window.open），不是在应用内嵌。
//   同时提供"复制链接"作为兜底。

import { useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

type Link = {
  id: string;
  game: string;
  title: string;
  url: string;
  kind: '官方' | '社区攻略' | '工具';
  authority: '中' | '低' | '未知';
  note: string;
  builtin: boolean;
};

// ── 内置链接 ────────────────────────────────────────────
// 全部为检索过程中真实出现过的地址，未使用推测 URL。
// authority 沿用检索返回的来源权威性评级。
//
// ★ v4.1.0 复核：为什么这份清单**不并进** `guide_entries` 表？
//   （初看像是"同一份东西写了两处"，实测后确认不是，故保留为常量。）
//   实测依据：`scripts/seed_guides.sql` 的 42 条里 `source_url` **全部是空串** ——
//   攻略库那 42 条记的是「怎么做」（方法 / 地点 / 避坑），属 `ai_unverified` 待核实知识；
//   而本清单记的是「去哪看」（带真实 URL 的外部书签）。
//   两者是不同性质的数据，且攻略库里**没有 URL 可读**。
//   结论：不合并。但**游戏清单必须只有一份**（见下方 games 状态），已从 games 表读。
const BUILTIN: Link[] = [
  // 冒险岛怀旧服
  {
    id: 'b-ms-1', game: '冒险岛怀旧服', kind: '社区攻略', authority: '中', builtin: true,
    title: '冒险岛怀旧服升级攻略详解（分职业 1-70 级）',
    url: 'https://m.18183.com/gonglue/202608/qrsl5qsl.html',
    note: '按冰雷法师/牧师/物理职业分别给出练级路线，含具体地图名。本软件 docs/17 的路线主要参考此类来源。',
  },
  {
    id: 'b-ms-2', game: '冒险岛怀旧服', kind: '社区攻略', authority: '低', builtin: true,
    title: '冒险岛079怀旧服 · 保姆级练级打金全攻略',
    url: 'https://www.toutiao.com/a7681956255157453364',
    note: '分阶段路线 + 打金点 + 挖矿。⚠️ 收益数字不可信，只看地点与流程。',
  },
  {
    id: 'b-ms-3', game: '冒险岛怀旧服', kind: '社区攻略', authority: '低', builtin: true,
    title: '冒险岛怪物图鉴掉落 & 刷取指南',
    url: 'https://www.guhive.com/speedrun/mxdgwtjdlampsqznxsmfwqbbbck/',
    note: '升级党/搬砖党两条路线分开写，含火龙掉卷轴、冰封雪域掉装备等具体点位。',
  },

  // DNF
  {
    id: 'b-dnf-1', game: 'DNF', kind: '社区攻略', authority: '中', builtin: true,
    title: '2026年9月DNF职业排行（含搬砖效率梯队）',
    url: 'https://www.guhive.com/speedrun/2026n9ydnfzypxzxclpmxsmzydtbzscx',
    note: '搬砖 T0：逐风者(风法)、帕拉丁、极诣·阿修罗。通关速度对比可参考。',
  },
  {
    id: 'b-dnf-2', game: 'DNF', kind: '社区攻略', authority: '中', builtin: true,
    title: '搬砖门槛与收益对照（17173）',
    url: 'https://dnf.17173.com/content/02032024/074000047.shtml',
    note: '名望门槛 vs 收益的对照表。注意：门槛会随版本上调，记得核对是否为最新版。',
  },
  {
    id: 'b-dnf-3', game: 'DNF', kind: '社区攻略', authority: '低', builtin: true,
    title: 'DNF搬砖哪个职业快（3DMGAME）',
    url: 'https://ol.3dmgame.com/gl/51903.html',
    note: '缔造者/帕拉丁/风法三职业简析。篇幅短，适合快速确认。',
  },

  // 梦幻西游 PC
  {
    id: 'b-mhxy-1', game: '梦幻西游PC', kind: '社区攻略', authority: '低', builtin: true,
    title: '2026梦幻西游搬砖攻略（电脑版·合规手动）',
    url: 'https://www.toutiao.com/a1859705559579784/',
    note: '选区/起号/每日流程/防封规则齐全。⚠️ 收益数字是营销号典型夸大，别信；防封铁律部分值得逐条看。',
  },

  // 火炬之光
  {
    id: 'b-tli-1', game: '火炬之光：无限', kind: '社区攻略', authority: '低', builtin: true,
    title: '火炬之光：无限 零基础搬砖指南（网易）',
    url: 'https://www.163.com/dy/article/KQOSPQKE0556F5EO.html',
    note: '开荒职业选择 + 模式别选错（独行模式无交易行、专家模式死亡即 over）+ 60-95级阶段目标。',
  },

  // 永恒之塔 2
  {
    id: 'b-aion2-1', game: '永恒之塔2', kind: '社区攻略', authority: '低', builtin: true,
    title: '《永恒之塔2》搬砖实测（克劳副本 / 采集 / 制作）',
    url: 'https://www.wz1580.com/3299.html',
    note: '克劳副本单刷、奥德变换木头套利、装备制作突变。⚠️ 收益数字严重夸大，只看"哪几种路径存在"。',
  },
];

// ★ v4.1.0：游戏清单**不再写死**。
//   原来这里是一份 7 款游戏的硬编码数组，而库里 `games` 表已经有 `name_cn` ——
//   两处各写一份必然会漂移。实测已经漂了：写死的清单里有「诛仙世界 / 流放之路2」，
//   而 BUILTIN 里**没有任何这两款的内置条目**（下拉里能选，却什么也筛不出来）。
//   现在改为从 `games` 表读，**一份来源**。新增游戏只加数据、不改前端。
//
//   读不到时保持空数组而不是退回写死清单 —— 退回写死等于把漂移藏起来。
//   下面的 UI 会明确说明「读不到游戏清单」，让问题可见。

const LS_KEY = 'brickdeck.guides.v1';

function loadCustom(): Link[] {
  try {
    const raw = localStorage.getItem(LS_KEY);
    if (!raw) return [];
    const arr = JSON.parse(raw);
    return Array.isArray(arr) ? arr : [];
  } catch {
    return [];
  }
}

export function GuidePanel() {
  const [custom, setCustom] = useState<Link[]>([]);
  const [filter, setFilter] = useState<string>('全部');
  const [adding, setAdding] = useState(false);
  // ★ 游戏清单来自后端 `list_games`（= games 表），不再写死
  const [games, setGames] = useState<string[]>([]);
  const [gamesErr, setGamesErr] = useState<string | null>(null);
  const [fGame, setFGame] = useState('');
  const [fTitle, setFTitle] = useState('');
  const [fUrl, setFUrl] = useState('');
  const [fNote, setFNote] = useState('');
  const [copied, setCopied] = useState<string | null>(null);
  const [addErr, setAddErr] = useState<string | null>(null);

  useEffect(() => { setCustom(loadCustom()); }, []);

  useEffect(() => {
    void (async () => {
      try {
        const r = await invoke<{ name_cn: string }[]>('list_games');
        const names = r.map((g) => g.name_cn).filter((n) => !!n);
        setGames(names);
        setFGame((cur) => cur || names[0] || '');
        setGamesErr(names.length === 0 ? '后端返回的游戏清单为空' : null);
      } catch (e) {
        setGamesErr(String(e));
      }
    })();
  }, []);

  const save = (next: Link[]) => {
    setCustom(next);
    try { localStorage.setItem(LS_KEY, JSON.stringify(next)); } catch { /* 忽略配额错误 */ }
  };

  const all = useMemo(
    () => [...BUILTIN, ...custom],
    [custom],
  );

  const shown = useMemo(
    () => (filter === '全部' ? all : all.filter((l) => l.game === filter)),
    [all, filter],
  );

  const open = (url: string) => {
    // 系统默认浏览器打开，不在应用内嵌。
    window.open(url, '_blank', 'noopener,noreferrer');
  };

  const copy = async (url: string, id: string) => {
    try {
      await navigator.clipboard.writeText(url);
      setCopied(id);
      setTimeout(() => setCopied(null), 1500);
    } catch {
      // 剪贴板不可用时提示手动复制
      window.prompt('复制这个链接：', url);
    }
  };

  const add = () => {
    const t = fTitle.trim();
    const u = fUrl.trim();
    // ★ 游戏为空时**不要静默 return** —— 用户点了保存却什么都没发生，
    //   会以为软件坏了。给出可读的原因（games 清单没读到时 fGame 就是空）。
    if (!fGame) { setAddErr('游戏清单还没读到，先重开本页或确认游戏已入库'); return; }
    if (!t || !u) { setAddErr('名称与网址都要填'); return; }
    setAddErr(null);
    const item: Link = {
      id: 'u-' + Date.now(),
      game: fGame,
      title: t,
      url: u.startsWith('http') ? u : 'https://' + u,
      kind: '工具',
      authority: '未知',
      note: fNote.trim() || '（自己添加的链接）',
      builtin: false,
    };
    save([...custom, item]);
    setFTitle(''); setFUrl(''); setFNote('');
    setAdding(false);
    setFilter(fGame);
  };

  const del = (id: string) => save(custom.filter((l) => l.id !== id));

  const authBadge = (a: Link['authority']) => {
    const cls = a === '中' ? 'gb-a mid' : a === '低' ? 'gb-a low' : 'gb-a unk';
    return <span className={cls}>来源权威性：{a}</span>;
  };

  return (
    <div className="tb-wrap">
      <div className="tb-head">
        <div>
          <h2 className="tb-title">攻略导航</h2>
          <div className="tb-sub">
            在<b>系统浏览器</b>打开，不内嵌。共 {all.length} 条（内置 {BUILTIN.length} + 自建 {custom.length}）
          </div>
        </div>
        <div className="hb-filters">
          <button className="hb-f primary" onClick={() => setAdding(true)}>+ 添加链接</button>
        </div>
      </div>

      <div className="tb-panel" style={{ marginBottom: 12 }}>
        <div className="tb-hint">
          <b>为什么不把网页直接嵌进来？</b><br />
          主流站点都设了 <code className="tb-code">X-Frame-Options: SAMEORIGIN</code> 或 CSP
          <code className="tb-code">frame-ancestors</code>，浏览器会<b>直接拒绝加载</b>——
          这是对方主动禁止，不是做不到。且把别人的内容框进自己界面，视觉上像本产品功能，署名关系模糊。<br />
          <b>更推荐的做法</b>：把你常看的博主、地图站、工具<b>添加到下面</b>，
          本页就是你的攻略书签夹（存本地，不上传）。
        </div>
      </div>

      <div className="hb-filters">
        <button className={filter === '全部' ? 'hb-f on' : 'hb-f'} onClick={() => setFilter('全部')}>全部</button>
        {games.map((g) => (
          <button key={g} className={filter === g ? 'hb-f on' : 'hb-f'} onClick={() => setFilter(g)}>
            {g}
          </button>
        ))}
      </div>

      {gamesErr && (
        <div className="tb-err" role="alert">
          读不到游戏清单（{gamesErr}）。下面的筛选与「添加链接」的游戏下拉会是空的 ——
          这是<b>取不到</b>，不是「没有游戏」。可点「添加链接」前先在设置里确认游戏已入库。
        </div>
      )}

      {adding && (
        <div className="tb-panel">
          <div className="tb-row">
            <select className="tb-in" style={{ width: 140 }} value={fGame} onChange={(e) => setFGame(e.target.value)}>
              {games.map((g) => <option key={g} value={g}>{g}</option>)}
            </select>
            <input className="tb-in" placeholder="名称（如：某某的地图工具）" value={fTitle} onChange={(e) => setFTitle(e.target.value)} />
            <input className="tb-in" placeholder="网址 https://..." value={fUrl} onChange={(e) => setFUrl(e.target.value)} />
          </div>
          <div className="tb-row" style={{ marginTop: 6 }}>
            <input className="tb-in" style={{ flex: 1 }} placeholder="备注（选填）" value={fNote} onChange={(e) => setFNote(e.target.value)} />
            <button className="tb-btn primary" onClick={add}>保存</button>
            <button className="tb-btn" onClick={() => { setAdding(false); setAddErr(null); }}>取消</button>
          </div>
          {addErr && <div className="tb-err" role="alert">{addErr}</div>}
        </div>
      )}

      {shown.length === 0 && (
        <div className="tb-empty">
          <div className="tb-empty-title">
            {filter === '全部' ? '还没有任何链接' : `「${filter}」还没有链接`}
          </div>
          <div className="tb-empty-desc">
            <b>内置链接只覆盖检索中真实出现过的来源</b>，没给出可用地址的一律不写推测 URL，
            所以多数游戏本来就没有内置条目（<b>不是加载失败</b>）。<br />
            你常看的攻略或工具，点右上角「添加链接」加进来即可 —— 存本地，不上传。
          </div>
        </div>
      )}

      <div className="gb-list">
        {shown.map((l) => (
          <div key={l.id} className="gb-card">
            <div className="gb-top">
              <span className="gb-game">{l.game}</span>
              <span className="gb-kind">{l.kind}</span>
              {authBadge(l.authority)}
              {!l.builtin && <span className="gb-a mine">自建</span>}
            </div>
            <div className="gb-title">{l.title}</div>
            <div className="gb-note">{l.note}</div>
            <div className="gb-url">{l.url}</div>
            <div className="gb-actions">
              <button className="tb-btn primary" onClick={() => open(l.url)}>在浏览器打开</button>
              <button className="tb-btn" onClick={() => copy(l.url, l.id)}>
                {copied === l.id ? '已复制' : '复制链接'}
              </button>
              {!l.builtin && <button className="tb-btn danger" onClick={() => del(l.id)}>删除</button>}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
