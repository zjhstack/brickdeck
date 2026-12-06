// v4.141.0 内容榜与来源台账 契约守卫
//
// 守的是：① 页签 5 处注册齐全（漏一处 = 点了空白页）；
//         ② 三态纪律（取不到 ≠ 空榜）；③ 来源台账每条都带授权与官方依据；
//         ④ Rust 单测零联网（离线模式）。
//
// ⚠️ 只读源码文本；不写 invoke('...' 完整字面量。

import { describe, expect, it } from 'vitest';

const FILES = {
  ...(import.meta.glob('../../**/*.{ts,tsx}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
  ...(import.meta.glob('../../../src-tauri/src/**/*.{rs,sql}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
  ...(import.meta.glob('../../../data/**/*.json', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
};

function srcOf(name: string): string {
  for (const [path, src] of Object.entries(FILES)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const APP = srcOf('App.tsx');
const CP = srcOf('CommandPalette.tsx');
const PANEL = srcOf('ContentBoardPanel.tsx');
const BOARD = srcOf('content_board.rs');
const LIB = srcOf('lib.rs');
const SPEC = JSON.parse(srcOf('api_spec.json')) as {
  commands: { count: number; list: string[]; by_module: Record<string, string[]> };
};

describe('v4.141.0 内容榜页签 5 处注册', () => {
  it('P map / TAB_GROUPS / TAB_GLYPH / main 条件渲染 全有', () => {
    expect(APP).toContain("contentBoard: lazy(() => import('./features/content/ContentBoardPanel')");
    expect(APP).toContain("{ key: 'contentBoard', label: '内容榜' }");
    expect(APP).toContain("contentBoard: '📚'");
    expect(APP).toContain("tab === 'contentBoard' && <P.contentBoard />");
  });

  it('命令面板能搜到', () => {
    expect(CP).toContain("{ key: 'contentBoard', label: '内容榜'");
  });
});

describe('v4.141.0 内容榜前端三态', () => {
  it('整体失败 / 分区失败都写明「不是没有内容」', () => {
    expect(PANEL).toContain('内容榜整体取不到');
    expect(PANEL).toContain('这是命令层失败，不是「没有任何内容」。');
    expect(PANEL).toContain('其他分区照常可用；这不是「没有上榜内容」，是数据源暂时连不上。');
  });

  it('空态按分区给口径，不用一句通用文案糊过去', () => {
    expect(PANEL).toContain('本榜只按你自己导入的书生成，不从网上编条目。');
    expect(PANEL).toContain('按本机真实的 position_ms 生成');
  });

  it('条目展示授权 / 说明 / 官方依据', () => {
    expect(PANEL).toContain('{x.license && (');
    expect(PANEL).toContain('{x.note && (');
    expect(PANEL).toContain('复制官方依据链接');
  });
});

describe('v4.141.0 内容榜后端与接口台账', () => {
  it('5 个分区顺序固定', () => {
    for (const c of ['ab_new', 'ab_progress', 'ab_librivox', 'gallery_sources', 'source_registry']) {
      expect(BOARD).toContain(c);
    }
  });

  it('Rust 单测走离线模式，零联网', () => {
    expect(BOARD).toContain('pub fn list_board(conn: &Connection, fetch_remote: bool)');
    expect(BOARD).toContain('list_board(&c, false)');
  });

  it('图源目录 / 来源台账每条都带授权与官方依据', () => {
    expect(BOARD).toContain('assert!(!x.license.is_empty()');
    expect(BOARD).toContain('assert!(!x.detail_url.is_empty()');
    expect(BOARD).toContain('assert!(!x.note.is_empty()');
  });

  it('Met API v1 已退役、必须 v1.1；抖音榜权限已回收', () => {
    expect(BOARD).toContain('v1.1');
    expect(BOARD).toContain('410');
    expect(BOARD).toContain('2024-11-05');
  });

  it('中文有声小说无合法自动源这条事实写在代码里', () => {
    expect(BOARD).toContain('中文有声小说**没有**可合法自动接入的榜/源');
    expect(BOARD).toContain('B2B 签约');
    expect(BOARD).toContain('不编条目');
  });

  it('命令三处注册一致（lib.rs / 扁平清单 / by_module）', () => {
    expect(LIB).toContain('ipc::content::list_content_board');
    expect(SPEC.commands.list).toContain('content::list_content_board');
    expect(SPEC.commands.by_module.content).toContain('list_content_board');
    expect(SPEC.commands.count).toBe(SPEC.commands.list.length);
  });
});

describe('v4.142.0 CC0 真实藏品 / 人工清单 / 状态徽标', () => {
  const CC0 = srcOf('cc0_artworks.rs');
  const CUR = srcOf('curated.rs');
  const MIG65 = srcOf('0065_curated_chart.sql');

  it('迁移 0065 只建表零 INSERT（v4.140.0 铁律）', () => {
    expect(MIG65).toContain('CREATE TABLE IF NOT EXISTS curated_chart_entries');
    expect(MIG65).not.toMatch(/^\s*INSERT\s/mi);
    expect(MIG65).not.toMatch(/^\s*UPDATE\s/mi);
    expect(MIG65).toContain("CHECK (chart_code IN ('douyin','guofeng'))");
  });

  it('CC0 只接两家机构、官方图 CDN 白名单、Met 必须 v1.1', () => {
    expect(CC0).toContain('collection/v1.1/search');
    expect(CC0).toContain('images.metmuseum.org');
    expect(CC0).toContain('openaccess-cdn.clevelandart.org');
    expect(CC0).toContain('isPublicDomain');
    expect(CC0).toContain('share_license_status');
    expect(CC0).toContain('两家都失败才 Err');
  });

  it('存入画廊沿用 A8：原图绝不落本机，storage_path 为 NULL', () => {
    expect(CC0).toContain('kind: "remote"');
    expect(CC0).toContain('storage_path=NULL');
    expect(CC0).toContain('A8：原图绝不落本机');
    expect(CC0).toContain('重复存同一张原图幂等');
  });

  it('人工清单缺出处整批拒收，且 code 有白名单', () => {
    expect(CUR).toContain('整批不写（事务回滚）');
    expect(CUR).toContain('缺出处链接');
    expect(CUR).toContain('CODES: [&str; 2]');
    expect(CUR).toContain('captured_at');
    expect(CUR).toContain('is_public_http');
  });

  it('前端：用户点才联网、导入带出处、状态徽标、原图不落本机', () => {
    expect(PANEL).toContain('⬇ 载入 CC0 公版藏品');
    expect(PANEL).toContain('绝不后台自动抓');
    expect(PANEL).toContain('精选清单导入 · 带出处才收');
    expect(PANEL).toContain('本应用不预置、不编造任何条目');
    expect(PANEL).toContain('只存 URL，原图绝不落本机');
    expect(PANEL).toContain('x.status && (');
    expect(PANEL).toContain('x.verified_at && (');
  });

  it('内容榜 6 分区 + 静态台账套结构化状态', () => {
    expect(BOARD).toContain('cc0_artworks');
    expect(BOARD).toContain('apply_status');
    expect(BOARD).toContain('GALLERY_STATUS');
    expect(BOARD).toContain('REGISTRY_STATUS');
    expect(BOARD).toContain('六个分区顺序固定');
  });

  it('6 个新命令三处注册一致', () => {
    for (const c of [
      'list_cc0_artworks', 'save_cc0_artwork', 'import_curated_chart',
      'list_curated_chart', 'clear_curated_chart', 'curated_chart_counts',
    ]) {
      expect(LIB).toContain(`ipc::content::${c}`);
      expect(SPEC.commands.list).toContain(`content::${c}`);
      expect(SPEC.commands.by_module.content).toContain(c);
    }
    expect(SPEC.commands.count).toBe(SPEC.commands.list.length);
  });

  it('v4.151：精选清单明细真正接通前端（不再是零调用孤儿命令）', () => {
    expect(PANEL).toContain('list_curated_chart');
    expect(PANEL).toContain('查看抖音明细');
    expect(PANEL).toContain('查看古风明细');
    expect(PANEL).toContain('真实入库行数');
    expect(PANEL).toContain('明细读取失败');
  });

  it('v4.151：条数读取失败不得伪装成 0 条', () => {
    expect(PANEL).not.toContain('setCounts([0, 0])');
    expect(PANEL).toContain('setCounts(null)');
    expect(PANEL).toContain('setCountsErr(errText(e))');
    expect(PANEL).toContain('这是读取失败，不是 0 条');
    expect(PANEL).toContain('精选条数：正在读取…');
  });
});
