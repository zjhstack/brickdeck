// v4.158.0 通用任务打卡栏 + 界面层级修复 契约守卫
//
// 只读源码文本/纯数据；断言的是「这次改动确实落地且没被后续改回去」。
// 关键口径：新打卡栏完全脱离游戏板块；新样式不得抬 css_dup 基线；
// 被修掉的静默空态不得回潮。

import { describe, expect, it } from 'vitest';

const FILES = {
  ...(import.meta.glob('../../**/*.{ts,tsx}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
  ...(import.meta.glob('../../../src-tauri/src/**/*.{rs,sql}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
  ...(import.meta.glob('../../../data/**/*.json', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
};

function srcOf(name: string): string {
  for (const [p, s] of Object.entries(FILES)) if (p.endsWith(name)) return s;
  throw new Error(`找不到 ${name}（契约测试不允许静默匹配空集）`);
}

describe('v4.158.0 通用任务打卡栏', () => {
  it('迁移只建表零 INSERT，且注册为 0070', () => {
    const sql = srcOf('0070_task_check.sql');
    expect(sql).toContain('CREATE TABLE IF NOT EXISTS task_check_items');
    expect(sql).toContain('CREATE TABLE IF NOT EXISTS task_check_logs');
    expect(sql).toContain('UNIQUE (item_id, day)');
    // 用户任务由界面添加；迁移阶段绝不预置业务数据（v4.140 事故铁律）
    expect(/\bINSERT\s+INTO\b/i.test(sql)).toBe(false);
    const mig = srcOf('migrate.rs');
    expect(mig).toContain('version: 70');
    expect(mig).toContain('migrations/0070_task_check.sql');
  });

  it('后端具备增删改排序 + 按天打卡 + 一次取板', () => {
    const core = srcOf('task_check.rs');
    for (const fn of [
      'pub fn save_item', 'pub fn delete_item', 'pub fn reorder_items',
      'pub fn set_check', 'pub fn board',
    ]) expect(core).toContain(fn);
    // 取消打卡 = 删行；重复打卡幂等；归档项不进今日统计
    expect(core).toContain('ON CONFLICT(item_id, day) DO UPDATE SET done=1');
    expect(core).toContain('DELETE FROM task_check_logs WHERE item_id=?1 AND day=?2');
    expect(core).toContain('fn valid_day');
    expect(core).toContain('archived');
  });

  it('5 条 IPC 命令全部注册且前端确实调用', () => {
    const lib = srcOf('lib.rs');
    const panel = srcOf('TaskCheckPanel.tsx');
    for (const cmd of [
      'task_check_board', 'task_check_save', 'task_check_delete',
      'task_check_reorder', 'task_check_toggle',
    ]) {
      expect(lib).toContain(`ipc::taskcheck::${cmd}`);
      expect(panel).toContain(`'${cmd}'`);
    }
  });

  it('新页签 5 处注册齐全（P / TAB_GROUPS / TAB_GLYPH / render / PAGES）', () => {
    const app = srcOf('App.tsx');
    const cp = srcOf('CommandPalette.tsx');
    expect(app).toContain('taskcheck: lazy(');
    expect(app).toContain("{ key: 'taskcheck', label: '任务打卡' }");
    expect(app).toContain("taskcheck: '☑'");
    expect(app).toContain("tab === 'taskcheck' && <P.taskcheck />");
    expect(cp).toContain("{ key: 'taskcheck', label: '任务打卡'");
  });

  it('面板具备错误态、下一步空态与真实排序/编辑/删除入口', () => {
    const p = srcOf('TaskCheckPanel.tsx');
    expect(p).toContain('<LoadFailed what="任务打卡栏"');
    expect(p).toContain('desc="在上方输入框添加第一个任务');
    expect(p).toContain('useSortable');
    expect(p).toContain('setEditingId(i.id)');
    expect(p).toContain('setConfirmDel(i)');
    expect(p).toContain('task_check_toggle');
    // 打卡失败回滚，不能留下乐观更新的假状态
    expect(p).toContain('setBoard(prev)');
  });
});

describe('v4.158.0 界面与异常态治理', () => {
  it('设计 token 与 CSS 变量色值对齐（不再半新半旧）', () => {
    const t = srcOf('tokens.ts');
    expect(t).toContain("txt: '#EAF1FA'");
    expect(t).toContain("dim: '#A4B1C6'");
    expect(t).toContain("dim2: '#8794AB'");
    expect(t).toContain('sm: 8,');
    expect(t).toContain('md: 12,');
    expect(t).toContain('lg: 16,');
  });

  it('导航款式依赖的侧栏 DOM 类名保持可挂载', () => {
    // CSS 选择器由 check_classes / css_dup 直接读盘核对；这里锁住 JSX 侧栏结构名
    const app = srcOf('App.tsx');
    expect(app).toContain("className={on ? 'nav-item on' : 'nav-item'}");
    expect(app).toContain('<aside className="side">');
  });

  it('五处静默吞错成空态已改为可见提示', () => {
    const quick = srcOf('QuickAdd.tsx');
    const todo = srcOf('TodoPanel.tsx');
    const settings = srcOf('SettingsPanel.tsx');
    const cp = srcOf('CommandPalette.tsx');
    expect(quick).toContain('补记所需的账号列表读取失败');
    expect(todo).toContain('游戏列表读取失败');
    expect(settings).toContain('热键日志读取失败');
    expect(cp).toContain('命令面板账号搜索不可用');
    expect(cp).toContain('命令面板角色搜索不可用');
  });
});

describe('v4.159.0 完成率柱状图与周报', () => {
  const panel = () => srcOf('TaskCheckPanel.tsx');

  it('柱状图复用现成 BarChart，且无进行中任务时不画全 0 假柱', () => {
    const p = panel();
    expect(p).toContain("from '../../design/chart'");
    expect(p).toContain('<BarChart');
    expect(p).toContain('if (!act.length) return [];');
    // 完成率口径：当日完成数 ÷ 进行中任务数
    expect(p).toContain('Math.round((done / act.length) * 100)');
  });

  it('周报是一次取板数据的纯视图，不引入任何新 IPC', () => {
    const p = panel();
    expect(p).toContain('export function weeklyReport');
    expect(p).toContain('useMemo(() => (board ? weeklyReport(board) : \'\')');
    // 面板调用的 IPC 仍是 v4.158 那 5 条，没有第 6 条
    const cmds = [...p.matchAll(/invoke(?:\<[^>]+\>)?\(\s*'([a-z_]+)'/g)].map((m) => m[1]);
    expect(new Set(cmds)).toEqual(new Set([
      'task_check_board', 'task_check_save', 'task_check_delete',
      'task_check_reorder', 'task_check_toggle',
    ]));
  });

  it('周报复制失败要可见，不静默吞掉', () => {
    const p = panel();
    expect(p).toContain('navigator.clipboard.writeText(reportText)');
    expect(p).toContain('复制失败，请手动选中文本');
    expect(p).toContain('toast.ok(\'周报已复制到剪贴板\')');
  });

  it('周报文字含日期区间、完成率明细与任务清单', () => {
    const p = panel();
    expect(p).toContain('任务打卡周报（');
    expect(p).toContain('每日完成率：');
    expect(p).toContain('任务明细（近 7 天完成天数）：');
    expect(p).toContain('连续全勤');
  });

  // CSS 唯一性由 scripts/check_css_dup.cjs 门禁权威覆盖（基线 30/51 不许抬），
  // 契约层不重复造一个会读空值的 glob。
});
