// ★ v4.156.0：HLS 点播播放台（开放电影 HLS 演示流，非直播）
//
// 为什么要独立组件：VideoStage 走 <video src> 多档直链回退，HLS 必须喂 master 给
// hls.js 才能拿到 ABR/切档；把两种协议塞进一个组件会让回退逻辑互相污染。
// 直播由 LiveSection 负责；这里只做「点播的 HLS 片源」，不显示 ON AIR/LIVE。
//
// 关键纪律（沿用 LiveSection 已实测通过的模式）：
//   · master 起播：绝不能把 variants[0]（单码率子列表）当 master 喂 hls.js。
//   · waitVideoRef：Skeleton/条件渲染会卸载 <video>，必须等 ref 真挂载再 attachMedia。
//   · 三级探测：master 200 不算可播；本文件只接收已在 openFilms.ts 逐条三级实测过的 URL。
//   · 档位来自 master RESOLUTION（MANIFEST_PARSED），切档走 hls.currentLevel，不重拉流。
//   · 失败可见：hls.js ERROR / 不支持都不静默吞，给用户可读原因 + 外部播放器入口。

import { useCallback, useEffect, useRef, useState } from 'react';
import type Hls from 'hls.js';
import { Btn, LoadFailed, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import {
  describeMediaError,
  fmtDur,
  listExternalPlayers,
  openInExternalPlayer,
  recordMediaPlay,
  type MediaVariant,
  type PlayerInfo,
} from './mediaApi';

interface Props {
  /** master.m3u8 地址（不是子列表） */
  master: string;
  title: string;
  subtitle?: string;
  itemId: string;
  source: string;
  /** 档位表仅用于展示（来自实测 master 的 RESOLUTION）；真切档由 hls.currentLevel 完成 */
  variants: MediaVariant[];
  onEnded?: () => void;
}

/** 等 <video> 真挂载后再返回 ref（Skeleton 卸载时直接取会拿到 null）。 */
async function waitVideoRef(get: () => HTMLVideoElement | null): Promise<HTMLVideoElement> {
  for (let i = 0; i < 60; i++) {
    const v = get();
    if (v) return v;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('视频容器 6 秒内未挂载');
}

export function HlsVodStage({ master, title, subtitle = '', itemId, source, variants, onEnded }: Props) {
  const videoRef = useRef<HTMLVideoElement>(null);
  const hlsRef = useRef<Hls | null>(null);
  const lastWrite = useRef(0);
  const started = useRef(false);

  const [err, setErr] = useState<{ err: string; hint: string } | null>(null);
  const [note, setNote] = useState('');
  const [levels, setLevels] = useState<{ label: string; index: number }[]>([]);
  const [level, setLevel] = useState(-1);
  const [cur, setCur] = useState(0);
  const [dur, setDur] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [muted, setMuted] = useState(false);
  const [players, setPlayers] = useState<PlayerInfo[]>([]);
  // v4.157：失败态重试必须真重新 loadSource；只清 err 是假重试。
  const [retryKey, setRetryKey] = useState(0);

  const destroyHls = useCallback(() => {
    hlsRef.current?.destroy();
    hlsRef.current = null;
  }, []);

  useEffect(() => () => destroyHls(), [destroyHls]);

  useEffect(() => {
    setErr(null);
    setNote('');
    setCur(0);
    setDur(0);
    setLevel(-1);
    setLevels([]);
    started.current = false;
    lastWrite.current = 0;
  }, [master]);

  useEffect(() => {
    listExternalPlayers().then(setPlayers).catch(() => setPlayers([]));
  }, []);

  useEffect(() => {
    let alive = true;
    void (async () => {
      destroyHls();
      try {
        const v = await waitVideoRef(() => videoRef.current);
        if (!alive) return;
        const mod = await import('hls.js');
        const HlsCls = mod.default;
        if (!HlsCls.isSupported()) {
          setErr({
            err: '本机 WebView2 不支持原生 HLS，hls.js 也不可用',
            hint: '可换支持 HLS 的外部播放器打开原址；不提供假播放键。',
          });
          return;
        }
        const hls = new HlsCls({ enableWorker: true, lowLatencyMode: false });
        hlsRef.current = hls;
        // 喂 master：子列表只含单一码率，ABR/切档全失效。
        hls.loadSource(master);
        hls.attachMedia(v);
        hls.on(HlsCls.Events.MANIFEST_PARSED, (_e, data) => {
          if (!alive) return;
          const ls = data.levels.map((l, i) => ({
            label: `${l.width || '?'}×${l.height || '?'} · ${Math.round((l.bitrate || 0) / 1000)}kbps`,
            index: i,
          }));
          setLevels(ls);
          setNote(`已解析 ${ls.length} 档（来自 master RESOLUTION）`);
          void v.play().catch(() => setNote('自动播放被拦，请点播放键'));
        });
        hls.on(HlsCls.Events.ERROR, (_e, data) => {
          if (!alive || !data.fatal) return;
          const d = data.details || '未知错误';
          setErr(describeMediaError(-1, true, d));
        });
      } catch (e) {
        if (alive) setErr(describeMediaError(-1, true, String(e)));
      }
    })();
    return () => {
      alive = false;
      destroyHls();
    };
  }, [master, retryKey, destroyHls]);

  const writeProgress = useCallback(
    (position: number, duration: number) => {
      if (!itemId || position < 1) return;
      void recordMediaPlay({
        kind: 'video',
        item_id: itemId,
        title,
        subtitle,
        source,
        position_secs: Math.floor(position),
        duration_secs: Math.floor(duration || 0),
      }).catch(() => setNote('播放记录未保存（写库失败），不影响本次播放。'));
    },
    [itemId, title, subtitle, source],
  );

  const onTimeUpdate = useCallback(() => {
    const v = videoRef.current;
    if (!v) return;
    setCur(v.currentTime);
    if (!started.current && v.currentTime > 0.5) started.current = true;
    const now = Date.now();
    if (started.current && now - lastWrite.current > 5000) {
      lastWrite.current = now;
      writeProgress(v.currentTime, v.duration || 0);
    }
  }, [writeProgress]);

  const switchLevel = useCallback((i: number) => {
    const hls = hlsRef.current;
    if (!hls) return;
    hls.currentLevel = i;
    setLevel(i);
    setNote(`已切到档位 ${i + 1}（不重新拉流）`);
  }, []);

  const togglePlay = useCallback(async () => {
    const v = videoRef.current;
    if (!v) return;
    if (v.paused) await v.play().catch(() => undefined);
    else v.pause();
  }, []);

  if (err) {
    return (
      <div>
        <LoadFailed
          what={`HLS 点播「${title}」`}
          err={`${err.err} ${err.hint}`}
          onRetry={() => { setErr(null); setRetryKey((k) => k + 1); }}
        />
        <div style={{ color: C.dim, fontSize: 12, padding: '6px 10px' }}>{err.hint}</div>
        {players.length > 0 && (
          <div style={{ display: 'flex', gap: 8, padding: '0 10px 10px' }}>
            {players.map((p) => (
              <Btn key={p.key} onClick={() => void openInExternalPlayer(master, p.key)}>用 {p.name} 打开</Btn>
            ))}
          </div>
        )}
      </div>
    );
  }

  const pct = dur > 0 ? Math.min(100, (cur / dur) * 100) : 0;

  return (
    <div style={{ border: `1px solid ${C.line}`, borderRadius: 10, overflow: 'hidden' }}>
      <video
        ref={videoRef}
        playsInline
        muted={muted}
        style={{ width: '100%', maxHeight: 560, background: '#000', display: 'block' }}
        onTimeUpdate={onTimeUpdate}
        onLoadedMetadata={(e) => setDur(e.currentTarget.duration || 0)}
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onEnded={() => { writeProgress(cur, dur); onEnded?.(); }}
        onClick={() => void togglePlay()}
      />
      <div style={{ display: 'flex', alignItems: 'center', gap: 8, padding: '8px 10px', flexWrap: 'wrap' }}>
        <Btn onClick={() => void togglePlay()}>{playing ? '⏸ 暂停' : '▶ 播放'}</Btn>
        <Btn onClick={() => setMuted((m) => !m)}>{muted ? '🔇 开声' : '🔊 静音'}</Btn>
        <Tag>HLS · {source}</Tag>
        <span style={{ color: C.dim, fontSize: 12 }}>{fmtDur(cur)} / {fmtDur(dur)}</span>
        {levels.length > 0 && (
          <select value={level} onChange={(e) => switchLevel(Number(e.target.value))} style={{ background: C.card, color: C.txt, border: `1px solid ${C.line}`, borderRadius: 6, padding: '3px 6px' }}>
            <option value={-1}>自动档位</option>
            {levels.map((l) => <option key={l.index} value={l.index}>{l.label}</option>)}
          </select>
        )}
      </div>
      <div style={{ height: 4, background: C.line }}>
        <div style={{ width: `${pct}%`, height: '100%', background: C.cyan }} />
      </div>
      {(note || variants.length > 0) && (
        <div style={{ color: C.dim, fontSize: 11, padding: '6px 10px' }}>
          {note || `实测档位：${variants.map((v) => v.label).join(' / ')}`}
        </div>
      )}
    </div>
  );
}
