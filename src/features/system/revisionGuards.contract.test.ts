// v4.137.0 · 全应用四类问题修订的防回退守卫
//
// ★ 这一轮修的多是「不报错」的缺陷：静默写脏数据、假成功下载、
//   覆盖主库后跳过换连接、连点并发写同一批记录。它们不会自己冒出来，
//   只能靠源码形态断言钉死。与 musicCharts / remoteThumb / bundleTransfer 同模式：
//   只读源码文本，不写 invoke('...') 完整字面量（后端命令参数键守卫会误扫）。

import { describe, expect, it } from 'vitest';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;
const RUST = import.meta.glob('../../../src-tauri/src/**/*.rs', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

// ⚠️ 不在 vitest 里读 index.css：本项目实测 CSS 走 Vite 管线后 ?raw 拿到空串
//    （见 rowReorder.contract.test.ts 的说明）。排版基线由 scripts/check_v4137_css.cjs
//    在构建门禁阶段用 Node 读原文校验，测试这边不摆一条永远假绿的断言。

function srcOf(map: Record<string, string>, name: string): string {
  for (const [path, src] of Object.entries(map)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const QUICK = srcOf(SOURCES, 'QuickAdd.tsx');
const DETECT = srcOf(SOURCES, 'DetectPanel.tsx');
const BACKUP = srcOf(SOURCES, 'BackupPanel.tsx');
const BUNDLE = srcOf(SOURCES, 'BundlePanel.tsx');
const CACHE = srcOf(SOURCES, 'CacheCleanPanel.tsx');
const GALLERY = srcOf(SOURCES, 'GalleryPanel.tsx');
const MUSIC = srcOf(SOURCES, 'MusicPlayerPanel.tsx');
const APP = srcOf(SOURCES, 'App.tsx');

const CAPTURE_RS = srcOf(RUST, 'core/capture.rs');
const ROUTE_RS = srcOf(RUST, 'core/route.rs');
const BACKUP_RS = srcOf(RUST, 'core/backup.rs');
const GALLERY_RS = srcOf(RUST, 'core/gallery.rs');
const BUNDLE_RS = srcOf(RUST, 'core/bundle.rs');
const BUNDLE_IPC_RS = srcOf(RUST, 'ipc/backup.rs');

describe('① 缺失能力：三块共享模块确实被各面板接上（不是孤岛文件）', () => {
  it('validate / format / feedback 在 7 个面板里都有真实引用', () => {
    expect(QUICK).toContain("from './validate'");
    expect(QUICK).toContain("from './feedback'");
    expect(DETECT).toContain('validate');
    expect(BACKUP).toContain('formatBytes');
    expect(BACKUP).toContain('errText');
    expect(BUNDLE).toContain('formatBytes');
    expect(CACHE).toContain('formatBytes');
    expect(GALLERY).toContain('httpUrl');
    expect(GALLERY).toContain('downloadBlob');
    expect(MUSIC).toContain('downloadBlob');
  });

  it('没有引入新技术选型：共享模块零第三方依赖', () => {
    for (const name of ['validate.ts', 'format.ts', 'feedback.ts']) {
      const src = srcOf(SOURCES, name);
      expect(src, `${name} 不该 import 外部库`).not.toMatch(/from ['"][^.'"]/);
    }
  });
});

describe('② 异常输入 / 边界 / 失败反馈', () => {
  it('快速补记：不再用 parseFloat / parseInt 静默截断', () => {
    expect(QUICK).toContain('finiteIn(revenue');
    expect(QUICK).toContain('intIn(done');
    expect(QUICK).not.toContain('parseFloat(');
    expect(QUICK).not.toContain('parseInt(');
    expect(QUICK).toContain('已完成数不能大于总任务数');
  });

  it('完成检测：NaN / 非正宽高 / 越界阈值在 invoke 之前拦下', () => {
    expect(DETECT).toContain('Number.isFinite');
    expect(DETECT).toContain("finiteIn(String(threshold), 0, 1");
    expect(DETECT).toContain('w <= 0 || h <= 0');
    expect(DETECT).toContain('threshold: thr.value');
  });

  it('备份 / 导出：空白目录、非法格式、切页签残留提示都有闸门', () => {
    expect(BACKUP).toContain('isBlank(dir)');
    expect(BACKUP).toContain("oneOf(format, ['csv', 'json']");
    expect(BACKUP).toContain('dir.trim()');
    expect(BACKUP).toContain('isBlank(dir) ? null : dir.trim()');
    expect(BACKUP).toContain('useEffect(()=>{ setMsg(null); },[tab]);');
  });

  it('画廊：连点 / 连续拖拽有共享 in-flight 锁，查询失败不伪装成功', () => {
    expect(GALLERY).toContain('urlAddInFlight.current');
    expect(GALLERY).toContain('filesInFlight.current');
    expect(GALLERY).toContain("failHint('待补缩略图清单读取'");
    expect(GALLERY).toContain('thumbErr ?');
    expect(GALLERY).toContain("downloadBlob(blob, name || 'image')");
  });

  it('音乐：本地音频写盘失败不再计入「导入成功」', () => {
    expect(MUSIC).toContain('failedLocalIds');
    expect(MUSIC).toContain('localFail > 0');
    expect(MUSIC).toContain('locals.filter((t) => !failedLocalIds.has(t.id))');
  });

  it('Rust：阈值 / 代价 / 目录 / 格式 / 标识五处后端兜底都在', () => {
    expect(CAPTURE_RS).toContain('threshold.is_finite()');
    expect(CAPTURE_RS).toContain('0.0..=1.0');
    expect(ROUTE_RS).toContain('代价必须是正数（不确定就填 1）');
    expect(ROUTE_RS).not.toContain('let cost = if cost > 0.0');
    expect(BACKUP_RS).toContain('备份目录不能为空');
    expect(BACKUP_RS).toContain('导出格式只支持 csv / json');
    expect(BACKUP_RS).toContain("Some(dir) if !dir.trim().is_empty()");
    expect(GALLERY_RS).toContain('fn safe_gallery_id(');
    expect(GALLERY_RS).toContain('图片标识不合法');
    expect(GALLERY_RS).toContain('不会覆盖已有文件');
  });

  it('整机包：覆盖主库后媒体失败累计为警告，且一定走到换连接', () => {
    expect(BUNDLE_RS).toContain('pub warnings: Vec<String>');
    expect(BUNDLE_RS).toContain('let mut warnings: Vec<String> = Vec::new()');
    expect(BUNDLE_RS).toContain('match std::fs::rename(&live, &backup_dir)');
    expect(BUNDLE_RS).toContain('Ok(BundleImportPlan {');
    expect(BUNDLE_IPC_RS).toContain('plan.warnings.join');
    expect(BUNDLE_IPC_RS).toContain('backup::open_restored(&plan.db_path)');
    // 顺序铁律：WAL 初始化必须在旧连接释放之后，本轮不许被挪位
    expect(BUNDLE_IPC_RS.indexOf('PRAGMA journal_mode = WAL'))
      .toBeGreaterThan(BUNDLE_IPC_RS.indexOf('backup::open_restored(&plan.db_path)'));
  });
});

describe('③ 运行与交互流程：不卡、不重复、不歧义', () => {
  it('启动两个互不依赖的 IPC 并发；顶栏自动完成有 in-flight 锁', () => {
    expect(APP).toContain('await Promise.all([');
    expect(APP).toContain('autoBusy.current');
    expect(APP).toContain('finally { autoBusy.current = false; }');
  });

  it('整机包连续选目录时，旧的慢校验不能覆盖新结果', () => {
    expect(BUNDLE).toContain('inspectSeq');
    expect(BUNDLE).toContain('if (seq !== inspectSeq.current) return;');
  });

  it('三个面板的体积显示都过 formatBytes，提示文案不再各自为政', () => {
    for (const [name, src] of [
      ['BackupPanel.tsx', BACKUP],
      ['BundlePanel.tsx', BUNDLE],
      ['CacheCleanPanel.tsx', CACHE],
    ] as const) {
      expect(src, `${name} 未接 formatBytes`).toContain('formatBytes(b)');
    }
    expect(BACKUP).toContain('errText(e)');
    expect(GALLERY).toContain('errText(e)');
  });
});

// ④ 的 CSS 排版基线（行高 / 字距 / 圆角 / 数字对齐 / 不含主题色）见
//    scripts/check_v4137_css.cjs —— 构建门禁里跑，结果写进交付清单。

describe('⑤ 不破坏原有可用行为：A4 / A5 / A8 契约锚点原样保留', () => {
  it('整机包页签与 M7 换机包一行没动', () => {
    expect(BACKUP).toContain("onClick={()=>setTab('bundle')}>整机包");
    expect(BACKUP).toContain('<BundlePanel />');
    expect(BACKUP).toContain('导出换机包（画廊 + 歌单）');
  });

  it('导入门控、A8 串行补齐与按钮禁用条件原样保留', () => {
    expect(BUNDLE).toContain('const canImport = !!inspect && inspect.problems.length === 0 && !busy;');
    expect(GALLERY).toContain('for (const t of thumbTargets) {');
    expect(GALLERY).toContain('disabled={thumbBusy || thumbTargets.length === 0}');
    expect(GALLERY).toContain('只取字节压成 400px 小图，不下载原图到本机');
    expect(GALLERY).toContain('const addUrl = useCallback(');
    expect(GALLERY).toContain('thumbNote = e instanceof Error ? e.message : String(e);');
  });
});

// ── ★ v4.145.0：联网 IPC 不占主 DB 锁 + 三态假空治理 ──────────
describe('v4.145.0 联网 IPC 不占主 DB 锁（与榜单卡顿同根）', () => {
  const cases: [string, string, string][] = [
    ['ipc/announcement.rs', 'fetch_announcement_now', 'announcement::fetch_source'],
    ['ipc/announcement.rs', 'fetch_announcement_due', 'announcement::fetch_due'],
    ['ipc/market.rs', 'market_fetch_now', 'market::fetch_source'],
    ['ipc/market.rs', 'market_fetch_due', 'market::fetch_due'],
    ['ipc/content.rs', 'list_content_board', 'content_board::list_board'],
    ['ipc/jym.rs', 'jym_market_reference', 'core::jym::fetch_market'],
  ];
  for (const [file, cmd, coreCall] of cases) {
    it(`${cmd} 用独立连接、不再持有主 Mutex`, () => {
      const src = srcOf(RUST, file);
      // 命令体必须收 AppHandle + 用 solo_conn，绝不能有 db.lock() 再联网
      expect(src).toContain('fn solo_conn(app: &AppHandle)');
      expect(src).toContain('Connection::open(dir.join("brickdeck.db"))');
      // ★ v4.151.0：公告命令改为 async + spawn_blocking；独立连接仍在闭包内。
      const at = src.search(new RegExp(`pub (?:async )?fn ${cmd}\\(`));
      expect(at, `${cmd} 命令定义不见了`).toBeGreaterThanOrEqual(0);
      const body = src.slice(at);
      const snippet = body.slice(0, body.indexOf('\n}', body.indexOf(coreCall)) + 2);
      expect(snippet).toContain('solo_conn(&app)?');
      expect(snippet).toContain(coreCall);
      expect(snippet).not.toContain('db.lock()');
    });
  }
});

describe('v4.145.0 三态假空治理（取不到不画成空数据）', () => {
  it('StalenessBoard 游戏列表失败显式 setErr，不静默空数组', () => {
    const src = srcOf(SOURCES, 'StalenessBoard.tsx');
    expect(src).toContain("setErr('游戏列表加载失败：' + String(e))");
  });
  it('LiveSection 三路 invoke 用 allSettled，失败保留旧数据 + 错误提示', () => {
    const src = srcOf(SOURCES, 'LiveSection.tsx');
    expect(src).toContain('Promise.allSettled');
    expect(src).toContain('显示的是上次结果');
    expect(src).toContain(".status === 'fulfilled'");
  });
  it('GuideLibraryPanel 与词无关的辅助数据按作用域缓存，不随搜索词重拉', () => {
    const src = srcOf(SOURCES, 'GuideLibraryPanel.tsx');
    expect(src).toContain('auxScopeRef');
    expect(src).toContain('auxCacheRef');
    expect(src).toContain('needAux');
  });
});
