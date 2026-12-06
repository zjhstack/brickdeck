// T-A01 场次计时器 —— IPC 调用封装
//
// 纯调用层，无状态。组件负责状态管理。
// 后端命令在 src-tauri/src/ipc/session.rs。

import { invoke } from '@tauri-apps/api/core';

/** 进行中的场次 */
export interface CurrentSession {
  session_id: number;
  uuid: string;
  account_id: number;
  character_id: number | null;
  account_label: string;
  character_name: string;
  started_at: number;
  source: string;
  elapsed_ms: number;
  elapsed_min: number;
  elapsed_sec: number;
}

/** 已结束的历史场次 */
export interface SessionHistory {
  session_id: number;
  uuid: string;
  account_id: number;
  character_id: number | null;
  account_label: string;
  character_name: string;
  started_at: number;
  ended_at: number;
  duration_min: number | null;
  revenue_cents: number | null;
  source: string;
  note: string | null;
}

/** 开始场次 */
export function startSession(
  accountId: number,
  characterId?: number,
  source = 'manual',
): Promise<{ session_id: number; uuid: string; started_at: number }> {
  return invoke('start_session', {
    accountId,
    characterId: characterId ?? null,
    source,
  });
}

/** 停止场次（不传 id 则停所有进行中） */
export function stopSession(
  sessionId?: number,
): Promise<{ stopped_count: number; ended_at: number }> {
  return invoke('stop_session', {
    sessionId: sessionId ?? null,
  });
}

/** 查询当前进行中的场次 */
export function getCurrentSession(): Promise<CurrentSession | null> {
  return invoke('get_current_session');
}

/** 列出最近历史场次 */
export function listSessions(limit = 20): Promise<SessionHistory[]> {
  return invoke('list_sessions', { limit });
}

/** 补录收益与备注 */
export function updateSession(
  sessionId: number,
  revenueCents?: number,
  note?: string,
): Promise<void> {
  return invoke('update_session', {
    sessionId,
    revenueCents: revenueCents ?? null,
    note: note ?? null,
  });
}

/**
 * 格式化毫秒为 HH:MM:SS
 *
 * ★ 跨零点正确性：后端用 UTC 毫秒时间戳，前端用 Date.now() 差值计算，
 *   两者都是绝对时间，不存在"23:59 → 00:01 只过了 2 分钟还是 24 小时"的歧义。
 */
export function fmtElapsed(ms: number): string {
  const totalSec = Math.floor(ms / 1000);
  const h = Math.floor(totalSec / 3600);
  const m = Math.floor((totalSec % 3600) / 60);
  const s = totalSec % 60;
  const p = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${p(m)}:${p(s)}` : `${p(m)}:${p(s)}`;
}

/** 计算实时时薪（分/小时），无时长返回 null */
export function calcHourly(revenueCents: number, elapsedMs: number): number | null {
  if (elapsedMs <= 0) return null;
  const hours = elapsedMs / 3600000;
  return Math.round(revenueCents / hours);
}
