// 打卡矩阵分类栏契约守卫（v4.74.6）
//
// ★ 守的是什么（真实缺陷，2026-10-16 用户截图点名）：
//   打卡页「显示列」那排分类（普通副本 / 5 人困难本 / 动态困难 …）此前是
//   `ChecklistPanel.tsx` 里写死的常量数组 —— 改不了名、建不了新栏、删不掉不用的栏。
//   用户原话：「每一个板块都具备修改名称、排序、增加和删除的完整能力」。
//   本版把这些能力抽成纯函数模块 `categoryConfig.ts`（打卡页与任务模板页共用），
//   所以这里是**直接调函数断言输出**，不是正则扫源码 —— 判据与它要守的东西同源。
//
// ★ 三条最容易悄悄改坏的规则（各有一条断言钉住）：
//   ① **删栏 ≠ 删任务**：被隐藏的键，`catOf` 必须落到「未分类」——
//      否则删除栏目就变成"整栏任务凭空消失"，那是最严重的那一类数据事故。
//   ② **改名只改显示**：`catLabel` 的优先级必须是 覆盖 > 自建真名 > 内置默认；
//      反过来会让"恢复默认名"失效、或让用户改的名字被 seed 默认值盖掉。
//   ③ **未知键必须有 tone**：`catTone` 未知键兜底 'h'，index.css 里 `.ck-cat.tone-h`
//      必须存在 —— 少一个类就是"静默失去区分度"，界面不报错、肉眼看不出。
//
// ★ 末尾两条静态断言防"同一件事两份定义"：
//   内置键此前在四处各写一份（ChecklistPanel / gen_task_seed.cjs / migrate.rs / index.css），
//   加任务模板页就是第五处。谁再抄一份，改了这份那份不生效 —— 本项目反复踩的坑。

import { describe, expect, it, beforeEach } from 'vitest';
import {
  BUILTIN_CATEGORIES,
  BUILTIN_LABEL,
  BUILTIN_TONE,
  UNCATEGORIZED,
  catLabel,
  catOf,
  catTone,
  isKnownCat,
  loadCatOrder,
  loadHiddenCats,
  loadLabelOverrides,
  loadUserCats,
  makeUserCatKey,
  saveCatOrder,
  saveHiddenCats,
  saveLabelOverrides,
  saveUserCats,
} from './categoryConfig';

/**
 * localStorage 打桩。
 * ★ 为什么必须自己造：本项目 vitest **没装 jsdom**（见 honestEmpty 的说明），
 *   而这些读写函数就是为了"按游戏分别存"才直接碰 localStorage 的。
 *   不打桩的话整模块在测试里直接 ReferenceError，等于守卫形同虚设。
 */
const store = new Map<string, string>();
(globalThis as unknown as { localStorage: unknown }).localStorage = {
  getItem: (k: string) => (store.has(k) ? store.get(k)! : null),
  setItem: (k: string, v: string) => void store.set(k, String(v)),
  removeItem: (k: string) => void store.delete(k),
  clear: () => store.clear(),
  key: (i: number) => [...store.keys()][i] ?? null,
  get length() {
    return store.size;
  },
};

const GID = 42;
const NO_HIDDEN = new Set<string>();
const hide = (...ks: string[]) => new Set(ks);

beforeEach(() => store.clear());

describe('catOf：删掉的栏目，其下的列必须并进「未分类」（一条都不许丢）', () => {
  it('null / 空串 → 未分类', () => {
    expect(catOf(null, { hidden: NO_HIDDEN })).toBe(UNCATEGORIZED);
    expect(catOf('', { hidden: NO_HIDDEN })).toBe(UNCATEGORIZED);
  });

  it('内置键原样返回', () => {
    for (const k of BUILTIN_CATEGORIES) {
      expect(catOf(k, { hidden: NO_HIDDEN })).toBe(k);
    }
  });

  it('ucat_ 自建键原样返回', () => {
    expect(catOf('ucat_abc_123456', { hidden: NO_HIDDEN })).toBe('ucat_abc_123456');
  });

  it('认不出的键 → 未分类（不能让整栏凭空消失）', () => {
    expect(catOf('dungeon_hard', { hidden: NO_HIDDEN })).toBe(UNCATEGORIZED);
    expect(catOf('随便一串', { hidden: NO_HIDDEN })).toBe(UNCATEGORIZED);
  });

  it('★ 被隐藏的键 → 未分类（这是"删除栏目"的落点）', () => {
    expect(catOf('guild', { hidden: hide('guild') })).toBe(UNCATEGORIZED);
    expect(catOf('ucat_x_1', { hidden: hide('ucat_x_1') })).toBe(UNCATEGORIZED);
  });

  it('★ 未分类自身永远不会被隐藏判定吞掉', () => {
    expect(catOf(UNCATEGORIZED, { hidden: NO_HIDDEN })).toBe(UNCATEGORIZED);
    expect(isKnownCat(UNCATEGORIZED)).toBe(true);
  });
});

describe('catLabel：覆盖 > 自建真名 > 内置默认 > 兜底键名', () => {
  const noUser = { userCats: [], overrides: {} };

  it('没有覆盖时用内置默认名', () => {
    expect(catLabel('dungeon_hard5', noUser)).toBe(BUILTIN_LABEL.dungeon_hard5);
  });

  it('★ 改名覆盖优先于内置默认名', () => {
    const ctx = { userCats: [], overrides: { dungeon_hard5: '五人本' } };
    expect(catLabel('dungeon_hard5', ctx)).toBe('五人本');
  });

  it('★ 自建栏用自己的真名，覆盖只对内置栏生效的那套优先级不能盖掉它', () => {
    const ctx = { userCats: [{ key: 'ucat_a_1', label: '小号日常' }], overrides: {} };
    expect(catLabel('ucat_a_1', ctx)).toBe('小号日常');
    // 内置栏的覆盖不该影响自建栏
    expect(catLabel('ucat_a_1', { userCats: ctx.userCats, overrides: { ucat_a_1: 'X' } })).toBe('X');
  });

  it('认不出的键兜底显示键名本身（不编造中文）', () => {
    expect(catLabel('zzz_unknown', noUser)).toBe('zzz_unknown');
  });

  it('空覆盖值不生效（改名成空格等于没改）', () => {
    expect(catLabel('guild', { userCats: [], overrides: { guild: '   ' } })).toBe(BUILTIN_LABEL.guild);
  });
});

describe('catTone：未知键必须有兜底样式，否则静默失去区分度', () => {
  it('内置键用各自 tone', () => {
    for (const k of BUILTIN_CATEGORIES) expect(catTone(k)).toBe(BUILTIN_TONE[k]);
  });

  it('★ 自建键兜底成 h（index.css 里 .ck-cat.tone-h 必须存在）', () => {
    expect(catTone('ucat_a_1')).toBe('h');
  });

  it('每个内置 tone 值都在 a~i 之内（对应 index.css 已定义的类）', () => {
    for (const t of Object.values(BUILTIN_TONE)) expect(t).toMatch(/^[a-i]$/);
  });
});

describe('makeUserCatKey：自建栏的键必须带 ucat_ 前缀且不撞车', () => {
  it('一律 ucat_ 前缀（isKnownCat 靠它认自建栏）', () => {
    expect(makeUserCatKey('小号日常').startsWith('ucat_')).toBe(true);
  });

  it('★ 同名连建两次不撞键', () => {
    expect(makeUserCatKey('小号日常')).not.toBe(makeUserCatKey('小号日常'));
  });

  it('空名也产出合法键（前端已拦空名，这里只保证不产出裸前缀）', () => {
    const k = makeUserCatKey('   ');
    expect(k.startsWith('ucat_')).toBe(true);
    expect(k.length).toBeGreaterThan('ucat_'.length);
  });
});

describe('localStorage 往返：按游戏分开存，脏数据不得污染界面', () => {
  it('自建分类写进去读出来，且按游戏隔离', () => {
    saveUserCats(GID, [{ key: 'ucat_a_1', label: '小号日常' }]);
    saveUserCats(GID + 1, [{ key: 'ucat_b_2', label: '活动副本' }]);
    expect(loadUserCats(GID)).toEqual([{ key: 'ucat_a_1', label: '小号日常' }]);
    expect(loadUserCats(GID + 1)).toEqual([{ key: 'ucat_b_2', label: '活动副本' }]);
  });

  it('★ 脏数据被丢弃：非 ucat_ 前缀 / 空 label / 结构不对', () => {
    store.set(
      `brickdeck.checklist.usercats.${GID}.v1`,
      JSON.stringify([
        { key: 'ucat_ok_1', label: '正常' },
        { key: 'dungeon_normal', label: '伪装成内置' },
        { key: 'ucat_no_label', label: '   ' },
        { key: 123, label: 456 },
        null,
      ]),
    );
    expect(loadUserCats(GID)).toEqual([{ key: 'ucat_ok_1', label: '正常' }]);
  });

  it('改名覆盖：空串不留痕（否则"恢复默认名"永远失效）', () => {
    saveLabelOverrides(GID, { guild: '帮派日常', field: '   ' });
    expect(loadLabelOverrides(GID)).toEqual({ guild: '帮派日常' });
  });

  it('隐藏集合往返', () => {
    saveHiddenCats(GID, hide('guild', 'field'));
    expect([...loadHiddenCats(GID)].sort()).toEqual(['field', 'guild']);
  });

  it('★ 顺序里认不出的键被剔除，其余按默认补在末尾（不能让旧存档把界面弄乱）', () => {
    saveCatOrder(GID, ['guild', '不存在的键', 'field']);
    const order = loadCatOrder(GID);
    expect(order.slice(0, 2)).toEqual(['guild', 'field']);
    // 补进来的必须包含全部内置键 + 未分类
    for (const k of [...BUILTIN_CATEGORIES, UNCATEGORIZED]) expect(order).toContain(k);
    // 无重复
    expect(new Set(order).size).toBe(order.length);
  });

  it('★ 顺序按游戏分别存', () => {
    saveCatOrder(GID, ['field', 'guild']);
    saveCatOrder(GID + 1, ['guild', 'field']);
    expect(loadCatOrder(GID).slice(0, 2)).toEqual(['field', 'guild']);
    expect(loadCatOrder(GID + 1).slice(0, 2)).toEqual(['guild', 'field']);
  });
});

// ── 静态断言：内置白名单只准有一份 ──────────────────────────────
describe('同一件事只准一份定义', () => {
  it('★ 前端除 categoryConfig.ts 外，别处不得再写死内置分类键', () => {
    const files = import.meta.glob('../**/*.{ts,tsx}', {
      query: '?raw',
      import: 'default',
      eager: true,
    }) as Record<string, string>;
    const offenders: string[] = [];
    for (const [rel, src] of Object.entries(files)) {
      if (rel.endsWith('categoryConfig.ts')) continue;
      if (/dungeon_normal|dungeon_hard5|dungeon_dynamic/.test(src)) offenders.push(rel);
    }
    expect(
      offenders,
      '内置分类键只能在 categoryConfig.ts 里写一份 —— 别处再抄一份，改了这份那份不生效',
    ).toEqual([]);
  });

  it('★ 前端内置键集合 === 后端 migrate.rs 白名单集合（差一个键就静默掉进「未分类」）', () => {
    // ★ 为什么用 ?raw 而不是 node:fs：本项目没装 @types/node，tsc 会直接报 TS2307。
    //   Vite 的 ?raw 导入对 .rs 同样有效（当纯文本资源读），且与上面那条断言同一套手法。
    const rsFiles = import.meta.glob('../../../src-tauri/src/data/migrate.rs', {
      query: '?raw',
      import: 'default',
      eager: true,
    }) as Record<string, string>;
    const rs = Object.values(rsFiles)[0] ?? '';
    const at = rs.indexOf('fn 活跃模板的副本分类必须在白名单内');
    expect(at).toBeGreaterThan(0);
    const seg = rs.slice(at, at + 1200);
    const keys = [...seg.matchAll(/"(dungeon_[a-z0-9]+|[a-z_]+)"/g)].map((m) => m[1]);
    const backend = new Set(keys);
    expect(backend.size).toBeGreaterThan(0);
    const missing = BUILTIN_CATEGORIES.filter((k) => !backend.has(k));
    expect(
      missing,
      '前端有、后端白名单没有的键 —— 后端守卫会判红，或 seed 数据掉进「未分类」',
    ).toEqual([]);
  });
});
