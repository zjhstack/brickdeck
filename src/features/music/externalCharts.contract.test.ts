// v4.141.0 外部公开榜 / 播放源扩展 契约守卫
//
// 守的是三件事：
//   ① 新增 6 个榜单分区必须走现有 ChartSection 契约（加性，不动现有 7 个 code）；
//   ② 外部榜条目是「仅元数据」，界面不许摆播放 / 加入歌单按钮；
//   ③ 新增播放源必须有官方依据 + 合规标注，且不许出现商业曲库 / 抓取代码。
//
// ⚠️ 只读源码文本与纯数据；不写 invoke('...' 完整字面量（后端守卫会扫测试源码）。

import { describe, expect, it } from 'vitest';

import { SOURCE_LIBRARY, SOURCE_STATIONS, SOURCE_STATION_MAP } from '../music/sourceLibrary';

// 前端在 src/ 下，后端 / 迁移 / 脚本 / 台账在项目根 —— 两套 glob 分开取再合并。
// 只扫明确目录，不把 node_modules 拉进来。
const FILES = {
  ...(import.meta.glob('../../**/*.{ts,tsx}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
  ...(import.meta.glob('../../../src-tauri/src/**/*.{rs,sql}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
  ...(import.meta.glob('../../../scripts/**/*.cjs', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
  ...(import.meta.glob('../../../data/**/*.json', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
};

function srcOf(name: string): string {
  // 排除 _bak_vXXXX 备份目录里的同名副本（它们也 endsWith 文件名，会命中旧版本）
  const hits = Object.entries(FILES).filter(([path]) => path.endsWith(name) && !path.includes('_bak'));
  if (hits.length) return hits[0][1];
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const PANEL = srcOf('MusicPlayerPanel.tsx');
const LIB = srcOf('sourceLibrary.ts');
const EXT = srcOf('external_charts.rs');
const MIG = srcOf('0064_content_charts.sql');

describe('v4.141.0 新增 6 个榜单分区（加性，不动现有 7 个）', () => {
  const added = ['ext_hot', 'ext_new', 'ext_surge', 'ext_mv', 'local_guofeng', 'curated_douyin', 'cc_genre', 'lang_region'];
  const old = ['local_hot', 'local_new', 'local_surge', 'radio_top', 'radio_region', 'cc_top', 'cc_new'];

  it('前端 ChartSection.code 联合类型含全部 15 个 code', () => {
    for (const c of [...old, ...added]) expect(PANEL).toContain(`'${c}'`);
  });

  it('三态错误态文案一条未改', () => {
    expect(PANEL).toContain('其他分区照常可用；这不是"没有上榜内容"，是数据源暂时连不上。');
    expect(PANEL).toContain('近 7 天没有播放记录，飙升榜为空');
  });

  it('meta 条目不显示播放按钮、不显示加入歌单', () => {
    expect(PANEL).toContain("e.kind !== 'local' && e.kind !== 'meta' && (");
    expect(PANEL).toContain("e.kind !== 'meta' && (");
    expect(PANEL).toContain("<Tag color={C.cyan}>元数据</Tag>");
  });

  it('抖音 / 古风 / 差分三类空态如实说明，不冒充「没有内容」', () => {
    expect(PANEL).toContain('本项目不编造榜单内容');
    expect(PANEL).toContain('本榜只按你自己库里真实存在的曲目生成');
    expect(PANEL).toContain('还没有可比数据');
  });

  it('外部榜来源标注与手动刷新入口都在', () => {
    expect(PANEL).toContain('Apple Marketing Tools RSS v2');
    expect(PANEL).toContain("'refresh_music_charts'");
    expect(PANEL).toContain('↻ 刷新外部榜');
  });

  it('后端 15 分区顺序被 Rust 单测钉死', () => {
    const charts = srcOf('charts.rs');
    for (const c of [...old, ...added]) expect(charts).toContain(`"${c}"`);
    expect(charts).toContain('0064_content_charts.sql');
  });
});

describe('v4.141.0 外部榜数据纪律', () => {
  it('只用 Apple RSS v2，且明确写了「仅元数据 / 不提供音频」', () => {
    expect(EXT).toContain('rss.marketingtools.apple.com/api/v2');
    expect(EXT).toContain('没有 preview / audio');
    expect(EXT).toContain("kind: \"meta\"");
  });

  it('有节流 / 新鲜期 / 90 天清理 / 失败保留旧快照', () => {
    expect(EXT).toContain('THROTTLE_MS');
    expect(EXT).toContain('FRESH_MS');
    expect(EXT).toContain('KEEP_MS');
    expect(EXT).toContain('DELETE FROM chart_snapshots WHERE fetched_at < ?1');
  });

  it('一次都没拉到必须 error，不许返回空 ok', () => {
    expect(EXT).toContain('尚未成功拉取过 Apple 公开榜');
    expect(EXT).toContain('按纪律不把「取不到」当成空榜');
  });

  it('抖音榜只读带出处的人工清单，未导入前不编条目', () => {
    expect(EXT).toContain('pub fn douyin_entries(conn: &Connection, limit: usize)');
    expect(EXT).toContain('curated::list_entries(conn, Some("douyin"))');
    expect(EXT).toContain('kind: "meta"');
    const CUR = srcOf('curated.rs');
    expect(CUR).toContain('缺出处链接');
    expect(CUR).toContain('整批必须回滚');
    expect(CUR).toContain('MAX_IMPORT');
  });

  it('v4.142.0 新歌榜按官方发行日排序，首次即有内容', () => {
    expect(EXT).toContain('ORDER BY release_date DESC, rank ASC');
    expect(EXT).toContain('按官方发行日排序');
    expect(EXT).toContain('Apple 未提供发行日，按榜位展示');
    expect(EXT).not.toContain('较上一批新入榜');
  });

  it('迁移只建表建索引，零 INSERT / 零 UPDATE（v4.140.0 铁律）', () => {
    expect(MIG).toContain('CREATE TABLE IF NOT EXISTS chart_snapshots');
    expect(MIG).not.toMatch(/^\s*INSERT\s/mi);
    expect(MIG).not.toMatch(/^\s*UPDATE\s/mi);
  });
});

describe('v4.141.0 新增播放源（SRG SSR 两台）', () => {
  const ids = ['rsc_classic', 'rsc_jazz'];

  it('两条源都在源库里，且登记了电台', () => {
    for (const id of ids) {
      const ch = SOURCE_LIBRARY.find((c) => c.id === id);
      expect(ch, `${id} 必须在 SOURCE_LIBRARY 里`).toBeDefined();
      expect(SOURCE_STATION_MAP[ch!.station], `${id} 必须登记电台`).toBeDefined();
    }
  });

  it('每台 3 条官方公布流，主用 https MP3、备用照官方原样的 http aacPlus', () => {
    for (const id of ids) {
      const ch = SOURCE_LIBRARY.find((c) => c.id === id)!;
      expect(ch.urls).toHaveLength(3);
      expect(ch.urls[0]).toMatch(/^https:\/\/stream\.srg-ssr\.ch\/srgssr\/.+\/mp3\/128$/);
      expect(ch.urls[1]).toMatch(/^http:\/\/stream\.srg-ssr\.ch\//);
      expect(ch.urls[2]).toMatch(/^http:\/\/stream\.srg-ssr\.ch\//);
      expect(new Set(ch.urls).size).toBe(3);
    }
  });

  it('新电台带齐来源 / 授权 / 覆盖 / 核实日期 / 维护信息', () => {
    for (const name of ['Radio Swiss Classic', 'Radio Swiss Jazz']) {
      const st = SOURCE_STATIONS.find((s) => s.id === name)!;
      expect(st.homepage).toMatch(/^https:\/\//);
      expect(st.termsUrl).toContain('reception/internet');
      expect(st.license).toContain('仅在线收听');
      expect(st.coverage).toContain('worldwide');
      expect(st.verifiedAt).toBe('2026-11-13');
      expect(st.maintainer).toContain('SRG SSR');
    }
  });

  it('源库不出现商业曲库域名、不出现抓取代码', () => {
    for (const b of ['music.163.com', 'y.qq.com', 'kugou.com', 'kuwo.cn', 'bilibili.com', 'spotify.com']) {
      expect(LIB).not.toContain(b);
    }
    expect(LIB).not.toMatch(/fetch\(/);
    expect(LIB).not.toMatch(/XMLHttpRequest/);
  });

  it('源库分组视图渲染合规标注（授权 / 覆盖 / 官方依据）', () => {
    expect(PANEL).toContain('来源合规标注');
    expect(PANEL).toContain('授权：{SOURCE_STATION_MAP[station].license}');
    expect(PANEL).toContain('官方依据：');
  });
});

// v4.148.0 三态纪律：写库失败绝不静默吞、绝不伪装成「无数据」
describe('v4.148.0 后端写库失败必须上报 error 态', () => {
  it('外部榜 MV 入库失败并入 first_err，不再 let _ 吞掉', () => {
    const EXT_SRC = srcOf('external_charts.rs');
    expect(EXT_SRC).toContain('if let Err(e) = insert_batch(conn, "us", "music-videos"');
    expect(EXT_SRC).not.toMatch(/let _ = insert_batch\(conn, "us", "music-videos"/);
  });

  it('公告入库失败计入 fail 并走 error 态，fresh 只统计成功', () => {
    const ANN = srcOf('announcement.rs');
    expect(ANN).toContain('fn ingest_outcome_status');
    expect(ANN).toContain('if fail > 0 {');
    expect(ANN).toContain('Err(e) => {\n                fail += 1;');
    expect(ANN).not.toMatch(/let _ = ingest\(/);
  });
});
