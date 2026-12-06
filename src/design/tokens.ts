// 设计 tokens —— 与 index.css :root 同步的静态镜像
//
// ★ v4.158.0：此前这里自称「全站唯一视觉来源」，实际 45 个组件 import 本文件、
//   CSS 另有一套变量，两边颜色/圆角早已漂移（txt/dim/dim2 均停留在 v4.61.0
//   对比度校准之前）。结果就是「改 CSS 换风格只生效一半」。
//   现在以 index.css :root 为权威源，本文件逐项对齐；组件里走 C.*/R.* 的
//   内联样式与走 CSS 变量的类名会呈现同一套视觉。改风格时两边必须一起改。

export const C = {
  bg: '#0B0F1A',
  card: 'rgba(255,255,255,.038)',
  card2: 'rgba(255,255,255,.055)',
  line: 'rgba(255,255,255,.09)',
  line2: 'rgba(34,211,238,.28)',
  txt: '#EAF1FA',
  dim: '#A4B1C6',
  dim2: '#8794AB',
  cyan: '#22D3EE',
  purple: '#A78BFA',
  green: '#34D399',
  orange: '#FB923C',
  red: '#F87171',
  blue: '#60A5FA',
  yellow: '#FBbf24',
} as const;

// 语义色：比直接用颜色值更容易维护
export const SEM = {
  ok: C.green,
  warn: C.orange,
  bad: C.red,
  info: C.cyan,
  muted: C.dim2,
} as const;

// 与 index.css 的 --r-sm/--r-md/--r-lg（8/12/16）一致；xl 为扩展档。
export const R = {
  sm: 8,
  md: 12,
  lg: 16,
  xl: 20,
} as const;

export const SP = {
  xs: 4,
  sm: 8,
  md: 12,
  lg: 16,
  xl: 22,
  xxl: 32,
} as const;

export const FS = {
  xs: 11,
  sm: 12,
  md: 13,
  lg: 14.5,
  xl: 17,
  xxl: 22,
} as const;

/** 数值 → 语义色。用于时薪、健康分、完成率等 */
export function tone(v: number, good: number, bad: number): string {
  if (v >= good) return SEM.ok;
  if (v <= bad) return SEM.bad;
  return SEM.warn;
}

/** 千分位 */
export function fmt(n: number | null | undefined, suffix = ''): string {
  if (n === null || n === undefined || Number.isNaN(n)) return '—';
  const s = Math.round(n).toLocaleString('zh-CN');
  return s + suffix;
}

/** 金币：自动降位。128000000 → 1.28 亿 */
export function fmtGold(n: number | null | undefined): string {
  if (n === null || n === undefined || Number.isNaN(n)) return '—';
  const a = Math.abs(n);
  if (a >= 1e8) return (n / 1e8).toFixed(2) + ' 亿';
  if (a >= 1e4) return (n / 1e4).toFixed(1) + ' 万';
  return Math.round(n).toLocaleString('zh-CN');
}

/** 时长：95 → 1小时35分 */
export function fmtDur(min: number | null | undefined): string {
  if (min === null || min === undefined || Number.isNaN(min) || min <= 0) return '—';
  const h = Math.floor(min / 60);
  const m = Math.round(min % 60);
  if (h === 0) return `${m} 分`;
  if (m === 0) return `${h} 小时`;
  return `${h} 小时 ${m} 分`;
}

/** 相对时间 */
export function fmtAgo(ms: number | null | undefined): string {
  if (!ms) return '—';
  const d = Date.now() - ms;
  const m = Math.floor(d / 60000);
  if (m < 1) return '刚刚';
  if (m < 60) return `${m} 分钟前`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h} 小时前`;
  const day = Math.floor(h / 24);
  if (day < 30) return `${day} 天前`;
  return `${Math.floor(day / 30)} 个月前`;
}

/**
 * 本地时区的 YYYY-MM-DD
 *
 * ★ 不要用 `new Date().toISOString().slice(0, 10)` —— 那是 **UTC 日期**。
 *   对中国用户（UTC+8）来说，北京时间 00:00–08:00 会被算成【前一天】，
 *   导致"今天"的记录出现在昨天的列表里，而后端 cycle_key 用的是北京时间，
 *   前后端口径不一致会产生各种"刚刚打完卡却显示没做"的怪现象。
 */
export function fmtLocalDate(d: Date = new Date()): string {
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}
