// v4.147.0「周期重置卡顿」优化契约守卫（源码级，无需 DOM）
//
// ★ 本轮真凶（真库 1151 条打卡 / 59 模板实测）：
//   不是单条 SQL 慢，而是「扇出 × 全局 DB 锁串行」：
//   ① 保存/删除周期重置规则 → rekey_completions_to_rules 每行 3 查询 + 逐条 autocommit
//   ② list_tasks 每行调 is_completed（内部 3 查询）= 59 模板 × 3 = 177 次查询
//   ③ 批量打卡后每个 target 重算一次账号健康快照（100+ 次）
//   ④ 打卡页 loadQuota 依赖 data，每次矩阵刷新都多发一次 quota_status IPC
//
// ★ 这些优化全是「看不见的性能」：编译不报、测试不红、界面照常显示，
//   回退后用户只会再次感到"重置卡很久"却没人知道哪一步退化。故用契约钉死。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

// 从 src/features/task/ 出发，src-tauri 在项目根 → 需回退三级
const RS = import.meta.glob('../../../src-tauri/src/**/*.rs', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(map: Record<string, string>, name: string): string {
  for (const [p, s] of Object.entries(map)) if (p.endsWith(name)) return s;
  throw new Error(`找不到 ${name}`);
}

/** 剥掉注释再断言，避免说明文字里提到旧代码形态导致假红 */
function codeOnly(s: string): string {
  return s.replace(/\/\*[\s\S]*?\*\//g, '').replace(/\/\/[^\n]*/g, '');
}

describe('周期重置性能：后端批量化不可回退', () => {
  const migrate = codeOnly(srcOf(RS, 'data/migrate.rs'));
  const completion = codeOnly(srcOf(RS, 'core/completion.rs'));
  const task = codeOnly(srcOf(RS, 'ipc/task.rs'));

  it('rekey 用预加载规则 + cycle_key_at 纯函数，不再每行查库', () => {
    const fn = migrate.slice(migrate.indexOf('fn rekey_completions_to_rules'));
    const body = fn.slice(0, fn.indexOf('\npub ') > 0 ? fn.indexOf('\npub ') : 3000);
    expect(body).toContain('cycle_key_at');        // 纯函数算键
    expect(body).toContain('fixes.push');           // 先收集变更
    expect(body).toContain('is_autocommit');        // 单事务（外层已开事务则不重复 BEGIN）
    // 旧形态：循环内 template_game_id / cycle_key_for 逐行查库 —— 必须消失
    expect(body).not.toMatch(/for\s+\(id,[^)]*\) in rows[\s\S]{0,400}cycle_key_for\(/);
  });

  it('list_tasks 用批量完成判定，不再每行调 is_completed', () => {
    expect(task).toContain('completed_for_templates');
    const fn = task.slice(task.indexOf('pub fn list_tasks'));
    const body = fn.slice(0, fn.indexOf('\n#[tauri::command]'));
    expect(body).not.toMatch(/completion::is_completed\(/);
  });

  it('completed_for_templates 与 cycle_key_for 共用规则真源', () => {
    const fn = completion.slice(completion.indexOf('pub fn completed_for_templates'));
    const body = fn.slice(0, fn.indexOf('\nfn fill_source_str'));
    expect(body).toContain('cycle_key_at');
    expect(body).toContain('cycle_key_calendar');   // 无规则时回退口径一致
  });

  it('批量记账/撤销的健康快照按账号去重', () => {
    for (const name of ['pub fn record_completion_batch', 'pub fn undo_completion_batch']) {
      const fn = task.slice(task.indexOf(name));
      const body = fn.slice(0, fn.indexOf('\n#[tauri::command]'));
      expect(body).toMatch(/accounts\.sort_unstable\(\)/);
      expect(body).toMatch(/accounts\.dedup\(\)/);
      expect(body).not.toMatch(/for t in &req\.targets\s*\{\s*reconcile_char_health_today/);
    }
  });
});

describe('周期重置性能：前端 loadQuota 不随矩阵数据重复触发', () => {
  const panel = codeOnly(srcOf(SOURCES, 'ChecklistPanel.tsx'));

  it('loadQuota 的 effect 只依赖 loadQuota，不含 data', () => {
    expect(panel).toMatch(/useEffect\(\(\)\s*=>\s*\{\s*void loadQuota\(\);\s*\},\s*\[loadQuota\]\)/);
    expect(panel).not.toMatch(/\[loadQuota,\s*data\]/);
  });
});
