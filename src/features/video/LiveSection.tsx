// ★ v4.150.0：直播板块（官方公开 HLS：Red Bull TV，真实分辨率档位）
//
// 视觉：播出控制台式 —— 顶部 ON AIR 状态条、频道卡带脉搏红点、单色等宽数字；
// 与长视频的影院式、短视频的竖屏流区分。
//
// 技术：
//   · Chromium/WebView2 不原生解 HLS → 动态 import('hls.js')（惰性，只有进直播才加载）。
//   · 档位来自官方 master.m3u8 的 RESOLUTION，切档走 hls.currentLevel（不重新拉流）。
//   · 失败：HLS fatal → 如实报错 + 可用性探测 + 外部播放器兜底；不伪装「正在直播」。
//   · 记录播放（kind='live'），带频道 id 与当前档位。

import { useCallback, useEffect, useRef, useState } from 'react';
import type Hls from 'hls.js';
import { Btn, Empty, LoadFailed, Note, Skeleton, Tag } from '../../design/ui';
import { useLatestAsync } from '../../design/useLatestAsync';
import { toast } from '../../design/toast';
import {
  describeMediaError,
  listExternalPlayers,
  listLiveChannels,
  openInExternalPlayer,
  probeMediaUrl,
  recordMediaPlay,
  type LiveChannel,
  type MediaPlay,
  type PlayerInfo,
} from '../media/mediaApi';
import { PlayHistoryList } from '../media/PlayHistoryList';
import { CategoryBar } from '../media/CategoryBar';
import { categoriesFor, type Category } from '../media/categoryRegistry';

/** 直播分类 → 频道 id 前缀（按内容主题归类；纯函数便于契约守卫）。 */
const LIVE_CAT_CHANNELS: Record<string, string[]> = {
  'live-sports':  ['redbull-tv'],
  'live-news':    ['nhk-world-japan'],
  'live-science': ['nasa-tv-1', 'nasa-tv-2'], // 已停播，条目保留并如实标 error
  'live-music':   [],
  'live-anchor':  [],
};
export function channelsForLiveCategory(catId: string, channels: LiveChannel[]): LiveChannel[] {
  const ids = LIVE_CAT_CHANNELS[catId];
  if (!ids) return [];
  return channels.filter((ch) => ids.some((id) => ch.id.startsWith(id)));
}

/**
 * 🔴 等 <video> 真正挂载后再返回。
 * 为什么需要：`load()` 里 `setChannels(null)` 会让组件先渲染 Skeleton，`<video>` 被卸载；
 * 紧接着的 `setChannels(rows)` 与 `play(first)` 处在同一 tick，React 还没提交，ref 仍是 null。
 * 之前直接取 `videoRef.current` ⇒ hls.js 永远 attach 不上，
 * 界面表现为「档位列出来了、LIVE 标签也亮着，但画面一直不动」，且没有任何报错。
 */
async function waitVideoRef(
  get: () => HTMLVideoElement | null,
  tries = 60,
): Promise<HTMLVideoElement | null> {
  for (let i = 0; i < tries; i += 1) {
    const v = get();
    if (v) return v;
    await new Promise((r) => setTimeout(r, 25));
  }
  return null;
}

export function LiveSection() {
  const videoRef = useRef<HTMLVideoElement>(null);
  const hlsRef = useRef<Hls | null>(null);
  const started = useRef(false);
  const autoPicked = useRef(false);
  const run = useLatestAsync();

  const [channels, setChannels] = useState<LiveChannel[] | null>(null);
  // ★ v4.155：直播分类（按内容主题），从注册表派生；频道按 id 归类。
  const [liveCat, setLiveCat] = useState('live-sports');
  const [catNote, setCatNote] = useState('');
  const [err, setErr] = useState('');
  const [active, setActive] = useState<LiveChannel | null>(null);
  const [levels, setLevels] = useState<{ index: number; label: string; height: number }[]>([]);
  const [level, setLevel] = useState(-1);
  const [playErr, setPlayErr] = useState<{ err: string; hint: string } | null>(null);
  // ★ v4.153：ON AIR 只能用「实际在播」来点亮。仅凭列表里的 status=ok 亮灯，
  // 运行期 HLS fatal 黑屏时仍在闪红灯 —— 那就是假 ON AIR。
  const [playing, setPlaying] = useState(false);
  const [autoBlocked, setAutoBlocked] = useState(false);
  const [probing, setProbing] = useState(false);
  const [players, setPlayers] = useState<PlayerInfo[]>([]);
  // 读取失败时给可见提示：不能让「探测失败」看起来像「本机一个播放器都没装」。
  const [playersErr, setPlayersErr] = useState('');
  const [historyKey, setHistoryKey] = useState(0);

  const load = useCallback(async () => {
    setErr('');
    setChannels(null);
    let msg = '';
    // v4.157：缓存命中先秒显列表，后台再校正；自动起播只做一次，避免缓存回填重播。
    const res = await run(
      () => listLiveChannels().catch((e) => { msg = String(e); throw e; }),
      (rows) => {
        setChannels(rows);
        if (autoPicked.current) return;
        autoPicked.current = true;
        const first = rows.find((r) => r.status === 'ok');
        if (first) void play(first);
        else if (rows[0]) setActive(rows[0]);
      },
      'live:channels',
    );
    if (res === 'error') setErr(msg || '直播频道读取失败');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [run]);

  const loadPlayers = useCallback(async () => {
    setPlayersErr('');
    try {
      const rows = await listExternalPlayers();
      setPlayers(rows);
    } catch (e) {
      setPlayers([]);
      setPlayersErr(String(e));
    }
  }, []);

  useEffect(() => {
    void load();
    void loadPlayers();
    return () => {
      hlsRef.current?.destroy();
      hlsRef.current = null;
    };
  }, [load, loadPlayers]);

  const destroyHls = useCallback(() => {
    hlsRef.current?.destroy();
    hlsRef.current = null;
    setLevels([]);
  }, []);

  const play = useCallback(
    async (ch: LiveChannel) => {
      setActive(ch);
      setPlayErr(null);
      setPlaying(false);
      setAutoBlocked(false);
      setLevels([]);
      setLevel(-1);
      started.current = false;
      destroyHls();
      const v = await waitVideoRef(() => videoRef.current);
      if (v) {
        v.pause();
        v.removeAttribute('src');
        v.load();
      }
      if (ch.status !== 'ok' || ch.variants.length === 0) {
        setPlayErr({ err: ch.error || '该频道当前不可用', hint: '官方直播可能停播；可换频道或稍后重试。' });
        return;
      }
      if (!v) {
        setPlayErr({
          err: '播放器元素没有就绪（界面可能正在重绘）',
          hint: '点「重试」或切到别的板块再回来即可；这不是直播流的问题。',
        });
        return;
      }
      // 🔴 必须用 master：variants 是 master 里的子播放列表（单一码率），
      // 直接播 variants[0] 的话 hls.js 只解析出一个档位，ABR 与切档全部失效。
      const source = ch.master || ch.variants[0].url;
      try {
        const mod = await import('hls.js');
        const HlsCls = mod.default;
        if (HlsCls.isSupported() && v) {
          const hls = new HlsCls({ enableWorker: true, lowLatencyMode: false });
          hlsRef.current = hls;
          hls.loadSource(source);
          hls.attachMedia(v);
          hls.on(HlsCls.Events.MANIFEST_PARSED, (_e, data) => {
            const ls = data.levels.map((l, i) => ({
              index: i,
              label: l.height ? `${l.height}p` : l.bitrate ? `${Math.round(l.bitrate / 1000)}k` : `档 ${i + 1}`,
              height: l.height || 0,
            }));
            setLevels(ls);
            if (!started.current) {
              started.current = true;
              recordMediaPlay({
                kind: 'live',
                item_id: ch.id,
                title: ch.name,
                subtitle: ch.subtitle,
                source: ch.name,
                url: source,
              })
                .then(() => setHistoryKey((k) => k + 1))
                .catch((e) => toast.warn(`播放记录没写进库：${String(e)}`));
            }
            // 自动播放被 WebView2 拦下时给可见提示，不再静默吞掉。
            v.play().catch(() => setAutoBlocked(true));
          });
          hls.on(HlsCls.Events.LEVEL_SWITCHED, (_e, data) => setLevel(data.level));
          hls.on(HlsCls.Events.ERROR, (_e, data) => {
            if (!data.fatal) return;
            setPlaying(false);
            setPlayErr(describeMediaError(0, true, `${data.details ?? 'unknown'}${data.response ? ` / HTTP ${data.response.code ?? '?'}` : ''}`));
          });
          return;
        }
        if (v && v.canPlayType('application/vnd.apple.mpegurl')) {
          v.src = source;
          v.play().catch(() => setAutoBlocked(true));
          return;
        }
        setPlayErr({
          err: '本机 WebView2 既不支持 HLS 原生播放，hls.js 也不可用',
          hint: '可用外部播放器（PotPlayer/VLC）打开官方流地址。',
        });
      } catch (e) {
        setPlayErr({
          err: `直播组件加载失败：${String(e)}`,
          hint: 'hls.js 是随包分发的本地依赖，加载失败通常是构建缺失；可先用外部播放器。',
        });
      }
    },
    [destroyHls],
  );

  const switchLevel = useCallback((i: number) => {
    setLevel(i);
    if (hlsRef.current) hlsRef.current.currentLevel = i;
  }, []);

  // v4.153：历史回放 = 重新按 id 找当前频道并起播。找不到就如实说，不静默无反应。
  const replay = useCallback(
    (row: MediaPlay) => {
      const ch = channels?.find((c) => c.id === row.item_id || (!!row.url && c.master === row.url));
      if (!ch) {
        toast.warn(`频道「${row.title}」不在当前列表中，可能已调整；请点 ↻ 重新探测。`);
        return;
      }
      void play(ch);
    },
    [channels, play],
  );

  /** ★ v4.155：切换直播分类 → 过滤频道；若当前频道不在该分类则切到该分类首个可播频道。 */
  const applyLiveCategory = useCallback(
    (c: Category) => {
      setLiveCat(c.id);
      setCatNote(c.availability === 'ok' ? '' : c.note || '暂无可播频道');
      if (!channels) return;
      const list = channelsForLiveCategory(c.id, channels);
      const firstOk = list.find((ch) => ch.status === 'ok');
      if (firstOk && active?.id !== firstOk.id) void play(firstOk);
      else if (!firstOk && list.length) setActive(list[0]);
    },
    [channels, active, play],
  );

  const probe = useCallback(async () => {
    const url = active?.master || active?.variants[0]?.url;
    if (!url) return;
    setProbing(true);
    try {
      const r = await probeMediaUrl(url);
      toast.info(`${r.ok ? '可达' : '不可达'}：${r.note}`);
    } catch (e) {
      toast.warn(String(e));
    } finally {
      setProbing(false);
    }
  }, [active]);

  if (err) return <LoadFailed what="直播频道" err={err} onRetry={() => void load()} />;
  if (channels === null) return <Skeleton rows={5} />;

  const visibleChannels = channelsForLiveCategory(liveCat, channels);

  return (
    <div className="vdl-root">
      <CategoryBar scope="live" active={liveCat} onSelect={applyLiveCategory} />
      {catNote && (
        <div className={`catbar-note ${categoriesFor('live').find((c) => c.id === liveCat)?.availability ?? 'empty'}`}>
          {catNote}
        </div>
      )}
      <div className="vdl-statusbar">
        <span className="vdl-onair" style={playing && !playErr ? undefined : { opacity: 0.42 }}>
          <span className="vdl-pulse" style={playing && !playErr ? undefined : { animation: 'none' }} />
          {playing && !playErr ? 'ON AIR' : '待机'}
        </span>
        <span className="vdl-status-desc">
          官方 CDN HLS · 只在线播放 · 档位为官方 master playlist 真实分辨率
        </span>
        <div style={{ flex: 1 }} />
        <Btn onClick={() => void load()}>↻ 重新探测频道</Btn>
      </div>

      <div className="vdl-body">
        <div className="vdl-main">
          <div className="vdl-screen">
            <video
              ref={videoRef}
              controls
              playsInline
              muted
              style={{ width: '100%', height: '100%', display: 'block', background: '#000' }}
              onPlay={() => {
                setPlaying(true);
                setAutoBlocked(false);
              }}
              onPause={() => setPlaying(false)}
              onError={() => {
                if (hlsRef.current) return; // HLS 错误由 hls.js 事件上报
                setPlaying(false);
                setPlayErr(describeMediaError(videoRef.current?.error?.code ?? 0, false));
              }}
            />
            <div className="vdl-overlay">
              <span className="vdl-live-dot" style={playing && !playErr ? undefined : { opacity: 0.35 }} />
              <span>{active?.name ?? '未选择频道'}</span>
              {playing && !playErr && active?.status === 'ok' && <span className="vdl-chip">LIVE</span>}
            </div>
          </div>

          {playErr && (
            <LoadFailed
              what="直播播放"
              err={`${playErr.err} —— ${playErr.hint}`}
              onRetry={() => active && void play(active)}
            />
          )}
          {autoBlocked && !playErr && (
            <Note>
              浏览器拦下了自动播放（静音策略）。点一下画面即可开声播放；这不是直播源的问题。
            </Note>
          )}

          <div className="vdl-controls">
            <div className="vdl-meta">
              <div className="vdl-name">{active?.name ?? '—'}</div>
              <div className="vdl-sub">{active?.subtitle ?? ''}</div>
            </div>
            <div style={{ flex: 1 }} />
            {levels.length > 0 && (
              <>
                <span className="vdl-label">画质</span>
                <select
                  className="vdl-select"
                  value={level}
                  onChange={(e) => switchLevel(Number(e.target.value))}
                >
                  <option value={-1}>自动</option>
                  {levels.map((l) => (
                    <option key={l.index} value={l.index}>
                      {l.label}
                    </option>
                  ))}
                </select>
              </>
            )}
            <Btn onClick={() => void probe()} disabled={probing}>
              {probing ? '探测中…' : '检查可用性'}
            </Btn>
            {players.length > 0 && (active?.master || active?.variants[0]?.url) && (
              <Btn
                onClick={() =>
                  openInExternalPlayer(active.master || active.variants[0].url, players[0].key)
                    .then((n) => toast.info(`已用 ${n} 打开`))
                    .catch((e) => toast.warn(String(e)))
                }
              >
                用 {players[0].name} 打开
              </Btn>
            )}
          </div>

          <div className="vdl-desc">{active?.description}</div>
          {active?.variants.length ? (
            <div className="vdl-variants">
              {active.variants.map((v) => (
                <Tag key={v.url}>
                  {v.label}
                  {v.width && v.height ? ` ${v.width}×${v.height}` : ''}
                  {v.bitrate ? ` · ${Math.round(v.bitrate / 1000)}kbps` : ''}
                </Tag>
              ))}
            </div>
          ) : null}

          {playersErr && (
            <Note>
              外部播放器列表读取失败：{playersErr}。当前只能用页内播放器，不代表本机没装播放器。
              <Btn onClick={() => void loadPlayers()}>重试探测</Btn>
            </Note>
          )}

          <Note>
            聚合直播站与电视台官网转播源一律不接：授权不明、易失效，且可能涉及转播权。
            当前接 Red Bull TV 与 NHK World-Japan 两条经 master / 子列表 / 分片三级实测可播的官方公开 HLS；
            NASA TV 两条保留条目并如实标「已停止分发」，不做假 ON AIR。未集成清单见「全部播放记录」页脚。
          </Note>

          <PlayHistoryList kind="live" limit={8} refreshKey={historyKey} compact onReplay={replay} />
        </div>

        <div className="vdl-channels">
          <div className="vdl-ch-title">频道</div>
          {visibleChannels.length === 0 && (
            <Empty
              icon="📡"
              title="该分类暂无可播频道"
              desc={categoriesFor('live').find((c) => c.id === liveCat)?.note || '暂无合规可播的直播源；不放假频道。'}
            />
          )}
          {visibleChannels.map((ch) => (
            <button
              key={ch.id}
              type="button"
              className={`vdl-ch ${active?.id === ch.id ? 'on' : ''} ${ch.status !== 'ok' ? 'bad' : ''}`}
              onClick={() => void play(ch)}
            >
              <span className="vdl-ch-icon">{ch.status === 'ok' ? '📡' : '⚠'}</span>
              <span className="vdl-ch-info">
                <span className="vdl-ch-name">
                  {ch.name}
                  {ch.status === 'ok' ? <span className="vdl-live-dot" /> : null}
                </span>
                <span className="vdl-ch-sub">{ch.subtitle}</span>
                <span className="vdl-ch-sub">
                  {ch.status === 'ok' ? `${ch.variants.length} 个官方档位` : ch.error}
                </span>
              </span>
            </button>
          ))}
          <div className="vdl-ch-note">
            只收录官方公共领域直播。其他直播源未接入的原因：授权/转播权不明、或本机不可达。
          </div>
        </div>
      </div>
    </div>
  );
}
