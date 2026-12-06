// ★ v4.150.0：短视频板块（竖屏流 + 上下切换 + 自动只播当前一条）
//
// 内容来源（都真实可播，不解析抖音/快手）：
//   · 本机视频库里时长 ≤ 120 秒的短片；
//   · 酷狗 MV 里时长 ≤ 180 秒的短片（官方公开接口，只在线播放）；
//   · v4.154：W3C 官方镜像的 Blender 开放电影预告（≤180 秒，CC BY 3.0）。
// 若两个来源都没有短片 → 如实空态，不放假卡片。
//
// 视觉/交互：竖屏 9:16 舞台 + 毛玻璃背景 + 琥珀色强调；滚轮/按钮/滑动切换；
// 只有当前一条挂 <video>（其余只显示封面），避免 N 个解码器同时吃内存。
// 横屏内容按 contain 居中，背景用封面模糊填充 —— 不裁切成假竖屏。

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { convertFileSrc } from '@tauri-apps/api/core';
import { Btn, Empty, Note, Skeleton } from '../../design/ui';
import { toast } from '../../design/toast';
import {
  fmtDur,
  listExternalPlayers,
  openInExternalPlayer,
  recordMediaPlay,
  type MediaPlay,
  type MediaVariant,
  type PlayerInfo,
} from '../media/mediaApi';
import { PlayHistoryList } from '../media/PlayHistoryList';
import { OPEN_FILMS } from '../media/openFilms';

interface LocalVideo {
  id: string;
  title: string;
  duration_secs: number | null;
  position_secs: number;
  favorite: boolean;
}
interface MvItem {
  id: string;
  title: string;
  artist: string;
  duration_sec: number;
  cover: string;
  tags?: string[];
}
interface MvPlayUrl {
  url: string;
  quality: string;
  container: string;
  variants?: { label: string; url: string; container: string; bitrate: number; size_bytes: number; note: string }[];
}

interface ShortItem {
  key: string;
  kind: 'local' | 'kugou' | 'open';
  id: string;
  title: string;
  subtitle: string;
  cover: string;
  duration: number;
  url?: string; // 本机直接有；酷狗按需取址
}
interface SourceErr {
  local: string;
  kugou: string;
  open: string; // 静态片单，恒为空；保留字段让三源结构一致
}

// ★ v4.154：短视频倍速档位（HTML5 playbackRate，浏览器原生解码，不引入外部 hook）。
const RATES = [1, 1.25, 1.5, 2, 0.75] as const;

/**
 * ★ v4.153：只有 <video> 真的触发 onPlay 才写播放记录。
 * 旧写法在「当前条目变化」的 effect 里直接写，用户只要滚动滑过就留下一条假记录，
 * 而且那时异步取址还没回来，url 恒为空。这里同时把 currentSrc 作为硬守卫。
 */
function markPlayed(
  item: ShortItem,
  currentSrc: string,
  seen: { current: string },
  onWritten: () => void,
) {
  if (!item || !currentSrc || seen.current === item.key) return;
  seen.current = item.key;
  recordMediaPlay({
    kind: 'short',
    item_id: item.key,
    title: item.title,
    subtitle: item.subtitle,
    source: item.kind === 'local' ? '本机' : item.kind === 'open' ? '开放电影（CC BY 3.0）' : '酷狗 MV',
    cover: item.cover,
    url: currentSrc,
    duration_secs: item.duration,
  })
    .then(onWritten)
    .catch((e) => toast.warn(`播放记录未保存：${String(e)}`));
}

export function ShortVideoSection() {
  const [items, setItems] = useState<ShortItem[] | null>(null);
  const [err, setErr] = useState('');
  // 两个来源必须分别记错：任一失败都不能混进「确实没有短片」的诚实空态。
  const [srcErr, setSrcErr] = useState<SourceErr>({ local: '', kugou: '', open: '' });
  const [srcFilter, setSrcFilter] = useState<'all' | 'local' | 'kugou' | 'open'>('all');
  const [idx, setIdx] = useState(0);
  const [variant, setVariant] = useState<MediaVariant | null>(null);
  const [resolving, setResolving] = useState(false);
  const [playErr, setPlayErr] = useState('');
  const [muted, setMuted] = useState(true);
  const [rateIdx, setRateIdx] = useState(0);
  const [historyKey, setHistoryKey] = useState(0);
  const [players, setPlayers] = useState<PlayerInfo[]>([]);
  const [playersErr, setPlayersErr] = useState('');
  const videoRef = useRef<HTMLVideoElement>(null);
  const feedRef = useRef<HTMLDivElement>(null);
  const recorded = useRef('');

  const load = useCallback(async () => {
    setErr('');
    setSrcErr({ local: '', kugou: '', open: '' });
    setItems(null);
    let localErr = '';
    let kugouErr = '';
    const localP: Promise<ShortItem[]> = invoke<LocalVideo[]>('list_videos')
      .then((rows) =>
        rows
          .filter((v) => v.duration_secs !== null && (v.duration_secs ?? 0) > 0 && (v.duration_secs ?? 0) <= 120)
          .map((v) => ({
            key: `local:${v.id}`,
            kind: 'local' as const,
            id: v.id,
            title: v.title,
            subtitle: '本机短片',
            cover: '',
            duration: v.duration_secs ?? 0,
          })),
      )
      .catch((e) => {
        localErr = String(e);
        setSrcErr((s) => ({ ...s, local: localErr }));
        return [];
      });
    const kugouP: Promise<ShortItem[]> = invoke<MvItem[]>('list_hot_mv', { limit: 40 })
      .then((rows) =>
        rows
          .filter((v) => v.duration_sec > 0 && v.duration_sec <= 180)
          .map((v) => ({
            key: `kugou:${v.id}`,
            kind: 'kugou' as const,
            id: v.id,
            title: v.title,
            subtitle: v.artist || '酷狗 MV 短片',
            cover: v.cover,
            duration: v.duration_sec,
          })),
      )
      .catch((e) => {
        kugouErr = String(e);
        setSrcErr((s) => ({ ...s, kugou: kugouErr }));
        return [];
      });
    // v4.154：静态开放电影预告，真实 URL/时长已实测；不需要联网取址，也不记错。
    const openP: Promise<ShortItem[]> = Promise.resolve(
      OPEN_FILMS.filter((f) => f.duration_sec > 0 && f.duration_sec <= 180).map((f) => ({
        key: `open:${f.id}`,
        kind: 'open' as const,
        id: f.id,
        title: f.title,
        subtitle: `${f.subtitle} · CC BY 3.0`,
        cover: '',
        duration: f.duration_sec,
        // ★ v4.154：开放电影是静态实测直链，直接带上，绝不走 resolve_online_mv_url 联网取址。
        url: f.variants[0]?.url ?? '',
      })),
    );
    const [lo, ku, op] = await Promise.all([localP, kugouP, openP]);
    const all = [...lo, ...ku, ...op];
    setItems(all);
    if (all.length === 0) {
      const failed = [
        localErr ? `本机短片（${localErr}）` : '',
        kugouErr ? `酷狗热榜（${kugouErr}）` : '',
      ].filter(Boolean);
      setErr(
        failed.length
          ? `来源读取失败：${failed.join('、')}。无法判断是否有短片，请点 ↻ 重试。`
          : '本机没有 ≤2 分钟的短片，酷狗热榜里也没有 ≤3 分钟的 MV。确实为空，不编造条目。',
      );
    }
  }, []);

  useEffect(() => {
    void load();
    listExternalPlayers()
      .then(setPlayers)
      .catch((e) => setPlayersErr(String(e)));
  }, [load]);

  const filtered = useMemo(() => {
    if (!items) return [];
    return srcFilter === 'all' ? items : items.filter((x) => x.kind === srcFilter);
  }, [items, srcFilter]);

  useEffect(() => {
    setIdx(0);
    setVariant(null);
    setPlayErr('');
  }, [srcFilter]);

  const cur = filtered[Math.min(idx, Math.max(0, filtered.length - 1))];
  const sourceFailures = [
    srcErr.local ? `本机短片：${srcErr.local}` : '',
    srcErr.kugou ? `酷狗 MV：${srcErr.kugou}` : '',
  ].filter(Boolean);
  const allFailed = items !== null && items.length === 0 && sourceFailures.length > 0;

  // 当前条目：本机取路径；酷狗取址
  useEffect(() => {
    let alive = true;
    setVariant(null);
    setPlayErr('');
    // v4.157：状态泄漏修复——换条先清 resolving；只有真取址分支才置 true。
    setResolving(false);
    if (!cur) return () => { alive = false; };
    // ★ v4.154：开放电影是静态实测直链，直接用随条目带上的 url，不联网取址、不记错。
    if (cur.kind === 'open') {
      if (!cur.url) {
        setPlayErr('开放电影条目缺播放地址，请点 ↻ 重新载入。');
        return;
      }
      setVariant({
        label: '开放电影 · 官方镜像',
        url: cur.url,
        container: 'mp4',
        width: 0,
        height: 0,
        bitrate: 0,
        note: 'CC BY 3.0 · 只在线播放官方原址，不下载不缓存。',
      });
      return;
    }
    if (cur.kind === 'local') {
      setResolving(true);
      invoke<string>('get_video_path', { id: cur.id })
        .then((p) => {
          if (!alive) return;
          setVariant({
            label: '本机文件',
            url: convertFileSrc(p),
            container: p.split('.').pop() ?? 'mp4',
            width: 0,
            height: 0,
            bitrate: 0,
            note: '',
          });
        })
        .catch((e) => alive && setPlayErr(`本机文件不可用：${String(e)}`))
      .finally(() => alive && setResolving(false));
      return;
    }
    setResolving(true);
    invoke<MvPlayUrl>('resolve_online_mv_url', { hash: cur.id })
      .then((r) => {
        if (!alive) return;
        const v = r.variants?.[0];
        setVariant({
          label: v?.label ?? (r.quality === 'hd' ? '高清' : '标清'),
          url: v?.url ?? r.url,
          container: v?.container ?? r.container,
          width: 0,
          height: 0,
          bitrate: v?.bitrate ?? 0,
          note: '',
        });
      })
      .catch((e) => alive && setPlayErr(`取播放地址失败：${String(e)}`))
      .finally(() => alive && setResolving(false));
    return () => {
      alive = false;
    };
  }, [cur?.key]);

  // ★ v4.154：<video> 每次换条都会重新挂载，DOM 属性 playbackRate 必须在挂载后再设。
  useEffect(() => {
    const v = videoRef.current;
    if (v) v.playbackRate = RATES[rateIdx];
  }, [variant?.url, rateIdx]);

  const cycleRate = useCallback(() => setRateIdx((i) => (i + 1) % RATES.length), []);

  const go = useCallback(
    (d: number) => {
      if (!filtered.length) return;
      const n = Math.min(filtered.length - 1, Math.max(0, idx + d));
      setIdx(n);
      feedRef.current?.scrollTo({ top: n * (feedRef.current?.clientHeight ?? 0), behavior: 'smooth' });
    },
    [filtered.length, idx],
  );

  // v4.153：从历史回放 = 按 item_id 找到对应条目（local:<id> / kugou:<hash>）并切过去。
  const replay = useCallback(
    (row: MediaPlay) => {
      if (row.kind !== 'short') return;
      const pos = filtered.findIndex((x) => x.key === row.item_id);
      if (pos < 0) {
        toast.warn('这条短片不在当前来源里，试试切到「全部」后再点一次。');
        return;
      }
      setSrcFilter('all');
      setIdx(pos);
      feedRef.current?.scrollTo({ top: pos * (feedRef.current?.clientHeight ?? 0), behavior: 'smooth' });
    },
    [filtered],
  );

  return (
    <div className="vds-root">
      <div className="vds-top">
        <span className="vds-brand">SHORTS</span>
        <span className="vds-count">{filtered.length} 条 · ≤3 分钟</span>
        <div style={{ flex: 1 }} />
        {(['all', 'local', 'kugou', 'open'] as const).map((k) => (
          <button
            key={k}
            type="button"
            className={`vds-filter ${srcFilter === k ? 'on' : ''}`}
            onClick={() => setSrcFilter(k)}
          >
            {k === 'all' ? '全部' : k === 'local' ? '本机短片' : k === 'kugou' ? '酷狗 MV' : '开放电影'}
          </button>
        ))}
        <Btn onClick={() => void load()}>↻</Btn>
      </div>

      {items === null && <Skeleton rows={4} />}
      {sourceFailures.length > 0 && (items?.length ?? 0) > 0 && (
        <Note>
          部分来源读取失败：{sourceFailures.join('；')}。当前只显示成功来源；点 ↻ 可重试。
        </Note>
      )}
      {playersErr && (
        <Note>
          外部播放器列表读取失败：{playersErr}。当前没有「外部播放」按钮，不代表本机没装播放器。
          <Btn
            onClick={() =>
              listExternalPlayers()
                .then((rows) => {
                  setPlayers(rows);
                  setPlayersErr('');
                })
                .catch((e) => setPlayersErr(String(e)))
            }
          >
            重试探测
          </Btn>
        </Note>
      )}
      {items !== null && filtered.length === 0 && (
        <Empty
          icon={allFailed ? '⚠' : '🎞'}
          title={allFailed ? '来源读取失败' : '没有短片'}
          desc={
            err ||
            (sourceFailures.length
              ? `部分来源读取失败（${sourceFailures.join('；')}），当前筛选下没有可显示的短片。`
              : '当前筛选下没有 ≤3 分钟的短片。')
          }
        />
      )}

      {filtered.length > 0 && (
        <div className="vds-body">
          <div
            className="vds-feed"
            ref={feedRef}
            onScroll={(e) => {
              const el = e.currentTarget;
              const i = Math.round(el.scrollTop / Math.max(1, el.clientHeight));
              if (i !== idx && i >= 0 && i < filtered.length) setIdx(i);
            }}
          >
            {filtered.map((it, i) => (
              <div key={it.key} className={`vds-slide ${i === idx ? 'on' : ''}`}>
                <div className="vds-bg" style={it.cover ? { backgroundImage: `url(${it.cover})` } : undefined} />
                {i === idx ? (
                  variant ? (
                    <video
                      ref={videoRef}
                      className="vds-video"
                      src={variant.url}
                      poster={it.cover}
                      autoPlay
                      loop
                      muted={muted}
                      playsInline
                      controls={false}
                      onClick={() => {
                        const v = videoRef.current;
                        if (!v) return;
                        if (v.paused) void v.play();
                        else v.pause();
                      }}
                      onPlay={() => markPlayed(it, videoRef.current?.currentSrc ?? '', recorded, () => setHistoryKey((k) => k + 1))}
                      onError={() => setPlayErr('当前短片无法解码；点「下一条」继续，或用外部播放器。')}
                    />
                  ) : (
                    <div className="vds-loading">
                      {resolving ? '正在取播放地址…' : playErr || '没有可用播放地址'}
                    </div>
                  )
                ) : (
                  <div className="vds-poster">
                    {it.cover ? <img src={it.cover} alt="" loading="lazy" decoding="async" /> : <span>🎞</span>}
                  </div>
                )}

                <div className="vds-overlay">
                  <div className="vds-title">{it.title}</div>
                  <div className="vds-sub">
                    {it.subtitle} · {fmtDur(it.duration)}
                  </div>
                  {i === idx && playErr && (
                    <div style={{ fontSize: 11, color: '#fca5a5', marginTop: 2 }}>{playErr}</div>
                  )}
                  {i === idx && (
                    <div className="vds-actions">
                      <button
                        type="button"
                        className="vds-act"
                        onClick={() => {
                          const v = videoRef.current;
                          if (!v) return;
                          v.muted = !v.muted;
                          setMuted(v.muted);
                          if (v.paused) void v.play();
                        }}
                      >
                        {muted ? '🔇 开声' : '🔊 静音'}
                      </button>
                      <button type="button" className="vds-act" title="播放倍速" onClick={cycleRate}>
                        {RATES[rateIdx]}× 倍速
                      </button>
                      <button type="button" className="vds-act" onClick={() => go(1)}>
                        下一条 ↓
                      </button>
                      {variant?.url && players.length > 0 && (
                        <button
                          type="button"
                          className="vds-act"
                          title={`本机检测到：${players.map((p) => p.name).join(' / ')}`}
                          onClick={() =>
                            openInExternalPlayer(variant.url, players[0].key)
                              .then((n) => toast.info(`已用 ${n} 打开`))
                              .catch((e) => toast.warn(String(e)))
                          }
                        >
                          ↗ 外部播放
                        </button>
                      )}
                    </div>
                  )}
                </div>
                <div className="vds-index">
                  {i + 1} / {filtered.length}
                </div>
              </div>
            ))}
          </div>

          <div className="vds-side">
            <Note>
              竖屏流只为排版；内容多为横屏，按原比例居中显示，不裁切。内容来自本机短片与酷狗 MV，
              不解析抖音/快手。
            </Note>
            <PlayHistoryList kind="short" limit={10} refreshKey={historyKey} compact onReplay={replay} />
          </div>
        </div>
      )}
      {items !== null && filtered.length > 0 && (
        <div className="vds-hint">
          滚轮/按钮切换 · 当前只解码一条 · 来源如实标注（本机 / 酷狗 MV / 开放电影）
        </div>
      )}
    </div>
  );
}
