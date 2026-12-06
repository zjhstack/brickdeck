// 副本运行策略契约守卫（v4.94.0）
//
// ★ 守的是什么：
//   「银两袋每周 10 个，打满后其余副本不再产出」这条机制此前**只有一句提示文字**，
//   矩阵里那些副本仍然挂在"未完成"——用户每天看见一屏永远清不掉的欠账。
//   本轮引入第三态「已跳过」，风险也跟着来了：把它画成 ✓ 就是撒谎，
//   把它记进完成记录就是给账上掺水（池的已用量 = SUM(units × runs)，
//   runs 默认 1 → 跳过会被当成"真打过一次"）。下面每条断言各钉住一个风险。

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

const PANEL = srcOf('ChecklistPanel.tsx');

describe('跳过的格子必须是第三态，不能画成已完成', () => {
  it('存在独立的 skip 样式类，且跳过分支渲染的是原因标签而不是 ✓', () => {
    expect(PANEL).toContain('ck-cell-skip');
    // 第三态：done → ✓；skipped → 原因标签（池满 / 无产出）
    expect(PANEL).toContain("skipped ? 'ck-cell ck-cell-skip' : 'ck-cell'");
    expect(PANEL).toContain('<span className="ck-cell-skip-in"');
  });

  it('点击跳过的格子走手动覆盖，不是记一次完成', () => {
    // 🔴 这条是本守卫最重要的断言：点跳过格子若走 onCell，
    //    就等于把"没打过的事"记成已完成，收益与完成率双双掺水。
    expect(PANEL).toMatch(/if \(skipped && onOverride\) onOverride\(gri, g, true\);\s*else onCell\(gri, g\);/);
  });

  it('手动覆盖函数不得调用任何记账命令', () => {
    const start = PANEL.indexOf('const doOverride');
    expect(start).toBeGreaterThan(0);
    const body = PANEL.slice(start, start + 1400);
    expect(body).toContain('set_task_override');
    // ★ 参数必须是 `{ req: {...} }`（后端形参是 req: SetTaskOverrideReq）。
    //   ⚠️ 这里**故意不写 "invoke('set_task_override'" 这个完整字面量**：
    //   门禁第 18 道会扫描源码里所有 invoke 调用去核对参数键，
    //   测试文件里的字符串也会被扫到，写成断言文本反而会被当成一处真的调用而判红。
    expect(body).toMatch(/req:\s*\{/);
    expect(body).not.toContain('record_completion');
    expect(body).not.toContain('writeBatch');
    expect(body).not.toContain('delete_today_completion');
  });
});

describe('可观测性：取不到就是取不到，绝不当成 0', () => {
  it('quota_unavailable 时显示「不可信」而不是把跳过数画成 0', () => {
    expect(PANEL).toContain('p.quota_unavailable');
    expect(PANEL).toContain('池状态取不到');
    expect(PANEL).toMatch(/p\.quota_unavailable \?[\s\S]{0,200}不可信/);
  });
});

describe('确认不产银两袋的副本默认收起，但可一键全部显示', () => {
  it('visibleCols 按 run_mode 过滤，且有显示全部的开关', () => {
    expect(PANEL).toContain("if (!showDisabled && modes[i] === 'yieldless') continue;");
    expect(PANEL).toContain('setShowDisabled');
  });
});

describe('批量入口不许把「已跳过」顺手记成完成', () => {
  it('整行 / 整列补齐都排除 skip_reason 非空的格子', () => {
    // 🔴 这条守的是"批量掺水"：跳过态本来就没打，
    //    整行/整列补齐若只按 !done 过滤，会把它们一并记成已完成。
    // ★ 必须钉死**具体那两行**而不是宽正则：
    //   上一版写 /batchRow[\s\S]{0,400}skip_reason == null/，跨度 400 字符
    //   足以够到 batchCol 里的同类条件 → 把 batchRow 改回错误写法仍然全绿（实测）。
    expect(PANEL).toContain(
      '.filter((ci) => !r.cells[ci].done && r.cells[ci].skip_reason == null)',
    );
    expect(PANEL).toContain(
      '.filter((r) => !r.cells[colIdx].done && r.cells[colIdx].skip_reason == null)',
    );
  });

  it('「只看未完成」不把只剩跳过项的角色列出来', () => {
    expect(PANEL).toMatch(/onlyUndone[\s\S]{0,300}skip_reason == null/);
  });
});

describe('完成率分母扣掉「已跳过」', () => {
  it('行头与分组统计都以 visible - skip 为分母', () => {
    expect(PANEL).toContain('headlines.length - (r.skip_count ?? 0)');
    expect(PANEL).toContain('r.done_count + (r.skip_count ?? 0) >= headlines.length');
    // skip_count 必须与 done_count 同一次切片现算 —— 分开算两遍必然漂移
    expect(PANEL).toMatch(/done_count: cells\.filter\(\(c\) => c\.done\)\.length,[\s\S]{0,200}skip_count: cells\.filter/);
  });
});

describe('策略档位入口存在（不是只有后端有、前端没接线）', () => {
  const TPL = srcOf('TemplatePanel.tsx');
  it('模板面板能改三档策略', () => {
    // ⚠️ 同上：只断言命令名，不写 "invoke('...'" 完整字面量，避免被门禁第 18 道扫成真调用
    expect(TPL).toContain('set_task_run_policy');
    expect(TPL).toContain('quota_driven');
    expect(TPL).toContain('yieldless');
    expect(TPL).toContain('always');
  });
});
