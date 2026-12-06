// useVirtualGrid 契约测试（★ v4.112.0 · docs/16 C2）
//
// 为什么写它：虚拟滚动最典型的两个缺陷都是**静默**的 ——
//   ① 漏渲染：滚到某处出现一片空白，只有滚到那才看得出，人工几乎必漏；
//   ② 列数算错：虚拟化前后列数不一致，筛选一下就跳版。
// 这两条都能用纯函数断言锁死，不必渲染 DOM（本项目 vitest 无 jsdom）。
//
// ★ 变异纪律：写完要做变异验证（把公式故意改错，确认判红），永远绿的守卫等于没守卫。

import { describe, expect, it } from 'vitest';
import { FIRST_PAINT_ROWS, gridCols, visibleRowRange } from './useVirtualGrid';
import GALLERY_SRC from '../features/gallery/GalleryPanel.tsx?raw';

describe('gridCols 列数公式', () => {
  it('与 CSS repeat(auto-fill, minmax(150px,1fr)) 同公式', () => {
    // 800 = 5 列 * 150 + 4 * 10 间隙 → (800+10)/(150+10) = 5.06 → 5
    expect(gridCols(800, 150, 10)).toBe(5);
    // 810 也只够 5 列（第 6 列需要 160）
    expect(gridCols(810, 150, 10)).toBe(5);
    // 970 = 6*150 + 5*10 = 950，余 20 仍不足一列 → 6
    expect(gridCols(970, 150, 10)).toBe(6);
  });

  it('宽度未知（0 / 负）时退化为 1 列，不返回 0 列', () => {
    expect(gridCols(0, 150, 10)).toBe(1);
    expect(gridCols(-100, 150, 10)).toBe(1);
  });

  it('再窄也至少 1 列（防止除出 0 列后 start/end 全塌成 0）', () => {
    expect(gridCols(10, 150, 10)).toBe(1);
  });
});

describe('visibleRowRange 可见行区间', () => {
  const base = { rows: 100, overscan: 2, viewH: 800 };

  it('顶部未滚动时从第 0 行开始，且覆盖整屏', () => {
    const r = visibleRowRange({ ...base, scrolledPast: 0, rowH: 110 });
    expect(r.first).toBe(0);
    // ceil((0+800)/110) = 8，+2 overscan = 10
    expect(r.last).toBe(10);
  });

  it('向下滚动时窗口跟着走，不会停在顶部', () => {
    const r = visibleRowRange({ ...base, scrolledPast: 1100, rowH: 110 });
    // floor(1100/110) = 10，-2 = 8
    expect(r.first).toBe(8);
    expect(r.last).toBe(20);
  });

  it('overscan 让窗口比视口大（上下各多 2 行）—— 宁可多渲染也不漏', () => {
    const r = visibleRowRange({ ...base, scrolledPast: 1100, rowH: 110 });
    const visibleRows = 800 / 110;
    expect(r.last - r.first + 1).toBeGreaterThan(visibleRows);
  });

  it('首部不越界（滚动到顶再往上也是 0）', () => {
    const r = visibleRowRange({ ...base, scrolledPast: -500, rowH: 110 });
    expect(r.first).toBe(0);
  });

  it('尾部不越界（滚到底不会算出超过总行数的行）', () => {
    const r = visibleRowRange({ ...base, scrolledPast: 999999, rowH: 110 });
    expect(r.last).toBe(base.rows - 1);
  });

  it('行高未知（0）时只铺首屏行，绝不返回全部 —— 否则等于没虚拟化', () => {
    const r = visibleRowRange({ ...base, scrolledPast: 0, rowH: 0 });
    expect(r.first).toBe(0);
    expect(r.last).toBe(Math.min(base.rows - 1, FIRST_PAINT_ROWS - 1));
    expect(r.last).toBeLessThan(base.rows - 1);
  });

  it('总行数为 0 时返回空区间（last < first，渲染不出任何行）', () => {
    const r = visibleRowRange({ ...base, rows: 0, scrolledPast: 0, rowH: 110 });
    expect(r.last).toBeLessThan(r.first);
  });

  it('last 永远不小于 first（窗口不会反向）', () => {
    for (const past of [0, 37, 110, 999, 5000]) {
      const r = visibleRowRange({ ...base, scrolledPast: past, rowH: 110 });
      expect(r.last).toBeGreaterThanOrEqual(r.first);
    }
  });
});

describe('画廊必须真的接上虚拟化', () => {
  it('引入 useVirtualGrid', () => {
    expect(GALLERY_SRC).toContain("from '../../design/useVirtualGrid'");
  });

  it('未达阈值时按原样全量渲染（小画廊行为不变）', () => {
    // 守卫：虚拟化必须是「阈值以上才启用」，不能无条件替换网格
    expect(GALLERY_SRC).toMatch(/grid\.active\s*\?/);
  });
});
