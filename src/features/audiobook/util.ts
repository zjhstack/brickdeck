// v4.128.0：有声书前端共享类型与纯函数（与后端 core/audiobook.rs 的序列化一一对应）
//
// ★ 这些函数做成纯函数并独立导出，是为了能写契约单测（见 contract.test.ts），
//   避免「改坏格式化」这类编译不报、运行才发现的回归。

/** 一本书（字段与后端 AudiobookRow 的 snake_case 序列化对应） */
export interface AudiobookRow {
  id: string;
  title: string;
  author: string | null;
  /** 'local' | 'librivox' */
  source: string;
  url: string | null;
  cover_url: string | null;
  description: string | null;
  language: string | null;
  librivox_id: string | null;
  chapter_count: number;
  created_at: number;
  updated_at: number;
}

/** 一章（字段与后端 ChapterRow 对应）。本地章节有 local_path，远程章节有 url。 */
export interface ChapterRow {
  id: string;
  book_id: string;
  title: string;
  index_no: number;
  local_path: string | null;
  url: string | null;
  /** 续播位置（毫秒） */
  position_ms: number;
  /** 总时长（毫秒）。null = 还没播过、没拿到元数据（界面显示"未知时长"） */
  duration_ms: number | null;
  mime: string;
}

/** LibriVox 目录搜索结果条目 */
export interface LibriVoxSearchItem {
  librivox_id: string;
  title: string;
  author: string;
  language: string | null;
  url_librivox: string | null;
  cover_url: string | null;
  totaltime: string | null;
  description: string | null;
}

/** 毫秒 → mm:ss（超过 1 小时 h:mm:ss）。NaN/负数/0 → '--:--'（绝不显示 00:00 冒充已知） */
export function fmtClock(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return '--:--';
  const totalSec = Math.floor(ms / 1000);
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  const mm = String(m).padStart(2, '0');
  const ss = String(s).padStart(2, '0');
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

/** 章节已听百分比（0-100）。无时长或非法 → null（界面显示"未知"而非 0%） */
export function chapterPct(position_ms: number, duration_ms: number | null): number | null {
  if (duration_ms == null || !Number.isFinite(duration_ms) || duration_ms <= 0) return null;
  if (!Number.isFinite(position_ms) || position_ms < 0) return 0;
  const p = (position_ms / duration_ms) * 100;
  if (p >= 100) return 100;
  if (p <= 0) return 0;
  return Math.round(p * 10) / 10;
}

/** 续播起播阈值：短于 5 秒当没看过；长于「总长-5 秒」说明已听完 */
export const RESUME_MIN_MS = 5_000;

/** 加载超时（毫秒）。失效音频既不报错也不响应，事件永远不触发，必须自己判死 */
export const LOAD_TIMEOUT_MS = 20_000;

/** 进度回写节流（毫秒）。timeupdate 每秒多次，每次写库太吵 */
export const PROGRESS_THROTTLE_MS = 5_000;

/** dialog 文件夹导入不传过滤器（文件夹模式 open 的 directory:true 不支持 filters）；
 *  但本地文件导入仍与之对应白名单，这里仅作文档常量提示。 */
export const AUDIO_EXTS = ['mp3', 'm4a', 'm4b', 'aac', 'ogg', 'oga', 'opus', 'wav', 'flac', 'wma', 'webm'];
