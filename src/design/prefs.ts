// 偏好持久化 —— 记住上次的上下文
//
// ★ 为什么需要：
//   默认落在"诛仙世界 + 账号1 + 今日打卡"——真库里 account_id=1 属于
//   game_id=1（诛仙世界），全新用户 localStorage 为空时落地即可开工，
//   与启动引导 pick_startup_game 的意图一致。但你实际常用的可能是别的
//   游戏 / 账号。25 个账号每次重选很烦，所以要记住上次的选择。
//
// ★ 为什么用 localStorage 而不是数据库：
//   这是**界面偏好**，不是业务数据。
//   放进数据库会跟备份/导出混在一起，也会在换机器时被带过去（不合适）。
//   localStorage 与本机绑定，符合"界面偏好"的语义。
//
// ★ 一个刻意的设计：所有读取都容错。
//   localStorage 可能被禁用、被清空、存了旧版本的值。
//   任何异常都回落到默认值，**绝不让偏好设置导致应用打不开**。

const K = 'brickdeck.prefs.v1';

export type Prefs = {
  gameId: number;
  accountId: number;
  tab: string;
  density: 'cozy' | 'compact';
  /// 字号：normal | large | xlarge
  fontScale: 'normal' | 'large' | 'xlarge';
  paletteHintSeen: boolean;
  /// 首页要显示哪些卡片。空数组 = 全部显示（默认）
  homeCards: string[];
  /// 页签是否显示图标。图标目录缺失时会自动降级为纯文字
  showIcons: boolean;
  /// 外观（v4.16.0）：refined = 精致排版（表面分层 / 字阶拉开 / 间距成节奏）；
  /// classic = 沿用 v4.15.0 及以前的观感。不满意精致版可一键回退。
  appearance: 'refined' | 'classic';
  /// ★ v4.118.0：最近访问的页签 key（最近的在前）。页签已 59 个，翻列表太慢。
  navRecent: string[];
  /// ★ v4.118.0：被折叠的导航分组名（只影响显示，不影响页签注册表）。
  navCollapsed: string[];
};

const DEF: Prefs = {
  gameId: 1,
  accountId: 1,
  tab: 'check',
  density: 'cozy',
  fontScale: 'normal',
  paletteHintSeen: false,
  homeCards: [],
  showIcons: true,
  appearance: 'refined',
  navRecent: [],
  navCollapsed: [],
};

export function loadPrefs(): Prefs {
  try {
    const raw = localStorage.getItem(K);
    if (!raw) return DEF;
    const o = JSON.parse(raw);
    // 逐字段校验：旧版本/损坏的值不会污染整个对象
    return {
      gameId: Number.isFinite(o?.gameId) ? Number(o.gameId) : DEF.gameId,
      accountId: Number.isFinite(o?.accountId) ? Number(o.accountId) : DEF.accountId,
      tab: typeof o?.tab === 'string' ? o.tab : DEF.tab,
      density: o?.density === 'compact' ? 'compact' : 'cozy',
      fontScale: o?.fontScale === 'large' ? 'large'
        : o?.fontScale === 'xlarge' ? 'xlarge' : 'normal',
      paletteHintSeen: !!o?.paletteHintSeen,
      homeCards: Array.isArray(o?.homeCards)
        ? o.homeCards.filter((x: unknown) => typeof x === 'string')
        : [],
      showIcons: typeof o?.showIcons === 'boolean' ? o.showIcons : true,
      // 旧版本没有这个字段 → 默认给精致版（v4.16.0 起的新观感）
      appearance: o?.appearance === 'classic' ? 'classic' : 'refined',
      // ★ v4.118.0：只收字符串数组，且截断长度 —— 旧版本/手改坏的值不许把导航搞崩
      navRecent: Array.isArray(o?.navRecent)
        ? o.navRecent.filter((x: unknown) => typeof x === 'string').slice(0, 12)
        : [],
      navCollapsed: Array.isArray(o?.navCollapsed)
        ? o.navCollapsed.filter((x: unknown) => typeof x === 'string').slice(0, 12)
        : [],
    };
  } catch {
    return DEF;
  }
}

export function savePrefs(p: Partial<Prefs>): void {
  try {
    localStorage.setItem(K, JSON.stringify({ ...loadPrefs(), ...p }));
  } catch {
    // localStorage 不可用时静默忽略 —— 偏好丢了不影响主功能
  }
}
