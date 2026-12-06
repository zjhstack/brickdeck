// 打卡矩阵「显示列」分类栏配置
//
// 为什么单独抽文件：v4.74.6 起分类不再是前端写死的常量 ——
// 用户可以改名、新建、删除、排序，且「任务模板」页也要能选分类。
// 配置与 localStorage 读写集中在这一处，ChecklistPanel 与 TemplatePanel 共用，
// 避免两处各自维护白名单，导致「建了新分类但模板页看不见」或「改了名两边不一致」。

/** 内置分类键（顺序即默认显示顺序）。
 *  ★ 与 scripts/gen_task_seed.cjs 的 CATEGORIES / migrate.rs 白名单守卫同步。 */
export const BUILTIN_CATEGORIES = [
  'dungeon_normal', 'dungeon_hard5', 'dungeon_dynamic', 'dungeon_raid',
  'dungeon_glory', 'dungeon_legacy',
  'dungeon_weekly',
  'pvp',
  'daily_life', 'guild', 'field', 'season',
  'party_quest',
] as const;

export type BuiltInCategoryKey = (typeof BUILTIN_CATEGORIES)[number];

export const UNCATEGORIZED = 'uncategorized' as const;

/** 内置分类的默认显示名。用户可覆盖，但这里的键名是真源。 */
export const BUILTIN_LABEL: Record<BuiltInCategoryKey | typeof UNCATEGORIZED, string> = {
  dungeon_normal: '普通副本',
  dungeon_hard5: '5 人困难本',
  dungeon_dynamic: '动态困难',
  dungeon_raid: '团队副本',
  dungeon_glory: '荣耀难度',
  dungeon_legacy: '已停用 · 往季',
  dungeon_weekly: '周常副本',
  pvp: '竞技',
  daily_life: '日常养成',
  guild: '帮派',
  field: '大世界',
  season: '赛季',
  party_quest: '组队任务',
  uncategorized: '未分类',
};

/** 内置分类的色调（对应 index.css 的 .ck-cat.tone-*）。 */
export const BUILTIN_TONE: Record<BuiltInCategoryKey | typeof UNCATEGORIZED, string> = {
  dungeon_normal: 'a', dungeon_hard5: 'b', dungeon_dynamic: 'c', dungeon_raid: 'd',
  dungeon_glory: 'e', dungeon_legacy: 'g', dungeon_weekly: 'f', pvp: 'i',
  daily_life: 'h', guild: 'h', field: 'h', season: 'h', party_quest: 'h', uncategorized: 'g',
};

/** 默认折叠的栏：普通本按用户原话「基本不参与但必须保留显示」——保留、但默认收起 */
export const CATS_FOLD_BY_DEFAULT: string[] = ['dungeon_normal', 'dungeon_legacy'];

/** 用户自建分类。 */
export type UserCategory = { key: string; label: string };

const NEW_LS_PREFIX = 'brickdeck.checklist.';

function newLsKey(gameId: number, suffix: string) {
  return `${NEW_LS_PREFIX}${suffix}.${gameId}.v1`;
}

// 候选4：分栏折叠态持久化的 localStorage 键（只存显示偏好，绝不写数据库）
const COLLAPSED_KEY = 'brickdeck.checklist.collapsed.v1';
// v4.74.4：分栏顺序持久化的 localStorage 键（按游戏分别存，Record<gameId, string[]>）。
const CAT_ORDER_KEY = 'brickdeck.checklist.catorder.v1';

/** 读 localStorage 中本游戏的用户自建分类。 */
export function loadUserCats(gameId: number): UserCategory[] {
  try {
    const raw = localStorage.getItem(newLsKey(gameId, 'usercats'));
    if (raw) {
      const arr = JSON.parse(raw) as unknown;
      if (Array.isArray(arr)) {
        return arr.filter((it): it is UserCategory =>
          it && typeof it.key === 'string' && typeof it.label === 'string' &&
          it.key.startsWith('ucat_') && it.key.trim() === it.key && it.label.trim() === it.label &&
          it.label.trim().length > 0,
        );
      }
    }
  } catch { /* ignore */ }
  return [];
}

/** 写 localStorage 中本游戏的用户自建分类。 */
export function saveUserCats(gameId: number, cats: UserCategory[]) {
  try {
    localStorage.setItem(newLsKey(gameId, 'usercats'), JSON.stringify(cats));
  } catch { /* ignore */ }
}

/** 读分类显示名覆盖（只对内置分类有效；用户分类的真名存在 userCats 里）。 */
export function loadLabelOverrides(gameId: number): Record<string, string> {
  try {
    const raw = localStorage.getItem(newLsKey(gameId, 'catlabels'));
    if (raw) {
      const obj = JSON.parse(raw) as unknown;
      if (obj && typeof obj === 'object' && !Array.isArray(obj)) {
        const out: Record<string, string> = {};
        for (const [k, v] of Object.entries(obj)) {
          if (typeof v === 'string' && v.trim().length > 0) out[k] = v.trim();
        }
        return out;
      }
    }
  } catch { /* ignore */ }
  return {};
}

export function saveLabelOverrides(gameId: number, overrides: Record<string, string>) {
  try {
    localStorage.setItem(newLsKey(gameId, 'catlabels'), JSON.stringify(overrides));
  } catch { /* ignore */ }
}

/** 读被隐藏的栏目键集合。 */
export function loadHiddenCats(gameId: number): Set<string> {
  try {
    const raw = localStorage.getItem(newLsKey(gameId, 'cathidden'));
    if (raw) {
      const arr = JSON.parse(raw) as unknown;
      if (Array.isArray(arr)) return new Set(arr.filter((k): k is string => typeof k === 'string'));
    }
  } catch { /* ignore */ }
  return new Set();
}

export function saveHiddenCats(gameId: number, hidden: Set<string>) {
  try {
    localStorage.setItem(newLsKey(gameId, 'cathidden'), JSON.stringify([...hidden]));
  } catch { /* ignore */ }
}

/** 读折叠态。 */
export function loadCollapsed(): Set<string> {
  try {
    const raw = localStorage.getItem(COLLAPSED_KEY);
    if (raw) {
      const arr = JSON.parse(raw) as unknown;
      if (Array.isArray(arr)) return new Set(arr.filter((k): k is string => typeof k === 'string'));
    }
  } catch { /* ignore */ }
  return new Set(CATS_FOLD_BY_DEFAULT);
}

export function saveCollapsed(hidden: Set<string>) {
  try {
    localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...hidden]));
  } catch { /* ignore */ }
}

/** 读分类显示顺序。兼容 v4.74.4/v4.74.5 的 Record<gameId, string[]> 旧键。 */
export function loadCatOrder(gameId: number): string[] {
  try {
    const raw = localStorage.getItem(CAT_ORDER_KEY);
    if (raw) {
      const all = JSON.parse(raw) as Record<string, string[]>;
      const arr = all?.[String(gameId)];
      if (Array.isArray(arr)) {
        const known = arr.filter((k): k is string => typeof k === 'string' && (isKnownCat(k)));
        const rest = defaultCatOrder(gameId).filter((k) => !known.includes(k));
        return [...known, ...rest];
      }
    }
  } catch { /* ignore */ }
  return defaultCatOrder(gameId);
}

export function saveCatOrder(gameId: number, order: string[]) {
  try {
    const raw = localStorage.getItem(CAT_ORDER_KEY);
    const all = raw ? (JSON.parse(raw) as Record<string, string[]>) : {};
    all[String(gameId)] = order;
    localStorage.setItem(CAT_ORDER_KEY, JSON.stringify(all));
  } catch { /* ignore */ }
}

/** 默认顺序：内置顺序 + 用户自建分类 + 未分类。 */
function defaultCatOrder(gameId: number): string[] {
  const user = loadUserCats(gameId).map((c) => c.key);
  return [...BUILTIN_CATEGORIES, ...user, UNCATEGORIZED];
}

/**
 * ★ v4.74.8：一键恢复默认顺序。
 *
 * 为什么要有：用户把 14 个栏目拖乱之后，想回到"刚装好时的样子"只能一栏栏
 * ↑↓ 挪回去 —— 那等于没有恢复能力。这里直接把顺序写回默认值
 * （内置顺序 + 自建栏按创建序 + 未分类兜底），**只动顺序**：
 * 自建栏、改名、隐藏状态一律不碰（那些不是"顺序问题"，别顺手清掉。
 */
export function resetCatOrder(gameId: number): string[] {
  const next = defaultCatOrder(gameId);
  saveCatOrder(gameId, next);
  return next;
}

/** 是否系统已知的键（内置、用户自建、未分类）。 */
export function isKnownCat(key: string | null | undefined): key is string {
  if (!key) return false;
  return key === UNCATEGORIZED || BUILTIN_CATEGORIES.includes(key as BuiltInCategoryKey) || key.startsWith('ucat_');
}

/** 把后端读出的原始 category 映射到显示键。未知或被隐藏的键一律视为未分类。 */
export function catOf(
  raw: string | null | undefined,
  { hidden }: { hidden: Set<string> },
): string {
  if (!raw) return UNCATEGORIZED;
  if (!isKnownCat(raw) || hidden.has(raw)) return UNCATEGORIZED;
  return raw;
}

/** 显示名：覆盖 > 用户自建 > 内置默认 > 兜底 raw */
export function catLabel(
  key: string,
  { userCats, overrides }: { userCats: UserCategory[]; overrides: Record<string, string> },
): string {
  // ★ 为什么这里还要再 trim 一次：`loadLabelOverrides` 已经在读盘时过滤过空值，
  //   但改名弹窗里改到一半的中间态（比如清空输入框）也会流到这里。
  //   让函数自己守住，比指望每个调用点都先过滤可靠 ——
  //   否则界面会显示一个**空白栏目名**，用户看不出是"删了名字"还是"软件坏了"。
  const ov = (overrides[key] ?? '').trim();
  if (ov) return ov;
  const user = userCats.find((c) => c.key === key);
  const ul = (user?.label ?? '').trim();
  if (ul) return ul;
  return BUILTIN_LABEL[key as BuiltInCategoryKey | typeof UNCATEGORIZED] ?? key;
}

/** 色调：内置 > 默认 h */
export function catTone(key: string): string {
  return BUILTIN_TONE[key as BuiltInCategoryKey | typeof UNCATEGORIZED] ?? 'h';
}

/** 生成新的用户分类键。 */
export function makeUserCatKey(label: string): string {
  const slug = label
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9\u4e00-\u9fa5]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 24);
  const base = slug || 'cat';
  const rnd = Math.random().toString(36).slice(2, 8);
  return `ucat_${base}_${rnd}`;
}
