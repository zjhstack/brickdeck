// v4.149.0 音乐板块首开卡顿根因守卫（源码级断言）
//
// 事故：Tauri v2 同步 #[tauri::command] 内部用 reqwest::blocking 联网会占住
//   主线程，UI 冻结。首开音乐面板挂载即调 radio_directory（7 镜像阻塞联网
//   最坏 6s + 10 分钟进程缓存 → 「第一次卡、之后不卡」），中文曲库页签首点
//   list_chinese_rank 同步 12s。历史修复只后台化了榜单（chart_prefetch），
//   漏掉了这几条同步联网路径。
//
// 纪律：所有「后端要联网」的 IPC 必须是 async fn + spawn_blocking，
//   阻塞操作丢到阻塞线程池，主线程立即释放。禁止同步 fn + blocking 联网。

import { describe, expect, it } from 'vitest';

const RS = import.meta.glob('../../../src-tauri/src/**/*.rs', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function rsOf(name: string): string {
  const hits = Object.entries(RS).filter(([p]) => p.endsWith(name) && !p.includes('_bak'));
  if (hits.length) return hits[0][1];
  throw new Error(`找不到 ${name}`);
}

const RADIO = rsOf('ipc/radio.rs');
const MUSIC = rsOf('ipc/music.rs');

describe('v4.149.0 联网 IPC 不得阻塞主线程', () => {
  it('radio_directory / get_radio_now_playing 必须 async + spawn_blocking', () => {
    // 首开卡死真凶：音乐面板挂载即调它
    expect(RADIO).toMatch(/pub async fn radio_directory\b/);
    expect(RADIO).toMatch(/pub async fn get_radio_now_playing\b/);
    expect(RADIO).toMatch(/spawn_blocking\(move \|\| radio_browser::fetch_directory/);
    expect(RADIO).toMatch(/spawn_blocking\(move \|\| radio::icy_now_playing/);
    // 回归：不能退回同步 fn
    expect(RADIO).not.toMatch(/pub fn radio_directory\b/);
    expect(RADIO).not.toMatch(/pub fn get_radio_now_playing\b/);
  });

  it('三个中文曲库联网命令必须 async + spawn_blocking', () => {
    expect(MUSIC).toMatch(/pub async fn search_online_music\b/);
    expect(MUSIC).toMatch(/pub async fn resolve_online_music_url\b/);
    expect(MUSIC).toMatch(/pub async fn list_chinese_rank\b/);
    expect(MUSIC).toMatch(/spawn_blocking\(move \|\| crate::core::online_music::search/);
    expect(MUSIC).toMatch(/spawn_blocking\(move \|\| crate::core::online_music::resolve_url/);
    expect(MUSIC).toMatch(/spawn_blocking\(move \|\| crate::core::online_music::rank/);
    expect(MUSIC).not.toMatch(/pub fn search_online_music\b/);
    expect(MUSIC).not.toMatch(/pub fn resolve_online_music_url\b/);
    expect(MUSIC).not.toMatch(/pub fn list_chinese_rank\b/);
  });

  it('榜单预取仍保持后台化（历史修复不被破坏）', () => {
    expect(MUSIC).toMatch(/chart_prefetch::kickoff\(&app, false\)/);
  });
});

describe('v4.149.0 在线 MV 官方源（只在线播放不落盘）', () => {
  const MV = rsOf('core/online_mv.rs');
  const PANEL = (import.meta.glob('../video/OnlineMvSection.tsx', { query: '?raw', import: 'default', eager: true }) as Record<string, string>);
  const PANEL_SRC = Object.values(PANEL)[0];

  it('后端只取官方公开接口，不碰视频解析红线', () => {
    expect(MV).toContain('msearch.kugou.com/api/v3/search/mv');
    expect(MV).toContain('m.kugou.com/app/i/mv.php');
    // 合规：不抓取 B站/YT/抖音，不落盘
    expect(MV).not.toMatch(/bilibili|youtube|yt-dlp|douyin/i);
    expect(MV).not.toMatch(/fs::write|create_dir|save.*file|download_to/i);
  });

  it('三个 MV 命令都是 async + spawn_blocking', () => {
    expect(MUSIC).toMatch(/pub async fn search_online_mv\b/);
    expect(MUSIC).toMatch(/pub async fn list_hot_mv\b/);
    expect(MUSIC).toMatch(/pub async fn resolve_online_mv_url\b/);
    expect(MUSIC).toMatch(/spawn_blocking\(move \|\| crate::core::online_mv::/);
  });

  it('前端三态：loading/error/empty 齐备且不摆假播放键', () => {
    expect(PANEL_SRC).toBeTruthy();
    expect(PANEL_SRC).toContain("invoke<MvItem[]>('list_hot_mv'");
    expect(PANEL_SRC).toContain("invoke<MvPlayUrl>('resolve_online_mv_url'");
    expect(PANEL_SRC).toContain("state === 'error'");
    expect(PANEL_SRC).toContain('items.length === 0');
    expect(PANEL_SRC).toContain('<video');
    // 合规标注在界面上
    expect(PANEL_SRC).toContain('不下载、不缓存、不转存');
  });
});
