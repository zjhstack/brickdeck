// 打卡矩阵「行（角色名）排序」契约守卫（v4.74.7）
//
// ★ 守的是什么（2026-10-17 用户截图点名）：
//   打卡矩阵里角色行（角色癸 11/38 …）的顺序此前只能去「角色名录」页改 ——
//   矩阵本身拖不动。用户原话：「每个名称项都可被拖动排序（或用上移/下移按钮），
//   所有板块内的名称都支持顺序调整，交互方式保持一致」。
//
// ★ 五条最容易悄悄改坏的规则（各有一条断言钉住）：
//   ① **落库通道只有一份**：矩阵与名录都必须走 `reorder_characters`
//      （characters.sort_order）。谁在矩阵里另写一套 localStorage 顺序，
//      两页顺序必然分裂 —— 这是本项目反复踩的「同一件事两份定义」坑。
//   ② **跨账号拒绝**：拖动 / ↑↓ 都必须先判同一账号 —— 跨账号不是排序，
//      是把角色塞进别的区服（名录页 v4.73.3 就定下的规则）。
//   ③ **在全序上换算**：必须在 `data.rows`（未过滤的完整顺序）上做移动，
//      不能在「只看未完成 / 搜索过滤」后的可见子集上换位 —— 否则隔着
//      被滤行的两行会被当成相邻，落库顺序就错了。
//   ④ **乐观更新 + 回读确认**：新顺序要先上屏（setData），再 invoke，
//      然后 load 回读 —— 只看前端 state 等于自己证明自己；失败必须回读
//      库里的真顺序（界面不许说谎）。
//   ⑤ **视觉反馈与单行禁用**：拖拽三态类名必须在 CSS 里真实存在，
//      单行（rows.length < 2）不得出现手柄 —— 「看起来可拖但顺序不变」
//      的假实现就漏抓在这两条上。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx,css}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

// Rust 源码单独一把（矩阵行序的落库语义在后端 checklist.rs 里）。
// ★ 层级注意：本文件在 src/features/task/ 下，回项目根要**三级** ..；
//   少一级会静默匹配到空集（find 返回 undefined），断言等于全空转。
const RS_SOURCES = import.meta.glob('../../../src-tauri/src/**/*.rs', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function src(suffix: string): string {
  const hit = Object.entries(SOURCES).find(([p]) => p.endsWith(suffix));
  if (!hit) throw new Error(`守卫找不到源码：${suffix}（glob 键：${Object.keys(SOURCES).join(', ')}）`);
  return hit[1];
}

const CK = src('./ChecklistPanel.tsx');
const CHAR = src('CharacterPanel.tsx');
// ★ CSS 不在这里读：vitest 里 css 走 Vite 管线，?raw 拿到的是**空串**（实测）。
//   「TSX 用了的类名必须在 index.css 里有定义」由门禁 check_classes.cjs 反查兜底，
//   那道门禁失败会直接挡发版 —— 职责不重。
const CHECKLIST_RS = Object.entries(RS_SOURCES)
  .find(([p]) => p.endsWith('core/checklist.rs'))?.[1] ?? '';
const ACCOUNT_RS = Object.entries(RS_SOURCES)
  .find(([p]) => p.endsWith('core/account.rs'))?.[1] ?? '';
const CHARACTER_RS = Object.entries(RS_SOURCES)
  .find(([p]) => p.endsWith('ipc/character.rs'))?.[1] ?? '';

// ── ① 落库通道只有一份 ────────────────────────────────────────────────
// ⚠️ 断言必须写成**正则**而不是 contains("invoke('reorder_characters'")：
//   lib.rs 有两道守卫会扫**所有** src 文件（含本测试文件）——
//   ① 「命令都在后端注册了」在**原文**上找 invoke\('xxx'，字符串原样出现
//      就会被当成真调用，拆一半（reorder_）还会报"命令未注册"；
//   ② 「invoke 参数键核对」剥注释后找同一形态，后面没有 { ids } 就误报。
//   正则写法 invoke\(\s*['"]… 里 invoke 后面跟的是反斜杠，两道守卫都匹配不到；
//   对被测源码（真调用处）语义完全等价。
describe('行排序：落库通道与名录同源', () => {
  it('矩阵父级必须走 reorder_characters 落库（不许另起 localStorage 一套）', () => {
    expect(CK).toMatch(/invoke\(\s*['"]reorder_characters['"]/);
  });
  it('名录页同样走 reorder_characters —— 两页共用 characters.sort_order', () => {
    expect(CHAR).toMatch(/invoke\(\s*['"]reorder_characters['"]/);
  });
  it('后端矩阵行序必须尊重共享排序键（否则落库了矩阵也不变 —— 假实现）', () => {
    // ★ v4.75.0：账号序 + 角色序都抽成 core/account 的两个常量，矩阵查询引用它们。
    //   旧断言钉的是 ORDER BY a.label, CASE WHEN ch.sort_order... 字面量，
    //   账号顺序可调后已换成常量引用（migrate.rs 里有配套的常量断言）。
    expect(CHECKLIST_RS).toMatch(/ACCOUNT_SORT_KEY/);
    expect(CHECKLIST_RS).toMatch(/CHARACTER_SORT_KEY/);
  });
  it('排序键常量定义在 core/account.rs 且带哨兵语义', () => {
    expect(ACCOUNT_RS).toMatch(/pub const ACCOUNT_SORT_KEY/);
    expect(ACCOUNT_RS).toMatch(/pub const CHARACTER_SORT_KEY/);
  });
  it('名录查询同样引用两个常量（两页不许各写一套 ORDER BY）', () => {
    expect(CHARACTER_RS).toMatch(/ACCOUNT_SORT_KEY/);
    expect(CHARACTER_RS).toMatch(/CHARACTER_SORT_KEY/);
  });
});

// ── ①b 账号（分组）排序（v4.75.0）────────────────────────────────────
describe('账号分组排序：矩阵与名录同一条落库通道', () => {
  it('两个面板都必须走 reorder_accounts 落库', () => {
    expect(CK).toMatch(/invoke\(\s*['"]reorder_accounts['"]/);
    expect(CHAR).toMatch(/invoke\(\s*['"]reorder_accounts['"]/);
  });
  it('后端 reorder_accounts 存在且按游戏校验（core/account.rs）', () => {
    expect(ACCOUNT_RS).toMatch(/pub fn reorder_accounts/);
    expect(ACCOUNT_RS).toMatch(/game_id/);
  });
  it('分组层必须用 ns 分区（嵌套列表共用 data-sort-idx 会定位错）', () => {
    // 分组（外层）与角色行/卡（内层）嵌套：外层引擎必须用另一套属性名，
    // 否则拖分组时指针经过角色行会命中行的下标，顺序当场错乱。
    expect(CK).toMatch(/ns: 'acct'/);
    expect(CHAR).toMatch(/ns: 'acct'/);
  });
  it('分组排序也必须有乐观更新 + 回读 + busy 守卫', () => {
    expect(CK).toMatch(/const reorderAccountGroups = useCallback/);
    expect(CK).toMatch(/if \(acctBusyRef\.current\) return;/);
    expect(CK).toMatch(/setData\(\{ \.\.\.cur, rows: nextRows \}\)/);
    expect(CHAR).toMatch(/const reorderAccountGroups = useCallback/);
    expect(CHAR).toMatch(/if \(acctBusyRef\.current\) return;/);
  });
  it('两个面板都有账号顺序恢复默认入口', () => {
    expect(CK).toMatch(/const restoreAccountOrder = useCallback/);
    expect(CHAR).toMatch(/const restoreAccountOrder = useCallback/);
  });
});

// ── ①c 角色重排序号从 1 开始（v4.75.0 修的真 bug 的契约守卫）─────────
// ★ 这个 bug 从 v4.73.3 活到 v4.74.8：reorder_characters 按下标 i 从 0 落库，
//   而排序键把 0 当「没排过」的哨兵 → 每次重排，提交列表的第一条跳到组尾。
//   用户把角色拖到第一位，回读后它出现在最后一位。行为级回归在后端
//   core/account.rs（「角色重排后第一条不许掉到末尾」），这里钉通道形状。
describe('角色重排：序号从 1 开始（哨兵 0 不许被写进去）', () => {
  it('后端必须写 (i + 1) 而不是 i', () => {
    expect(ACCOUNT_RS).toMatch(/\(i \+ 1\) as i64/);
  });
  it('IPC 层是薄包装（逻辑在 core，才有单测可守）', () => {
    expect(CHARACTER_RS).toMatch(/core::account::reorder_characters/);
  });
});

// ── ② 跨账号拒绝 ──────────────────────────────────────────────────────
describe('行排序：跨账号必须拒绝', () => {
  it('父级 drop/换位前判 fr.account_id !== tr.account_id 并拒绝', () => {
    expect(CK).toMatch(/fr\.account_id !== tr\.account_id/);
  });
  it('Matrix 的同账号判定收在引擎 canMove 里（rows[a].account_id === rows[b].account_id）', () => {
    expect(CK).toMatch(/canMove: \(a, b\) => rows\[a\]\.account_id === rows\[b\]\.account_id/);
  });
  it('↑↓ 邻位同样判同账号（rows[j].account_id !== rows[ri].account_id）', () => {
    expect(CK).toMatch(/rows\[j\]\.account_id !== rows\[ri\]\.account_id/);
  });
});

// ── ②b 全应用只有一套拖拽引擎（v4.74.8 收口）─────────────────────────
describe('拖拽引擎：四 surface 共用 useSortable，不允许再写第二套', () => {
  const ENGINE = src('design/useSortable.ts');
  it('引擎存在且基于 Pointer Events（鼠标 / 触屏 / 笔一套代码）', () => {
    expect(ENGINE).toMatch(/pointermove/);
    expect(ENGINE).toMatch(/pointerup/);
    expect(ENGINE).toMatch(/pointercancel/);
    expect(ENGINE).toMatch(/onPointerDown/); // attrs 给条目挂的起手
  });
  it('引擎有起手阈值（低于阈值算点击，不劫持按钮点击）', () => {
    expect(ENGINE).toMatch(/DRAG_THRESHOLD = 6/);
    expect(ENGINE).toMatch(/Math\.abs\(ev\.clientX - p\.x\) < DRAG_THRESHOLD/);
  });
  it('引擎激活时给 body 加 srt-active（禁滚动穿透 / 禁选区 / 抓取光标）', () => {
    expect(ENGINE).toMatch(/classList\.add\('srt-active'\)/);
    expect(ENGINE).toMatch(/classList\.remove\('srt-active'\)/);
  });
  it('引擎按 rAF 节流、Esc 可取消、卸载兜底摘监听', () => {
    expect(ENGINE).toMatch(/requestAnimationFrame/);
    expect(ENGINE).toMatch(/e\.key === 'Escape'/);
    expect(ENGINE).toMatch(/useEffect\(\(\) => cleanup, \[cleanup\]\)/);
  });
  it('三个排序 surface 全部改用 useSortable（HTML5 DnD 不再有第二套）', () => {
    expect(CK).toMatch(/useSortable/);
    expect(src('./TemplatePanel.tsx')).toMatch(/useSortable/);
    expect(src('account/CharacterPanel.tsx')).toMatch(/useSortable/);
  });
  it('三个 surface 都不再出现 draggable（HTML5 DnD 的入口）', () => {
    for (const f of ['./ChecklistPanel.tsx', './TemplatePanel.tsx', 'account/CharacterPanel.tsx']) {
      expect(src(f)).not.toMatch(/draggable/);
    }
  });
});

// ── ②c 一键恢复默认顺序（每个排序 surface 都要有）─────────────────────
describe('恢复默认顺序：四 surface 都有入口', () => {
  it('分类栏：resetCatOrder 且被打卡页调用', () => {
    expect(src('./categoryConfig.ts')).toMatch(/export function resetCatOrder/);
    expect(CK).toMatch(/resetCatOrder\(gameId\)/);
  });
  it('矩阵角色行：restoreRowOrder（按 id 升序提交 = 默认序）', () => {
    expect(CK).toMatch(/const restoreRowOrder = useCallback/);
    expect(CK).toMatch(/\.sort\(\(a, b\) => a\.character_id - b\.character_id\)/);
  });
  it('模板栏位：restoreDefault（同周期内按 id 升序）', () => {
    expect(src('./TemplatePanel.tsx')).toMatch(/const restoreDefault = \(cyc: string\)/);
  });
  it('角色名录：restoreDefault（按 id 升序）', () => {
    expect(src('account/CharacterPanel.tsx')).toMatch(/const restoreDefault = useCallback/);
  });
});

// ── ③ 全序换算 ────────────────────────────────────────────────────────
describe('行排序：在完整顺序上换算，不在过滤子集上换位', () => {
  it('必须从 dataRef（未过滤 data.rows）里按 character_id 找全序下标', () => {
    expect(CK).toMatch(/const full = cur\.rows;/);
    expect(CK).toMatch(/full\.findIndex\(\(x\) => x\.character_id === fr\.character_id\)/);
  });
  it('drag 用 splice 移动（含 fi < ti 的下标补偿），swap 用换位', () => {
    expect(CK).toMatch(/if \(fi < ti\) ti -= 1;/);
    expect(CK).toMatch(/next\.splice\(ti, 0, moved\)/);
    expect(CK).toMatch(/kind === 'swap'/);
  });
});

// ── ④ 乐观更新 + 回读确认 ─────────────────────────────────────────────
describe('行排序：先上屏、再落库、后回读', () => {
  it('落库前必须乐观 setData（新顺序立即反映 —— 要求 1）', () => {
    expect(CK).toMatch(/setData\(\{ \.\.\.cur, rows: next \}\)/);
  });
  it('成功与失败两条路都必须 silent 回读（失败回滚到库里的真顺序）', () => {
    expect(CK).toMatch(/await load\(\{ silent: true \}\)/);
  });
  it('快速连续拖动必须有 busy 守卫（不产生错乱或丢失）', () => {
    expect(CK).toMatch(/if \(reorderBusyRef\.current\) return;/);
  });
  it('排序后必须清空键盘焦点（行号全变，旧焦点会高亮到别的角色）', () => {
    expect(CK).toMatch(/setFocus\(null\);/);
  });
});

// ── ⑤ 视觉反馈 / 单行禁用 / 两处矩阵一致 ─────────────────────────────
describe('行排序：视觉反馈与边界', () => {
  it('三态类名必须在 TSX 里真实使用（CSS 侧由门禁 check_classes 反查）', () => {
    for (const cls of ['ck-row-dragging', 'ck-row-over', 'ck-row-over-no']) {
      expect(CK).toContain(cls);
    }
  });
  it('手柄与 ↑↓ 的类名必须在 TSX 里真实使用（悬停显形靠它们）', () => {
    for (const cls of ['ck-row-grip', 'ck-row-ops', 'ck-row-op-b']) {
      expect(CK).toContain(cls);
    }
  });
  it('单行必须禁用排序（canReorder 要求 rows.length >= 2）', () => {
    expect(CK).toMatch(/canReorder = !!onReorderRow && rows\.length >= 2/);
  });
  it('分组与扁平两处 Matrix 必须都接 onReorderRow（不许部分板块能排、部分不能）', () => {
    const n = (CK.match(/onReorderRow=\{reorderRows\}/g) ?? []).length;
    expect(n).toBe(2);
  });
  it('起手门槛在引擎里（位移 < 6px 不算拖拽）—— 从按钮上起手也不会劫持点击', () => {
    const ENGINE = src('design/useSortable.ts');
    expect(ENGINE).toMatch(/if \(!enabledRef\.current\) return;/);
    expect(ENGINE).toMatch(/if \(e\.pointerType === 'mouse' && e\.button !== 0\) return;/);
  });
});
