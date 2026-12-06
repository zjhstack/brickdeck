// ★ v4.155.0：播放源 → 分类注册表（点播 VOD / 直播 LIVE 统一分类体系）
//
// 设计目标（用户 2026-11-25 需求）：
//   1) 点播与直播各有分类体系，分类筛选栏**从注册表派生**，不写死在组件里；
//   2) 新增播放源时按 categories 标签**自动创建/归入分类**（registerSource 幂等）；
//   3) 三态诚实：某分类若无「官方/公共领域/CC 且实测可播」的源 → 标 available=false，
//      界面显示「暂无合规可播源」，绝不放假卡片、假播放键。
//
// 红线：
//   · 只登记「官方 / 公共领域 / CC / 用户本机导入」源，不接聚合 VOD、不解析站外流、不下载、不 re-host。
//   · 「福利」等擦边分类不建；「写真/艺术」用 CC0 机构藏品（Met/Cleveland/NASA），只展示不下载。
//   · 标签未知时 registerSource 会自动建类，但 `available=false`，直到有实测源登记。
//
// 本模块是纯数据 + 纯函数，无 IPC、无副作用，便于契约测试逐条钉死。

export type SourceScope = 'vod' | 'live';

/** 分类可用性：
 *  - ok      ：有实测可播的合规源
 *  - empty   ：分类有效但当前无内容（如本机片库未导入）
 *  - none    ：公开渠道无合规可播源（如韩剧日剧/AI短剧）——界面如实标注，不放假卡片
 */
export type CategoryAvailability = 'ok' | 'empty' | 'none';

export interface Category {
  id: string;
  label: string;
  glyph: string;
  scope: SourceScope; // 该分类归属点播还是直播
  order: number;
  availability: CategoryAvailability;
  note?: string; // none/empty 时的诚实说明
}

export type SourceKind =
  | 'nasa'        // NASA 官方影像 API（公共领域）
  | 'kugou'       // 酷狗官方 MV 接口（在线播放）
  | 'openfilm'    // Blender 开放电影（CC BY 3.0，W3C 镜像）
  | 'local'       // 用户本机片库
  | 'gallery'     // CC0 机构藏品（艺术写真，走画廊）
  | 'hls-official'// 官方 HLS 直播（Red Bull TV / NHK）
  | 'custom';     // 新增自定义源

export interface SourceDef {
  id: string;
  label: string;
  kind: SourceKind;
  scope: SourceScope;
  categories: string[];   // 分类 id 标签；registerSource 遇到未知标签会建类
  availability: CategoryAvailability;
  /** 调用方式：IPC 命令名 / 静态数据表 id / 本机库；前端据此决定怎么取内容 */
  loader: string;
  license: string;
  note?: string;
}

// ── 分类目录 ────────────────────────────────────────────────────────────────
// 用户点名分类 + 我补充的分类（纪录片/科普/艺术写真/太空探索等）。
// availability 会在 registerSource 时按实际源自动升级为 ok。
const SEED_CATEGORIES: Category[] = [
  // —— 点播 VOD ——
  { id: 'movie',      label: '电影',     glyph: '🎬', scope: 'vod', order: 10, availability: 'ok',   note: 'Blender 开放电影（CC BY 3.0）' },
  { id: 'tv',         label: '电视剧',   glyph: '📺', scope: 'vod', order: 20, availability: 'none', note: '暂无合规可播源：公开渠道无官方/公共领域/CC 且可实测播放的整剧源；不接聚合 VOD' },
  { id: 'anime',      label: '动漫',     glyph: '🌸', scope: 'vod', order: 30, availability: 'empty', note: '暂无合规动漫源；可从本机片库导入后归类' },
  { id: 'bangumi',    label: '番剧',     glyph: '🎴', scope: 'vod', order: 40, availability: 'none', note: '番剧为版权内容，公开渠道无合规可播源' },
  { id: 'western',    label: '欧美',     glyph: '🌍', scope: 'vod', order: 50, availability: 'ok',   note: 'Blender 欧美开放电影 + NASA 欧美公共领域影像' },
  { id: 'krjp',       label: '韩剧日剧', glyph: '🇰🇷', scope: 'vod', order: 60, availability: 'none', note: '版权内容，公开渠道无合规可播源' },
  { id: 'mv',         label: 'MV',       glyph: '🎵', scope: 'vod', order: 70, availability: 'ok',   note: '酷狗官方公开 MV 接口，只在线播放' },
  { id: 'dance',      label: '舞蹈',     glyph: '💃', scope: 'vod', order: 80, availability: 'empty', note: '暂无合规舞蹈源；可从本机片库导入后归类' },
  { id: 'fitness',    label: '健身',     glyph: '🏋️', scope: 'vod', order: 90, availability: 'empty', note: '暂无合规健身源；可从本机片库导入后归类' },
  { id: 'aishort',    label: 'AI短剧',   glyph: '🤖', scope: 'vod', order: 100, availability: 'none', note: '暂无合规 AI 短剧公开源；可从本机片库导入后归类' },
  { id: 'documentary',label: '纪录片',   glyph: '🎞️', scope: 'vod', order: 110, availability: 'ok',   note: 'NASA 官方公共领域影像' },
  { id: 'science',    label: '科普',     glyph: '🔬', scope: 'vod', order: 120, availability: 'ok',   note: 'NASA 官方科学影像' },
  { id: 'space',      label: '太空探索', glyph: '🚀', scope: 'vod', order: 130, availability: 'ok',   note: 'NASA 官方航天影像' },
  { id: 'artphoto',   label: '艺术写真', glyph: '🗿', scope: 'vod', order: 140, availability: 'ok',   note: 'Met / Cleveland / NASA CC0 馆藏，只展示不下载' },
  { id: 'local',      label: '本机片库', glyph: '📁', scope: 'vod', order: 150, availability: 'empty', note: '导入本机视频后出现' },
  { id: 'scifi',      label: '科幻',     glyph: '🛸', scope: 'vod', order: 160, availability: 'empty', note: 'Tears of Steel（Blender Mango，CC BY 3.0）' },

  // —— 直播 LIVE（按内容主题分，用户确认口径）——
  { id: 'live-sports', label: '体育极限', glyph: '🏂', scope: 'live', order: 10, availability: 'ok',   note: 'Red Bull TV 官方 HLS' },
  { id: 'live-news',   label: '新闻国际', glyph: '📰', scope: 'live', order: 20, availability: 'ok',   note: 'NHK World-Japan 官方 HLS' },
  { id: 'live-science',label: '科技科普', glyph: '🛰️', scope: 'live', order: 30, availability: 'empty', note: '暂无合规科技直播源（NASA TV 已停播）' },
  { id: 'live-anchor', label: '主播',     glyph: '🎙️', scope: 'live', order: 40, availability: 'none', note: '秀场主播为版权/平台内容，无合规公开源' },
  { id: 'live-music',  label: '音乐现场', glyph: '🎤', scope: 'live', order: 50, availability: 'empty', note: '暂无合规音乐直播源' },
];

const categories = new Map<string, Category>();
for (const c of SEED_CATEGORIES) categories.set(c.id, { ...c });

// ── 播放源注册表 ────────────────────────────────────────────────────────────
const sources = new Map<string, SourceDef>();

/**
 * 登记/更新一个播放源。幂等：同 id 覆盖。
 * 🔴 自动建类：任何 categories 标签若尚不存在，自动建一个 availability='empty' 的分类，
 *    待有 availability='ok' 的源登记时再把分类升级为 ok。这就是「添加播放源自动创建分类」。
 */
export function registerSource(def: SourceDef): Category[] {
  const created: Category[] = [];
  for (const catId of def.categories) {
    if (!categories.has(catId)) {
      const auto: Category = {
        id: catId,
        label: prettyLabel(catId),
        glyph: '🏷️',
        scope: def.scope,
        order: 900 + categories.size,
        availability: 'empty',
        note: '由播放源标签自动创建，尚未有实测可播内容',
      };
      categories.set(catId, auto);
      created.push(auto);
    }
  }
  sources.set(def.id, { ...def });
  recomputeAvailability();
  return created;
}

/** 从英文/拼音 id 生成可读标签（自动建类时的兜底文案）。 */
function prettyLabel(id: string): string {
  const map: Record<string, string> = {
    jazz: '爵士', classical: '古典', opera: '歌剧', concert: '演唱会',
    kids: '少儿历史', comedy: '喜剧', horror: '恐怖', thriller: '悬疑',
    sample: '开放样片',
  };
  return map[id] ?? id.replace(/[-_]/g, ' ').trim();
}

/** 按实际源重算每个分类的 availability（ok 优先于 empty 优先于 none）。 */
function recomputeAvailability(): void {
  const best = new Map<string, CategoryAvailability>();
  for (const s of sources.values()) {
    for (const c of s.categories) {
      const cur = best.get(c);
      if (cur !== 'ok') best.set(c, s.availability);
    }
  }
  for (const [id, cat] of categories) {
    const derived = best.get(id);
    if (derived === 'ok') {
      cat.availability = 'ok';
      cat.note = undefined;
    } else if (derived === 'empty') {
      cat.availability = 'empty';
    } else if (derived === 'none') {
      cat.availability = 'none';
    }
    // derived 为空（该类尚未登记任何源）→ 保留种子里的可用性声明
  }
}

// 初始源（都是已实测或诚实标注的现有源）—— 单一事实源，供启动登记与测试重置共用
const INITIAL_SOURCES: SourceDef[] = [
  { id: 'open-films', label: '开放电影', kind: 'openfilm', scope: 'vod', categories: ['movie', 'western', 'scifi'], availability: 'ok', loader: 'static:OPEN_FILMS', license: 'CC BY 3.0 · Blender Foundation', note: 'Sintel / Big Buck Bunny / Tears of Steel，W3C + unified-streaming + test-videos 授权镜像实测可播' },
  { id: 'mdn-samples', label: 'MDN 开放样片', kind: 'openfilm', scope: 'vod', categories: ['sample'], availability: 'ok', loader: 'static:OPEN_FILMS', license: 'CC0 / CC BY 3.0 · MDN + Blender', note: 'MDN shared-assets 实测 206；花朵/Friday 为 CC0，Sintel/ToS 片段保留 Blender CC BY 3.0 署名。sample 分类由本源自动创建' },
  { id: 'nasa-video', label: 'NASA 影像库', kind: 'nasa', scope: 'vod', categories: ['documentary', 'science', 'space', 'western'], availability: 'ok', loader: 'ipc:search_nasa_videos', license: 'NASA 公共领域', note: 'images-api.nasa.gov 官方接口，关键词逐个实测有结果' },
  { id: 'tears-of-steel', label: 'Tears of Steel（HLS 点播）', kind: 'custom', scope: 'vod', categories: ['movie', 'scifi', 'western'], availability: 'ok', loader: 'static:OPEN_FILMS', license: 'CC BY 3.0 · Blender Mango', note: 'master/子列表/分片三级实测通过；只作点播，不冒充直播' },
  { id: 'kugou-mv', label: '酷狗 MV', kind: 'kugou', scope: 'vod', categories: ['mv'], availability: 'ok', loader: 'ipc:search_online_mv', license: '酷狗官方公开接口', note: '只在线播放，不下载不缓存' },
  { id: 'local-library', label: '本机片库', kind: 'local', scope: 'vod', categories: ['local', 'anime', 'dance', 'fitness'], availability: 'empty', loader: 'ipc:list_videos', license: '用户自有文件', note: '用户导入后出现；可用于动漫/舞蹈/健身等无合规在线源的分类' },
  { id: 'cc0-gallery', label: 'CC0 艺术藏品', kind: 'gallery', scope: 'vod', categories: ['artphoto'], availability: 'ok', loader: 'ipc:search_image_source', license: 'CC0 · Met / Cleveland / NASA', note: '只展示不下载；走现有画廊' },
  { id: 'redbull-tv', label: 'Red Bull TV', kind: 'hls-official', scope: 'live', categories: ['live-sports'], availability: 'ok', loader: 'ipc:list_live_channels', license: 'Red Bull TV 官方 HLS', note: 'master/子列表/分片三级实测通过' },
  { id: 'nhk-world', label: 'NHK World-Japan', kind: 'hls-official', scope: 'live', categories: ['live-news'], availability: 'ok', loader: 'ipc:list_live_channels', license: 'NHK 官方 HLS', note: '东京节点实测通过' },
];

// 启动登记
for (const def of INITIAL_SOURCES) registerSource(def);

// ── 查询/派生 API（供 UI 与契约测试使用）————————————————————————————

/** 按 scope 取分类（按 order 排序）。 */
export function categoriesFor(scope: SourceScope): Category[] {
  return [...categories.values()].filter((c) => c.scope === scope).sort((a, b) => a.order - b.order);
}

/** 某分类下的源（只返回该 scope）。 */
export function sourcesForCategory(catId: string, scope?: SourceScope): SourceDef[] {
  return [...sources.values()].filter(
    (s) => s.categories.includes(catId) && (!scope || s.scope === scope),
  );
}

/** 某分类是否「有可播内容」（ok 源至少一个）。 */
export function categoryPlayable(catId: string): boolean {
  return sourcesForCategory(catId).some((s) => s.availability === 'ok');
}

/** 全部已登记源（快照，只读用途）。 */
export function allSources(): SourceDef[] {
  return [...sources.values()];
}

/** 重置到种子状态，仅供测试使用。 */
export function __resetRegistryForTest(): void {
  categories.clear();
  for (const c of SEED_CATEGORIES) categories.set(c.id, { ...c });
  sources.clear();
  // 重新执行初始登记（复用同一份单一事实源）
  for (const def of INITIAL_SOURCES) registerSource(def);
}
