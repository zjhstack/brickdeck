// 侧栏导航的纯逻辑（v4.118.0）
//
// ★ 为什么抽出来：页签已经到 59 个，侧栏滚动很长，「找页签」和「回去」两件事
//   都变成了翻列表。这里补三件事：**最近访问**、**分组折叠**、**关键词过滤**。
//   三件事都是纯计算，不碰 React，才能被单测真正咬住（改坏了立刻红）。
//
// ★ 一条分寸：这些函数**只决定「显示什么」**，绝不改变页签注册表。
//   页签是否真的存在仍由 App.tsx 的 P / TAB_GROUPS / render / PAGES 四处一致来保证
//   （`scripts/check_tabs.cjs`）；这里过滤掉的只是「这一次不显示」。

export interface NavItem {
  key: string;
  label: string;
}

export interface NavGroup {
  name: string;
  items: NavItem[];
}

/** 「最近访问」组最多放几项。放太多就变成第二个完整列表了。 */
export const RECENT_LIMIT = 6;

/** 最近访问组的名字（要避开真实分组名，否则折叠状态会串） */
export const RECENT_GROUP = '最近';

/**
 * 把一个页签推进「最近访问」，最近的排最前，去重，超长截断。
 *
 * ★ 去重后再插入（而不是先插后去重）：同一个页签点十次不该在列表里占十个位置。
 * ★ 不校验 key 是否存在于注册表 —— 那是 `recentGroup` 的职责（它能拿到注册表），
 *   这里多一层校验只会让两处规则不一致。
 */
export function pushRecent(
  recent: readonly string[],
  key: string,
  limit: number = RECENT_LIMIT,
): string[] {
  if (!key) return [...recent];
  const next = [key, ...recent.filter((k) => k !== key)];
  return next.slice(0, Math.max(1, limit));
}

/** 折叠 / 展开一个分组（幂等） */
export function toggleCollapsed(list: readonly string[], name: string): string[] {
  return list.includes(name) ? list.filter((n) => n !== name) : [...list, name];
}

/**
 * 关键词过滤：空格分词、全部命中才算命中（AND），大小写不敏感。
 *
 * ★ 为什么要 AND 而不是 OR：输「任务 模板」时用户想要的是「任务模板」这一项，
 *   OR 会把「任务看板」「任务模板」「模板」三屏都留下来，等于没筛。
 * ★ 同时匹配 key 和 label：他记得住 `zsxecon` 这类 key 的时候也应该能搜到。
 */
export function matchesNav(q: string, item: NavItem): boolean {
  const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const hay = `${item.label} ${item.key}`.toLowerCase();
  return words.every((w) => hay.includes(w));
}

/** 按关键词过滤分组；某个分组一条都不剩时整组不显示（不留空标题） */
export function filterGroups(groups: readonly NavGroup[], q: string): NavGroup[] {
  if (!q.trim()) return groups.map((g) => ({ ...g, items: [...g.items] }));
  const out: NavGroup[] = [];
  for (const g of groups) {
    const items = g.items.filter((i) => matchesNav(q, i));
    if (items.length > 0) out.push({ name: g.name, items });
  }
  return out;
}

/**
 * 生成「最近」组。
 *
 * ★ 必须丢掉注册表里已经不存在的 key：页签会改版下线，
 *   而 localStorage 里的最近记录会留着重启 —— 直接渲染就是点了没反应的死按钮。
 * ★ `exclude` 用来排除当前页签：已经在眼前的那一项没必要再占一个位置。
 */
export function recentGroup(
  groups: readonly NavGroup[],
  recent: readonly string[],
  exclude: string | null = null,
  limit: number = RECENT_LIMIT,
): NavGroup | null {
  const labelOf = new Map<string, string>();
  for (const g of groups) for (const i of g.items) labelOf.set(i.key, i.label);
  const items: NavItem[] = [];
  for (const k of recent) {
    if (k === exclude) continue;
    const label = labelOf.get(k);
    if (!label) continue; // 已下线的页签：丢掉，不留死按钮
    if (items.some((i) => i.key === k)) continue;
    items.push({ key: k, label });
    if (items.length >= limit) break;
  }
  return items.length > 0 ? { name: RECENT_GROUP, items } : null;
}
