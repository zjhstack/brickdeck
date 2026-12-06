// ★ v4.150.0：视频播放台（档位切换 + 失败自动回退 + 进度写历史 + 外部播放器）
//
// 为什么抽成组件：长视频与 MV 都是「多档位直链 → <video>」，如果各写一份，
// 回退顺序、进度节流、错误分类迟早会漂。直播不走这里（HLS 需要 hls.js 换 level）。
//
// 关键行为：
//   · variants 变化 → 从第 0 档开始；换档保留当前播放位置。
//   · onError → 自动尝试下一档，并明确提示「已切到 X」；全部失败才显示 LoadFailed。
//   · 进度每 5 秒写一次统一播放记录（同一 item 30 分钟内只更新不新增）。
//   · 外部播放器按钮只在检测到本机真有 PotPlayer/VLC/mpv 时出现。

import { useCallback, useEffect, useRef, useState } from 'react';
import type { KeyboardEvent as ReactKeyboardEvent, MouseEvent as ReactMouseEvent } from 'react';
import { Btn, LoadFailed, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import { toast } from '../../design/toast';
import {
  describeMediaError,
  fmtDur,
  listExternalPlayers,
  openInExternalPlayer,
  probeMediaUrl,
  recordMediaPlay,
  type MediaVariant,
  type PlayKind,
  type PlayerInfo,
} from './mediaApi';

interface Props {
  variants: MediaVariant[];
  title: string;
  subtitle?: string;
  poster?: string;
  kind: PlayKind;
  itemId: string;
  source: string;
  onEnded?: () => void;
  autoPlay?: boolean;
  /** v4.153：真实续播起点（秒）。由调用方从真实播放记录/片库进度传入；不传则从 0 开始。 */
  startAtSec?: number;
}

const PROGRESS_MS = 5000;

export function VideoStage({
  variants,
  title,
  subtitle = '',
  poster,
  kind,
  itemId,
  source,
  onEnded,
  autoPlay = true,
  startAtSec,
}: Props) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const videoRef = useRef<HTMLVideoElement>(null);
  const lastWrite = useRef(0);
  const started = useRef(false);

  const [idx, setIdx] = useState(0);
  const [err, setErr] = useState<{ err: string; hint: string } | null>(null);
  const [note, setNote] = useState('');
  const [cur, setCur] = useState(0);
  const [dur, setDur] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [rate, setRate] = useState(1);
  const [muted, setMuted] = useState(false);
  const [players, setPlayers] = useState<PlayerInfo[]>([]);
  const [playersErr, setPlayersErr] = useState('');
  const [autoBlocked, setAutoBlocked] = useState(false);
  const [probing, setProbing] = useState(false);
  // v4.153 播放器式交互（借鉴本机 BoxPlayer / mpv / VLC 的通用共识）
  const [volume, setVolume] = useState(1);
  const [osd, setOsd] = useState('');
  const [previewSec, setPreviewSec] = useState<number | null>(null);
  const [abA, setAbA] = useState<number | null>(null);
  const [abB, setAbB] = useState<number | null>(null);
  // v4.154：睡眠定时与快捷键帮助。定时只在本条内有效，换片即清除，
  // 到点只暂停并写一次进度，不做「偷偷关应用」这种用户没要求的事。
  const [help, setHelp] = useState(false);
  const [sleepMin, setSleepMin] = useState(0);
  const [sleepUntil, setSleepUntil] = useState(0);
  const [sleepLeft, setSleepLeft] = useState(0);
  const osdTimer = useRef(0);

  useEffect(() => {
    setIdx(0);
    setErr(null);
    setNote('');
    setCur(0);
    setDur(0);
    setAbA(null);
    setAbB(null);
    setPreviewSec(null);
    setAutoBlocked(false);
    setHelp(false);
    setSleepMin(0);
    setSleepUntil(0);
    setSleepLeft(0);
    started.current = false;
  }, [itemId, variants]);

  const showOsd = useCallback((text: string) => {
    setOsd(text);
    window.clearTimeout(osdTimer.current);
    osdTimer.current = window.setTimeout(() => setOsd(''), 1300);
  }, []);

  useEffect(() => () => window.clearTimeout(osdTimer.current), []);

  useEffect(() => {
    // v4.153：探测失败必须可见，不能让按钮静默消失（等价于「本机没装播放器」的谎）。
    listExternalPlayers()
      .then((rows) => {
        setPlayers(rows);
        setPlayersErr('');
      })
      .catch((e) => {
        setPlayers([]);
        setPlayersErr(String(e));
      });
  }, []);

  const current = variants[Math.min(idx, Math.max(0, variants.length - 1))];

  const writeProgress = useCallback(
    (position: number, duration: number) => {
      if (!itemId) return;
      recordMediaPlay({
        kind,
        item_id: itemId,
        title,
        subtitle,
        source,
        cover: poster ?? '',
        url: current?.url ?? '',
        position_secs: Math.max(0, Math.round(position)),
        duration_secs: Math.max(0, Math.round(duration)),
      }).catch(() => {
        // 历史写入失败不该打断播放；下一次节流会再试。
        // 但绝不吞掉「用户看不见的写库故障」—— 状态条会显示「记录未保存」。
        setNote('播放记录未保存（写库失败），不影响本次播放。');
      });
    },
    [kind, itemId, title, subtitle, source, poster, current?.url],
  );

  // 睡眠定时：到点只暂停当前视频并写一次进度，不关应用、不删数据。
  // 必须放在 writeProgress 声明之后，否则 TS2448（use-before-declaration）。
  useEffect(() => {
    if (!sleepUntil) return;
    const tick = () => {
      const left = Math.max(0, sleepUntil - Date.now());
      setSleepLeft(left);
      if (left > 0) return;
      const v = videoRef.current;
      if (v && !v.paused) {
        v.pause();
        showOsd('睡眠定时到，已暂停');
        writeProgress(v.currentTime, v.duration || 0);
      }
      setSleepUntil(0);
      setSleepMin(0);
      setSleepLeft(0);
    };
    tick();
    const t = window.setInterval(tick, 1000);
    return () => window.clearInterval(t);
  }, [sleepUntil, showOsd, writeProgress]);

  useEffect(() => {
    const v = videoRef.current;
    if (!v || !current) return;
    const keep = startAtSec ?? cur;
    v.load();
    if (keep > 0) {
      const onMeta = () => {
        try {
          v.currentTime = keep;
        } catch {
          /* 某些容器不允许立即 seek，忽略 */
        }
        v.removeEventListener('loadedmetadata', onMeta);
      };
      v.addEventListener('loadedmetadata', onMeta);
    }
    v.playbackRate = rate;
    v.muted = muted;
    if (autoPlay) {
      v.play().catch(() => setAutoBlocked(true));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [current?.url]);

  const onError = useCallback(() => {
    const code = videoRef.current?.error?.code ?? 0;
    if (idx + 1 < variants.length) {
      const next = variants[idx + 1];
      setNote(`当前档位播放失败，已自动切到「${next.label}」`);
      setErr(null);
      setIdx(idx + 1);
    } else {
      setErr(describeMediaError(code, current?.container === 'm3u8'));
    }
  }, [idx, variants, current?.container]);

  const switchVariant = useCallback(
    (i: number) => {
      if (i === idx) return;
      setNote(`已切到「${variants[i]?.label ?? '档位'}」`);
      setErr(null);
      setIdx(i);
    },
    [idx, variants],
  );

  const probe = useCallback(async () => {
    if (!current?.url) return;
    setProbing(true);
    try {
      const r = await probeMediaUrl(current.url);
      toast.info(`${r.ok ? '可用' : '不可用'}：${r.note}`);
    } catch (e) {
      toast.warn(`探测失败：${String(e)}`);
    } finally {
      setProbing(false);
    }
  }, [current?.url]);

  /** 借鉴播放器的通用快捷键；只在播放器容器获得焦点时生效，不抢全局按键。 */
  const onKeyDown = useCallback(
    (e: ReactKeyboardEvent<HTMLDivElement>) => {
      const v = videoRef.current;
      if (!v) return;
      const tag = (e.target as HTMLElement | null)?.tagName;
      if (tag === 'INPUT' || tag === 'SELECT' || tag === 'TEXTAREA') return;
      switch (e.key) {
        case ' ':
          e.preventDefault();
          {
            const wasPaused = v.paused;
            if (wasPaused) void v.play();
            else v.pause();
            showOsd(wasPaused ? '播放' : '暂停');
          }
          break;
        case 'ArrowLeft':
          e.preventDefault();
          v.currentTime = Math.max(0, v.currentTime - 5);
          showOsd(`后退 5 秒 · ${fmtDur(v.currentTime)}`);
          break;
        case 'ArrowRight':
          e.preventDefault();
          v.currentTime = Math.min(v.duration || Infinity, v.currentTime + 5);
          showOsd(`前进 5 秒 · ${fmtDur(v.currentTime)}`);
          break;
        case 'j':
          e.preventDefault();
          v.currentTime = Math.max(0, v.currentTime - 10);
          showOsd(`后退 10 秒 · ${fmtDur(v.currentTime)}`);
          break;
        case 'l':
          e.preventDefault();
          v.currentTime = Math.min(v.duration || Infinity, v.currentTime + 10);
          showOsd(`前进 10 秒 · ${fmtDur(v.currentTime)}`);
          break;
        case 'ArrowUp':
          e.preventDefault();
          v.volume = Math.min(1, Number((v.volume + 0.1).toFixed(2)));
          setVolume(v.volume);
          showOsd(`音量 ${Math.round(v.volume * 100)}%`);
          break;
        case 'ArrowDown':
          e.preventDefault();
          v.volume = Math.max(0, Number((v.volume - 0.1).toFixed(2)));
          setVolume(v.volume);
          showOsd(`音量 ${Math.round(v.volume * 100)}%`);
          break;
        case 'f':
          e.preventDefault();
          if (document.fullscreenElement) void document.exitFullscreen();
          else void wrapRef.current?.requestFullscreen?.().catch((err) => toast.warn(`全屏失败：${String(err)}`));
          break;
        case 'm':
          e.preventDefault();
          v.muted = !v.muted;
          setMuted(v.muted);
          showOsd(v.muted ? '静音' : '开声');
          break;
        case 'p':
          e.preventDefault();
          if (document.pictureInPictureElement) void document.exitPictureInPicture();
          else if (v.requestPictureInPicture) {
            void v.requestPictureInPicture().catch((err) => toast.warn(`画中画不可用：${String(err)}`));
          } else showOsd('当前 WebView 不支持画中画');
          break;
        case '?':
          e.preventDefault();
          setHelp((v0) => !v0);
          break;
        default:
          break;
      }
    },
    [showOsd],
  );

  const previewSeek = useCallback(
    (e: ReactMouseEvent<HTMLDivElement>) => {
      if (!dur || dur <= 0) return;
      const r = e.currentTarget.getBoundingClientRect();
      const ratio = Math.min(1, Math.max(0, (e.clientX - r.left) / Math.max(1, r.width)));
      setPreviewSec(ratio * dur);
    },
    [dur],
  );
  const commitSeek = useCallback(
    (e: ReactMouseEvent<HTMLDivElement>) => {
      const v = videoRef.current;
      if (!v || !dur || dur <= 0) return;
      const r = e.currentTarget.getBoundingClientRect();
      const ratio = Math.min(1, Math.max(0, (e.clientX - r.left) / Math.max(1, r.width)));
      v.currentTime = ratio * dur;
      showOsd(`跳到 ${fmtDur(v.currentTime)}`);
    },
    [dur, showOsd],
  );

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <div
        ref={wrapRef}
        tabIndex={0}
        onKeyDown={onKeyDown}
        title="点一下播放器后按 ? 看全部快捷键：空格 · ←/→ ±5 秒 · j/l ±10 秒 · ↑↓ 音量 · f 全屏 · m 静音 · p 画中画"
        style={{
          position: 'relative',
          background: '#000',
          borderRadius: 12,
          overflow: 'hidden',
          aspectRatio: '16 / 9',
          maxHeight: '58vh',
          border: `1px solid ${C.line}`,
        }}
      >
        <video
          ref={videoRef}
          src={current?.url}
          poster={poster}
          controls
          playsInline
          preload="metadata"
          style={{ width: '100%', height: '100%', display: 'block', background: '#000' }}
          onLoadedMetadata={(e) => setDur(e.currentTarget.duration || 0)}
          onTimeUpdate={(e) => {
            const v = e.currentTarget;
            setCur(v.currentTime);
            if (Date.now() - lastWrite.current > PROGRESS_MS) {
              lastWrite.current = Date.now();
              writeProgress(v.currentTime, v.duration || 0);
            }
            // A-B 循环：只在用户显式设过两个点且 B>A 时生效，不偷偷循环整片。
            if (abA !== null && abB !== null && abB > abA + 0.3 && v.currentTime >= abB) {
              v.currentTime = abA;
              showOsd('A-B 循环');
            }
          }}
          onPlay={() => {
            setPlaying(true);
            if (!started.current) {
              started.current = true;
              writeProgress(videoRef.current?.currentTime ?? 0, videoRef.current?.duration ?? 0);
            }
          }}
          onPause={() => {
            setPlaying(false);
            writeProgress(videoRef.current?.currentTime ?? 0, videoRef.current?.duration ?? 0);
          }}
          onEnded={() => {
            setPlaying(false);
            writeProgress(0, videoRef.current?.duration ?? 0);
            onEnded?.();
          }}
          onError={onError}
          onRateChange={(e) => setRate(e.currentTarget.playbackRate)}
          onVolumeChange={(e) => {
            setMuted(e.currentTarget.muted);
            setVolume(e.currentTarget.volume);
          }}
        />
        {help && (
          <div
            style={{
              position: 'absolute',
              right: 10,
              bottom: 10,
              zIndex: 3,
              maxWidth: 300,
              padding: '10px 12px',
              borderRadius: 10,
              background: 'rgba(8,12,22,.92)',
              border: `1px solid ${C.line}`,
              color: C.txt,
              fontSize: 11,
              lineHeight: 1.65,
            }}
          >
            <div style={{ fontWeight: 700, marginBottom: 4 }}>快捷键（先点一下画面）</div>
            <div>空格 播放/暂停 · ←/→ ±5 秒</div>
            <div>j / l 后退/前进 10 秒 · ↑/↓ 音量</div>
            <div>f 全屏 · m 静音 · p 画中画 · ? 收起</div>
            <button
              type="button"
              onClick={() => setHelp(false)}
              style={{ marginTop: 6, background: 'none', border: 'none', color: C.cyan, cursor: 'pointer', padding: 0 }}
            >
              知道了
            </button>
          </div>
        )}
        {osd && (
          <div
            style={{
              position: 'absolute',
              top: 12,
              left: '50%',
              transform: 'translateX(-50%)',
              background: 'rgba(0,0,0,.68)',
              color: '#e8f6ff',
              padding: '5px 12px',
              borderRadius: 999,
              fontSize: 12,
              pointerEvents: 'none',
              letterSpacing: .3,
            }}
          >
            {osd}
          </div>
        )}
      </div>

      {/* v4.153：进度条时间预览。只有真实拿到时长才显示，点击才 seek —— 不画假进度。 */}
      <div
        onMouseMove={previewSeek}
        onMouseLeave={() => setPreviewSec(null)}
        onClick={commitSeek}
        title={dur > 0 ? '移动看时间，点击跳转' : '时长未知，无法预览或跳转'}
        style={{
          position: 'relative',
          height: 16,
          borderRadius: 4,
          cursor: dur > 0 ? 'pointer' : 'default',
          background: 'rgba(255,255,255,.06)',
          overflow: 'hidden',
        }}
      >
        <div
          style={{
            position: 'absolute',
            left: 0,
            top: 0,
            bottom: 0,
            width: `${dur > 0 ? Math.min(100, (cur / dur) * 100) : 0}%`,
            background: 'rgba(34,211,238,.45)',
          }}
        />
        {previewSec !== null && (
          <span
            style={{
              position: 'absolute',
              right: 6,
              top: 0,
              fontSize: 10.5,
              lineHeight: '16px',
              color: C.txt,
              background: 'rgba(0,0,0,.45)',
              padding: '0 4px',
            }}
          >
            {fmtDur(previewSec)}
          </span>
        )}
      </div>

      {note && (
        <div style={{ fontSize: 11.5, color: C.orange, display: 'flex', gap: 6, alignItems: 'center' }}>
          <span>●</span>
          <span>{note}</span>
        </div>
      )}

      {autoBlocked && !err && (
        <div style={{ fontSize: 11.5, color: C.orange }}>
          自动播放被浏览器拦下了；点一下画面即可播放。这不是视频源的问题。
        </div>
      )}

      {err && (
        <LoadFailed
          what="视频播放"
          err={`${err.err} —— ${err.hint}`}
          onRetry={() => {
            setErr(null);
            setIdx(0);
          }}
        />
      )}

      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
        <div style={{ fontSize: 12.5, color: C.txt, fontWeight: 600, maxWidth: 360, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
          {title}
        </div>
        <Tag>{current?.container ? `.${current.container}` : '未知容器'}</Tag>
        {current?.height ? <Tag>{current.height}p</Tag> : null}
        <div style={{ flex: 1 }} />
        <span style={{ fontSize: 11, color: C.dim2 }}>
          {fmtDur(cur)} / {dur > 0 ? fmtDur(dur) : '时长未知'}
        </span>
        <Btn onClick={() => void probe()} disabled={probing}>
          {probing ? '探测中…' : '检查可用性'}
        </Btn>
        {playersErr && (
          <span style={{ fontSize: 11, color: C.orange }} title={playersErr}>
            外部播放器探测失败（不代表本机没装）
          </span>
        )}
        {players.length > 0 && current?.url && (
          <Btn
            onClick={() =>
              openInExternalPlayer(current.url, players[0].key)
                .then((name) => toast.info(`已用 ${name} 打开`))
                .catch((e) => toast.warn(String(e)))
            }
            title={`本机检测到：${players.map((p) => p.name).join(' / ')}`}
          >
            用 {players[0].name} 打开
          </Btn>
        )}
      </div>

      {variants.length > 1 && (
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          <span style={{ fontSize: 11, color: C.dim2 }}>分辨率/档位</span>
          {variants.map((v, i) => (
            <button
              key={`${v.url}-${i}`}
              type="button"
              onClick={() => switchVariant(i)}
              title={v.note || v.url}
              style={{
                padding: '3px 9px',
                borderRadius: 999,
                fontSize: 11,
                cursor: 'pointer',
                border: `1px solid ${i === idx ? C.cyan : C.line}`,
                background: i === idx ? 'rgba(34,211,238,.12)' : 'transparent',
                color: i === idx ? C.cyan : C.dim,
              }}
            >
              {v.label}
              {v.height ? ` · ${v.height}p` : ''}
            </button>
          ))}
          <span style={{ fontSize: 10.5, color: C.dim2 }}>
            播放失败会自动按顺序回退；像素以实际解码为准
          </span>
        </div>
      )}

      <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: 11, color: C.dim2 }}>
        <span>{playing ? '播放中' : '已暂停'}</span>
        <span>·</span>
        <span>{rate}×</span>
        <select
          value={rate}
          onChange={(e) => {
            const r = Number(e.target.value);
            if (videoRef.current) videoRef.current.playbackRate = r;
          }}
          style={{ background: C.card2, color: C.txt, border: `1px solid ${C.line}`, borderRadius: 6, fontSize: 11 }}
        >
          {[0.75, 1, 1.25, 1.5, 2].map((r) => (
            <option key={r} value={r}>
              {r}×
            </option>
          ))}
        </select>
        <select
          aria-label="睡眠定时"
          value={sleepMin}
          onChange={(e) => {
            const m = Number(e.target.value);
            setSleepMin(m);
            if (m === 0) {
              setSleepUntil(0);
              setSleepLeft(0);
              showOsd('已关闭睡眠定时');
            } else {
              const until = Date.now() + m * 60_000;
              setSleepUntil(until);
              setSleepLeft(until - Date.now());
              showOsd(`${m} 分钟后暂停`);
            }
          }}
          style={{ background: C.card2, color: C.txt, border: `1px solid ${C.line}`, borderRadius: 6, fontSize: 11 }}
        >
          <option value={0}>睡眠 关</option>
          <option value={5}>5 分钟</option>
          <option value={15}>15 分钟</option>
          <option value={30}>30 分钟</option>
          <option value={60}>60 分钟</option>
        </select>
        {sleepUntil > 0 && (
          <span style={{ color: C.orange }} title="到点暂停当前视频，不关闭应用">
            睡眠 {fmtDur(Math.ceil(sleepLeft / 1000))} 后暂停
          </span>
        )}
        <button
          type="button"
          onClick={() => setHelp((v0) => !v0)}
          style={{ background: 'none', border: 'none', color: C.cyan, cursor: 'pointer', fontSize: 11 }}
        >
          快捷键 (?)
        </button>
        <button
          type="button"
          onClick={() => {
            const v = videoRef.current;
            if (!v) return;
            v.muted = !v.muted;
            setMuted(v.muted);
          }}
          style={{ background: 'none', border: 'none', color: C.dim, cursor: 'pointer', fontSize: 11 }}
        >
          {muted ? '开启声音' : '静音'}
        </button>
      </div>

      <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap', fontSize: 11, color: C.dim2 }}>
        <span>音量</span>
        <input
          aria-label="音量"
          type="range"
          min={0}
          max={1}
          step={0.05}
          value={muted ? 0 : volume}
          onChange={(e) => {
            const v = videoRef.current;
            const val = Number(e.target.value);
            setVolume(val);
            if (v) {
              v.volume = val;
              if (val > 0 && v.muted) v.muted = false;
            }
          }}
          style={{ width: 96, accentColor: C.cyan }}
        />
        <span>{Math.round((muted ? 0 : volume) * 100)}%</span>
        <span>·</span>
        <button
          type="button"
          onClick={() => {
            const v = videoRef.current;
            if (v?.requestPictureInPicture) {
              void v.requestPictureInPicture().catch((e) => toast.warn(`画中画不可用：${String(e)}`));
            } else toast.warn('当前 WebView 不支持画中画');
          }}
          style={{ background: 'none', border: 'none', color: C.dim, cursor: 'pointer', fontSize: 11 }}
        >
          画中画 (p)
        </button>
        <button
          type="button"
          onClick={() => {
            if (document.fullscreenElement) void document.exitFullscreen();
            else void wrapRef.current?.requestFullscreen?.().catch((e) => toast.warn(`全屏失败：${String(e)}`));
          }}
          style={{ background: 'none', border: 'none', color: C.dim, cursor: 'pointer', fontSize: 11 }}
        >
          全屏 (f)
        </button>
        <span>·</span>
        <button
          type="button"
          onClick={() => {
            setAbA(videoRef.current?.currentTime ?? 0);
            showOsd('已设 A 点');
          }}
          style={{ background: 'none', border: 'none', color: abA === null ? C.dim : C.cyan, cursor: 'pointer', fontSize: 11 }}
        >
          A 点{abA !== null ? ` ${fmtDur(abA)}` : ''}
        </button>
        <button
          type="button"
          onClick={() => {
            setAbB(videoRef.current?.currentTime ?? 0);
            showOsd('已设 B 点');
          }}
          style={{ background: 'none', border: 'none', color: abB === null ? C.dim : C.cyan, cursor: 'pointer', fontSize: 11 }}
        >
          B 点{abB !== null ? ` ${fmtDur(abB)}` : ''}
        </button>
        {(abA !== null || abB !== null) && (
          <button
            type="button"
            onClick={() => {
              setAbA(null);
              setAbB(null);
              showOsd('已清除 A-B');
            }}
            style={{ background: 'none', border: 'none', color: C.orange, cursor: 'pointer', fontSize: 11 }}
          >
            清除 A-B
          </button>
        )}
        <span style={{ marginLeft: 'auto', fontSize: 10.5 }}>空格/←→/j l/↑↓/f/m/p/?</span>
      </div>
    </div>
  );
}
