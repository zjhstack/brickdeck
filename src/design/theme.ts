// 主题系统 —— 壁纸套在每个板块上
//
// ★ 设计原则：图和代码分离。
//   本文件只管「怎么贴」，不管「贴什么」。图片放在 wallpapers/ 目录，
//   映射写在 wallpapers/themes.json。这样换图不用改一行代码。
//
// ★ 最大的坑：壁纸一贴，文字就看不清了。
//   所以这里做的不是简单贴个 background-image，而是三层保护：
//     1) 暗化遮罩（dim）    —— 压低壁纸亮度
//     2) 模糊（blur）       —— 打散细节，避免和文字抢视觉
//     3) 内容层自带底色      —— 卡片自己再垫一层
//   三者叠加，保证任何图都不会让数据读不清。
//
// ★ v2 修的两个真问题：
//   1) 原来 theme.ts 写好了却从没被 App.tsx 引用 —— 主题页签能改配置，
//      但界面上一张图都不会出现。现在由 ThemeProvider 统一消费。
//   2) 分辨率目录可能不存在（本仓库只有 2k）。pickRes 现在接受
//      可用目录列表，缺哪个就往下退，绝不返回不存在的路径。
//
// ⚠️ 本模块只做展示，不涉及任何游戏操作。

export type ResMode = 'auto' | '2k' | '4k' | 'original';

export type ThemeId =
  | 'byuse' | 'neon' | 'xian' | 'dark' | 'faerie' | 'astro' | 'mixed' | 'none';

/** 导航栏款式（v2.24.0）—— 同一条页签条，五种外观 */
export type NavStyle = 'pill' | 'underline' | 'glow' | 'segmented' | 'minimal';

/** 可选导航款式 + 中文说明（文案同时显示在「主题」页签，方便用户选） */
export const NAV_STYLES: { id: NavStyle; name: string; desc: string }[] = [
  { id: 'pill', name: '胶囊', desc: '选中项填成渐变实心胶囊，最醒目（默认）' },
  { id: 'underline', name: '下划线', desc: '无底色，选中项用霓虹下划线 + 亮字，最清爽' },
  { id: 'glow', name: '霓虹描边', desc: '透明底 + 霓虹描边与辉光，赛博朋克感最强' },
  { id: 'segmented', name: '分段控件', desc: '整条包进一段轨道，选中项为实心滑块（类 iOS 分段）' },
  { id: 'minimal', name: '极简', desc: '去掉边框与底色，仅靠文字色与圆点区分，最省空间' },
];
const NAV_IDS: NavStyle[] = NAV_STYLES.map((s) => s.id);

export type ThemeConf = {
  /** 当前主题；none = 不用壁纸（纯色背景，最省眼） */
  theme: ThemeId;
  /** 分辨率档位；auto = 按屏幕 DPR 自动选 */
  res: ResMode;
  /** 模糊像素 0-8 */
  blur: number;
  /** 暗化强度 0-0.9，越大越暗 */
  dim: number;
  /** 顶栏/页签是否也透出壁纸（默认 false：贴了会看不清） */
  chrome: boolean;
  /** 导航栏款式（v2.24.0） */
  nav: NavStyle;
};

/** 壁纸映射表（wallpapers/themes.json 的结构） */
export type ThemeCfg = {
  version: number;
  slots: string[];
  /** 真实存在的分辨率目录 */
  resolutions: Record<string, string>;
  default: { blur: number; dim: number; theme: string; res: string };
  themes: Record<string, { name: string; desc: string; images: Record<string, string> }>;
};

export const DEFAULT_THEME: ThemeConf = {
  theme: 'byuse',
  res: 'auto',
  blur: 2,
  dim: 0.62,
  chrome: false,
  nav: 'pill',
};

export const THEME_IDS: ThemeId[] = [
  'byuse', 'neon', 'xian', 'dark', 'faerie', 'astro', 'mixed', 'none',
];

const KEY = 'brickdeck.theme.v2';

const clamp = (n: number, lo: number, hi: number, d: number) =>
  typeof n === 'number' && Number.isFinite(n) ? Math.max(lo, Math.min(hi, n)) : d;

export function loadTheme(): ThemeConf {
  try {
    const s = localStorage.getItem(KEY);
    if (!s) return { ...DEFAULT_THEME };
    const o = JSON.parse(s) ?? {};
    return {
      theme: THEME_IDS.includes(o.theme) ? o.theme : DEFAULT_THEME.theme,
      res: (['auto', '2k', '4k', 'original'].includes(o.res) ? o.res : 'auto') as ResMode,
      blur: clamp(o.blur, 0, 8, DEFAULT_THEME.blur),
      dim: clamp(o.dim, 0, 0.9, DEFAULT_THEME.dim),
      chrome: typeof o.chrome === 'boolean' ? o.chrome : false,
      nav: NAV_IDS.includes(o.nav) ? o.nav : DEFAULT_THEME.nav,
    };
  } catch {
    return { ...DEFAULT_THEME };
  }
}

export function saveTheme(t: ThemeConf): void {
  try { localStorage.setItem(KEY, JSON.stringify(t)); } catch { /* 隐私模式下忽略 */ }
}

/**
 * 按屏幕选分辨率档位，并且只从**实际存在**的目录里选。
 *
 * ★ 为什么必须传 available：本仓库只有 wallpapers/2k/。
 *   早期版本无条件返回 '4k'/'original'，URL 指向不存在的目录，
 *   浏览器静默失败 —— 表现就是"主题点了没反应"。
 */
export function pickRes(mode: ResMode, available: string[] = []): string {
  const list = available.length ? available : ['2k'];
  const has = (r: string) => list.includes(r);
  // 优先级：4k > 2k > original。缺的就往下一档退。
  const order: string[] = ['4k', '2k', 'original'];
  if (mode !== 'auto') return has(mode) ? mode : (order.find(has) ?? '2k');
  const w = typeof window !== 'undefined'
    ? window.screen.width * (window.devicePixelRatio || 1)
    : 1920;
  const want = w >= 3000 ? '4k' : w >= 2200 ? '2k' : 'original';
  if (has(want)) return want;
  return order.find(has) ?? '2k';
}

/** 取某个板块在某主题下的壁纸文件名 */
export function fileFor(
  cfg: ThemeCfg | null,
  theme: ThemeId,
  slot: string,
): string | null {
  if (!cfg || theme === 'none') return null;
  return cfg.themes?.[theme]?.images?.[slot] ?? null;
}

/** 拼出可直接用在 CSS 里的 url()。相对路径，跟着 index.html 走。 */
export function wallpaperUrl(file: string | null, res: string): string | null {
  if (!file) return null;
  return `wallpapers/${res}/${file}`;
}

export const THEME_NAMES: Record<ThemeId, string> = {
  byuse: '按用途分配',
  neon: '赛博朋克 · 霓虹',
  xian: '仙侠水墨',
  dark: '暗黑机械',
  faerie: '奇幻秘境',
  astro: '星海抽象',
  mixed: '混搭',
  none: '不用壁纸',
};

export const THEME_DESC: Record<ThemeId, string> = {
  byuse: '64 个页签复用 25 张真实壁纸，按用途分组，风格跟着用途走',
  neon: '赛博朋克霓虹夜景：冷蓝 + 品红，配合发光边框与网格底纹',
  xian: '东方仙侠山水云海，空灵淡雅',
  dark: '工业机械与熔炉，硬朗冷峻',
  faerie: '远古森林与浮空遗迹，神秘梦幻',
  astro: '星云与几何抽象，冷静克制',
  mixed: '64 个页签循环复用 25 张真实壁纸',
  none: '纯深色背景，最省眼、最不影响读数',
};

/** 主题主色，用于强调色与选中态 */
export const THEME_ACCENT: Record<ThemeId, string> = {
  byuse: '#22D3EE',
  neon: '#22D3EE',
  xian: '#A78BFA',
  dark: '#FB923C',
  faerie: '#34D399',
  astro: '#60A5FA',
  mixed: '#22D3EE',
  none: '#22D3EE',
};

/** 主题副色，用于渐变另一端 */
export const THEME_ACCENT2: Record<ThemeId, string> = {
  byuse: '#A78BFA',
  neon: '#F472B6',
  xian: '#67E8F9',
  dark: '#FBBF24',
  faerie: '#A3E635',
  astro: '#C084FC',
  mixed: '#A78BFA',
  none: '#A78BFA',
};
