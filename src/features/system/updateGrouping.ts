// T-UI-20：更新弹窗的「更新条目分组」（v4.63.0）
//
// ★ 为什么单独抽成一个模块（而不是继续写在 UpdateDialog.tsx 里）：
//   原实现是
//       const grouped = ORDER.map(c => ({cat:c, items:entries.filter(e=>e.category===c)}))
//                            .filter(g => g.items.length > 0);
//   它**只遍历 7 个已知 category** —— 词表外的条目压根不在遍历范围内，于是被静默丢弃。
//   实测 seed：446 条 changelog 有 145 条（32.5%）在更新弹窗里永远不显示
//   （honest 43 / ui 27 / test 22 / release 16 / data 15 …）。
//   这种「界面静默少显示东西」的缺陷肉眼在界面上根本看不出来，
//   必须能被单测**直接调函数**验证 → 所以把分组逻辑抽成纯函数。
//
// ★ 修法（用户选定方案①）：给未知分类中性兜底，排在 7 个已知类之后。
//   - 已知 7 类：保留既有中文语义、图标、顺序；
//   - 未知分类：**各成一组**，label 直接显示原始 category 字符串，样式取中性灰。
//     ⇒ 不把 145 条统统一股脑塞进「其他」（那会丢掉 honest / release 这类区分度），
//       也**不编造中文语义**（诚实红线：不知道它是什么意思，就原样显示）。

export interface Entry {
  version: string; category: string;
  title: string; detail: string | null; module: string | null;
}

/** 7 个已知分类：有确定语义，所以有中文标签和专属图标 */
export const CAT_META: Record<string, { label: string; css: string; icon: string }> = {
  breaking: { label: '破坏性变更', css: 'bd-red',   icon: '⚠' },
  security: { label: '安全',      css: 'bd-red',   icon: '🔒' },
  feature:  { label: '新功能',    css: 'bd-ok',    icon: '✦' },
  improve:  { label: '改进',      css: 'bd-cyan',  icon: '◈' },
  perf:     { label: '性能',      css: 'bd-cyan',  icon: '⚡' },
  fix:      { label: '修复',      css: 'bd-warn',  icon: '✓' },
  docs:     { label: '文档',      css: 'bd-gray',  icon: '≡' },
};

/** 已知分类的展示顺序（破坏性 → 安全 → … → 文档） */
export const ORDER = ['breaking','security','feature','improve','perf','fix','docs'];

/** 词表外分类的中性兜底：不编语义，只给中性样式 */
export const CAT_FALLBACK = { css: 'bd-gray', icon: '·' };

export interface Group {
  cat: string; items: Entry[];
  label: string; css: string; icon: string;
  /** 是否为词表外分类（走中性兜底） */
  unknown: boolean;
}

/**
 * 把更新条目按 category 分组。
 *
 * ★ 不变量（由 updateGrouping.contract.test.ts 守着）：
 *   ① 输出各组 items 的**并集大小 === 输入条数** —— 一条都不能被丢掉；
 *   ② 已知 7 类按 ORDER 相对顺序在前；
 *   ③ 未知分类排在后面，且**各自独立成组**（不合并、不改名、不编造中文语义）。
 */
export function groupEntries(entries: Entry[]): Group[] {
  const groups: Group[] = [];

  const push = (cat: string, items: Entry[]) => {
    if (items.length === 0) return;
    const meta = CAT_META[cat];
    groups.push({
      cat,
      items,
      label: meta ? meta.label : cat,
      css: meta ? meta.css : CAT_FALLBACK.css,
      icon: meta ? meta.icon : CAT_FALLBACK.icon,
      unknown: !meta,
    });
  };

  // ① 已知 7 类：按 ORDER 的固定顺序（语义越重越靠前）
  for (const c of ORDER) {
    push(c, entries.filter(e => e.category === c));
  }

  // ② 词表外：按首次出现顺序追加在后面，各成一组
  const seen = new Set<string>();
  for (const e of entries) {
    if (CAT_META[e.category] || seen.has(e.category)) continue;
    seen.add(e.category);
    push(e.category, entries.filter(x => x.category === e.category));
  }

  return groups;
}
