// ★ v4.149.0 在线 MV —— 酷狗官方公开接口（搜索 / 热榜 / 取址），只在线播放不落盘
//
// 边界（与已交付的酷我音频源 online_music 同一口径）：
//   · 数据来自酷狗官方公开 keyless 接口，无需登录、不破解、不绕过会员；
//   · 只取真实直链交给 <video> 在线播放：**不下载、不缓存、不 re-host、不落盘**；
//   · 不碰 B 站 / YouTube / 抖音的视频解析（docs/24 B3 一级红线，本组件不涉及）；
//   · 三态纪律：取不到就是 error/empty，绝不伪装成有内容、绝不摆假播放键；
//   · 容器如实标注（酷狗返回的多为 MKV，Edge/WebView2 实测可解码，个别机器不支持时报错给出下一步）。
//
// 首开不卡：所有联网 IPC 后端都是 async + spawn_blocking，本组件只在用户
//   主动切到「在线 MV」时才拉热榜，且用 loading 态，不阻塞 UI 主线程。

import { useCallback, useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, LoadFailed, Note, SkeletonGrid, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import { toast } from '../../design/toast';
import { PlayHistoryList } from '../media/PlayHistoryList';
import { recordMediaPlay, type MediaPlay, type MediaVariant } from '../media/mediaApi';

interface MvItem {
  id: string;
  title: string;
  artist: string;
  duration_sec: number;
  cover: string;
  play_count: number;
  source: string;
  tags?: string[];
}
interface MvPlayUrl {
  url: string;
  quality: string;
  container: string;
  bitrate: number;
  size_bytes: number;
  source: string;
  variants?: MediaVariant[];
}

type LoadState = 'idle' | 'loading' | 'ok' | 'error';

function fmtDur(sec: number): string {
  if (!sec || sec < 0) return '--:--';
  const m = Math.floor(sec / 60);
  const s = Math.floor(sec % 60);
  return `${m}:${String(s).padStart(2, '0')}`;
}
function fmtCount(n: number): string {
  if (n >= 10000) return `${(n / 10000).toFixed(1)}万`;
  return String(n || 0);
}

export function OnlineMvSection() {
  const [view, setView] = useState<'hot' | 'search'>('hot');
  const [items, setItems] = useState<MvItem[]>([]);
  const [state, setState] = useState<LoadState>('idle');
  const [errMsg, setErrMsg] = useState('');
  const [q, setQ] = useState('');
  const [searched, setSearched] = useState(false);

  const [current, setCurrent] = useState<MvItem | null>(null);
  const [playUrl, setPlayUrl] = useState<MvPlayUrl | null>(null);
  const [resolving, setResolving] = useState(false);
  const [playErr, setPlayErr] = useState<{ err: string; hint: string } | null>(null);
  // v4.150.0：真实档位（hd/sd/备用直链）+ 当前档位 + 历史刷新
  const [variants, setVariants] = useState<MediaVariant[]>([]);
  const [vIdx, setVIdx] = useState(0);
  const [note, setNote] = useState('');
  const [historyKey, setHistoryKey] = useState(0);
  const recorded = useRef('');
  const videoRef = useRef<HTMLVideoElement>(null);

  // 热榜：只在首次切到在线 MV 时拉一次（lazy，不在挂载时联网）
  const loadHot = useCallback(async () => {
    setState('loading'); setErrMsg(''); setSearched(false); setView('hot');
    try {
      const rows = await invoke<MvItem[]>('list_hot_mv', { limit: 20 });
      setItems(rows); setState('ok');
    } catch (e) {
      setErrMsg(String(e)); setState('error');
    }
  }, []);

  useEffect(() => { void loadHot(); }, [loadHot]);

  const doSearch = useCallback(async () => {
    const kw = q.trim();
    if (!kw) { toast.warn('先输入 MV 名或歌手名'); return; }
    setView('search'); setSearched(true);
    setState('loading'); setErrMsg('');
    try {
      const rows = await invoke<MvItem[]>('search_online_mv', { keyword: kw, limit: 20 });
      setItems(rows); setState('ok');
    } catch (e) {
      setErrMsg(String(e)); setState('error');
    }
  }, [q]);

  const playMv = useCallback(async (it: MvItem) => {
    setCurrent(it); setPlayUrl(null); setPlayErr(null); setResolving(true);
    // 换片先停旧的
    const v = videoRef.current;
    if (v) { v.pause(); v.removeAttribute('src'); v.load(); }
    try {
      const r = await invoke<MvPlayUrl>('resolve_online_mv_url', { hash: it.id });
      setPlayUrl(r);
      setVariants(
        r.variants && r.variants.length
          ? r.variants
          : [{ label: r.quality === 'hd' ? '高清 hd' : '标清 sd', url: r.url, container: r.container, width: 0, height: 0, bitrate: r.bitrate, note: '' }],
      );
      setVIdx(0);
      setNote('');
    } catch (e) {
      setPlayErr({
        err: `取播放地址失败：${String(e)}`,
        hint: '这是酷狗官方公开接口，直链带时效且可能被下架。换个 MV 试试，或稍后重试。',
      });
    } finally {
      setResolving(false);
    }
  }, []);

  const onVideoError = useCallback(() => {
    const v = videoRef.current;
    const code = v?.error?.code ?? 0;
    // v4.150.0：先按档位顺序自动回退（hd → sd → 备用直链），全失败才报错。
    if (vIdx + 1 < variants.length) {
      setNote(`当前档位无法播放，已自动切到「${variants[vIdx + 1].label}」`);
      setPlayErr(null);
      setVIdx(vIdx + 1);
      return;
    }
    setPlayErr({
      err: `播放器无法解码这个 MV（错误码 ${code}）`,
      hint: '酷狗返回的多为 MKV 容器，本机 WebView2 一般可解码；若失败，可换一个 MV 或用外部播放器打开。',
    });
  }, [vIdx, variants]);

  const activeUrl = variants[vIdx]?.url ?? playUrl?.url ?? '';

  // v4.153：历史回放按 hash 重新取址（直链有时效，不复用旧 url）。
  const replayMv = useCallback((row: MediaPlay) => {
    if (row.kind !== 'mv') return;
    const it = items.find((x) => x.id === row.item_id) ?? {
      id: row.item_id,
      title: row.title,
      artist: row.subtitle,
      duration_sec: Math.round(row.duration_secs),
      cover: row.cover,
      play_count: 0,
      source: 'kugou',
    };
    void playMv(it);
  }, [items, playMv]);

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <SectionHeader
        sub="酷狗官方公开接口 · 只在线播放不下载不缓存 · 不碰 B 站/YouTube/抖音 · MKV 容器如实标注"
        right={<Btn kind="ghost" onClick={() => void loadHot()} disabled={state === 'loading'}>↻ 刷新热榜</Btn>}
      >在线 MV</SectionHeader>

      <Note kind="info">
        <b>来源与边界</b>：MV 来自酷狗官方公开接口（keyless、无需登录），与「中文曲库」的酷我音频源同一口径。
        只在线播放，<b>不下载、不缓存、不转存</b>；直链有时效，失效时重新点一次即可。
      </Note>

      {/* 搜索条 */}
      <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
        <input
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter') void doSearch(); }}
          placeholder="搜 MV 名或歌手，如：周杰伦 / 晴天"
          style={{
            flex: 1, padding: '9px 12px', borderRadius: 8,
            border: `1px solid ${C.line}`, background: C.card, color: C.txt, fontSize: 13,
          }}
        />
        <Btn kind="primary" onClick={() => void doSearch()} disabled={state === 'loading'}>🔍 搜索</Btn>
      </div>

      {/* 播放器 */}
      <Card>
        {!current ? (
          <div style={{ padding: '36px 12px', textAlign: 'center', color: C.dim }}>
            <div style={{ fontSize: 34, marginBottom: 8 }}>🎬</div>
            从下面点一个 MV 开始在线播放
          </div>
        ) : (
          <div>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 8, gap: 8 }}>
              <div style={{ minWidth: 0 }}>
                <div style={{ color: C.txt, fontWeight: 600, fontSize: 14, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {current.title}
                </div>
                <div style={{ color: C.dim, fontSize: 12, marginTop: 2 }}>{current.artist}</div>
              </div>
              {playUrl && <Tag>{playUrl.quality.toUpperCase()} · {playUrl.container.toUpperCase()}</Tag>}
            </div>
            <div style={{ position: 'relative', background: '#000', borderRadius: 8, overflow: 'hidden', aspectRatio: '16 / 9' }}>
              {resolving && (
                <div style={{ position: 'absolute', inset: 0, display: 'grid', placeItems: 'center', color: C.dim, fontSize: 13 }}>
                  ⏳ 正在向酷狗取播放地址…
                </div>
              )}
              {playUrl && !resolving && (
                <video
                  ref={videoRef}
                  src={activeUrl}
                  controls
                  autoPlay
                  playsInline
                  preload="metadata"
                  onError={onVideoError}
                  onPlay={() => {
                    if (!current || recorded.current === current.id) return;
                    recorded.current = current.id;
                    recordMediaPlay({
                      kind: 'mv',
                      item_id: current.id,
                      title: current.title,
                      subtitle: current.artist,
                      source: '酷狗 MV',
                      cover: current.cover,
                      url: activeUrl,
                      duration_secs: current.duration_sec,
                    })
                      .then(() => setHistoryKey((k) => k + 1))
                      .catch((e) => setNote(`播放记录未保存：${String(e)}`));
                  }}
                  style={{ width: '100%', height: '100%', display: 'block' }}
                />
              )}
            </div>
            {note && (
              <div style={{ marginTop: 6, fontSize: 11.5, color: C.orange }}>{note}</div>
            )}
            {variants.length > 1 && (
              <div style={{ marginTop: 8, display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
                <span style={{ fontSize: 11, color: C.dim2 }}>画质档位</span>
                {variants.map((v, i) => (
                  <button
                    key={`${v.url}-${i}`}
                    type="button"
                    onClick={() => {
                      if (i === vIdx) return;
                      const t = videoRef.current?.currentTime ?? 0;
                      setVIdx(i);
                      setNote(`已切到「${v.label}」`);
                      requestAnimationFrame(() => {
                        const el = videoRef.current;
                        if (!el) return;
                        const onMeta = () => {
                          try { el.currentTime = t; } catch { /* 某些容器不允许立即 seek */ }
                          el.removeEventListener('loadedmetadata', onMeta);
                        };
                        el.addEventListener('loadedmetadata', onMeta);
                      });
                    }}
                    style={{
                      padding: '2px 8px', borderRadius: 999, fontSize: 10.5, cursor: 'pointer',
                      border: `1px solid ${i === vIdx ? C.cyan : C.line}`,
                      background: i === vIdx ? 'rgba(34,211,238,.12)' : 'transparent',
                      color: i === vIdx ? C.cyan : C.dim,
                    }}
                  >
                    {v.label}
                  </button>
                ))}
              </div>
            )}
            {playErr && (
              <div style={{ marginTop: 8 }}>
                <LoadFailed what="在线 MV 播放" err={`${playErr.err}；${playErr.hint}`} onRetry={() => void playMv(current)} />
              </div>
            )}
            {playUrl && (
              <div style={{ marginTop: 8, display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                <span style={{ color: C.dim2, fontSize: 11 }}>
                  画质 {playUrl.quality.toUpperCase()} · 码率 {playUrl.bitrate ? `${Math.round(playUrl.bitrate / 1000)} kbps` : '未知'}
                  · 容器 {playUrl.container.toUpperCase()}（如实标注）
                </span>
                <a
                  href={playUrl.url}
                  target="_blank"
                  rel="noreferrer"
                  style={{ color: C.cyan, fontSize: 11, textDecoration: 'none' }}
                >
                  ↗ 在浏览器打开原地址
                </a>
              </div>
            )}
          </div>
        )}
      </Card>

      <PlayHistoryList kind="mv" limit={8} refreshKey={historyKey} compact onReplay={replayMv} />

      {/* 列表 */}
      {state === 'loading' && <SkeletonGrid n={6} min={210} h={150} />}
      {state === 'error' && (
        <LoadFailed
          what="在线 MV"
          err={`${errMsg}；这是酷狗官方公开接口，稳定性由对方决定。可点「刷新热榜」重试；网络不通或接口变更时会这样，不会给你看假列表。`}
          onRetry={() => void (view === 'search' ? doSearch() : loadHot())}
        />
      )}
      {state === 'ok' && items.length === 0 && (
        <Empty title={searched ? '没有搜到 MV' : '热榜暂时为空'} desc={searched ? '换个关键词试试' : '稍后点刷新'} />
      )}
      {state === 'ok' && items.length > 0 && (
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(210px, 1fr))', gap: 10 }}>
          {items.map((it) => (
            <MvCard key={it.id} item={it} active={current?.id === it.id} onClick={() => void playMv(it)} />
          ))}
        </div>
      )}
    </div>
  );
}

function MvCard({ item, active, onClick }: { item: MvItem; active: boolean; onClick: () => void }) {
  const [coverFailed, setCoverFailed] = useState(false);
  return (
    <button
      type="button"
      onClick={onClick}
      style={{
        textAlign: 'left', cursor: 'pointer', padding: 0,
        background: active ? C.card2 : C.card,
        border: `1px solid ${active ? C.cyan : C.line}`,
        borderRadius: 10, overflow: 'hidden', color: C.txt,
      }}
    >
      <div style={{ position: 'relative', aspectRatio: '16 / 9', background: 'rgba(0,0,0,.3)' }}>
        {item.cover && !coverFailed ? (
          <img
            src={item.cover}
            alt=""
            loading="lazy"
            onError={() => setCoverFailed(true)}
            style={{ width: '100%', height: '100%', objectFit: 'cover', display: 'block' }}
          />
        ) : (
          <div style={{ width: '100%', height: '100%', display: 'grid', placeItems: 'center', color: C.dim2, fontSize: 26 }}>🎬</div>
        )}
        <span style={{
          position: 'absolute', right: 6, bottom: 6, padding: '2px 6px', borderRadius: 5,
          background: 'rgba(0,0,0,.7)', color: '#fff', fontSize: 11,
        }}>{fmtDur(item.duration_sec)}</span>
      </div>
      <div style={{ padding: '8px 10px' }}>
        <div style={{ fontSize: 13, fontWeight: 600, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{item.title}</div>
        <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 4, color: C.dim, fontSize: 11 }}>
          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', maxWidth: '70%' }}>{item.artist || '未知歌手'}</span>
          {item.play_count > 0 && <span>▶ {fmtCount(item.play_count)}</span>}
        </div>
      </div>
    </button>
  );
}

// 轻量标题（与 SectionTitle 同视觉，避免为二级区引入复杂 props）
function SectionHeader({ children, sub, right }: { children: ReactNode; sub?: string; right?: ReactNode }) {
  return (
    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-end', gap: 12 }}>
      <div>
        <div style={{ fontSize: 16, fontWeight: 700, color: C.txt }}>{children}</div>
        {sub && <div style={{ fontSize: 11, color: C.dim, marginTop: 3 }}>{sub}</div>}
      </div>
      {right}
    </div>
  );
}
