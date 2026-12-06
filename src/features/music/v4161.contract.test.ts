// ★ v4.161.0 音乐模块真缺陷修复守卫（原 AI 轮换链一条已在 v4.167.0 随 AI 板块移除）
//
// ══════════════════════════════════════════════════════════════
// 这一版修的 P0 全是「不报错、但功能实际失效或把应用冻住」的缺陷，
// 恰恰是最容易在以后重构时被改回去的那一类。所以每一条都钉住**根因**，
// 而不是钉住某段实现文字。
//
// ② 榜单后台刷新无界回环 → emit → loadCharts → list_music_charts → kickoff → emit…
//    每次新建线程 + SQLite 连接。
// ③ kb_search 同步 + 持主库锁 + 走网络 → 一次语义检索冻住整个应用几十秒。
// ④ 中文排行榜条目没有 rid → 「▶ 播放」必然失败。
//
// 另修 1 组 P1：播放流水双写把 position_secs 覆盖成 0 + 重试静默吞错。
// ══════════════════════════════════════════════════════════════

import { describe, expect, it } from 'vitest';

const FE = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;
const RS = import.meta.glob('../../../src-tauri/src/**/*.{rs,sql}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function fe(suffix: string): string {
  const k = Object.keys(FE).find((p) => p.endsWith(suffix));
  if (!k) throw new Error(`找不到前端源码：${suffix}`);
  return FE[k];
}
function rs(suffix: string): string {
  const k = Object.keys(RS).find((p) => p.endsWith(suffix));
  if (!k) throw new Error(`找不到后端源码：${suffix}`);
  return RS[k];
}

/** 剥掉行注释与块注释，避免断言命中说明文字而非真实代码。 */
function stripComments(src: string): string {
  return src
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .split('\n')
    .filter((l) => !l.trim().startsWith('//'))
    .join('\n');
}

/**
 * 取一个 Rust 函数体：从 `fn name(` 起到**该函数自己的**收尾花括号。
 * 不能用「到下一个 pub fn 为止」—— 那会把中间的私有函数一起吞进来
 * （v4.161.0 实测踩到：kb.rs 里 prepare 与 search_prepared 中间隔着
 *  search_semantic_prepared，按位置切片会误判 prepare 里有联网调用）。
 */
function rustFnBody(src: string, name: string): string {
  const m = new RegExp(String.raw`fn\s+${name}\s*\(`).exec(src);
  if (!m) throw new Error(`找不到 Rust 函数：${name}`);
  const start = src.indexOf('{', m.index);
  if (start < 0) throw new Error(`函数 ${name} 没有函数体`);
  let depth = 0;
  for (let i = start; i < src.length; i++) {
    const ch = src[i];
    if (ch === '{') depth++;
    else if (ch === '}') {
      depth--;
      if (depth === 0) return src.slice(m.index, i + 1);
    }
  }
  throw new Error(`函数 ${name} 的花括号不配对`);
}

// ══════════════════════════════════════════════════════════════
// ② 榜单后台刷新回环：只在真的写入新快照时才 emit
// ══════════════════════════════════════════════════════════════
describe('v4.161.0 ② 榜单刷新回环：不得 emit → loadCharts → emit 无界循环', () => {
  const pref = rs('/core/chart_prefetch.rs');
  const panel = fe('MusicPlayerPanel.tsx');

  it('后端只在 changed=true 时才 emit（空跑不通知）', () => {
    const code = stripComments(pref);
    // 旧写法是无条件 emit
    expect(code).not.toMatch(/let _ = app\.emit\(CHARTS_UPDATED_EVENT, result\);\s*\n\s*\}\);/);
    // 新写法：条件 emit
    expect(code).toContain('if result.changed || force {');
    expect(code).toContain('let _ = app.emit(CHARTS_UPDATED_EVENT, result);');
  });

  it('用刷新前后的快照版本号判定"是否真的写进了新数据"', () => {
    const code = stripComments(pref);
    expect(code).toContain('fn snapshot_version(conn: &Connection) -> (i64, i64)');
    expect(code).toContain('let before = snapshot_version(&conn);');
    expect(code).toContain('let after = snapshot_version(&conn);');
    expect(code).toContain('changed: after != before');
  });

  it('前端再加一道 in-flight 守卫（同一时刻只允许一次榜单重拉）', () => {
    expect(panel).toContain('const chartsLoadingRef = useRef(false);');
    const body = panel.slice(panel.indexOf('const loadCharts = useCallback('));
    const seg = body.slice(0, body.indexOf('}, []);'));
    expect(seg).toContain('if (chartsLoadingRef.current) return;');
    expect(seg).toContain('chartsLoadingRef.current = true;');
    // 必须在 finally 里复位，否则一次失败就永久卡死榜单
    expect(seg).toContain('chartsLoadingRef.current = false;');
  });
});

// ══════════════════════════════════════════════════════════════
// ③ kb_search：async + 短锁（v4.167.0 起已无联网段）
// ══════════════════════════════════════════════════════════════
describe('v4.161.0 ③ / v4.167.0 kb_search：短锁读库，且已彻底不联网', () => {
  const ipcKb = rs('/ipc/kb.rs');
  const coreKb = rs('/core/kb.rs');

  it('命令是 async 且走 spawn_blocking', () => {
    const code = stripComments(ipcKb);
    expect(code).toContain('pub async fn kb_search(');
    expect(code).toContain('spawn_blocking');
  });

  it('短锁只读文档与关键词，联网段在锁释放之后', () => {
    const code = stripComments(ipcKb);
    // 短锁块里只做 prepare（纯本地读）
    expect(code).toContain('kb::prepare(&conn, game_id, &query, k)?');
    // 联网段在 spawn_blocking 里，且**不再持有 conn**
    expect(code).toContain('kb::search_prepared(&prepared, &query, k)');
    // 关键：spawn_blocking 的**闭包里**不能出现 conn（否则等于把锁带进联网段）。
    // ⚠️ 只取闭包那一段：从 spawn_blocking 到它的 `.await` 为止。
    const body = stripComments(rustFnBody(ipcKb, 'kb_search'));
    const spawnAt = body.indexOf('spawn_blocking');
    const awaitAt = body.indexOf('.await', spawnAt);
    const spawnSeg = body.slice(spawnAt, awaitAt);
    expect(spawnSeg).toContain('kb::search_prepared(&prepared, &query, k)');
    expect(spawnSeg).not.toContain('&conn');
    expect(spawnSeg).not.toContain('db.lock()');
  });

  it('core 层拆成 prepare（读库）/ search_prepared（纯本地返回）两段', () => {
    const code = stripComments(coreKb);
    expect(code).toContain('pub fn prepare(');
    expect(code).toContain('pub fn search_prepared(');
    // ★ v4.167.0：云端嵌入随 AI 板块移除，两段都不得再有任何联网迹象。
    //   这条从「联网必须在放锁后」反转为「已经彻底不联网」，守卫意图没变：
    //   一旦有人把联网能力加回来却塞进持锁段，下面几条立刻红。
    const prepareSeg = stripComments(rustFnBody(coreKb, 'prepare'));
    const outSeg = stripComments(rustFnBody(coreKb, 'search_prepared'));
    for (const seg of [prepareSeg, outSeg]) {
      expect(seg).not.toContain('embed::');
      expect(seg).not.toContain('reqwest');
      expect(seg).not.toContain('blocking');
    }
    // 整个 core/kb.rs 不许再出现嵌入模块与语义召回函数
    expect(code).not.toContain('core::embed');
    expect(code).not.toContain('search_semantic_prepared');
  });
});

// ══════════════════════════════════════════════════════════════
// ④ 中文排行榜条目：没有 rid 也能播
// ══════════════════════════════════════════════════════════════
describe('v4.161.0 ④ 中文榜条目点播：没有 rid 也能取到可播直链', () => {
  const panel = fe('MusicPlayerPanel.tsx');
  const online = rs('/core/online_music.rs');

  it('后端 RankTrack 确实没有 id 字段（这正是旧版必然失败的根因）', () => {
    const code = stripComments(online);
    const seg = code.slice(code.indexOf('pub struct RankTrack'), code.indexOf('pub struct RankTrack') + 500);
    expect(seg).toContain('pub struct RankTrack');
    expect(seg).not.toContain('pub id:');
    expect(seg).toContain('pub hash:');
  });

  it('前端类型允许 id 缺省（榜单条目本来就没有）', () => {
    expect(panel).toContain('id?: string;');
  });

  it('没有 id 时先按歌名+歌手搜同名曲取 rid，再走既有取址接口', () => {
    const code = stripComments(panel);
    expect(code).toContain('const resolveRankRid = useCallback(');
    expect(code).toContain("'search_online_music'");
    expect(code).toContain('if (!rid) {');
    expect(code).toContain('const got = await resolveRankRid(t.name, t.artist);');
    // 最终仍走既有的取址接口（不新增 IPC）
    expect(code).toContain("'resolve_online_music_url'");
  });

  it('同名同歌手才算精确匹配，否则如实告知（不假装精确命中）', () => {
    expect(panel).toContain('没有同名同歌手的精确匹配');
    expect(panel).toContain('toast.warn');
  });
});

// ══════════════════════════════════════════════════════════════
// ⑤ 榜单取数：冷缓存 8.3 秒持锁联网 → 拆成「短锁读配置 → 放锁联网 → 短锁组装」
// ══════════════════════════════════════════════════════════════
describe('v4.161.0 ⑤ 榜单取数：不得持主库锁联网', () => {
  const ipcMusic = rs('/ipc/music.rs');
  const coreCharts = rs('/core/charts.rs');

  it('命令是 async 且走 spawn_blocking', () => {
    const code = stripComments(ipcMusic);
    expect(code).toContain('pub async fn list_music_charts(');
    expect(code).toContain('spawn_blocking');
  });

  it('联网段在锁外：短锁只读配置，spawn_blocking 里不持 conn', () => {
    // ⚠️ 必须按**函数体**取，不能对整个文件 slice：
    //    同一个 ipc/music.rs 里还有别的命令也用 spawn_blocking，
    //    对全文找第一个出现位置会拿到别的函数的代码（v4.161.0 实测踩到）。
    const body = stripComments(rustFnBody(ipcMusic, 'list_music_charts'));
    // 短锁只读两条配置
    expect(body).toContain('charts::radio_region(&conn)');
    expect(body).toContain('charts::cc_client_id(&conn)');
    // 联网在 spawn_blocking 里
    expect(body).toContain('charts::fetch_remote_charts(region, cc_id)');
    // 关键：spawn_blocking 的**闭包里**不能出现 conn（否则等于把锁带进联网段）。
    // ⚠️ 只取闭包那一段：从 spawn_blocking 到它的 `.await` 为止 ——
    //    再往后是「组装才重新拿锁」，那里出现 &conn 是对的。
    const spawnAt = body.indexOf('spawn_blocking');
    const awaitAt = body.indexOf('.await', spawnAt);
    const spawnSeg = body.slice(spawnAt, awaitAt);
    expect(spawnSeg).toContain('fetch_remote_charts(region, cc_id)');
    expect(spawnSeg).not.toContain('&conn');
    expect(spawnSeg).not.toContain('db.lock()');
    // 组装才重新拿锁
    expect(body).toContain('charts::list_charts(&conn, metric, &remote)');
  });

  it('core 层 list_charts 不再自己联网（联网段独立成 fetch_remote_charts）', () => {
    const code = stripComments(coreCharts);
    expect(code).toContain('pub fn fetch_remote_charts(');
    // list_charts 函数体里不得出现联网调用
    const body = stripComments(rustFnBody(coreCharts, 'list_charts'));
    expect(body).not.toContain('radio_top()');
    expect(body).not.toContain('radio_top_with(');
    expect(body).not.toContain('cc_fetch(');
    // 联网函数体里也不该碰数据库
    const fetchBody = stripComments(rustFnBody(coreCharts, 'fetch_remote_charts'));
    expect(fetchBody).not.toContain('conn');
  });

  it('单测用离线替身，不在测试里真联网', () => {
    const code = stripComments(coreCharts);
    expect(code).toContain('fn test_remote() -> RemoteCharts');
    expect(code).toContain('list_charts(&c, HotMetric::Play, &test_remote())');
  });
});

// ══════════════════════════════════════════════════════════════
// P1：播放流水双写覆盖 + 静默吞错
// ══════════════════════════════════════════════════════════════
describe('v4.161.0 P1 播放流水：唯一写入方 + 失败可见', () => {
  const charts = rs('/core/charts.rs');
  const abook = rs('/core/audiobook.rs');

  it('后端不再二次写统一流水（避免 position_secs 被覆盖成 0）', () => {
    expect(stripComments(charts)).not.toContain('core::media_plays::record_play');
    expect(stripComments(abook)).not.toContain('core::media_plays::record_play');
  });

  it('前端两个板块都用 recordMediaPlay 且带真实续播位置', () => {
    expect(fe('MusicPlayerPanel.tsx')).toContain('position_secs: Math.round(pendingSeekRef.current ?? 0)');
    expect(fe('AudiobookPanel.tsx')).toContain('position_secs: Math.round((pendingSeekRef.current ?? 0) * 1000) / 1000');
  });

  it('播放流水记录失败必须有界重试且失败可见，不许静默吞错', () => {
    const panel = fe('MusicPlayerPanel.tsx');
    const code = stripComments(panel);
    expect(code).toContain('let tries = 0;');
    expect(code).toContain('if (tries > 3) {');
    expect(code).toContain('播放流水没记上');
  });
});
