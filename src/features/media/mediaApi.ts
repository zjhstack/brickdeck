// ★ v4.150.0：视频 / 直播 / 短视频 / 播放记录的共享类型与 IPC 封装
//
// 为什么单独一层：这几个板块（长视频 / 直播 / 短视频 / MV / 音乐 / 有声书）共用
// 一套播放历史读写与档位选择；直接在每个组件里写 invoke 字符串会出现口径漂移
// （某个板块把 kind 拼错、把 limit 传成字符串之类）。

import { invoke } from '@tauri-apps/api/core';

export interface MediaItem {
  id: string;
  title: string;
  subtitle: string;
  description: string;
  duration_sec: number;
  cover: string;
  source: string;
  kind: string;
  asset_url: string;
  page_url: string;
  tags: string[];
  published_at: string;
  license: string;
}

export interface MediaVariant {
  label: string;
  url: string;
  container: string;
  width: number;
  height: number;
  bitrate: number;
  note: string;
}

export interface MediaResolve {
  source: string;
  variants: MediaVariant[];
  note: string;
}

export interface LiveChannel {
  id: string;
  name: string;
  subtitle: string;
  description: string;
  cover: string;
  page_url: string;
  status: 'ok' | 'error';
  error: string;
  /** master playlist 地址；交给 hls.js 做自适应。别拿 variants[0] 顶替（那是单码率子列表）。 */
  master: string;
  variants: MediaVariant[];
}

export interface ProbeResult {
  ok: boolean;
  status: number;
  content_type: string;
  content_length: number;
  elapsed_ms: number;
  note: string;
}

export interface PlayerInfo {
  key: string;
  name: string;
  path: string;
}

export type PlayKind = 'video' | 'live' | 'short' | 'mv' | 'music' | 'abook';

export interface MediaPlay {
  id: number;
  kind: PlayKind;
  item_id: string;
  title: string;
  subtitle: string;
  source: string;
  cover: string;
  url: string;
  position_secs: number;
  duration_secs: number;
  played_at: number;
}

export interface RecordPlayInput {
  kind: PlayKind;
  item_id?: string;
  title: string;
  subtitle?: string;
  source?: string;
  cover?: string;
  url?: string;
  position_secs?: number;
  duration_secs?: number;
}

/** 长视频：NASA 官方影像库 */
export const searchNasaVideos = (keyword: string, limit = 20) =>
  invoke<MediaItem[]>('search_nasa_videos', { keyword, limit });

export const listFeaturedVideos = (limit = 20) =>
  invoke<MediaItem[]>('list_featured_videos', { limit });

export const resolveNasaVideo = (id: string) =>
  invoke<MediaResolve>('resolve_nasa_video', { id });

/** 直播：官方公开 HLS 频道（带真实分辨率档位；停播频道如实标 error） */
export const listLiveChannels = () => invoke<LiveChannel[]>('list_live_channels');

export const probeMediaUrl = (url: string) => invoke<ProbeResult>('probe_media_url', { url });

export const listExternalPlayers = () => invoke<PlayerInfo[]>('list_external_players');

export const openInExternalPlayer = (url: string, prefer?: string) =>
  invoke<string>('open_in_external_player', { url, prefer: prefer ?? null });

/** 播放记录 */
export const recordMediaPlay = (req: RecordPlayInput) =>
  invoke<number>('record_media_play', { req });

export const listMediaPlays = (kind: PlayKind | null, limit = 30) =>
  invoke<MediaPlay[]>('list_media_plays', { kind, limit });

export const mediaPlayCounts = () => invoke<[string, number][]>('media_play_counts');

export const clearMediaPlays = (kind: PlayKind | null) =>
  invoke<number>('clear_media_plays', { kind });

/** 时间/时长/播放量格式化（各板块统一口径） */
export function fmtDur(sec: number | null | undefined): string {
  if (sec === null || sec === undefined || !Number.isFinite(sec) || sec <= 0) return '--:--';
  const s = Math.round(sec);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = s % 60;
  return h > 0
    ? `${h}:${String(m).padStart(2, '0')}:${String(ss).padStart(2, '0')}`
    : `${m}:${String(ss).padStart(2, '0')}`;
}

export function fmtBytes(n: number): string {
  if (!n || n <= 0) return '—';
  const mb = n / 1024 / 1024;
  return mb >= 1024 ? `${(mb / 1024).toFixed(2)} GB` : `${mb.toFixed(1)} MB`;
}

export function fmtAgo(ts: number): string {
  if (!ts) return '';
  const diff = Date.now() - ts;
  if (diff < 60_000) return '刚刚';
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} 小时前`;
  const d = new Date(ts);
  return `${d.getMonth() + 1}-${String(d.getDate()).padStart(2, '0')} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
}

/**
 * 把播放器错误翻成人话。视频/直播共用，避免某个板块只说「播放失败」。
 * 与 MvPanel.describeVideoError 同一口径，但独立实现（不耦合大组件）。
 */
export function describeMediaError(code: number, isHls: boolean, detail = ''): { err: string; hint: string } {
  if (isHls) {
    // v4.153：保留 hls.js 的具体 details（networkError / mediaError / fragLoadError…），
    // 否则「停播 / CDN 403 / DNS 失败」全被压成一句通用文案，用户无从判断下一步。
    const why = detail ? `（hls.js: ${detail}）` : '';
    return {
      err: `直播流加载失败（HLS）${why}`,
      hint: '官方直播流可能临时停播或本机网络无法访问该 CDN；可换频道，或用外部播放器打开。',
    };
  }
  switch (code) {
    case 1:
      return { err: '播放被中断（MEDIA_ERR_ABORTED）', hint: '多为手动切换或加载超时，重试即可。' };
    case 2:
      return { err: '读取失败（MEDIA_ERR_NETWORK）', hint: '直链可能已过期或网络中断，重新取址再试。' };
    case 3:
      return {
        err: '解码失败（MEDIA_ERR_DECODE）',
        hint: '容器/编码本机 WebView2 不支持；可切其他档位，或用外部播放器打开。',
      };
    case 4:
      return { err: '格式不支持（MEDIA_ERR_SRC_NOT_SUPPORTED）', hint: '换档位或换源；也可用外部播放器。' };
    default:
      return { err: `播放失败（错误码 ${code}）`, hint: '换一个条目或档位再试。' };
  }
}
