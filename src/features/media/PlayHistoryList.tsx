// ★ v4.150.0：列表式播放记录（所有播放板块共用）
//
// 设计：
//   · 一条一行，左封面/图标、中标题与来源、右时间与进度；不做瀑布流。
//   · 读取失败 → 明确 error + 重试；确实没记录 → 空态文案，不混为一谈。
//   · 点击条目 = 回放（父组件决定怎么回放；直链可能已失效，父组件必须如实报错）。
//   · 清空只清当前板块，二次确认；不静默清全部。

import { useCallback, useEffect, useState } from 'react';
import { clearAsyncCache, useLatestAsync } from '../../design/useLatestAsync';
import { usePoll } from '../../design/usePoll';
import { Btn, Empty, LoadFailed, Skeleton } from '../../design/ui';
import { C } from '../../design/tokens';
import {
  clearMediaPlays,
  fmtAgo,
  fmtDur,
  listMediaPlays,
  type MediaPlay,
  type PlayKind,
} from '../media/mediaApi';

const KIND_LABEL: Record<string, string> = {
  video: '视频',
  live: '直播',
  short: '短视频',
  mv: 'MV',
  music: '音乐',
  abook: '有声书',
};

interface Props {
  kind: PlayKind | null;
  title?: string;
  limit?: number;
  /** 父组件每次开始播放后 +1，触发刷新 */
  refreshKey?: number;
  onReplay?: (row: MediaPlay) => void;
  /** 没有 onReplay 时显示给用户的去向说明（不许写「该板块不支持」这种假话） */
  replayHint?: string;
  compact?: boolean;
  hideClear?: boolean;
  /** 自动刷新间隔（毫秒，0=关）。播放面板常驻时保证新记录能自己出现。 */
  autoRefreshMs?: number;
}

export function PlayHistoryList({
  kind,
  title = '最近播放',
  limit = 30,
  refreshKey = 0,
  onReplay,
  replayHint = '该处没有回放入口，请到对应板块的最近播放中点击条目。',
  compact = false,
  hideClear = false,
  autoRefreshMs = 30000,
}: Props) {
  const [rows, setRows] = useState<MediaPlay[] | null>(null);
  const [err, setErr] = useState('');
  const [busy, setBusy] = useState(false);
  const run = useLatestAsync();
  const cacheKey = `plays:${kind ?? 'all'}:${limit}`;

  const load = useCallback(async () => {
    setErr('');
    let msg = '';
    // v4.157：跨板块切回先同步回填 60s 缓存，再后台校正；错误仍如实落 err。
    const res = await run(
      () => listMediaPlays(kind, limit).catch((e) => { msg = String(e); throw e; }),
      (r) => setRows(r),
      cacheKey,
    );
    if (res === 'error') {
      setErr(msg || '播放记录读取失败');
      setRows(null);
    }
  }, [kind, limit, cacheKey, run]);

  useEffect(() => {
    void load();
  }, [load, refreshKey]);

  // v4.157：统一走中央轮询调度器（按 key 去重 + hidden 暂停），不再多实例自建 setInterval。
  usePoll(cacheKey, load, {
    intervalMs: autoRefreshMs,
    enabled: autoRefreshMs > 0,
    immediate: false,
  });

  const clear = useCallback(async () => {
    if (!window.confirm(`清空${kind ? KIND_LABEL[kind] : '全部'}播放记录？此操作不可撤销。`)) return;
    setBusy(true);
    try {
      await clearMediaPlays(kind);
      clearAsyncCache(); // 写操作后禁止旧缓存把已清空记录闪回来
      await load();
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
  }, [kind, load]);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
        <div style={{ fontSize: 13, fontWeight: 600, color: C.txt }}>{title}</div>
        <div style={{ fontSize: 11, color: C.dim2 }}>
          {kind ? KIND_LABEL[kind] : '全部板块'} · 本机记录
        </div>
        <div style={{ flex: 1 }} />
        {!hideClear && rows && rows.length > 0 && (
          <Btn onClick={() => void clear()} disabled={busy}>
            {busy ? '清空中…' : '清空'}
          </Btn>
        )}
        <Btn onClick={() => void load()}>
          ↻
        </Btn>
      </div>

      {err && <LoadFailed what="播放记录" err={err} onRetry={() => void load()} />}
      {!err && rows === null && <Skeleton rows={compact ? 2 : 3} />}
      {!err && rows && rows.length === 0 && (
        <Empty
          icon="🕘"
          title="还没有播放记录"
          desc="在这里播放过的内容会按时间倒序出现在这里，方便接着看。"
        />
      )}
      {!err && rows && rows.length > 0 && (
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            border: `1px solid ${C.line}`,
            borderRadius: 10,
            overflow: 'hidden',
          }}
        >
          {rows.map((r, i) => {
            const pct =
              r.duration_secs > 0 ? Math.min(100, Math.max(0, (r.position_secs / r.duration_secs) * 100)) : 0;
            return (
              <button
                key={r.id}
                type="button"
                onClick={() => onReplay?.(r)}
                disabled={!onReplay}
                title={onReplay ? '点击回放' : replayHint}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 10,
                  padding: compact ? '7px 10px' : '9px 12px',
                  background: i % 2 ? 'rgba(255,255,255,.018)' : 'transparent',
                  border: 'none',
                  borderBottom: i === rows.length - 1 ? 'none' : `1px solid ${C.line}`,
                  color: C.txt,
                  textAlign: 'left',
                  cursor: onReplay ? 'pointer' : 'default',
                  width: '100%',
                }}
              >
                <span
                  style={{
                    width: 30,
                    height: 30,
                    borderRadius: 7,
                    flex: '0 0 30px',
                    background: C.card2,
                    display: 'grid',
                    placeItems: 'center',
                    fontSize: 14,
                    overflow: 'hidden',
                  }}
                >
                  {r.cover ? (
                    <img
                      src={r.cover}
                      alt=""
                      loading="lazy"
                      decoding="async"
                      style={{ width: '100%', height: '100%', objectFit: 'cover' }}
                      onError={(e) => {
                        (e.currentTarget as HTMLImageElement).style.display = 'none';
                      }}
                    />
                  ) : (
                    '▶'
                  )}
                </span>
                <span style={{ flex: 1, minWidth: 0 }}>
                  <span
                    style={{
                      display: 'block',
                      fontSize: 12.5,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {r.title}
                  </span>
                  <span style={{ display: 'block', fontSize: 10.5, color: C.dim2, marginTop: 2 }}>
                    {KIND_LABEL[r.kind] ?? r.kind}
                    {r.subtitle ? ` · ${r.subtitle}` : ''}
                    {r.position_secs > 1 ? ` · 看到 ${fmtDur(r.position_secs)}` : ''}
                  </span>
                  {pct > 1 && (
                    <span
                      style={{
                        display: 'block',
                        height: 2,
                        marginTop: 4,
                        borderRadius: 2,
                        background: 'rgba(255,255,255,.08)',
                      }}
                    >
                      <span
                        style={{
                          display: 'block',
                          width: `${pct}%`,
                          height: '100%',
                          borderRadius: 2,
                          background: C.cyan,
                        }}
                      />
                    </span>
                  )}
                </span>
                <span style={{ fontSize: 10.5, color: C.dim2, flex: '0 0 auto' }}>{fmtAgo(r.played_at)}</span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
