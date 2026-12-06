// T-UI-20 守卫：更新弹窗的分组**不得静默丢弃条目**
//
// ★ 守的是什么（真实缺陷，2026-10-12 实测）：
//   原实现是
//       const grouped = ORDER.map(c => ({cat:c, items:entries.filter(e=>e.category===c)}))
//                            .filter(g => g.items.length > 0);
//   它只遍历 7 个已知 category —— 词表外的条目**根本不在遍历范围内**，于是被静默丢弃。
//   实测 seed：446 条 changelog 有 **145 条（32.5%）** 在更新弹窗里永远不显示
//   （honest 43 / ui 27 / test 22 / release 16 / data 15 等 16 种）。
//   界面上看不出来（只是"条目少了"，不报错），只能靠单测钉死。
//
// ★ 为什么能测"真行为"：分组逻辑已抽成纯函数 `groupEntries`（无 React、无 DOM），
//   所以这里是**直接调函数断言输出**，不是正则扫源码 —— 判据与它要守的东西同源。
//
// ★ 唯一一条静态断言（末尾）：防止有人在 UpdateDialog.tsx 里**再维护一份**
//   ORDER / CAT_META / filter —— "同一件事两个版本"是这个项目反复踩的坑，
//   一旦出现两份，改了这份那份不生效，界面又开始说谎。

import { describe, expect, it } from 'vitest';
import { groupEntries, CAT_META, CAT_FALLBACK, type Entry } from './updateGrouping';

const e = (category: string, title = '条目'): Entry => ({
  version: '4.63.0', category, title, detail: null, module: null,
});

describe('T-UI-20 更新弹窗分组：一条都不能丢', () => {
  it('各组条目数之和 === 输入条数（含词表外分类）', () => {
    const input = [e('feature'), e('fix'), e('honest'), e('ui'), e('release'), e('feature')];
    const g = groupEntries(input);
    expect(g.reduce((s, x) => s + x.items.length, 0)).toBe(input.length);
  });

  it('词表外分类不会被静默丢弃', () => {
    const g = groupEntries([e('honest'), e('ui'), e('test')]);
    expect(g.map(x => x.cat)).toEqual(['honest', 'ui', 'test']);
    expect(g.every(x => x.unknown)).toBe(true);
  });

  it('未知分类各成一组：不合并成「其他」、不编中文语义', () => {
    const g = groupEntries([e('honest'), e('ui')]);
    // 两个不同的未知分类必须是两个组，不能合并
    expect(g.length).toBe(2);
    // 未知分类原样显示，不编造中文语义
    expect(g[0].label).toBe('honest');
    expect(g[1].label).toBe('ui');
  });

  it('未知分类用中性灰样式', () => {
    const g = groupEntries([e('release')]);
    expect(g[0].css).toBe(CAT_FALLBACK.css);
    expect(g[0].icon).toBe(CAT_FALLBACK.icon);
    expect(g[0].unknown).toBe(true);
  });

  it('未知分类严格排在 7 个已知类之后', () => {
    const g = groupEntries([e('honest'), e('feature'), e('ui'), e('breaking'), e('test')]);
    const idx = (f: (x: (typeof g)[number]) => boolean) =>
      g.map((x, i) => ({ x, i })).filter(o => f(o.x)).map(o => o.i);
    const known = idx(x => !x.unknown);
    const unknown = idx(x => x.unknown);
    expect(known.length).toBeGreaterThan(0);
    expect(unknown.length).toBeGreaterThan(0);
    expect(Math.max(...known)).toBeLessThan(Math.min(...unknown));
  });

  it('已知 7 类保持既有中文语义与固定顺序', () => {
    const g = groupEntries([e('docs'), e('breaking'), e('fix')]);
    expect(g.map(x => x.cat)).toEqual(['breaking', 'fix', 'docs']);
    expect(g[0].label).toBe(CAT_META['breaking'].label);
    expect(g[0].unknown).toBe(false);
  });

  it('空条目 → 空分组，不报错', () => {
    expect(groupEntries([])).toEqual([]);
  });

  it('同一未知分类的多条会归到同一组', () => {
    const g = groupEntries([e('honest', 'a'), e('ui', 'b'), e('honest', 'c')]);
    const honest = g.find(x => x.cat === 'honest')!;
    expect(honest.items.length).toBe(2);
  });
});

// ---- 静态断言：UpdateDialog 不得再自己维护一份分类表/过滤 ----
const SRC = import.meta.glob('./*.tsx', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

describe('T-UI-20 不得出现「两份分类表」', () => {
  it('UpdateDialog.tsx 必须复用 updateGrouping，不得自建 ORDER / CAT_META', () => {
    const src = Object.entries(SRC).find(([p]) => p.endsWith('UpdateDialog.tsx'))?.[1] ?? '';
    // 读不到源码 = 守卫空转，直接判红
    expect(src.length).toBeGreaterThan(0);
    // 必须调用统一分组函数
    expect(src).toContain('groupEntries');
    // 剥掉注释后再判，避免"注释里提到 ORDER"造成误报
    const code = src
      .split('\n')
      .filter(l => !l.trimStart().startsWith('//') && !l.trimStart().startsWith('*'))
      .join('\n');
    // 不得自建 ORDER / CAT_META（与 updateGrouping 里的那份重复就会漂）
    expect(code).not.toMatch(/const\s+ORDER\s*=/);
    expect(code).not.toMatch(/const\s+CAT_META\s*=/);
    // 不得自己写按 category 过滤
    expect(code).not.toMatch(/\.filter\(\s*e\s*=>\s*e\.category\s*===/);
  });
});
