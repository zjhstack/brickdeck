// v4.92.0 生活职业收益台账（前端 localStorage，独立稳定，不依赖后端）
//
// ★ 背景：用户反馈「生活职业收益过低 / 每周波动大难统计 / 收益统计功能已暂停 /
//   收益仅新赛季初期高、随赛季推进贬值」。本模块把采集·采矿·钓鱼·制造的产出
//   以「数量 × 单价」逐条登记，并给出**稳定统计**（按周聚合、4 周移动平均平滑、
//   各职业小计、赛季贬值曲线），恢复并完善此前暂停的收益统计呈现。
//
// ★ 设计取舍：
//   1. 用 localStorage 而非后端 —— 这条台账是「用户自己边搬边填」的轻量记录，
//      不需要账户/游戏维度，也不该污染 account_health_daily（那是计时收益的真源）。
//   2. 单一真源 + 纯函数聚合，面板只渲染，方便以后若想并入后端 qty_earning 也只改这一层。
//   3. 元气（vital=true 的职业受每周 3000 元气上限约束）—— 直接引用 zsxEconomy 的口径。

export type Profession = 'gather' | 'mine' | 'fish' | 'craft';

export const PROFS: { id: Profession; name: string; icon: string; vital: boolean }[] = [
  { id: 'gather', name: '采集', icon: '🌿', vital: true },
  { id: 'mine', name: '采矿', icon: '⛏', vital: true },
  { id: 'fish', name: '钓鱼', icon: '🎣', vital: true },
  { id: 'craft', name: '制造', icon: '🔨', vital: false },
];

export const PROF_NAME: Record<Profession, string> = PROFS.reduce(
  (m, p) => ((m[p.id] = p.name), m),
  {} as Record<Profession, string>,
);

export interface LifeEntry {
  id: string;
  profession: Profession;
  date: string; // YYYY-MM-DD（本地时区，见 fmtLocalDate 的教训）
  item: string;
  qty: number;
  /** 单价（元 / 单位）。0 = 尚未定价（只记产量，不记金额） */
  unitPrice: number;
  /** 赛季标记，如 'S4'。用于赛季贬值曲线 */
  season: string;
  createdAt: number;
}

export const K = 'brickdeck.life.v1';

function read(): LifeEntry[] {
  try {
    const raw = localStorage.getItem(K);
    if (!raw) return [];
    const o = JSON.parse(raw) as unknown;
    if (!Array.isArray(o)) return [];
    return o
      .filter((t): t is Record<string, unknown> => typeof t === 'object' && t !== null)
      .map((t) => ({
        id: typeof t.id === 'string' ? t.id : `l${Date.now()}${Math.floor(Math.random() * 1e4)}`,
        profession: (PROFS.find((p) => p.id === t.profession) ? t.profession : 'gather') as Profession,
        date: typeof t.date === 'string' ? t.date : '',
        item: typeof t.item === 'string' ? t.item : '产出',
        qty: typeof t.qty === 'number' && Number.isFinite(t.qty) ? t.qty : 0,
        unitPrice: typeof t.unitPrice === 'number' && Number.isFinite(t.unitPrice) ? t.unitPrice : 0,
        season: typeof t.season === 'string' ? t.season : '',
        createdAt: typeof t.createdAt === 'number' ? t.createdAt : Date.now(),
      }))
      .filter((t) => !!t.date);
  } catch {
    return [];
  }
}

function write(list: LifeEntry[]): void {
  try {
    localStorage.setItem(K, JSON.stringify(list));
  } catch {
    /* 静默 */
  }
}

export function listEntries(): LifeEntry[] {
  return read();
}

export function addEntry(e: Omit<LifeEntry, 'id' | 'createdAt'>): LifeEntry {
  const entry: LifeEntry = { ...e, id: `l${Date.now()}${Math.floor(Math.random() * 1e4)}`, createdAt: Date.now() };
  const all = read();
  all.push(entry);
  write(all);
  return entry;
}

export function removeEntry(id: string): void {
  write(read().filter((e) => e.id !== id));
}

export function clearEntries(): void {
  write([]);
}

export const valueOf = (e: LifeEntry): number => e.qty * e.unitPrice;

// ── 纯函数聚合（面板只渲染，统计逻辑都在这里）────────────────────

/** ISO 周键：YYYY-Www（周一为一周起点），用于按周稳定聚合 */
export function weekKey(dateStr: string): string {
  const d = new Date(dateStr + 'T00:00:00');
  if (Number.isNaN(d.getTime())) return '—';
  const day = (d.getDay() + 6) % 7; // 周一=0
  d.setDate(d.getDate() - day + 3); // 移到本周周四（ISO 周锚点）
  const firstThursday = new Date(d.getFullYear(), 0, 4);
  const week =
    1 +
    Math.round(
      ((d.getTime() - firstThursday.getTime()) / 86400000 - 3 + ((firstThursday.getDay() + 6) % 7)) / 7,
    );
  return `${d.getFullYear()}-W${String(week).padStart(2, '0')}`;
}

export interface WeekPoint {
  key: string;
  label: string;
  value: number;
}

/** 按周聚合总收益（只计有单价的条目） */
export function weeklyTotal(entries: LifeEntry[]): WeekPoint[] {
  const map = new Map<string, number>();
  for (const e of entries) {
    if (e.unitPrice <= 0) continue;
    const k = weekKey(e.date);
    map.set(k, (map.get(k) ?? 0) + valueOf(e));
  }
  return [...map.entries()]
    .map(([k, v]) => ({ key: k, label: k.replace(/^\d+-/, ''), value: Math.round(v) }))
    .sort((a, b) => a.key.localeCompare(b.key));
}

/** N 周移动平均（平滑曲线，抵消单周波动） */
export function movingAverage(series: WeekPoint[], n = 4): WeekPoint[] {
  if (series.length <= n) return series.map((p) => ({ ...p }));
  const out: WeekPoint[] = [];
  for (let i = 0; i < series.length; i++) {
    if (i < n - 1) {
      out.push({ ...series[i] });
      continue;
    }
    const slice = series.slice(i - n + 1, i + 1);
    const avg = slice.reduce((s, p) => s + p.value, 0) / n;
    out.push({ key: series[i].key, label: series[i].label, value: Math.round(avg) });
  }
  return out;
}

/** 中位数（稳定代表值，比均值更抗极端周） */
export function median(nums: number[]): number {
  if (!nums.length) return 0;
  const s = [...nums].sort((a, b) => a - b);
  const mid = Math.floor(s.length / 2);
  return s.length % 2 ? s[mid] : Math.round((s[mid - 1] + s[mid]) / 2);
}

/** 各职业累计（金额，只计有单价） */
export function byProfession(entries: LifeEntry[]): Record<Profession, { value: number; qty: number; count: number }> {
  const acc: Record<Profession, { value: number; qty: number; count: number }> = {
    gather: { value: 0, qty: 0, count: 0 },
    mine: { value: 0, qty: 0, count: 0 },
    fish: { value: 0, qty: 0, count: 0 },
    craft: { value:0, qty: 0, count: 0 },
  };
  for (const e of entries) {
    acc[e.profession].qty += e.qty;
    acc[e.profession].count += 1;
    if (e.unitPrice > 0) acc[e.profession].value += valueOf(e);
  }
  return acc;
}

export interface SeasonPoint {
  season: string;
  avg: number;
  weeks: number;
}

/** 赛季贬值曲线：每个赛季的平均周收益（看随赛季推进是否递减） */
export function seasonCurve(entries: LifeEntry[]): SeasonPoint[] {
  const map = new Map<string, number[]>(); // season -> 周收益数组
  const wk = new Map<string, string>(); // season -> 出现的周集合（去重计数）
  const weekVal = new Map<string, number>(); // 周键 -> 该周总收益
  for (const e of entries) {
    if (e.unitPrice <= 0 || !e.season) continue;
    const k = weekKey(e.date);
    weekVal.set(k, (weekVal.get(k) ?? 0) + valueOf(e));
    if (!map.has(e.season)) map.set(e.season, []);
    if (!wk.has(e.season)) wk.set(e.season, '');
    // 用对象记周集合
    const set = (wk.get(e.season) as unknown as Record<string, true>) || {};
    set[k] = true;
    wk.set(e.season, set as unknown as string);
  }
  const out: SeasonPoint[] = [];
  for (const [season, vals] of map.entries()) {
    const set = wk.get(season) as unknown as Record<string, true>;
    const weeks = Object.keys(set).length;
    out.push({ season, avg: weeks ? Math.round(vals.reduce((s, v) => s + v, 0) / weeks) : 0, weeks });
  }
  return out.sort((a, b) => a.season.localeCompare(b.season));
}
