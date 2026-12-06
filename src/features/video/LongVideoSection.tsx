// ★ v4.150.0：长视频板块（NASA 官方影像库 + 酷狗 MV 两个真实可用源）
// ★ v4.153.0：新增本机片库（导入/续播/收藏/筛选）+ 连播队列 + watch-later 起点；
//   NASA 预设扩到真实返回结果的官方关键词。搜索框对本机片库即时过滤，不联网。
// ★ v4.154.0：新增「开放电影」源（W3C 官方镜像的 Blender CC BY 3.0 开放电影），
//   静态条目只给官方原址，在线播放；时长/像素来自 mp4 原子实测，不编造。
//
// 视觉：影院式左大屏 + 右侧竖排片单，深蓝黑底 + 青色强调；与直播的「播出控制台」
// 和短视频的「竖屏流」刻意区分。
//
// 分类/筛选：NASA 走官方关键词预设，酷狗走接口真实返回的 tags（不编分类）。
// 本机片库走 SQLite 真实行（duration/position/favorite），不摆假卡片。

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { toast } from '../../design/toast';
import { Btn, Empty, LoadFailed, Note, SkeletonGrid, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import {
  fmtDur,
  listMediaPlays,
  resolveNasaVideo,
  searchNasaVideos,
  listFeaturedVideos,
  type MediaItem,
  type MediaPlay,
  type MediaVariant,
} from '../media/mediaApi';
import { VideoStage } from '../media/VideoStage';
import { HlsVodStage } from '../media/HlsVodStage';
import { PlayHistoryList } from '../media/PlayHistoryList';
import { OPEN_FILMS, type OpenFilm } from '../media/openFilms';
import { CategoryBar } from '../media/CategoryBar';
import { categoriesFor, type Category } from '../media/categoryRegistry';
import type { VideoItem } from './MvPanel';

/** 本机片库行（与 MvPanel 共用同一后端 VideoRow 形状）。 */
type LocalVideo = VideoItem;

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
  variants?: { label: string; url: string; container: string; bitrate: number; size_bytes: number; note: string }[];
}

// 2026-11-24 逐个调用 images-api.nasa.gov/search?media_type=video&page_size=1 验证过：
// 下列关键词全部返回 ≥1 条官方视频；「精选」用官方 featured 列表，不编造。
const NASA_CATS: { label: string; q: string }[] = [
  { label: '精选', q: '' },
  { label: '地球', q: 'earth' },
  { label: '月球', q: 'moon' },
  { label: '火星', q: 'mars' },
  { label: '发射', q: 'launch' },
  { label: '星云', q: 'nebula' },
  { label: '空间站', q: 'space station' },
  { label: '星系', q: 'galaxy' },
  { label: '宇航员', q: 'astronaut' },
  { label: '火箭', q: 'rocket' },
  { label: '卫星', q: 'satellite' },
  { label: '太阳', q: 'solar' },
  { label: '望远镜', q: 'telescope' },
  { label: '宇宙', q: 'universe' },
  { label: '深空', q: 'deep space' },
  { label: '哈勃', q: 'Hubble' },
  { label: '太空行走', q: 'space walk' },
];

const IMPORT_EXTS = ['mp4', 'mkv', 'webm', 'mov', 'm4v', 'avi', 'flv', 'wmv', 'ts', '3gp'];

type Src = 'nasa' | 'kugou' | 'local' | 'open';

/** v4.157：列表过滤与分类自动选片必须用同一口径，否则会出现「列表是 A、舞台是 B」。 */
function openMatches(f: OpenFilm, keyword: string): boolean {
  const kw = keyword.trim().toLowerCase();
  if (!kw) return true;
  return (
    f.title.toLowerCase().includes(kw) ||
    f.subtitle.toLowerCase().includes(kw) ||
    f.license.toLowerCase().includes(kw)
  );
}

export function LongVideoSection() {
  const [src, setSrc] = useState<Src>('nasa');
  // ★ v4.155：顶层内容分类（电影/动漫/纪录片/…），从注册表派生，点击时映射到来源。
  // v4.157：首屏实际加载 NASA 精选，分类高亮必须对齐；旧值 movie 会让界面说谎。
  const [vodCat, setVodCat] = useState('documentary');
  const [catNote, setCatNote] = useState('');
  const [nasa, setNasa] = useState<MediaItem[] | null>(null);
  const [mv, setMv] = useState<MvItem[] | null>(null);
  const [state, setState] = useState<'idle' | 'loading' | 'ok' | 'error'>('idle');
  const [err, setErr] = useState('');
  const [q, setQ] = useState('');
  const [cat, setCat] = useState('精选');
  const [active, setActive] = useState<MediaItem | null>(null);
  const [activeMv, setActiveMv] = useState<MvItem | null>(null);
  const [variants, setVariants] = useState<MediaVariant[]>([]);
  const [resolving, setResolving] = useState(false);
  // v4.153：取址失败必须落状态。旧写法只弹 toast，随后左侧卡片仍高亮、
  // 舞台却说「从右侧片单选一条」——界面自相矛盾且没有重试入口。
  const [pickErr, setPickErr] = useState<{ key: string; msg: string } | null>(null);
  const [historyKey, setHistoryKey] = useState(0);
  const [tagFilter, setTagFilter] = useState('全部');

  // v4.153 P2：本机片库 + 连播 + watch-later。全部状态来自真实行/真实记录。
  const [locals, setLocals] = useState<LocalVideo[] | null>(null);
  const [activeLocal, setActiveLocal] = useState<LocalVideo | null>(null);
  const [activeOpen, setActiveOpen] = useState<OpenFilm | null>(null);
  const [favoriteOnly, setFavoriteOnly] = useState(false);
  const [autoNext, setAutoNext] = useState(false);
  const [startAtSec, setStartAtSec] = useState<number | undefined>(undefined);
  const [localActionErr, setLocalActionErr] = useState('');
  const [importing, setImporting] = useState(false);
  const [queueNote, setQueueNote] = useState('');
  const [resumeErr, setResumeErr] = useState('');
  // v4.157：切源/分类后必须作废在途列表请求，否则 NASA 精选晚返回会覆盖用户刚点的样片。
  const loadSeq = useRef(0);

  const loadMv = useCallback(async () => {
    const mine = ++loadSeq.current;
    setState('loading');
    setErr('');
    try {
      const rows = await invoke<MvItem[]>('list_hot_mv', { limit: 30 });
      if (mine !== loadSeq.current) return;
      setMv(rows);
      setState('ok');
    } catch (e) {
      if (mine !== loadSeq.current) return;
      setErr(String(e));
      setState('error');
      setMv(null);
    }
  }, []);

  const loadLocals = useCallback(async () => {
    const mine = ++loadSeq.current;
    setState('loading');
    setErr('');
    setLocalActionErr('');
    try {
      const rows = await invoke<LocalVideo[]>('list_videos');
      if (mine !== loadSeq.current) return;
      setLocals(rows);
      setState('ok');
    } catch (e) {
      if (mine !== loadSeq.current) return;
      setLocals(null);
      setErr(String(e));
      setState('error');
    }
  }, []);

  /** watch-later：只读真实播放流水；失败不阻塞播放，但必须可见。 */
  const resumeFor = useCallback(async (kind: 'video' | 'mv', itemId: string) => {
    try {
      const rows = await listMediaPlays(kind, 200);
      const row = rows.find((r) => r.item_id === itemId);
      setResumeErr('');
      if (!row || row.position_secs <= 0) return 0;
      // 看到片尾 5 秒内视为已看完，下次从头播；不做「卡在末尾无法重播」。
      if (row.duration_secs > 0 && row.position_secs >= row.duration_secs - 5) return 0;
      return Math.round(row.position_secs);
    } catch (e) {
      setResumeErr(`续播记录读取失败，本次从 0 开始：${String(e)}`);
      return 0;
    }
  }, []);

  useEffect(() => {
    void loadNasa('');
    // 只在首次挂载拉一次 NASA 精选；切源不重复联网
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const pickNasa = useCallback(
    async (it: MediaItem) => {
      setActive(it);
      setActiveMv(null);
      setActiveLocal(null);
      setActiveOpen(null);
      setVariants([]);
      setPickErr(null);
      setQueueNote('');
      setStartAtSec(0);
      setResolving(true);
      try {
        const at = await resumeFor('video', `nasa:${it.id}`);
        setStartAtSec(at);
        const r = await resolveNasaVideo(it.id);
        setVariants(r.variants);
        setHistoryKey((k) => k + 1);
      } catch (e) {
        setPickErr({ key: it.id, msg: `取播放地址失败：${String(e)}` });
      } finally {
        setResolving(false);
      }
    },
    [resumeFor],
  );

  const pickMv = useCallback(
    async (it: MvItem) => {
    setActiveMv(it);
    setActive(null);
    setActiveLocal(null);
    setActiveOpen(null);
    setVariants([]);
      setPickErr(null);
      setQueueNote('');
      setStartAtSec(0);
      setResolving(true);
      try {
        const at = await resumeFor('mv', `kugou:${it.id}`);
        setStartAtSec(at);
        const r = await invoke<MvPlayUrl>('resolve_online_mv_url', { hash: it.id });
      const vs: MediaVariant[] =
        r.variants && r.variants.length
          ? r.variants.map((v) => ({ ...v, width: 0, height: 0 }))
          : [
              {
                label: r.quality === 'hd' ? '高清 hd' : '标清 sd',
                url: r.url,
                container: r.container,
                width: 0,
                height: 0,
                bitrate: r.bitrate,
                note: '',
              },
            ];
      setVariants(vs);
      setHistoryKey((k) => k + 1);
    } catch (e) {
      setPickErr({ key: it.id, msg: `取播放地址失败：${String(e)}` });
    } finally {
      setResolving(false);
    }
    },
    [resumeFor],
  );

  const pickLocal = useCallback(async (it: LocalVideo) => {
    setActiveLocal(it);
    setActive(null);
    setActiveMv(null);
    setActiveOpen(null);
    setVariants([]);
    setPickErr(null);
    setQueueNote('');
    setResumeErr('');
    setStartAtSec(0);
    setResolving(true);
    try {
      const abs = await invoke<string>('get_video_path', { id: it.id });
      const container = abs.split('.').pop()?.toLowerCase() ?? 'local';
      setVariants([
        {
          label: '本机原文件',
          url: convertFileSrc(abs),
          container,
          width: 0,
          height: 0,
          bitrate: 0,
          note: '本机文件，不联网；续播位置写回 SQLite',
        },
      ]);
      const at =
        it.position_secs > 0 && (!it.duration_secs || it.position_secs < it.duration_secs - 5)
          ? Math.round(it.position_secs)
          : 0;
      setStartAtSec(at);
      setHistoryKey((k) => k + 1);
    } catch (e) {
      setPickErr({ key: it.id, msg: `本机文件不可读（可能已被外部删除）：${String(e)}` });
    } finally {
      setResolving(false);
    }
  }, []);

  /** v4.154：开放电影为静态真实条目，不需要联网取址；直接把官方直链交给播放器。 */
  const pickOpen = useCallback(
    async (it: OpenFilm) => {
      setActiveOpen(it);
      setActive(null);
      setActiveMv(null);
      setActiveLocal(null);
      setPickErr(null);
      setQueueNote('');
      setResumeErr('');
      setStartAtSec(0);
      setVariants(it.variants);
      try {
        const at = await resumeFor('video', `open:${it.id}`);
        setStartAtSec(at);
        setHistoryKey((k) => k + 1);
      } catch {
        // resumeFor 内部已把失败写进 resumeErr，不阻断播放。
      }
    },
    [resumeFor],
  );

  const loadNasa = useCallback(async (keyword: string) => {
    const mine = ++loadSeq.current;
    setState('loading');
    setErr('');
    try {
      const rows = keyword.trim()
        ? await searchNasaVideos(keyword.trim(), 24)
        : await listFeaturedVideos(24);
      if (mine !== loadSeq.current) return;
      setNasa(rows);
      setState('ok');
      if (rows[0]) void pickNasa(rows[0]);
    } catch (e) {
      if (mine !== loadSeq.current) return;
      setErr(String(e));
      setState('error');
      setNasa(null);
    }
  }, []);

  const doSearch = useCallback(async () => {
    if (src === 'local' || src === 'open') {
      // 本机片库与开放电影都是即时本地过滤，没有联网检索；搜索框已在下方 filtered* 生效。
      return;
    }
    if (src === 'nasa') {
      setCat('搜索');
      await loadNasa(q);
    } else {
      const kw = q.trim();
      if (!kw) {
        await loadMv();
        return;
      }
      setState('loading');
      setErr('');
      try {
        const rows = await invoke<MvItem[]>('search_online_mv', { keyword: kw, limit: 30 });
        setMv(rows);
        setState('ok');
      } catch (e) {
        setErr(String(e));
        setState('error');
      }
    }
  }, [src, q, loadNasa, loadMv]);

  const filteredOpen = useMemo(() => OPEN_FILMS.filter((f) => openMatches(f, q)), [q]);

  const switchSrc = useCallback(
    (s: Src) => {
      loadSeq.current += 1; // 作废在途列表请求，防止旧结果覆盖当前选择
      setSrc(s);
      setErr('');
      setPickErr(null);
      setTagFilter('全部');
      setQueueNote('');
      // v4.157：搜索词是共享的；切到静态/本地片源时必须清空，
      // 否则从 NASA 搜「moon」再点开放电影会出现「一边播放、一边说没匹配」。
      if (s !== 'nasa') setQ('');
      if (s === 'kugou' && mv === null) void loadMv();
      if (s === 'local' && locals === null) void loadLocals();
      if (s === 'open') {
        setState('ok');
        if (!activeOpen) void pickOpen(OPEN_FILMS[0]);
      }
    },
    [mv, locals, activeOpen, loadMv, loadLocals, pickOpen],
  );

  /**
   * ★ v4.155：分类 → 来源映射。点击顶层分类时把它映射到最合适的播放源。
   * none/empty 分类只显示诚实说明，绝不加载假卡片或假播放键。
   * 映射来自注册表的 source.loader，新增源登记后按其 loader 自动归类。
   */
  const applyVodCategory = useCallback(
    (c: Category) => {
      setVodCat(c.id);
      setCatNote(c.availability === 'ok' ? '' : c.note || '暂无可播内容');
      if (c.availability === 'none') {
        // 无合规源：不切到任何会「假装加载」的来源，停在原处并显示说明。
        return;
      }
      const map: Record<string, { src: Src; keyword?: string }> = {
        movie:        { src: 'open' },
        western:      { src: 'open' },
        scifi:        { src: 'open', keyword: 'Tears of Steel' },
        sample:       { src: 'open', keyword: 'MDN' },
        documentary:  { src: 'nasa', keyword: '' },
        science:      { src: 'nasa', keyword: 'science' },
        space:        { src: 'nasa', keyword: 'space' },
        mv:           { src: 'kugou' },
        local:        { src: 'local' },
        anime:        { src: 'local' },
        dance:        { src: 'local' },
        fitness:      { src: 'local' },
        artphoto:     { src: 'open' }, // CC0 艺术写真走独立画廊页；此处仅提示
      };
      const target = map[c.id];
      if (!target) return;
      if (c.id === 'artphoto') {
        setCatNote('艺术写真（CC0 馆藏）请到「图片画廊」页签浏览；这里不放缩略图，尊重授权与展示口径。');
        return;
      }
      switchSrc(target.src);
      if (target.src === 'nasa') {
        const kw = target.keyword ?? '';
        setQ(kw);
        setCat(kw ? '分类' : '精选');
        void loadNasa(kw);
      } else if (target.src === 'open') {
        // 开放电影是静态片单：关键词直接在本地过滤，不联网、不伪装加载。
        const kw = target.keyword ?? '';
        setQ(kw);
        // v4.157：分类点击后舞台必须落在同一批内容的第一条，不能沿用上一条。
        const first = OPEN_FILMS.find((f) => openMatches(f, kw));
        if (first) void pickOpen(first);
      }
    },
    [switchSrc, loadNasa, pickOpen],
  );

  const doImport = useCallback(async () => {
    let picked: string | string[] | null;
    try {
      picked = await open({ multiple: true, filters: [{ name: '视频', extensions: IMPORT_EXTS }] });
    } catch (e) {
      setLocalActionErr(`打开文件选择框失败：${String(e)}`);
      return;
    }
    if (picked == null) return; // 用户取消不是错误
    const paths = Array.isArray(picked) ? picked : [picked];
    if (paths.length === 0) return;
    setImporting(true);
    setLocalActionErr('');
    const fails: string[] = [];
    let ok = 0;
    for (const p of paths) {
      try {
        await invoke('import_video_path', { path: p });
        ok++;
      } catch (e) {
        fails.push(`${p}：${String(e)}`);
      }
    }
    setImporting(false);
    await loadLocals();
    if (ok > 0) toast.ok(`已导入 ${ok} 个视频${fails.length ? `，${fails.length} 个失败` : ''}`);
    if (ok === 0) setLocalActionErr(`没有导入任何视频${fails.length ? `：${fails.join('；')}` : ''}`);
    else if (fails.length) setLocalActionErr(fails.join('；'));
  }, [loadLocals]);

  const toggleFavorite = useCallback(
    async (it: LocalVideo) => {
      try {
        await invoke('update_video', { req: { id: it.id, favorite: !it.favorite } });
        setLocals((rows) => rows?.map((r) => (r.id === it.id ? { ...r, favorite: !it.favorite } : r)) ?? null);
        setActiveLocal((cur) => (cur?.id === it.id ? { ...cur, favorite: !it.favorite } : cur));
        setLocalActionErr('');
      } catch (e) {
        setLocalActionErr(`收藏状态未保存：${String(e)}`);
      }
    },
    [],
  );

  const mvTags = useMemo(() => {
    const s = new Set<string>();
    (mv ?? []).forEach((m) => (m.tags ?? []).forEach((t) => s.add(t)));
    return ['全部', ...Array.from(s).slice(0, 8)];
  }, [mv]);

  const filteredMv = useMemo(() => {
    if (!mv) return [];
    if (tagFilter === '全部') return mv;
    return mv.filter((m) => (m.tags ?? []).includes(tagFilter));
  }, [mv, tagFilter]);

  const filteredLocals = useMemo(() => {
    if (!locals) return [];
    const kw = q.trim().toLowerCase();
    return locals.filter(
      (r) => (!favoriteOnly || r.favorite) && (!kw || r.title.toLowerCase().includes(kw)),
    );
  }, [locals, favoriteOnly, q]);

  // v4.153：连播队列。只在列表里顺序前进；播完最后一条就停，不偷偷循环整库。
  // v4.154：force=true 用于用户手点「下一条」，不受连播开关限制。
  const playNext = useCallback((force = false) => {
    if (!autoNext && !force) return;
    if (src === 'open') {
      const i = filteredOpen.findIndex((x) => x.id === activeOpen?.id);
      const next = filteredOpen[i + 1];
      if (next) void pickOpen(next);
      else setQueueNote('已是开放电影片单最后一条，停止。');
      return;
    }
    if (src === 'nasa') {
      const i = (nasa ?? []).findIndex((x) => x.id === active?.id);
      const next = (nasa ?? [])[i + 1];
      if (next) void pickNasa(next);
      else setQueueNote('已是当前片单最后一条，连播停止。');
      return;
    }
    if (src === 'kugou') {
      const i = filteredMv.findIndex((x) => x.id === activeMv?.id);
      const next = filteredMv[i + 1];
      if (next) void pickMv(next);
      else setQueueNote('已是当前片单最后一条，连播停止。');
      return;
    }
    const i = filteredLocals.findIndex((x) => x.id === activeLocal?.id);
    const next = filteredLocals[i + 1];
    if (next) void pickLocal(next);
    else setQueueNote('已是当前片单最后一条，连播停止。');
  }, [autoNext, src, filteredOpen, activeOpen, pickOpen, nasa, active, pickNasa, filteredMv, activeMv, pickMv, filteredLocals, activeLocal, pickLocal]);

  // v4.153：历史回放按 item_id 前缀还原条目。当前列表里找得到就用原条目，
  // 找不到就用记录里的标题/封面重建最小条目，仍然按 id 重新取址（直链会过期）。
  const replay = useCallback(
    (row: MediaPlay) => {
      if (row.kind !== 'video' && row.kind !== 'mv') return;
      if (row.item_id.startsWith('open:')) {
        const id = row.item_id.slice(5);
        const it = OPEN_FILMS.find((f) => f.id === id);
        if (!it) {
          setSrc('open');
          setLocalActionErr(`开放电影片单里已没有「${row.title}」，请从右侧重新选一条。`);
          return;
        }
        setSrc('open');
        void pickOpen(it);
        return;
      }
      if (row.item_id.startsWith('local:')) {
        const id = row.item_id.slice(6);
        const it = locals?.find((x) => x.id === id);
        if (!it) {
          setSrc('local');
          setLocalActionErr(`本机片库里已没有「${row.title}」（可能已删除），从右侧重新选一条。`);
          return;
        }
        setSrc('local');
        void pickLocal(it);
        return;
      }
      if (row.item_id.startsWith('nasa:')) {
        const id = row.item_id.slice(5);
        const it = nasa?.find((x) => x.id === id) ?? {
          id,
          title: row.title,
          subtitle: row.subtitle,
          description: '',
          duration_sec: Math.round(row.duration_secs),
          cover: row.cover,
          source: 'nasa',
          kind: 'video',
          asset_url: row.url,
          page_url: '',
          tags: [],
          published_at: '',
          license: '公共领域（NASA Media Usage Guidelines）',
        };
        setSrc('nasa');
        void pickNasa(it);
        return;
      }
      if (row.item_id.startsWith('kugou:')) {
        const id = row.item_id.slice(6);
        const it = mv?.find((x) => x.id === id) ?? {
          id,
          title: row.title,
          artist: row.subtitle,
          duration_sec: Math.round(row.duration_secs),
          cover: row.cover,
          play_count: 0,
          source: 'kugou',
        };
        setSrc('kugou');
        void pickMv(it);
      }
    },
    [locals, nasa, mv, pickLocal, pickNasa, pickMv, pickOpen],
  );

  const activeTitle = activeLocal?.title ?? activeOpen?.title ?? active?.title ?? activeMv?.title ?? '';
  const activeSub = activeLocal
    ? `本机片库 · ${fmtDur(activeLocal.duration_secs)} · ${activeLocal.favorite ? '已收藏' : '未收藏'}`
    : activeOpen
      ? `开放电影 · ${fmtDur(activeOpen.duration_sec)} · ${activeOpen.width}×${activeOpen.height}`
      : active?.subtitle ?? activeMv?.artist ?? '';
  const activeCover = activeLocal || activeOpen ? '' : active?.cover ?? activeMv?.cover ?? '';
  const activeDesc = activeOpen?.description ?? active?.description ?? '';

  return (
    <div className="vdv-root">
      <CategoryBar scope="vod" active={vodCat} onSelect={applyVodCategory} />
      {catNote && (
        <div className={`catbar-note ${categoriesFor('vod').find((c) => c.id === vodCat)?.availability ?? 'empty'}`}>
          {catNote}
        </div>
      )}
      <div className="vdv-srcbar">
        <button
          type="button"
          className={`vdv-src ${src === 'nasa' ? 'on' : ''}`}
          onClick={() => switchSrc('nasa')}
        >
          <span className="vdv-src-dot" />
          NASA 影像库
          <span className="vdv-src-sub">公共领域 · 官方接口</span>
        </button>
        <button
          type="button"
          className={`vdv-src ${src === 'kugou' ? 'on' : ''}`}
          onClick={() => switchSrc('kugou')}
        >
          <span className="vdv-src-dot" />
          酷狗 MV
          <span className="vdv-src-sub">官方公开接口 · 只在线播放</span>
        </button>
        <button
          type="button"
          className={`vdv-src ${src === 'local' ? 'on' : ''}`}
          onClick={() => switchSrc('local')}
        >
          <span className="vdv-src-dot" />
          本机片库
          <span className="vdv-src-sub">SQLite · 导入 / 续播 / 收藏</span>
        </button>
        <button
          type="button"
          className={`vdv-src ${src === 'open' ? 'on' : ''}`}
          onClick={() => switchSrc('open')}
        >
          <span className="vdv-src-dot" />
          开放电影
          <span className="vdv-src-sub">W3C 镜像 · Blender CC BY 3.0</span>
        </button>
        <div style={{ flex: 1 }} />
        <input
          className="vdv-search"
          placeholder={
            src === 'nasa'
              ? '搜 NASA 影像（英文关键词更准）'
              : src === 'kugou'
                ? '搜 MV / 歌手'
                : src === 'local'
                  ? '过滤本机片库标题'
                  : '过滤开放电影片名 / 署名'
          }
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') void doSearch();
          }}
        />
        <Btn kind="primary" onClick={() => void doSearch()} disabled={src === 'local' || src === 'open'}>
          {src === 'local' || src === 'open' ? '已即时过滤' : '搜索'}
        </Btn>
      </div>

      {src === 'nasa' && (
        <div className="vdv-chips">
          {NASA_CATS.map((c) => (
            <button
              key={c.label}
              type="button"
              className={`vdv-chip ${cat === c.label ? 'on' : ''}`}
              onClick={() => {
                setCat(c.label);
                setQ(c.q);
                void loadNasa(c.q);
              }}
            >
              {c.label}
            </button>
          ))}
        </div>
      )}
      {src === 'kugou' && mvTags.length > 1 && (
        <div className="vdv-chips">
          {mvTags.map((t) => (
            <button
              key={t}
              type="button"
              className={`vdv-chip ${tagFilter === t ? 'on' : ''}`}
              onClick={() => setTagFilter(t)}
            >
              {t}
            </button>
          ))}
        </div>
      )}
      {src === 'local' && (
        <div className="vdv-chips">
          <button
            type="button"
            className={`vdv-chip ${favoriteOnly ? 'on' : ''}`}
            onClick={() => setFavoriteOnly((v) => !v)}
          >
            仅看收藏
          </button>
          <button
            type="button"
            className={`vdv-chip ${autoNext ? 'on' : ''}`}
            onClick={() => {
              setAutoNext((v) => !v);
              setQueueNote('');
            }}
          >
            连播 {autoNext ? '开' : '关'}
          </button>
          <Btn kind="primary" onClick={() => void doImport()} disabled={importing}>
            {importing ? '导入中…' : '导入本机视频'}
          </Btn>
          <span style={{ fontSize: 10.5, color: C.dim2 }}>
            只复制本机文件到片库；不联网、不下载
          </span>
        </div>
      )}
      {src === 'open' && (
        <div className="vdv-chips">
          <span style={{ fontSize: 10.5, color: C.dim2 }}>
            官方原址在线播放 · 不下载、不缓存字节 · 授权 CC BY 3.0
          </span>
          <Btn onClick={() => playNext(true)} disabled={!activeOpen}>
            下一条 ▶
          </Btn>
        </div>
      )}
      {src === 'local' && localActionErr && (
        <div style={{ fontSize: 11.5, color: C.orange, marginBottom: 6 }}>{localActionErr}</div>
      )}
      {resumeErr && (
        <div style={{ fontSize: 11.5, color: C.orange, marginBottom: 6 }}>{resumeErr}</div>
      )}

      <div className="vdv-body">
        <div className="vdv-main">
          {variants.length > 0 && variants[0]?.container === 'hls' ? (
            <HlsVodStage
              master={variants[0].url}
              variants={variants}
              title={activeTitle}
              subtitle={activeSub}
              itemId={activeLocal
                ? `local:${activeLocal.id}`
                : activeOpen
                  ? `open:${activeOpen.id}`
                  : `nasa:${active?.id ?? ''}`}
              source={activeOpen ? '开放电影' : active ? 'nasa' : '视频'}
              onEnded={() => playNext()}
            />
          ) : variants.length > 0 ? (
            <VideoStage
              variants={variants}
              title={activeTitle}
              subtitle={activeSub}
              poster={activeCover}
              kind={activeMv ? 'mv' : 'video'}
              itemId={activeLocal
                ? `local:${activeLocal.id}`
                : activeOpen
                  ? `open:${activeOpen.id}`
                  : active
                    ? `nasa:${active.id}`
                    : `kugou:${activeMv?.id ?? ''}`}
              source={activeLocal ? '本机片库' : activeOpen ? '开放电影' : active ? 'nasa' : 'kugou'}
              startAtSec={startAtSec}
              onEnded={() => playNext()}
              autoPlay
            />
          ) : resolving ? (
            <div className="vdv-stage-skel">
              <div className="vdv-spinner" />
              <div style={{ color: C.dim, fontSize: 12 }}>正在取播放档位…</div>
            </div>
          ) : pickErr ? (
            <div className="vdv-stage-skel">
              <div style={{ fontSize: 24 }}>⚠</div>
              <div style={{ color: '#fca5a5', fontSize: 12.5, maxWidth: 420, textAlign: 'center' }}>
                {pickErr.msg}
              </div>
              <Btn
                onClick={() => {
                  if (activeLocal) void pickLocal(activeLocal);
                  else if (activeOpen) void pickOpen(activeOpen);
                  else if (active) void pickNasa(active);
                  else if (activeMv) void pickMv(activeMv);
                }}
              >
                重试取址
              </Btn>
            </div>
          ) : (
            <div className="vdv-stage-skel">
              <div style={{ fontSize: 28 }}>🎞</div>
              <div style={{ color: C.dim, fontSize: 12.5 }}>
                {src === 'local'
                  ? '从右侧片库选一条开始播放；本机文件不联网，续播位置会写回 SQLite。'
                  : src === 'open'
                    ? '从右侧选一部开放电影；只在线播放官方原址，不下载、不缓存视频字节。'
                    : '从右侧片单选一条开始播放。在线源只在线播放，不下载、不缓存。'}
              </div>
            </div>
          )}

          {queueNote && (
            <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 6 }}>{queueNote}</div>
          )}

          {active && (
            <div className="vdv-meta">
              <div className="vdv-meta-t">{active.title}</div>
              <div className="vdv-meta-s">
                {active.subtitle} {active.published_at ? `· ${active.published_at.slice(0, 10)}` : ''}
              </div>
              <div className="vdv-meta-tags">
                <Tag>{active.license}</Tag>
                {active.tags.slice(0, 4).map((t) => (
                  <Tag key={t}>{t}</Tag>
                ))}
                <a href={active.page_url} target="_blank" rel="noreferrer" className="vdv-link">
                  NASA 官方页 ↗
                </a>
              </div>
              {activeDesc && <div className="vdv-desc">{activeDesc}</div>}
            </div>
          )}
          {activeOpen && (
            <div className="vdv-meta">
              <div className="vdv-meta-t">{activeOpen.title}</div>
              <div className="vdv-meta-s">
                {activeOpen.subtitle} · {fmtDur(activeOpen.duration_sec)} · {activeOpen.width}×{activeOpen.height}
              </div>
              <div className="vdv-meta-tags">
                <Tag>{activeOpen.license}</Tag>
                <Tag>W3C 官方镜像</Tag>
                <a href={activeOpen.page_url} target="_blank" rel="noreferrer" className="vdv-link">
                  Blender 授权说明 ↗
                </a>
              </div>
              <Note>{activeOpen.description}</Note>
            </div>
          )}
          {activeLocal && (
            <div className="vdv-meta">
              <div className="vdv-meta-t">{activeLocal.title}</div>
              <div className="vdv-meta-s">
                本机 · {fmtDur(activeLocal.duration_secs)} · 上次播到 {fmtDur(activeLocal.position_secs)}
              </div>
              <div className="vdv-meta-tags">
                <Tag>{activeLocal.mime || '本地文件'}</Tag>
                <Tag>{activeLocal.favorite ? '★ 已收藏' : '☆ 未收藏'}</Tag>
                <Btn onClick={() => void toggleFavorite(activeLocal)}>
                  {activeLocal.favorite ? '取消收藏' : '加入收藏'}
                </Btn>
              </div>
              <Note>本机片库只读本地文件；续播位置与收藏写回 SQLite，不联网。</Note>
            </div>
          )}
          {activeMv && (
            <div className="vdv-meta">
              <div className="vdv-meta-t">{activeMv.title}</div>
              <div className="vdv-meta-s">
                {activeMv.artist} · {fmtDur(activeMv.duration_sec)} · 播放 {activeMv.play_count.toLocaleString()}
              </div>
              <Note>酷狗官方公开接口，直链带时效；取不到会如实报错，不摆假播放键。</Note>
            </div>
          )}

          <div style={{ marginTop: 10 }}>
            <div style={{ fontSize: 11.5, color: C.dim2, marginBottom: 4 }}>播放记录</div>
            <HistoryInline
              refreshKey={historyKey}
              kind={src === 'kugou' ? 'mv' : 'video'}
              onReplay={replay}
            />
          </div>
        </div>

        <div className="vdv-list">
          {state === 'error' && (
            <LoadFailed
              what={src === 'nasa' ? 'NASA 影像库' : src === 'kugou' ? '酷狗 MV' : src === 'open' ? '开放电影片单' : '本机片库'}
              err={err}
              onRetry={() => {
                if (src === 'nasa') void loadNasa(q);
                else if (src === 'kugou') void loadMv();
                else void loadLocals();
              }}
            />
          )}
          {state === 'loading' && <SkeletonGrid n={8} />}
          {state === 'ok' && src === 'nasa' && (nasa ?? []).length === 0 && (
            <Empty icon="🛰" title="没有匹配的影像" desc="换个英文关键词，或点「精选」。" />
          )}
          {state === 'ok' && src === 'nasa' &&
            (nasa ?? []).map((it) => (
              <button
                key={it.id}
                type="button"
                className={`vdc-card ${active?.id === it.id ? 'on' : ''}`}
                onClick={() => void pickNasa(it)}
              >
                <span className="vdc-thumb">
                  {it.cover ? <img src={it.cover} alt="" loading="lazy" decoding="async" /> : <span>🛰</span>}
                </span>
                <span className="vdc-info">
                  <span className="vdc-title">{it.title}</span>
                  <span className="vdc-sub">{it.subtitle}</span>
                  <span className="vdc-tags">
                    {it.tags.slice(0, 2).map((t) => (
                      <span key={t} className="vdc-tag">
                        {t}
                      </span>
                    ))}
                  </span>
                </span>
              </button>
            ))}
          {state === 'ok' && src === 'open' && filteredOpen.length === 0 && (
            <Empty icon="🎬" title="没有匹配的开放电影" desc="换个片名或署名关键词；片单只含实测可播的官方条目。" />
          )}
          {state === 'ok' && src === 'open' &&
            filteredOpen.map((it) => (
              <button
                key={it.id}
                type="button"
                className={`vdc-card ${activeOpen?.id === it.id ? 'on' : ''}`}
                onClick={() => void pickOpen(it)}
              >
                <span className="vdc-thumb">
                  <span>🎬</span>
                  <span className="vdc-dur">{fmtDur(it.duration_sec)}</span>
                </span>
                <span className="vdc-info">
                  <span className="vdc-title">{it.title}</span>
                  <span className="vdc-sub">{it.subtitle}</span>
                  <span className="vdc-tags">
                    <span className="vdc-tag">CC BY 3.0</span>
                    <span className="vdc-tag">{it.width}×{it.height}</span>
                  </span>
                </span>
              </button>
            ))}
          {state === 'ok' && src === 'kugou' &&
            filteredMv.map((it) => (
              <button
                key={it.id}
                type="button"
                className={`vdc-card ${activeMv?.id === it.id ? 'on' : ''}`}
                onClick={() => void pickMv(it)}
              >
                <span className="vdc-thumb">
                  {it.cover ? <img src={it.cover} alt="" loading="lazy" decoding="async" /> : <span>🎬</span>}
                  <span className="vdc-dur">{fmtDur(it.duration_sec)}</span>
                </span>
                <span className="vdc-info">
                  <span className="vdc-title">{it.title}</span>
                  <span className="vdc-sub">{it.artist || '未知艺人'}</span>
                  <span className="vdc-tags">
                    {(it.tags ?? []).slice(0, 2).map((t) => (
                      <span key={t} className="vdc-tag">
                        {t}
                      </span>
                    ))}
                  </span>
                </span>
              </button>
            ))}
          {state === 'ok' && src === 'local' && (locals ?? []).length === 0 && (
            <Empty
              icon="📼"
              title="本机片库还是空的"
              desc="点上方「导入本机视频」选文件；只复制到本机片库，不联网、不下载。"
            />
          )}
          {state === 'ok' && src === 'local' && (locals ?? []).length > 0 && filteredLocals.length === 0 && (
            <Empty
              icon="🔍"
              title="没有匹配的本地视频"
              desc={favoriteOnly ? '当前只看收藏；点「仅看收藏」关掉，或换个标题关键词。' : '换个标题关键词试试。'}
            />
          )}
          {state === 'ok' && src === 'local' &&
            filteredLocals.map((it) => (
              <button
                key={it.id}
                type="button"
                className={`vdc-card ${activeLocal?.id === it.id ? 'on' : ''}`}
                onClick={() => void pickLocal(it)}
              >
                <span className="vdc-thumb">
                  <span>{it.favorite ? '★' : '🎞'}</span>
                  <span className="vdc-dur">{fmtDur(it.duration_secs)}</span>
                </span>
                <span className="vdc-info">
                  <span className="vdc-title">{it.title}</span>
                  <span className="vdc-sub">
                    {it.favorite ? '已收藏 · ' : ''}
                    {it.position_secs > 0 ? `续播 ${fmtDur(it.position_secs)}` : '未播过'}
                  </span>
                  <span className="vdc-tags">
                    <span className="vdc-tag">{it.mime || '本地文件'}</span>
                  </span>
                </span>
              </button>
            ))}
        </div>
      </div>
    </div>
  );
}

function HistoryInline({
  refreshKey,
  kind,
  onReplay,
}: {
  refreshKey: number;
  kind: 'video' | 'mv';
  onReplay: (row: MediaPlay) => void;
}) {
  return <PlayHistoryList kind={kind} limit={8} refreshKey={refreshKey} compact onReplay={onReplay} />;
}
