// 打卡矩阵「单格乐观更新」契约守卫（v4.89.2）
//
// ★ 守的是什么（2026-10-19 用户录屏实证的真 bug）：
//   用户按账号筛选（1002·青云区，3 个角色）后点「角色庚」的格子，
//   账面正确落库（task_completions 里 character_id=13 记上了），
//   但**格子永远不亮**；再点还提示「本周期已经记过了」。
//   取消筛选后能看到勾打到了「角色丁」头上 —— 别人的行。
//
//   根因：`toggle` 收到的 rowIdx 是**过滤后** `rows` 的下标（3 行里的 0/1/2），
//   而 `setData` 里 `cur.rows` 是 `today_checklist` 返回的**全量**角色列表（18 行）。
//   旧代码直接 `next[rowIdx]` —— 点第 0 行翻到的是全局第 0 行（角色丁），
//   而不是角色庚。写入用 `row.character_id`（过滤后的行）所以账是对的，
//   只有视觉翻错行 —— 这正是最难看穿的那类 bug：数据没问题，界面说谎。
//
// ★ 三条规则（各有一条断言钉住）：
//   ① 乐观更新必须按 **character_id** 在全量 rows 里定位（findIndex），
//      不许直接用 rowIdx 索引 cur.rows —— 两套下标体系混用即错位。
//   ② 翻格必须同时重算该行的 done_count（行头 x/N 与列头 dn/n 都读它），
//      只翻 cells 会让统计停在旧值。
//   ③ 定位不到（gi < 0）必须原样返回，不许静默翻第 0 行兜底。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

const PANEL = 'ChecklistPanel.tsx';

function panelSrc(): string {
  for (const [path, src] of Object.entries(SOURCES)) {
    if (path.endsWith(PANEL)) return src;
  }
  throw new Error(`找不到 ${PANEL}，契约测试静默匹配到空集等于全空转`);
}

describe('单格乐观更新：过滤后下标必须换算成全局行', () => {
  const src = panelSrc();

  it('① 乐观更新按 character_id 定位，不用 rowIdx 直接索引 cur.rows', () => {
    // 必须有 findIndex + character_id 定位
    expect(src).toMatch(/cur\.rows\.findIndex\(\s*\(r\)\s*=>\s*r\.character_id\s*===\s*row\.character_id\s*\)/);
    // 不许出现旧的错位写法：从 cur.rows 切片后直接用 rowIdx 取行
    expect(src).not.toMatch(/const next = cur\.rows\.slice\(\);\s*\n\s*const row = next\[rowIdx\]/);
  });

  it('② 翻格同时重算 done_count', () => {
    // done_count 必须由 cells 现算，不能留着旧值
    expect(src).toMatch(/done_count:\s*cells\.filter\(\(x\)\s*=>\s*x\.done\)\.length/);
  });

  it('③ 定位不到时原样返回，不兜底翻第 0 行', () => {
    expect(src).toMatch(/if \(gi < 0\) return cur;/);
    // 兜底成 next[0] 是错位修复里最危险的写法
    expect(src).not.toMatch(/gi < 0[^}]*next\[0\]/);
  });
});
