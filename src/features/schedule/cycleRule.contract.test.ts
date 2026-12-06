// 周期重置规则「同周期多条 + 自由配置」契约守卫（v4.75.0）
//
// ★ 守的是什么（用户原话）：
//   「将任务事件重置时间改为可自由配置，支持用户自定义设置重置时间和规则」。
//   旧实现一个游戏一个周期只能存**一条**规则（表上带着 UNIQUE(game_id, cycle)），
//   DNF 周本 周一/二/四/六 都重置的形态根本填不进来；规则也只能改、不能删，
//   填错了永远留着一条错的倒计时。
//
// ★ 七条规则（各有一条断言钉住）：
//   ① **同周期多条**：迁移 0045 必须去掉 UNIQUE(game_id, cycle)，
//      且保留 uuid UNIQUE（upsert 的冲突目标）。
//   ② **编辑/删除按 uuid 定位**：save_cycle_rule 必须传 uuid（None=新增），
//      delete_cycle_rule 必须带 uuid —— 否则多条规则时改的是哪条全凭运气。
//   ③ **删除后重算周期键**：ipc 删除后必须跑 rekey_completions_to_rules，
//      否则「删了规则，昨天的打卡显示没打」。
//   ④ **编辑器回填走原始字段**：reset_time/weekday/day 必须从后端透出，
//      不许从 rule_desc（「每周一 06:00」）反解析 —— 改一次展示格式就回填错。
//   ⑤ **未配置不假设**：空态提示必须在（EMPTY_HINT），不许默认「每周一」。
//   ⑥ **迁移可重入**：0045 用 ALTER TABLE RENAME TO 造旧表副本，
//      不许出现裸建表（第二次启动会崩，migrate.rs 有守卫）。
//   ⑦ **倒计时本地现算**：每条卡按 next_reset_at 现算，不显示后端一次性字符串。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

// Rust / SQL 源码单独一把。★ 层级注意：本文件在 src/features/schedule/ 下，
// 回项目根要**三级** ..；少一级会静默匹配到空集，断言等于全空转。
const RS_SOURCES = import.meta.glob('../../../src-tauri/src/**/*.{rs,sql}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function src(suffix: string): string {
  const hit = Object.entries(SOURCES).find(([p]) => p.endsWith(suffix));
  if (!hit) throw new Error(`守卫找不到源码：${suffix}（glob 键：${Object.keys(SOURCES).join(', ')}）`);
  return hit[1];
}

const CYC = src('CycleCountdown.tsx');
const CORE = Object.entries(RS_SOURCES).find(([p]) => p.endsWith('core/cycle_reset.rs'))?.[1] ?? '';
const IPC = Object.entries(RS_SOURCES).find(([p]) => p.endsWith('ipc/cycle.rs'))?.[1] ?? '';
const MIG45_RAW = Object.entries(RS_SOURCES).find(([p]) => p.endsWith('0045_cycle_reset_multi.sql'))?.[1] ?? '';

// ★ 0045 的注释里**必须**写清"去掉了 UNIQUE(game_id, cycle)"（那是本次改动的动机），
//   所以断言"表上不再有该约束"前先剥掉 -- 行注释，否则会被自己的注释误伤。
const MIG45 = MIG45_RAW
  .split('\n')
  .filter((l) => !l.trim().startsWith('--'))
  .join('\n');

// ── ① 同周期多条（迁移层）────────────────────────────────────────────
describe('周期规则：同周期多条', () => {
  it('0045 必须去掉 UNIQUE(game_id, cycle)，保留 uuid UNIQUE', () => {
    expect(MIG45).not.toMatch(/UNIQUE\s*\(\s*game_id\s*,\s*cycle\s*\)/);
    expect(MIG45).toMatch(/uuid\s+TEXT\s+UNIQUE\s+NOT\s+NULL/);
  });
  it('旧表副本必须走 ALTER TABLE RENAME TO（不许裸建表，第二次启动会崩）', () => {
    expect(MIG45).toMatch(/ALTER\s+TABLE\s+cycle_reset_rules\s+RENAME\s+TO\s+cycle_reset_rules_pre_v4750/);
    // 幂等三件套：IF NOT EXISTS + INSERT OR IGNORE + 拷完删旧表
    expect(MIG45).toMatch(/CREATE\s+TABLE\s+IF\s+NOT\s+EXISTS\s+cycle_reset_rules/);
    expect(MIG45).toMatch(/INSERT\s+OR\s+IGNORE\s+INTO\s+cycle_reset_rules/);
    expect(MIG45).toMatch(/DROP\s+TABLE\s+cycle_reset_rules_pre_v4750/);
  });
});

// ── ② 编辑/删除按 uuid 定位 ─────────────────────────────────────────
// ⚠️ 断言必须写成**正则**而不是 contains("invoke('delete_cycle_rule'"):
//   lib.rs 有两道守卫会扫**所有** src 文件（含本测试文件）——
//   ① 「命令都在后端注册了」在原文上找 invoke\('xxx'\)，字符串原样出现
//      就会被当成真调用；② 「invoke 参数键核对」剥注释后找同一形态。
//   正则写法 invoke\(\s*['"]… 里 invoke 后面跟的是反斜杠，两道守卫都匹配不到；
//   对被测源码（真调用处）语义完全等价。
describe('周期规则：uuid 定位', () => {
  it('保存必须带 uuid（None=新增 / Some=编辑这一条）', () => {
    expect(CYC).toMatch(/invoke\(\s*['"]save_cycle_rule['"]/);
    // uuid 键出现在 save 的实参里（rule?.uuid ?? null）
    expect(CYC).toMatch(/uuid:\s*rule\?\.uuid\s*\?\?\s*null/);
  });
  it('删除必须走 delete_cycle_rule 且带 gameId/cycle/uuid 三个键', () => {
    expect(CYC).toMatch(/invoke\(\s*['"]delete_cycle_rule['"]/);
    expect(CYC).toMatch(/delete_cycle_rule['"]\s*,\s*\{\s*gameId\s*,\s*cycle\s*,\s*uuid/);
  });
  it('后端 UpsertRule 有 uuid 字段，delete_rule 按 uuid 删', () => {
    expect(CORE).toMatch(/pub\s+uuid:\s*Option<String>/);
    expect(CORE).toMatch(/DELETE\s+FROM\s+cycle_reset_rules\s+WHERE\s+game_id=\?1\s+AND\s+cycle=\?2\s+AND\s+uuid=\?3/);
  });
});

// ── ③ 删除后重算周期键 ──────────────────────────────────────────────
describe('周期规则：删改后历史周期键必须重算', () => {
  it('save 与 delete 两条 IPC 都必须跑 rekey_completions_to_rules', () => {
    const n = (IPC.match(/rekey_completions_to_rules/g) ?? []).length;
    expect(n).toBeGreaterThanOrEqual(2);
  });
});

// ── ④ 编辑器回填走原始字段 ──────────────────────────────────────────
describe('周期规则：编辑器回填', () => {
  it('后端倒计时必须透出 reset_time/reset_weekday/reset_day', () => {
    expect(CORE).toMatch(/pub\s+reset_time:\s*Option<String>/);
    expect(CORE).toMatch(/pub\s+reset_weekday:\s*Option<i64>/);
    expect(CORE).toMatch(/pub\s+reset_day:\s*Option<i64>/);
  });
  it('前端编辑器必须从原始字段回填（不许解析 rule_desc）', () => {
    expect(CYC).toMatch(/useState\(rule\?\.reset_time/);
    expect(CYC).toMatch(/useState\(rule\?\.reset_weekday/);
    expect(CYC).toMatch(/useState\(rule\?\.reset_day/);
  });
});

// ── ⑤ 未配置不假设 ─────────────────────────────────────────────────
describe('周期规则：未配置不假设', () => {
  it('空态提示必须在（含「不预设」字样），且不许默认成每周一', () => {
    expect(CYC).toMatch(/EMPTY_HINT/);
    expect(CYC).toMatch(/不预设/);
    expect(CYC).not.toMatch(/weekday\s*=\s*1\s*\/\/\s*默认每周一/);
  });
  it('备注与出处可填但非必填（留空即 null，不编造）', () => {
    expect(CYC).toMatch(/note:\s*note\.trim\(\)\s*\|\|\s*null/);
    expect(CYC).toMatch(/source_url:\s*sourceUrl\.trim\(\)\s*\|\|\s*null/);
  });
});

// ── ⑥ 多条规则各自成卡 ──────────────────────────────────────────────
describe('周期规则：多条各自倒计时', () => {
  it('列表按 cycle 分组渲染，每条规则一张卡（key 用 uuid）', () => {
    expect(CYC).toMatch(/items\.filter\(\(i\)\s*=>\s*i\.cycle\s*===\s*cyc\)/);
    expect(CYC).toMatch(/rules\.map\(\(r\)\s*=>/);
    expect(CYC).toMatch(/key=\{r\.uuid\}/);
  });
  it('倒计时本地现算（next_reset_at - Date.now()），不显示后端一次性字符串', () => {
    expect(CYC).toMatch(/humanizeRemain\(r\.next_reset_at\s*-\s*Date\.now\(\)\)/);
  });
});
