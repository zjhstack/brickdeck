// 整机迁移包契约守卫（v4.135.0 · A5）
//
// ★ 守的是什么（都是踩了**不报错**的坑）：
//   ① 只导出 .db 不带媒体字节 —— 换机后「记录都在、图全空」（M7 只补了画廊+歌单）；
//   ② 导入不做清单校验就覆盖 —— 半个包 / 坏包会把真库换掉，且不可逆；
//   ③ 偷偷联网上传 —— 违背「不自动上传」红线，用户完全看不见；
//   ④ 把包装进数据根自己里面 —— 递归复制会把包自己也复制进去，越滚越大；
//   ⑤ 覆盖后不清跨页签缓存 —— 界面继续显示导入前已不存在的数据。
// 测试只读源码文本（与 musicCharts / stationVolume 同模式），
// 命令名一律不写 invoke('...' 完整字面量（后端「前端 invoke 参数键」守卫会误扫）。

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

function srcOf(map: Record<string, string>, name: string): string {
  for (const [path, src] of Object.entries(map)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const PANEL = srcOf(SOURCES, 'BundlePanel.tsx');
const BACKUP = srcOf(SOURCES, 'BackupPanel.tsx');
const BUNDLE_RS = srcOf(RUST, 'core/bundle.rs');
const LIB_RS = srcOf(RUST, 'lib.rs');
const IPC_RS = srcOf(RUST, 'ipc/backup.rs');

describe('A5 整机包：四个命令都接上，且真的注册了', () => {
  it('前端调用四个命令（估算 / 导出 / 校验 / 导入）', () => {
    // ⚠️ 只断言命令名，不写 invoke 完整字面量
    for (const cmd of [
      'bundle_estimate_cmd',
      'export_bundle_cmd',
      'inspect_bundle_cmd',
      'import_bundle_cmd',
    ]) {
      expect(PANEL).toContain(`'${cmd}'`);
      expect(IPC_RS).toContain(`pub fn ${cmd}(`);
      expect(LIB_RS).toContain(`ipc::backup::${cmd},`);
    }
  });

  it('挂载在「整机包」页签，M7 换机包一行没被删', () => {
    expect(BACKUP).toContain("onClick={()=>setTab('bundle')}>整机包");
    expect(BACKUP).toContain('<BundlePanel />');
    expect(BACKUP).toContain('导出换机包（画廊 + 歌单）');
  });
});

describe('A5 整机包：不自动上传，位置由用户自己选', () => {
  it('用系统目录对话框选位置，不写死路径', () => {
    expect(PANEL).toContain('open({ directory: true');
    expect(PANEL).toContain("from '@tauri-apps/plugin-dialog'");
  });

  it('界面写明不自动上传，源码里没有任何网络上传/抓取调用', () => {
    expect(PANEL).toContain('不自动上传');
    expect(PANEL).toContain('不联网、不调用任何云服务');
    expect(PANEL).not.toContain('fetch(');
    expect(PANEL).not.toContain('XMLHttpRequest');
    expect(PANEL).not.toContain('upload');
    // 后端同样不许出现网络客户端
    expect(BUNDLE_RS).not.toContain('reqwest');
  });
});

describe('A5 整机包：导入前必须校验，校验不过禁止导入', () => {
  it('选包目录即触发 inspect，且导入按钮依赖「零问题」', () => {
    expect(PANEL).toContain("setInspect(null)");
    expect(PANEL).toContain("await invoke<InspectResult>('inspect_bundle_cmd', { path: picked })");
    expect(PANEL).toContain('const canImport = !!inspect && inspect.problems.length === 0 && !busy;');
    expect(PANEL).toContain('disabled={!canImport}');
  });

  it('doImport 里再兜一层门控，且必须先确认影响范围', () => {
    const i = PANEL.indexOf('const doImport = async () =>');
    const j = PANEL.indexOf('const selectedBytes =', i);
    expect(i).toBeGreaterThan(0);
    expect(j).toBeGreaterThan(i);
    const fn = PANEL.slice(i, j);
    expect(fn).toContain('!inspect || inspect.problems.length > 0');
    expect(fn).toContain('confirm(');
    expect(fn).toContain('覆盖当前整库');
    expect(fn).toContain('clearAsyncCache()');
  });

  it('Rust 侧校验不过一律中止，且不改动任何数据', () => {
    expect(BUNDLE_RS).toContain('if !inspect.problems.is_empty()');
    expect(BUNDLE_RS).toContain('整机包校验未通过，已中止导入');
    // 校验项必须包含：清单缺失 / 非 SQLite / 文件数或字节数不符
    expect(BUNDLE_RS).toContain('这不是整机包：目录里没有 manifest.json');
    expect(BUNDLE_RS).toContain('数据库快照不是有效的 SQLite 文件');
    expect(BUNDLE_RS).toContain('与清单不符');
  });
});

describe('A5 整机包：整库 + 四类字节，且不许把包打进自己', () => {
  it('DB 走 VACUUM INTO 一致性快照，四类媒体目录白名单齐全', () => {
    expect(BUNDLE_RS).toContain('VACUUM INTO');
    expect(BUNDLE_RS).toContain('"gallery", "music", "video", "audiobook"');
    expect(BUNDLE_RS).toContain('pub const MEDIA_DIRS');
  });

  it('导出目录在数据根自己里面必须拒绝（防递归复制）', () => {
    expect(BUNDLE_RS).toContain('same_or_inside(&target_root, &root)');
    expect(BUNDLE_RS).toContain('导出目录不能是应用数据目录本身或其子目录');
  });

  it('字节走 fs::copy 目录树，不经 IPC；清单带版本与体积', () => {
    expect(BUNDLE_RS).toContain('std::fs::copy(');
    expect(BUNDLE_RS).toContain('pub schema: i64');
    expect(BUNDLE_RS).toContain('version::CURRENT_VERSION');
    expect(BUNDLE_RS).toContain('total_bytes');
    // 明确不引入 zip / 单文件打包（大视频打成单文件会半途失败）
    expect(BUNDLE_RS).not.toContain('zip::');
  });

  it('覆盖前自动安全备份，旧媒体目录改名保留而不是删除', () => {
    expect(BUNDLE_RS).toContain('backup::create_backup(');
    expect(BUNDLE_RS).toContain('pre-restore-{}');
    expect(BUNDLE_RS).toContain('std::fs::rename(&live, &backup_dir)');
    expect(BUNDLE_RS).not.toContain('remove_dir_all(&live)');
  });

  it('导入后整个换掉 DB 连接，且 WAL 初始化必须在旧连接释放之后', () => {
    expect(IPC_RS).toContain('backup::open_restored(&plan.db_path)');
    expect(IPC_RS).toContain('backup::remove_wal_sidecars(&plan.db_path)');
    // 🔴 v4.135.0 实机踩到：旧连接还活着时执行 journal_mode = WAL → database is locked
    expect(IPC_RS).toContain('PRAGMA journal_mode = WAL');
    expect(IPC_RS.indexOf('PRAGMA journal_mode = WAL'))
      .toBeGreaterThan(IPC_RS.indexOf('backup::remove_wal_sidecars'));
    // open_restored 自己不能带 PRAGMA
    const i = srcOf(RUST, 'core/backup.rs').indexOf('pub fn open_restored(');
    const body = srcOf(RUST, 'core/backup.rs').slice(i, i + 500);
    expect(body).not.toContain('PRAGMA journal_mode');
  });
});
