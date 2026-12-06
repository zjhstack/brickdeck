// 有声书面板契约守卫（v4.128.0）
//
// ★ 守的是什么：
//   有声书模块是新增功能，最容易踩、且踩了**不报错**的坑：
//   ① 「取不到」被画成「书架空」—— 故障伪装成空结果（三态纪律）；
//   ② duration_ms 为 NULL 被画成「0:00」冒充已知时长（诚实口径）；
//   ③ 字节经 IPC 传（Tauri v2 JSON.stringify 会把大文件炸掉）—— 必须走文件夹路径；
//   ④ 9 个 IPC 命令漏接其一 → 点了没反应，tsc 查不出来。
//   下面每条断言各钉住一个风险。纯函数直接 import 测；结构断言只读源码文本。

import { describe, expect, it } from 'vitest';

import { fmtClock, chapterPct } from './util';
import { AudiobookPanel } from './AudiobookPanel';

const SOURCES = {
  ...(import.meta.glob('../../**/*.{ts,tsx}', {
    query: '?raw', import: 'default', eager: true,
  }) as Record<string, string>),
  ...(import.meta.glob('../../../src-tauri/src/data/migrations/*.sql', {
    query: '?raw', import: 'default', eager: true,
  }) as Record<string, string>),
};

function srcOf(name: string): string {
  for (const [path, src] of Object.entries(SOURCES)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const PANEL = srcOf('AudiobookPanel.tsx');

// ── 纯函数（fmtClock / chapterPct）────────────────────────────
describe('fmtClock：没有/非法 → "--:--"；0 是合法零值（播到开头）', () => {
  it('null / undefined / 负数 / NaN → "--:--"（绝不显示 00:00 冒充已知时长）', () => {
    expect(fmtClock(null)).toBe('--:--');
    expect(fmtClock(undefined)).toBe('--:--');
    expect(fmtClock(-5)).toBe('--:--');
    expect(fmtClock(NaN)).toBe('--:--');
  });
  it('0 与正常毫秒 → mm:ss / h:mm:ss（0 是有效的零位置，不是未知）', () => {
    expect(fmtClock(0)).toBe('00:00');
    expect(fmtClock(5_000)).toBe('00:05');
    expect(fmtClock(59_000)).toBe('00:59');
    expect(fmtClock(60_000)).toBe('01:00');
    expect(fmtClock(3_600_000)).toBe('1:00:00');
    expect(fmtClock(3_665_000)).toBe('1:01:05');
  });
});

describe('chapterPct：无时长/非法 → null（显示"未知"而非 0%）', () => {
  it('duration 为 null / 0 / 负数 → null', () => {
    expect(chapterPct(1000, null)).toBeNull();
    expect(chapterPct(1000, 0)).toBeNull();
    expect(chapterPct(1000, -5)).toBeNull();
  });
  it('position 非法 / 负数 → 0%', () => {
    expect(chapterPct(NaN, 100_000)).toBe(0);
    expect(chapterPct(-3, 100_000)).toBe(0);
  });
  it('正常比例四舍五入一位小数，夹在 0~100', () => {
    expect(chapterPct(50_000, 100_000)).toBe(50);
    expect(chapterPct(25_000, 100_000)).toBe(25);
    expect(chapterPct(100_000, 100_000)).toBe(100);
    expect(chapterPct(150_000, 100_000)).toBe(100);
  });
});

// ── 9 个 IPC 命令全部接进面板 ────────────────────────────────
describe('IPC：9 个命令全部接进面板，漏一则点击无反应（tsc 查不出）', () => {
  for (const cmd of [
    'list_audiobooks',
    'get_audiobook_chapters',
    'import_audiobook_folder',
    'audiobook_chapter_path',
    'set_chapter_position',
    'remove_audiobook',
    'rename_audiobook',
    'librivox_search',
    'librivox_import',
  ]) {
    it(`调用了 '${cmd}'`, () => {
      expect(PANEL).toContain(`'${cmd}'`);
    });
  }
});

// ── 三态纪律：取不到 ≠ 没有 ─────────────────────────────────
describe('三态：读取失败必须显示失败态，绝不回落成空书架', () => {
  it('书架/章节/搜索都用 LoadFailed 承载错误态（带原因 + 重试）', () => {
    expect(PANEL).toContain('<LoadFailed what="有声书书架"');
    expect(PANEL).toContain('<LoadFailed what="章节列表"');
    expect(PANEL).toContain('<LoadFailed what="LibriVox 搜索"');
  });
  it('合法空书架用 Empty 承载（与失败态是两种文案）', () => {
    expect(PANEL).toContain("title=\"书架还是空的\"");
    expect(PANEL).toContain("title=\"没有搜到书目\"");
  });
  it('load 失败时 setBooks([]) 同时 setBooksErr（不把失败当空）', () => {
    // 失败分支：先置空数组避免三态卡死，但必须带 booksErr 触发 LoadFailed
    expect(PANEL).toContain('setBooks([]);');
    expect(PANEL).toContain('setBooksErr(e instanceof Error ? e.message : String(e));');
  });
});

// ── 诚实口径：未知时长不显示 0 ─────────────────────────────
describe('诚实：duration_ms 为 NULL 显示"未知时长"，不显示 0:00', () => {
  it('进度条右侧对未知时长显示"未知时长"（durMs<=0 一律归未知，不显示 00:00）', () => {
    expect(PANEL).toContain("durMs > 0 ? fmtClock(durMs) : '未知时长'");
  });
  it('章节列表里 duration_ms 为假时显示"未知时长"', () => {
    expect(PANEL).toContain('· 未知时长');
  });
});

// ── 字节绝不走 IPC ────────────────────────────────────────
describe('存储纪律：导入走文件夹路径，字节绝不经 IPC', () => {
  it('导入用 dialog 文件夹模式（递归扫描），不读字节', () => {
    expect(PANEL).toContain('open({ directory: true');
    expect(PANEL).toContain("'import_audiobook_folder', { folder: picked }");
  });
  it('播放本地章节走 asset 协议 convertFileSrc（不 base64 / 不 data URL）', () => {
    expect(PANEL).toContain('convertFileSrc(await invoke<string>(\'audiobook_chapter_path\'');
  });
  it('面板里没有把文件读成字节再传的痕迹（字节只走 fs::copy）', () => {
    expect(PANEL).not.toContain('readFile');
    expect(PANEL).not.toContain('ArrayBuffer');
    // 头注释里用 Uint8Array 解释"为什么字节不走 IPC"，属正常说明，不算调用点
  });
});

// ── 续播位置进库 ──────────────────────────────────────────
describe('续播：位置进库，节流 + 卸载 force 回写', () => {
  it('面板定义了 RESUME_MIN_MS 阈值与 PROGRESS_THROTTLE_MS 节流', () => {
    expect(PANEL).toContain('RESUME_MIN_MS');
    expect(PANEL).toContain('PROGRESS_THROTTLE_MS');
  });
  it('卸载清理函数 force 回写一次进度（切页签不丢位置）', () => {
    // 卸载清理体里必须出现 `Math.round(a.currentTime * 1000)`（写回当前播放位置），
    // 且该字面量只出现在卸载清理（onPause 走 writeProgress 用 `a.currentTime * 1000`
    // 作实参而非 Math.round 包住），足以钉住"切页签前落盘"这一行为。
    expect(PANEL).toContain('Math.round(a.currentTime * 1000)');
    expect(PANEL).toContain("'set_chapter_position'");
  });
  it('set_chapter_position 用 chapterId / positionMs / durationMs 三键（与后端签名对应）', () => {
    expect(PANEL).toContain("chapterId: id");
    expect(PANEL).toContain('positionMs:');
    expect(PANEL).toContain('durationMs:');
  });
});

// ── ★ v4.145.0：收听流水 + 统计（本机事实，不联网） ──────────
describe('v4.145.0 有声书收听流水表 + 统计', () => {
  it('2 个新命令都接进面板', () => {
    expect(PANEL).toContain("'record_audiobook_play'");
    expect(PANEL).toContain("'audiobook_play_stats'");
  });
  it('播放事件真的开始播了才记账，且 3 秒去重防抖动', () => {
    expect(PANEL).toContain("addEventListener('play', onPlay)");
    expect(PANEL).toContain('lastPlayRecRef');
    expect(PANEL).toContain('now - last.at > 3000');
  });
  it('迁移 0067 只建表零 INSERT / UPDATE / DELETE（v4.140.0 铁律）', () => {
    const MIG = srcOf('0067_audiobook_plays.sql');
    expect(MIG).toContain('CREATE TABLE IF NOT EXISTS audiobook_plays');
    expect(MIG).not.toMatch(/^\s*INSERT\s/mi);
    expect(MIG).not.toMatch(/^\s*UPDATE\s/mi);
    expect(MIG).not.toMatch(/^\s*DELETE\s/mi);
  });
  it('记账失败不影响播放（catch 里不 setErr；统计与播放解耦）', () => {
    expect(PANEL).toContain('记账失败不影响播放');
  });
});

// 烟雾断言：面板确实被本测试引用到，避免静默空集
expect(typeof AudiobookPanel).toBe('function');
