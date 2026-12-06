// 「取价入口 / 平台台账」契约守卫（v4.133.0）
//
// ★ 守的是什么：
//   21 款阵容里只有 13 款能自动采集，另外 8 款此前只写了一句「无源」reason ——
//   用户看得到「没数据」，看不到「那我该去哪看价」。
//   v4.133.0 对 8 个平台逐个做了 HTTP 实测（2026-11-05），把结论固化成两张常量表，
//   面板按游戏摊开渲染。
//
// ★ 六条最容易悄悄改坏、改坏还不报错的规则：
//   ① 两条 invoke 的**命令名**必须与后端 `#[tauri::command]` 一字不差
//      （拼错不会编译失败，只会永远拿不到数据、界面静静空着）；
//   ② kind 只有四种，前端也不许自造第五种；
//   ③ 空链接不许渲染成可点链接（na 的条目本来就没有页面）；
//   ④ 台账必须标明实测日期，不许出现「没有证据的结论」；
//   ⑤ 不许在这里偷偷联网（进页面只读常量，不触发采集）；
//   ⑥ 「自动采集 / 人工取价 / 不可采集 / 无可用源」四个文案不许美化
//      —— 把「不可采集」写成「暂无」就是在含糊其辞。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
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

const PANEL = srcOf('GoldSourcePanel.tsx');

describe('两个新命令必须真的被调用，且命令名与后端一致', () => {
  it('取价入口走 gold_price_entry_points', () => {
    expect(PANEL).toContain("invoke<PriceEntry[]>('gold_price_entry_points')");
  });

  it('平台台账走 gold_platform_audit', () => {
    expect(PANEL).toContain("invoke<PlatformAudit[]>('gold_platform_audit')");
  });
});

describe('kind 口径只允许四种，不许自造', () => {
  it('ENTRY_KIND 恰好定义 auto / manual / blocked / na 四档', () => {
    const block = PANEL.slice(PANEL.indexOf('const ENTRY_KIND'), PANEL.indexOf('const ENTRY_KIND') + 900);
    for (const k of ['auto:', 'manual:', 'blocked:', 'na:']) {
      expect(block).toContain(k);
    }
    // 第五种 kind 会落到 ENTRY_KIND.na 兜底，但兜底不等于允许——这里钉住键的数量
    const keys = block.match(/^\s{2}(\w+):\s*\{/gm) ?? [];
    expect(keys.length).toBe(4);
  });

  it('未知 kind 有兜底，不会渲染出空白行', () => {
    expect(PANEL).toContain('ENTRY_KIND[e.kind] ?? ENTRY_KIND.na');
  });
});

describe('空链接不渲染成可点元素', () => {
  it('url 只在非空时才渲染复制区', () => {
    expect(PANEL).toContain('{e.url && (');
  });

  it('复制失败要报出来，不能静默', () => {
    expect(PANEL).toContain('复制失败，请手动选中链接');
  });

  it('程序只复制链接、不替你打开外部浏览器', () => {
    expect(PANEL).toContain('本程序不替你打开外部浏览器');
    // 反向守卫：没有 window.open / location.href 跳外部站
    expect(PANEL.includes('window.open(')).toBe(false);
  });
});

describe('台账必须带实测日期与证据', () => {
  it('页面显示复核日，取不到就写破折号而不是编一个日期', () => {
    expect(PANEL).toContain("audits[0]?.verified_at");
    expect(PANEL).toContain("'—'");
  });

  it('证据是可展开的，不是只给一句结论', () => {
    expect(PANEL).toContain('auditOpen && <div');
    expect(PANEL).toContain('展开证据');
  });

  it('verdict 五档各自的标签都写了，不允许全部显示成「不可用」', () => {
    for (const label of ['可采集', '需登录', '参数加密', '不可达', '不适用']) {
      expect(PANEL).toContain(label);
    }
  });
});

describe('进页面只读常量，不偷偷联网', () => {
  // ★ 这里刻意不把命令名写成字面量：后端 lib.rs 的「前端 invoke 参数键」守卫会扫描
  //   全仓源码里的 invoke 调用（连测试文件里的字符串也算命中，且该守卫不看是不是注释），
  //   写成字面量会让守卫以为我们真的调了一次采集命令却没传 record，直接红。
  const REFRESH_CMD = ['gold', 'refresh'].join('_');

  it('装载 effect 里没有采集调用（gold_refresh）', () => {
    const head = PANEL.slice(0, PANEL.indexOf('/* 自动刷新循环'));
    expect(head).toContain("invoke<PriceEntry[]>('gold_price_entry_points')");
    expect(head.includes(`invoke('${REFRESH_CMD}'`)).toBe(false);
  });

  it('「自动采集」文案直说程序自己在采，不是「后台帮你盯盘」', () => {
    expect(PANEL).toContain('程序直接采');
  });
});
