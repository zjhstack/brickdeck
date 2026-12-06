// 侧栏导航增强 + 授权码收窄 的契约守卫（v4.118.0）
//
// ★ 守两件事：
//   ① **授权码只在诛仙世界专属板块显示**（用户原话：「只限于诛仙世界板块，其他板块不要显示」）。
//      改之前只有「选中游戏是诛仙」一道条件 → 任何页签顶上都会挂一行授权码。
//      这条最容易回退：把 `ZSX_AUTH_TABS.has(tab) &&` 删掉，界面照样能跑、tsc 照样绿。
//   ② **侧栏三件补充的语义**：最近访问去重/上限、折叠幂等、过滤是 AND 不是 OR、
//      「最近」组必须丢掉已下线的页签（否则留下点了没反应的死按钮）。

import { describe, expect, it } from 'vitest';

import {
  RECENT_GROUP,
  RECENT_LIMIT,
  filterGroups,
  matchesNav,
  pushRecent,
  recentGroup,
  toggleCollapsed,
} from './navLayout';

const SOURCES = import.meta.glob('../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(name: string): string {
  for (const [path, src] of Object.entries(SOURCES)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const APP = srcOf('App.tsx');

const GROUPS = [
  {
    name: '日常',
    items: [
      { key: 'check', label: '打卡' },
      { key: 'task', label: '任务看板' },
      { key: 'tpl', label: '任务模板' },
    ],
  },
  { name: '休闲', items: [{ key: 'music', label: '音乐' }] },
  {
    name: '诛仙世界',
    items: [
      { key: 'zsxecon', label: '诛仙经济' },
      { key: 'life', label: '生活职业收益' },
    ],
  },
];

describe('pushRecent：去重 + 最近的在前 + 上限', () => {
  it('新页签插到最前', () => {
    expect(pushRecent(['a', 'b'], 'c')).toEqual(['c', 'a', 'b']);
  });

  it('重复访问不占多个位置（去重后重排到最前）', () => {
    expect(pushRecent(['a', 'b', 'c'], 'b')).toEqual(['b', 'a', 'c']);
  });

  it('超过上限时截断，且保留最新的那条', () => {
    const list = ['a', 'b', 'c', 'd', 'e', 'f'];
    const out = pushRecent(list, 'g', RECENT_LIMIT);
    expect(out).toHaveLength(RECENT_LIMIT);
    expect(out[0]).toBe('g');
    // 最老的一条被挤掉
    expect(out).not.toContain('f');
  });

  it('空 key 不写进最近（否则会多出一个点了没反应的项）', () => {
    expect(pushRecent(['a'], '')).toEqual(['a']);
  });
});

describe('toggleCollapsed：幂等折叠', () => {
  it('折叠再展开回到原状', () => {
    const once = toggleCollapsed([], '日常');
    expect(once).toEqual(['日常']);
    expect(toggleCollapsed(once, '日常')).toEqual([]);
  });

  it('不动其他分组', () => {
    expect(toggleCollapsed(['日常'], '休闲')).toEqual(['日常', '休闲']);
  });
});

describe('matchesNav：空格分词是 AND，不是 OR', () => {
  it('单个词命中标签或 key 都算', () => {
    expect(matchesNav('模板', { key: 'tpl', label: '任务模板' })).toBe(true);
    expect(matchesNav('tpl', { key: 'tpl', label: '任务模板' })).toBe(true);
  });

  it('两个词必须同时命中（输「任务 模板」不该把「任务看板」也留下）', () => {
    expect(matchesNav('任务 模板', { key: 'tpl', label: '任务模板' })).toBe(true);
    expect(matchesNav('任务 模板', { key: 'task', label: '任务看板' })).toBe(false);
  });

  it('大小写不敏感', () => {
    expect(matchesNav('ZSXECON', { key: 'zsxecon', label: '诛仙经济' })).toBe(true);
  });

  it('空查询命中一切', () => {
    expect(matchesNav('   ', { key: 'x', label: '随便' })).toBe(true);
  });
});

describe('filterGroups：命中的保留，整组空的不留空标题', () => {
  it('只留命中项', () => {
    const out = filterGroups(GROUPS, '音乐');
    expect(out).toHaveLength(1);
    expect(out[0].name).toBe('休闲');
    expect(out[0].items.map((i) => i.key)).toEqual(['music']);
  });

  it('一个都不命中时返回空数组（由调用方显示「没有匹配」）', () => {
    expect(filterGroups(GROUPS, 'zzzz')).toEqual([]);
  });

  it('空查询原样返回，且是副本（不改注册表对象）', () => {
    const out = filterGroups(GROUPS, '');
    expect(out).toHaveLength(GROUPS.length);
    expect(out[0]).not.toBe(GROUPS[0]);
    expect(out[0].items).not.toBe(GROUPS[0].items);
  });
});

describe('recentGroup：死按钮与当前页签都要处理', () => {
  it('按最近顺序生成，名字固定', () => {
    const g = recentGroup(GROUPS, ['life', 'check']);
    expect(g?.name).toBe(RECENT_GROUP);
    expect(g?.items.map((i) => i.key)).toEqual(['life', 'check']);
  });

  it('注册表里已没有的 key 直接丢掉（页签下线后 localPrefs 还会有残值）', () => {
    const g = recentGroup(GROUPS, ['life', 'gone-tab', 'check']);
    expect(g?.items.map((i) => i.key)).toEqual(['life', 'check']);
  });

  it('排除当前页签', () => {
    const g = recentGroup(GROUPS, ['life', 'check'], 'life');
    expect(g?.items.map((i) => i.key)).toEqual(['check']);
  });

  it('一条都不剩时返回 null，而不是空组头', () => {
    expect(recentGroup(GROUPS, [])).toBeNull();
    expect(recentGroup(GROUPS, ['gone'], null)).toBeNull();
  });

  it('重复 key 只出现一次', () => {
    const g = recentGroup(GROUPS, ['check', 'check', 'life']);
    expect(g?.items.map((i) => i.key)).toEqual(['check', 'life']);
  });
});

describe('授权码只在诛仙世界板块显示', () => {
  it('白名单存在，且只放诛仙世界专属页签', () => {
    expect(APP).toContain('const ZSX_AUTH_TABS = new Set<Tab>(');
    const m = APP.match(/const ZSX_AUTH_TABS = new Set<Tab>\(\[([^\]]*)\]\)/);
    expect(m, 'ZSX_AUTH_TABS 的定义样式变了，这条守卫会失明').toBeTruthy();
    const keys = (m?.[1] ?? '').split(',').map((x) => x.trim().replace(/^'|'$/g, '')).filter(Boolean);
    // ★ 4.118.1：用户确认的「诛仙主流程」5 页
    expect(keys).toContain('zsxecon');
    expect(keys).toContain('life');
    expect(keys).toContain('check');
    expect(keys).toContain('task');
    expect(keys).toContain('chars');
    // ★ 跨游戏共用的页签不许进白名单 —— 那是「其他板块」
    for (const bad of ['music', 'mv', 'gallery', 'settings', 'theme', 'search', 'backup']) {
      expect(keys).not.toContain(bad);
    }
  });

  it('渲染处两道闸：页签在白名单里 且 顶栏当前游戏是诛仙', () => {
    // ★ 关键断言：授权码要出现，必须「页签在 ZSX_AUTH_TABS 里」**且**「gameCode 等于 zsx」。
    //   4.118.1 只留了页签条件、直接传字面量 "zsx"，结果选了别的游戏授权码还在（错）。
    //   4.118.2 改回：传 gameCode={gameCode}，并在前面加 gameCode === 'zsx' 这道闸。
    expect(APP).toContain(
      '{ZSX_AUTH_TABS.has(tab) && gameCode === \'zsx\' && <AuthCodeBar gameCode={gameCode} />}',
    );
    // ★ 反向断言：绝不能写回「只靠页签、脱离顶栏游戏」的版本（那是 4.118.1 的错版）。
    expect(APP).not.toContain('{ZSX_AUTH_TABS.has(tab) && <AuthCodeBar gameCode="zsx" />}');
  });

  it('组件自身仍保留「非诛仙不渲染」的第二道闸', () => {
    const bar = srcOf('AuthCodeBar.tsx');
    expect(bar).toContain("if (gameCode !== 'zsx') return null;");
  });
});

describe('侧栏接线：搜到的必须点得到，最近必须带电', () => {
  it('过滤态忽略折叠（否则搜到了却藏起来）', () => {
    expect(APP).toContain('const searching = q.trim().length > 0;');
    expect(APP).toContain('const folded = !searching && navCollapsed.includes(g.name);');
  });

  it('回车跳第一个命中项', () => {
    expect(APP).toMatch(/if \(e\.key === 'Enter'\)[\s\S]{0,120}goTab\(first\.key as Tab\)/);
  });

  it('最近访问随 goTab 记录，并落进偏好（重启后还在）', () => {
    expect(APP).toContain('pushRecent(prev, t)');
    expect(APP).toContain('savePrefs({ navRecent: next })');
  });

  it('折叠状态同样落进偏好', () => {
    expect(APP).toContain('toggleCollapsed(prev, name)');
    expect(APP).toContain('savePrefs({ navCollapsed: next })');
  });

  it('侧栏确实收到了这两个 prop（不然算了也没用）', () => {
    expect(APP).toContain('navRecent={navRecent}');
    expect(APP).toContain('navCollapsed={navCollapsed}');
    expect(APP).toContain('onToggleGroup={onToggleNavGroup}');
  });

  it('一键全收 / 全开：全收把所有分组都放进折叠表，全开清空', () => {
    expect(APP).toContain('onCollapseAll={onCollapseAllGroups}');
    expect(APP).toMatch(
      /const next = collapse \? TAB_GROUPS\.map\(\(g\) => g\.name\) : \[\];/,
    );
    expect(APP).toContain('savePrefs({ navCollapsed: next })');
  });

  it('导航按钮必须 memo 且回调用稳定的 goTab（内联箭头会让 memo 全量失效且不报错）', () => {
    expect(APP).toContain('const NavBtn = memo(function NavBtn(');
    expect(APP).toContain('onPick={goTab}');
    // 反例：不许出现内联箭头传 goTab
    expect(APP).not.toMatch(/onPick=\{\([^)]*\) => goTab\(/);
  });

  it('帮助页必须写上侧栏这三件事（没写的功能等于不存在）', () => {
    const help = srcOf('ShortcutHelp.tsx');
    expect(help).toContain('侧栏导航');
    expect(help).toContain('搜索框：空格分词');
    expect(help).toContain('折叠/展开该分组');
  });
});
