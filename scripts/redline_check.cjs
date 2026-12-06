#!/usr/bin/env node
/**
 * BrickDeck 分区红线扫描 —— Node 兜底版
 *
 * 用法: node scripts/redline_check.cjs
 *
 * ★ 为什么有这个文件：
 *   `redline_check.sh` 依赖 bash + grep。本机（Windows）曾多次出现
 *   bash shim 损坏（dirname/cd 报错、grep/head 缺失）导致 CI 根本跑不起来。
 *   这里用 Node 复刻同一套规则，规则文件仍是 scripts/redline_patterns_*.txt，
 *   两边判定口径保持一致，谁可用就用谁。
 *
 * ⚠️ 与 .sh 一致：grep 是**区分大小写**的。若给正则加 `i`，
 *   `KeyboardEvent` 会被误判命中 `rdev`（device_query 规则），产生假阳性。
 */

const fs = require('fs');
const path = require('path');

const ROOT = path.resolve(__dirname, '..');
const EXT = new Set(['.rs', '.ts', '.tsx', '.py', '.sql', '.json', '.toml']);
const SKIP_DIR = new Set(['node_modules', 'target', 'dist', '.git', '__pycache__', '.svelte-kit']);

function readPatterns(file) {
  return fs.readFileSync(path.join(ROOT, file), 'utf8')
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith('#'));
}

function readZones() {
  return fs.readFileSync(path.join(ROOT, 'scripts/redline_zones.conf'), 'utf8')
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith('#'))
    .map((l) => {
      const [dir, ruleset] = l.split('|').map((x) => (x || '').trim());
      return [dir, ruleset];
    });
}

function walk(dir, out) {
  let ents;
  try { ents = fs.readdirSync(dir, { withFileTypes: true }); } catch { return; }
  for (const e of ents) {
    const full = path.join(dir, e.name);
    if (e.isDirectory()) {
      if (!SKIP_DIR.has(e.name)) walk(full, out);
    } else if (EXT.has(path.extname(e.name).toLowerCase())) {
      out.push(full);
    }
  }
}

const fileCache = new Map();
function filesOf(zoneAbs) {
  if (!fileCache.has(zoneAbs)) {
    const out = [];
    walk(zoneAbs, out);
    fileCache.set(zoneAbs, out);
  }
  return fileCache.get(zoneAbs);
}

let FAILED = 0;

/** 在指定目录内按行扫描一组正则 */
function scan(zoneAbs, zoneLabel, patterns) {
  const files = filesOf(zoneAbs);
  for (const raw of patterns) {
    let re;
    try { re = new RegExp(raw); } catch { continue; }
    for (const f of files) {
      const lines = fs.readFileSync(f, 'utf8').split(/\r?\n/);
      for (let i = 0; i < lines.length; i++) {
        const line = lines[i];
        if (!re.test(line)) continue;
        const t = line.trim();
        // 排除注释里的自指说明（与 .sh 同规则）
        if ((t.startsWith('//') || t.startsWith('#') || t.startsWith('*'))
            && /(不得|禁止|不允许|严禁)/.test(t.slice(0, 200))) continue;
        console.log(`\n[FAIL][${zoneLabel}] 命中: ${raw}`);
        console.log(`  ${path.relative(ROOT, f).replace(/\\/g, '/')}:${i + 1}: ${t.slice(0, 140)}`);
        FAILED = 1;
      }
    }
  }
}

console.log('==========================================');
console.log(' BrickDeck 分区红线扫描 (node)');
console.log('==========================================');

const GLOBAL_PAT = readPatterns('scripts/redline_patterns_global.txt');
const STRICT_PAT = readPatterns('scripts/redline_patterns_strict.txt');

for (const [dir, ruleset] of readZones()) {
  const zoneAbs = path.join(ROOT, dir);
  if (!fs.existsSync(zoneAbs)) { console.log(`\n-- [${dir}] 跳过（目录不存在）`); continue; }
  console.log(`\n-- [${dir}] 规则集: ${ruleset}（${filesOf(zoneAbs).length} 个文件）`);
  scan(zoneAbs, dir, GLOBAL_PAT);
  if (ruleset === 'STRICT') scan(zoneAbs, dir, STRICT_PAT);
}

console.log('\n==========================================');
console.log(' 附加检查');
console.log('==========================================');

// 网游侧 IPC 不得出现输入类命令
const INPUT_RE = /(send_input|send_key|send_mouse|click_at|press_key|move_mouse|auto_click)/;
let ipcHit = 0;
for (const rel of ['src-tauri/src/ipc', 'src-online']) {
  const abs = path.join(ROOT, rel);
  if (!fs.existsSync(abs)) continue;
  const out = [];
  walk(abs, out);
  for (const f of out) {
    fs.readFileSync(f, 'utf8').split(/\r?\n/).forEach((l, i) => {
      if (INPUT_RE.test(l)) {
        console.log(`[FAIL] IPC 输入类: ${path.relative(ROOT, f).replace(/\\/g, '/')}:${i + 1}`);
        ipcHit = 1;
      }
    });
  }
}
console.log(ipcHit ? '[FAIL] 网游侧 IPC 出现输入类命令' : '[OK] 网游侧 IPC 无输入类命令');
FAILED = FAILED || ipcHit;

// 迁移里不得出现凭证类字段
const CRED_RE = /(password|token|cookie|session_key|auth_key)\s+(TEXT|VARCHAR|INTEGER|BLOB)/;
let credHit = 0;
for (const rel of ['src-shared/data/migrations', 'src-tauri/src/data/migrations']) {
  const abs = path.join(ROOT, rel);
  if (!fs.existsSync(abs)) continue;
  const out = [];
  walk(abs, out);
  for (const f of out) {
    fs.readFileSync(f, 'utf8').split(/\r?\n/).forEach((l, i) => {
      if (CRED_RE.test(l)) {
        console.log(`[FAIL] 凭证字段: ${path.relative(ROOT, f).replace(/\\/g, '/')}:${i + 1}`);
        credHit = 1;
      }
    });
  }
}
console.log(credHit ? '[FAIL] 出现凭证类字段' : '[OK] 无凭证类字段');
FAILED = FAILED || credHit;

// ── 界面文案不得写死"内置/预置模板条数" ───────────────────────────
// ★ 实测踩过两次（v3.3.0 把 9 条合并模板拆成 45 条之后同时爆掉）：
//     · ChecklistPanel 空状态：「已内置模板：诛仙世界 10 条、DNF 5 条…」
//     · TemplatePanel  空状态：「冒险岛、永恒之塔2、火炬之光目前都是 0 条」
//   这类"文案在描述数据、数据变了文案没变"和"把多个活动挤成一列"是**同一族**缺陷：
//   都是界面在讲一件数据没说过的事。用户看到「诛仙世界 10 条」却只数到 3 列，
//   只会以为软件坏了 —— 比直接留空更糟。
//   ⚠️ 规则刻意收窄到「内置/预置 + 数字 + 条」：
//     「最近 50 条记录」「样本不足 5 条」「同时最多 4 条」是**设计常量**
//     （SQL LIMIT / 阈值 / 队列长度），写死是对的，不该被这条守卫拦。
//     想报数据的条数，就现算（例：ChecklistPanel 空状态调 list_templates）。
const HARDCOUNT_RE = /(?:内置|预置)\s*(?:模板\s*)?[0-9]+\s*条|已内置模板|预置\s*[0-9]+\s*条/;
let hardHit = 0;
for (const rel of ['src', 'src-shared']) {
  const abs = path.join(ROOT, rel);
  if (!fs.existsSync(abs)) continue;
  const out = [];
  walk(abs, out);
  for (const f of out) {
    if (!/\.(ts|tsx)$/.test(f)) continue;
    fs.readFileSync(f, 'utf8').split(/\r?\n/).forEach((l, i) => {
      if (HARDCOUNT_RE.test(l)) {
        console.log(`[FAIL] 写死的数据条数: ${path.relative(ROOT, f).replace(/\\/g, '/')}:${i + 1}`);
        hardHit = 1;
      }
    });
  }
}
console.log(hardHit
  ? '[FAIL] 界面文案写死了「内置/预置模板条数」—— 请改成从 list_templates 现算'
  : '[OK] 无写死的数据条数');
FAILED = FAILED || hardHit;

console.log('\n==========================================');
console.log(FAILED ? '❌ 红线扫描失败，禁止合入' : '✅ 分区红线扫描全部通过');
console.log('==========================================');
process.exit(FAILED);
