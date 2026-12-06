// ★ v4.151.0：联网 IPC 异步守卫
//
// 守的是 v4.149「首开卡死」事故的同类回退：Tauri v2 同步命令跑 UI 主线程，
// 命令里只要出现 reqwest::blocking（哪怕 15~20s 超时），窗口就整窗冻结。
// v4.150 已把 media 五个命令改掉，但 announcement / gallery / plugins 三处漏网。
// 这里逐条钉住：命令必须 pub async fn，且函数体内必须 spawn_blocking。

import { describe, expect, it } from 'vitest';

const RS = import.meta.glob('../../../src-tauri/src/**/*.rs', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function rs(suffix: string): string {
  const hits = Object.entries(RS).filter(
    ([p]) => p.endsWith(suffix) && !p.includes('_bak') && !p.includes('_orig'),
  );
  if (!hits.length) throw new Error(`找不到后端源码：${suffix}`);
  return hits[0][1];
}

/** 取命令函数体（到下一个顶层 #[tauri::command] 或文件尾）。 */
function commandBody(src: string, name: string): string {
  const at = src.indexOf(`fn ${name}(`);
  if (at < 0) throw new Error(`找不到命令 ${name}`);
  // 遇到下一个顶层函数 / 属性就截止：helper 里的 blocking 客户端不算命令本体
  const ends = [
    src.indexOf('\nfn ', at + 1),
    src.indexOf('\npub fn ', at + 1),
    src.indexOf('\npub async fn ', at + 1),
    src.indexOf('\n#[tauri::command', at + 1),
  ].filter((i) => i >= 0);
  const end = ends.length ? Math.min(...ends) : src.length;
  return src.slice(Math.max(0, at - 160), end);
}

const NETWORK_COMMANDS: Array<[string, string]> = [
  ['ipc/plugins.rs', 'fetch_connector_now'],
  ['ipc/announcement.rs', 'fetch_announcement_now'],
  ['ipc/announcement.rs', 'fetch_announcement_due'],
  ['ipc/gallery.rs', 'fetch_remote_image_data'],
  ['ipc/media.rs', 'search_nasa_videos'],
  ['ipc/media.rs', 'list_live_channels'],
];

describe('v4.151.0 联网 IPC 不得冻结 UI', () => {
  it.each(NETWORK_COMMANDS)('%s::%s 必须是 async 命令', (file, name) => {
    const src = rs(file);
    expect(src).toContain(`pub async fn ${name}(`);
    expect(src).not.toContain(`pub fn ${name}(`);
  });

  it.each(NETWORK_COMMANDS)('%s::%s 命令体内必须 spawn_blocking', (file, name) => {
    const body = commandBody(rs(file), name);
    expect(body).toContain('spawn_blocking');
  });

  it('公告抓取用独立连接，绝不占主库锁过网络', () => {
    const body = commandBody(rs('ipc/announcement.rs'), 'fetch_announcement_now');
    expect(body).toContain('solo_conn');
    expect(body).not.toContain('Mutex');
  });

  it('同步 blocking 客户端只允许出现在 spawn_blocking 调用的 helper 里', () => {
    const plugins = rs('ipc/plugins.rs');
    // helper 本身是私有同步函数；若哪天命令直接调用 reqwest::blocking 就会命中上一条守卫
    expect(plugins).toContain('fn fetch_connector_now_blocking(');
    expect(commandBody(plugins, 'fetch_connector_now')).not.toContain('reqwest::blocking');
  });
});
