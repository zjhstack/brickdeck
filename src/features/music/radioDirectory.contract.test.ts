// 在线电台目录契约守卫（v4.95.0 · B4）
//
// ★ 守的是什么：
//   B4 把 Radio Browser 在线目录接进音乐页。两个最容易踩、且踩了**不报错**的坑：
//   ① 「取不到」被画成「没有电台」—— 故障伪装成空结果，用户以为电台都关了；
//   ② 直播流被当点播渲染 —— 画一条永远不动的假进度条（界面在说谎）。
//   下面每条断言各钉住一个风险。测试只读源码文本（与 runPolicy 同模式），
//   命令名一律不写 invoke('...' 完整字面量。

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

const PANEL = srcOf('MusicPlayerPanel.tsx');

describe('在线目录：取不到就必须显示取不到，绝不伪装成空列表', () => {
  it('调用了 radio_directory 且参数走 req 包装', () => {
    // ⚠️ 只断言命令名 + req 包装，不写 invoke('radio_directory' 完整字面量
    expect(PANEL).toContain("'radio_directory', { req })");
  });

  it('三态齐全：转圈 / 取不到（带原因）/ 有列表', () => {
    expect(PANEL).toContain("'idle' | 'loading' | 'ok' | 'error'");
    expect(PANEL).toContain('正在从 Radio Browser 拉取目录');
    expect(PANEL).toContain('在线目录取不到');
    // 取不到时必须说明原因从哪来（后端 Err 文本原样展示，不吞掉）
    expect(PANEL).toContain('setDirErr(e instanceof Error ? e.message : String(e))');
  });

  it('取不到时明确告知已回落内置源，而不是显示 0 条', () => {
    // 🔴 本条守坑①：失败分支必须说"已切到内置源库"，
    //    且 51 个内置源所在的 Card 与本目录相互独立、不受影响。
    expect(PANEL).toContain('已切到内置源库');
    expect(PANEL).toContain('照常可用，不受影响');
    // 错误分支不得把 dirStations 渲染成列表（网格只在 ok 且有数据时出现）
    expect(PANEL).toContain("dirState === 'ok' && dirStations.length > 0 && (");
  });

  it('「这个分类没有电台」与「取不到」是两句不同的话，不许混', () => {
    // 真空结果是合法结果（换个分类试试）；故障是故障。两句文案必须同时存在且不同。
    expect(PANEL).toContain('这个分类下没有取到电台');
    expect(PANEL).not.toContain('在线目录取不到（0 条）');
  });
});

describe('在线目录：分类维度不少于三种', () => {
  it('流派 + 国家两组 chips，另有名称搜索', () => {
    expect(PANEL).toContain('RB_TAGS');
    expect(PANEL).toContain('RB_COUNTRIES');
    // 流派至少覆盖 流行/摇滚/爵士/古典（方案要求 ≥3 种分组维度）
    for (const t of ['pop', 'rock', 'jazz', 'classical']) {
      expect(PANEL).toContain(`tag: '${t}'`);
    }
    for (const c of ['CN', 'US', 'JP']) {
      expect(PANEL).toContain(`cc: '${c}'`);
    }
    expect(PANEL).toContain('按电台名搜');
    // 名称搜索是显式触发，不逐字拉一次（打一个字发一次请求 = 打爆镜像）
    expect(PANEL).toContain("if (e.key === 'Enter') searchByName();");
  });

  it('加入/播放在线电台时带 kind=radio + live + channel=rb: 前缀', () => {
    // channel 前缀 rb: 让 ICY 轮询与智能换源都能识别这是 Radio Browser 来的台
    expect(PANEL).toMatch(/channel: `rb:\$\{st\.uuid\}`/);
    expect(PANEL).toContain("kind: 'radio'");
    expect(PANEL).toContain('live: true');
  });
});

describe('直播流不许当点播渲染', () => {
  it('isLiveTrack 以 live 列为真源，kind=soma/radio 兜底', () => {
    // 🔴 兜底不能少：漏同步 live 列的 soma/radio 行仍必须判成直播
    expect(PANEL).toMatch(/return t\.live === true \|\| t\.kind === 'soma' \|\| t\.kind === 'radio';/);
  });

  it('进度条整行藏在 !isLive 条件里（直播没有时长，进度条是假的）', () => {
    // ★ 钉死结构：条件块的第一个子元素就是带当前时间标签的进度行。
    //   写成宽正则（/!isLive[\s\S]{0,400}type="range"/）会够到别的 range
    //   （音量条也是 range）→ 把进度条移出条件仍然全绿（v4.94 踩过同型假绿）。
    expect(PANEL).toMatch(
      /\{!isLive && \(\s*<div style=\{\{ display: 'flex', gap: 10, alignItems: 'center', marginTop: 12 \}\}>\s*<span style=\{\{ fontSize: 12, color: C\.dim, width: 44 \}\}>\{fmtTime\(cur\)\}/,
    );
    // 直播曲目标「直播」角标：用户一眼知道为什么没有进度条
    expect(PANEL).toContain('{isLive && <Tag color={C.cyan}>直播</Tag>}');
  });

  it('直播禁用倍速、隐藏续播按钮、不记播放位置', () => {
    expect(PANEL).toContain('disabled={isLive}');
    expect(PANEL).toContain("title={isLive ? '直播流不支持倍速' : '播放倍速'}");
    // 续播按钮（"从头播（上次 xx:xx）"）对直播没有意义，一并隐藏
    expect(PANEL).toMatch(/\{!isLive && typeof savedPos === 'number'/);
    // savePos 对直播流早退：无限流记了也没处 seek
    expect(PANEL).toContain('if (!tr || isLiveTrack(tr)) return;');
  });

  it('seek 快捷键对直播不生效', () => {
    // 左右键快进快退只在非直播时抢键
    expect(PANEL).toContain('} else if (!isLive && a && dur) {');
  });
});

describe('直播态数据必须落库，不能只活在前端', () => {
  it('syncTracks 新增曲目时把 live 一起写给后端', () => {
    // 🔴 只写前端不写库 → 重开后 DB 说点播、界面画假进度条。
    expect(PANEL).toContain('live: isLiveTrack(t),');
    expect(PANEL).toContain("t.kind === 'radio' ? 'radio_browser' : 'user'");
  });

  it('导出再导入不丢直播态', () => {
    // 老导出文件没有 live 字段 → soma/radio 按定义即直播，不能默认成点播
    expect(PANEL).toContain("const live = t.live === true || kind === 'soma' || kind === 'radio';");
  });
});
