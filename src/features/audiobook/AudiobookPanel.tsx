// ★ v4.128.0：本地有声书库面板 —— 导入本机音频文件夹、本地播放、续播、LibriVox 目录只读增强
//
// ══════════════════════════════════════════════════════════════
// ★★ 改动前必读（与 MvPanel / MusicPlayerPanel 同族的坑）★★
//
// 1. **字节永远不过 IPC。** 导入是「dialog 取**文件夹路径** → 后端递归扫描 + fs::copy」，
//    本文件只传路径字符串；播放本地章节走 asset 协议 convertFileSrc(绝对路径)
//    （Tauri v2 的 JSON.stringify 会把 Uint8Array 展开成数字数组，大文件必炸）。
//
// 2. **CSP 必须放行 asset 协议（已配，别删）。** tauri.conf.json 的 media-src 含
//    `asset: http://asset.localhost`；scope 开 $APPLOCALDATA/**。
//
// 3. **失败必须分类到人能看懂。** HTMLMediaElement 只给 1~4 的错误码，直接显示
//    「播放失败」等于没说。本文件把 4 个码 + 加载超时 + autoplay 拦截分别翻成具体原因。
//
// 4. **三态列表纪律（MvPanel 同款）：** items=null 且 err='' = 加载中；
//    err 非空 = 读取失败（带原因+重试，绝不回落空列表）；items=[] = 合法空。
//
// 5. **诚实口径：** duration_ms 为 NULL = 没拿到元数据 → 显示「未知时长」，绝不显示 0；
//    远程 LibriVox 章节只存 url，不下载、不破解；本机若不可达，只显示链接、不强行播放
//    （绝不编造"已下载"）。
//
// 6. **续播位置进库（与 video 同口径）：** 听了一半是有声书资产，清浏览器数据不该丢。
//    position_ms 毫秒；RESUME_MIN 阈值、节流回写、卸载 force 回写。
// ══════════════════════════════════════════════════════════════

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Btn, Card, Empty, LoadFailed, Note, SectionTitle, Skeleton, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import { PlayHistoryList } from '../media/PlayHistoryList';
import { recordMediaPlay, type MediaPlay } from '../media/mediaApi';
import { toast } from '../../design/toast';
import { readLocal, writeLocal } from '../../design/localStore';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import {
  AudiobookRow,
  ChapterRow,
  LibriVoxSearchItem,
  fmtClock,
  chapterPct,
  RESUME_MIN_MS,
  LOAD_TIMEOUT_MS,
  PROGRESS_THROTTLE_MS,
} from './util';

// ── 播放偏好（体量极小，走 localStorage；进度与元数据在 SQLite） ──
interface AbSettings {
  volume: number;
  rate: number;
  /** 是否记住并恢复播放位置 */
  resume: boolean;
  /** 播完自动下一章 */
  autoNext: boolean;
}

const K = 'brickdeck.audiobook.v1';
const DEF: AbSettings = { volume: 0.8, rate: 1, resume: true, autoNext: false };

/** ★ v4.145.0：收听统计（与后端 audiobook::AudiobookPlayStats 对齐） */
interface AudiobookPlayStats {
  total_plays: number;
  last_played_at: number;
  plays_last7: number;
  plays_prev7: number;
}

const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));

function validate(o: unknown): AbSettings | null {
  if (typeof o !== 'object' || o === null) return null;
  const r = o as Record<string, unknown>;
  return {
    volume: typeof r.volume === 'number' && Number.isFinite(r.volume) ? clamp(r.volume, 0, 1) : DEF.volume,
    rate: typeof r.rate === 'number' && Number.isFinite(r.rate) ? clamp(r.rate, 0.5, 2) : DEF.rate,
    resume: typeof r.resume === 'boolean' ? r.resume : DEF.resume,
    autoNext: typeof r.autoNext === 'boolean' ? r.autoNext : DEF.autoNext,
  };
}

/** 倍速档位 */
const RATES = [0.75, 1, 1.25, 1.5, 1.75, 2];

/** 睡眠定时档位（分钟） */
const SLEEP_MINUTES = [15, 30, 45, 60, 90];

/** 把 MediaError.code 翻成人能看懂的原因 + 下一步（★ 见文件头第 3 条） */
function describeAudioError(code: number | null, src: string): { err: string; hint: string } {
  const isRemote = /^https?:/i.test(src);
  switch (code) {
    case 1:
      return { err: '加载被中止', hint: '通常是切换了章节或加载被取消。再点一次播放即可。' };
    case 2:
      return isRemote
        ? {
            err: '网络错误 —— 远程音频取不到',
            hint: '在线音频在本机可能不可达（archive.org 被网络限制）。这是只读目录增强，不下载音频；可点章节上的 LibriVox 链接到官网收听。',
          }
        : { err: '网络错误', hint: '播放本地文件不该出现网络错误。如果刚换过文件位置，重新导入一次。' };
    case 3:
      return {
        err: '音频解码失败 —— 格式不支持或文件损坏',
        hint: '这个文件浏览器解不动。本地文件常见原因：编码不被 WebView2 支持或文件本身损坏；远程文件可能是容器格式问题。',
      };
    case 4:
      return isRemote
        ? {
            err: '远程音频源无法加载 —— 可能本机不可达',
            hint: '在线音频在本机网络环境下取不到（archive.org 被限制）。这是只读目录增强，不下载音频；可点章节上的 LibriVox 链接到官网收听。',
          }
        : {
            err: '音频源无法加载 —— 文件不见了或格式不被支持',
            hint: '最常见的原因：① 文件被外部移动/删除了（可以删掉这条记录重新导入）；② 格式不被 WebView2 支持。',
          };
    default:
      return { err: '播放失败（未知原因）', hint: `浏览器没有给出具体错误码。当前播放地址：${src}` };
  }
}

// ── 面板 ────────────────────────────────────────────────────────
export function AudiobookPanel() {
  // 书架三态：books=null 且 booksErr='' = 加载中；booksErr 非空 = 读取失败；books=[] = 空
  const [books, setBooks] = useState<AudiobookRow[] | null>(null);
  const [booksErr, setBooksErr] = useState('');

  // 当前打开的书（null = 书架视图；非 null = 章节阅读视图）
  const [openId, setOpenId] = useState<string | null>(null);
  const [chapters, setChapters] = useState<ChapterRow[] | null>(null);
  const [chaptersErr, setChaptersErr] = useState('');

  // 导入 / 搜索状态
  const [importing, setImporting] = useState(false);
  const [lvMode, setLvMode] = useState(false);
  const [lvQuery, setLvQuery] = useState('');
  const [lvItems, setLvItems] = useState<LibriVoxSearchItem[] | null>(null);
  const [lvErr, setLvErr] = useState('');
  const [lvLoading, setLvLoading] = useState(false);
  const [lvImportingId, setLvImportingId] = useState<string | null>(null);

  // 改名（就地编辑）
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingTitle, setEditingTitle] = useState('');

  // ── 播放器 ──
  const [currentChapterId, setCurrentChapterId] = useState<string | null>(null);
  const [playing, setPlaying] = useState(false);
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState<{ err: string; hint: string } | null>(null);
  const [curMs, setCurMs] = useState(0);
  const [durMs, setDurMs] = useState(0);
  const [seeking, setSeeking] = useState(false);

  // ★ v4.145.0：收听统计（本机事实流水，不联网）
  const [playStats, setPlayStats] = useState<AudiobookPlayStats | null>(null);

  const audioRef = useRef<HTMLAudioElement | null>(null);
  /** 播放流水去重：同一章 3 秒内重复 play 事件只记一笔（seek/恢复抖动） */
  const lastPlayRecRef = useRef<{ id: string; at: number } | null>(null);
  /** 等 loadedmetadata 之后再 seek 的目标（秒，续播用） */
  const pendingSeekRef = useRef<number | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const lastWriteRef = useRef(0);
  const curIdRef = useRef<string | null>(null);
  curIdRef.current = currentChapterId;
  const durRef = useRef(0);
  durRef.current = durMs;

  // 睡眠定时（存截止时间戳）
  const [sleepDeadline, setSleepDeadline] = useState<number | null>(null);
  const [sleepLeft, setSleepLeft] = useState<number | null>(null);

  // ── 偏好 ──
  const [settings, setSettings] = useState<AbSettings>(DEF);
  const settingsRef = useRef<AbSettings>(DEF);
  settingsRef.current = settings;
  const persistSettings = useCallback((next: AbSettings) => {
    setSettings(next);
    settingsRef.current = next;
    writeLocal(K, next);
  }, []);

  useEffect(() => {
    setSettings(readLocal(K, DEF, validate));
  }, []);

  // 卸载时清定时器 + 落最后一次进度（切页签 = 面板卸载，位置不能丢）
  useEffect(
    () => () => {
      if (timerRef.current) clearTimeout(timerRef.current);
      const a = audioRef.current;
      const id = curIdRef.current;
      if (a && id && !a.paused && a.currentTime > 0) {
        void invoke('set_chapter_position', {
          chapterId: id,
          positionMs: Math.round(a.currentTime * 1000),
          durationMs: durRef.current > 0 ? durRef.current : null,
        }).catch(() => {});
      }
    },
    [],
  );

  // ── 载入书架（三态纪律） ──────────────────────────────────
  const loadBooks = useCallback(async () => {
    setBooksErr('');
    setBooks(null);
    try {
      const rows = (await invoke<AudiobookRow[]>('list_audiobooks')) ?? [];
      setBooks(rows);
    } catch (e) {
      // 🔴 读取失败 ≠ 没有书：失败态带原因 + 重试，绝不回落成空列表
      setBooks([]);
      setBooksErr(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    void loadBooks();
  }, [loadBooks]);

  /** ★ v4.145.0：载入本机收听统计（失败静默——统计是锦上添花，不拖垮主面板） */
  const loadStats = useCallback(async () => {
    try {
      const s = await invoke<AudiobookPlayStats>('audiobook_play_stats', { scope: 'all', id: null });
      setPlayStats(s);
    } catch {
      setPlayStats(null);
    }
  }, []);

  useEffect(() => {
    void loadStats();
  }, [loadStats]);

  // ── 打开书 → 载入章节（三态纪律） ───────────────────────
  const openBook = useCallback(
    async (id: string) => {
      setOpenId(id);
      setCurrentChapterId(null);
      setPlaying(false);
      setErr(null);
      setChaptersErr('');
      setChapters(null);
      try {
        const rows = (await invoke<ChapterRow[]>('get_audiobook_chapters', { bookId: id })) ?? [];
        setChapters(rows);
      } catch (e) {
        setChapters([]);
        setChaptersErr(e instanceof Error ? e.message : String(e));
      }
    },
    [],
  );

  const closeBook = useCallback(() => {
    // 切走前把当前章节进度落盘
    const a = audioRef.current;
    const id = curIdRef.current;
    if (a && id && !a.paused && a.currentTime > 0) {
      void invoke('set_chapter_position', {
        chapterId: id,
        positionMs: Math.round(a.currentTime * 1000),
        durationMs: durRef.current > 0 ? durRef.current : null,
      }).catch(() => {});
    }
    if (a) {
      a.pause();
      a.removeAttribute('src');
      a.load();
    }
    setOpenId(null);
    setCurrentChapterId(null);
    setPlaying(false);
    setErr(null);
  }, []);

  // ── 进度回写（节流；失败静默，下次 timeupdate 还会再写） ──
  const writeProgress = useCallback((id: string, posMs: number, dMs: number, force = false) => {
    const now = Date.now();
    if (!force && now - lastWriteRef.current < PROGRESS_THROTTLE_MS) return;
    lastWriteRef.current = now;
    void invoke('set_chapter_position', {
      chapterId: id,
      positionMs: Number.isFinite(posMs) && posMs > 0 ? Math.round(posMs) : 0,
      durationMs: Number.isFinite(dMs) && dMs > 0 ? Math.round(dMs) : null,
    }).catch(() => {
      // 记不上不影响听；pause/ended/unmount 的 force 写兜底
    });
  }, []);

  /** 本地 patch 一行章节（回写/删除后同步列表，不整表重拉） */
  const patchChapter = useCallback((id: string, patch: Partial<ChapterRow>) => {
    setChapters((prev) => (prev ? prev.map((c) => (c.id === id ? { ...c, ...patch } : c)) : prev));
  }, []);

  // ── 播放 ────────────────────────────────────────────────
  const play = useCallback(
    async (ch: ChapterRow) => {
      const a = audioRef.current;
      if (!a) return;
      // 换章节前把上一个进度落盘（不等节流）
      const prevId = curIdRef.current;
      if (prevId && prevId !== ch.id && a.currentTime > 0) {
        writeProgress(prevId, a.currentTime * 1000, durRef.current, true);
      }

      setErr(null);
      setLoading(true);
      setCurMs(0);
      setDurMs(0);
      if (timerRef.current) clearTimeout(timerRef.current);
      timerRef.current = setTimeout(() => {
        // 到点还没拿到元数据 = 既不成功也不报错，必须自己判死
        if (a.readyState < 1) {
          setLoading(false);
          setPlaying(false);
          setErr({
            err: `加载超时（${LOAD_TIMEOUT_MS / 1000} 秒没响应）`,
            hint: '这个文件既不返回音频也不报错。可能是文件损坏，或存放在读取很慢的位置（网络盘/移动硬盘）。',
          });
        }
      }, LOAD_TIMEOUT_MS);

      let src: string;
      if (ch.local_path) {
        try {
          src = convertFileSrc(await invoke<string>('audiobook_chapter_path', { chapterId: ch.id }));
        } catch (e) {
          setLoading(false);
          setPlaying(false);
          if (timerRef.current) clearTimeout(timerRef.current);
          setErr({ err: '音频文件取不到', hint: e instanceof Error ? e.message : String(e) });
          return;
        }
      } else if (ch.url) {
        src = ch.url;
      } else {
        setLoading(false);
        setPlaying(false);
        setErr({ err: '这个章节没有可播放的音频', hint: '既无本地文件也无远程链接。' });
        return;
      }

      // 续播：上次听到哪儿就从哪儿继续（除非从头播）
      const savedMs = ch.position_ms;
      const knownDurMs = ch.duration_ms;
      pendingSeekRef.current =
        settingsRef.current.resume &&
        savedMs > RESUME_MIN_MS &&
        (knownDurMs == null || savedMs < knownDurMs - RESUME_MIN_MS)
          ? savedMs / 1000
          : null;

      // v4.153：统一播放流水。有声书历史回放靠它才有条目；失败可见，不静默吞。
      void recordMediaPlay({
        kind: 'abook',
        item_id: ch.id,
        title: ch.title,
        subtitle: '有声书章节',
        source: ch.local_path ? '本地' : '在线',
        url: src,
        position_secs: Math.round((pendingSeekRef.current ?? 0) * 1000) / 1000,
        duration_secs: Math.round((ch.duration_ms ?? 0) / 1000),
      }).catch((e: unknown) => toast.warn(`有声书播放流水未保存：${String(e)}`));

      setCurrentChapterId(ch.id);
      a.src = src;
      a.playbackRate = settingsRef.current.rate;
      a.volume = settingsRef.current.volume;
      a.play().catch((e: unknown) => {
        setLoading(false);
        setPlaying(false);
        const msg = e instanceof Error ? e.message : String(e);
        if (/NotAllowed|not allowed/i.test(msg)) {
          setErr({
            err: '浏览器拦截了自动播放',
            hint: '再点一次播放按钮即可 —— 这是浏览器的自动播放策略，需要你先有一次点击交互。',
          });
        } else {
          setErr({ err: `无法开始播放：${msg}`, hint: '请确认文件完好，或换一章试试。' });
        }
      });
    },
    [writeProgress],
  );

  // v4.153：有声书历史回放入口。章节已删或文件被移走时 play() 会如实报错。
  const replayAbook = useCallback(
    (row: MediaPlay) => {
      if (row.kind !== 'abook') return;
      const ch = chapters?.find((c) => c.id === row.item_id);
      if (ch) {
        void play(ch);
        return;
      }
      if (!row.url) {
        toast.warn('这一章已不在书库里，且记录没有保存地址；请重新导入有声书。');
        return;
      }
      void play({
        id: row.item_id,
        book_id: '',
        title: row.title,
        index_no: 0,
        local_path: null,
        url: row.url,
        position_ms: row.position_secs * 1000,
        duration_ms: row.duration_secs ? row.duration_secs * 1000 : null,
        mime: '',
      });
    },
    [chapters, play],
  );

  const currentChapter = useMemo(
    () => chapters?.find((c) => c.id === currentChapterId) ?? null,
    [chapters, currentChapterId],
  );
  const curIdx = currentChapter ? (chapters ?? []).findIndex((c) => c.id === currentChapter.id) : -1;

  const toggle = useCallback(() => {
    const a = audioRef.current;
    if (!a) return;
    if (!currentChapter) {
      setErr({ err: '还没有选中章节', hint: '在下面的列表里点一章，或先导入一本有声书。' });
      return;
    }
    if (!a.src) {
      void play(currentChapter);
      return;
    }
    if (a.paused) {
      a.play().catch(() => undefined);
    } else {
      a.pause();
    }
  }, [currentChapter, play]);

  const seekTo = useCallback((ms: number) => {
    const a = audioRef.current;
    if (!a) return;
    try {
      a.currentTime = ms / 1000;
      setCurMs(ms);
    } catch {
      // 某些容器不支持 seek，忽略即可
    }
  }, []);

  const stepChapter = useCallback(
    (dir: 1 | -1) => {
      const list = chapters ?? [];
      if (list.length === 0) return;
      const i = curIdx < 0 ? 0 : (curIdx + dir + list.length) % list.length;
      void play(list[i]);
    },
    [curIdx, chapters, play],
  );

  // ── 音频元素事件 ────────────────────────────────────────
  useEffect(() => {
    const a = audioRef.current;
    if (!a) return;
    const onLoaded = () => {
      setLoading(false);
      setErr(null);
      setDurMs(Number.isFinite(a.duration) ? Math.round(a.duration * 1000) : 0);
      const pend = pendingSeekRef.current;
      if (pend != null) {
        if (Number.isFinite(a.duration) && pend < a.duration - RESUME_MIN_MS / 1000) {
          try {
            a.currentTime = pend;
            setCurMs(Math.round(pend * 1000));
          } catch {
            // 不支持 seek 就算了
          }
        }
        pendingSeekRef.current = null;
      }
    };
    const onTime = () => {
      if (!seeking) setCurMs(Math.round(a.currentTime * 1000));
      const id = curIdRef.current;
      if (id && !a.paused) writeProgress(id, a.currentTime * 1000, a.duration * 1000);
    };
    const onPlay = () => {
      setPlaying(true);
      // ★ v4.145.0：真的开始播了 → 记一笔本机收听流水（3 秒去重防抖动重复记）
      const id = curIdRef.current;
      if (id) {
        const last = lastPlayRecRef.current;
        const now = Date.now();
        if (!last || last.id !== id || now - last.at > 3000) {
          lastPlayRecRef.current = { id, at: now };
          void invoke('record_audiobook_play', { chapterId: id, source: 'user' })
            .then(() => loadStats())
            .catch(() => {
              // 记账失败不影响播放；统计缺失是次要问题，绝不打断收听
            });
        }
      }
    };
    const onPause = () => {
      setPlaying(false);
      const id = curIdRef.current;
      if (id) writeProgress(id, a.currentTime * 1000, a.duration * 1000, true);
    };
    const onError = () => {
      setLoading(false);
      setPlaying(false);
      if (timerRef.current) clearTimeout(timerRef.current);
      const code = a.error ? a.error.code : null;
      setErr(describeAudioError(code, a.currentSrc || a.src || ''));
    };
    const onWaiting = () => setLoading(true);
    const onPlaying = () => {
      setLoading(false);
      setErr(null);
    };
    const onEnded = () => {
      const id = curIdRef.current;
      if (id) {
        writeProgress(id, 0, a.duration * 1000, true);
        patchChapter(id, { position_ms: 0, duration_ms: Number.isFinite(a.duration) ? Math.round(a.duration * 1000) : null });
      }
      setCurMs(0);
      setPlaying(false);
      if (settingsRef.current.autoNext) {
        const list = chapters ?? [];
        if (list.length > 0) {
          const i = curIdx < 0 ? 0 : (curIdx + 1) % list.length;
          void play(list[i]);
        }
      }
    };
    a.addEventListener('loadedmetadata', onLoaded);
    a.addEventListener('durationchange', onLoaded);
    a.addEventListener('timeupdate', onTime);
    a.addEventListener('play', onPlay);
    a.addEventListener('pause', onPause);
    a.addEventListener('error', onError);
    a.addEventListener('waiting', onWaiting);
    a.addEventListener('playing', onPlaying);
    a.addEventListener('ended', onEnded);
    return () => {
      a.removeEventListener('loadedmetadata', onLoaded);
      a.removeEventListener('durationchange', onLoaded);
      a.removeEventListener('timeupdate', onTime);
      a.removeEventListener('play', onPlay);
      a.removeEventListener('pause', onPause);
      a.removeEventListener('error', onError);
      a.removeEventListener('waiting', onWaiting);
      a.removeEventListener('playing', onPlaying);
      a.removeEventListener('ended', onEnded);
    };
  }, [curIdx, chapters, patchChapter, play, seeking, writeProgress, loadStats]);

  // 音量 / 倍速写回音频元素
  useEffect(() => {
    if (audioRef.current) audioRef.current.volume = settings.volume;
  }, [settings.volume]);
  useEffect(() => {
    if (audioRef.current) audioRef.current.playbackRate = settings.rate;
  }, [settings.rate]);

  // ── 睡眠定时器（按时间戳算，窗口最小化被节流也精确） ──
  useEffect(() => {
    if (sleepDeadline === null) {
      setSleepLeft(null);
      return;
    }
    const tick = () => {
      const left = Math.round((sleepDeadline - Date.now()) / 1000);
      if (left <= 0) {
        const a = audioRef.current;
        if (a) a.pause();
        setPlaying(false);
        setSleepDeadline(null);
        setSleepLeft(null);
        toast.ok('睡眠定时到，已暂停');
      } else {
        setSleepLeft(left);
      }
    };
    tick();
    const t = setInterval(tick, 1000);
    return () => clearInterval(t);
  }, [sleepDeadline]);

  // ── 导入（dialog 取文件夹 → 后端 fs::copy） ───────────────
  const doImport = useCallback(async () => {
    let picked: string | null = null;
    try {
      picked = await open({ directory: true, title: '选择有声书文件夹（递归扫描音频文件）' });
    } catch (e) {
      toast.warn(e instanceof Error ? e.message : String(e));
      return;
    }
    // 用户取消 = null，不是错误
    if (picked == null) return;
    setImporting(true);
    try {
      const row = await invoke<AudiobookRow>('import_audiobook_folder', { folder: picked });
      toast.ok(`已导入《${row.title}》· ${row.chapter_count} 章`);
      await loadBooks();
    } catch (e) {
      toast.warn(e instanceof Error ? e.message : String(e));
    } finally {
      setImporting(false);
    }
  }, [loadBooks]);

  // ── LibriVox 搜索 / 导入 ────────────────────────────────
  const doLvSearch = useCallback(async () => {
    setLvLoading(true);
    setLvErr('');
    setLvItems(null);
    try {
      const items = (await invoke<LibriVoxSearchItem[]>('librivox_search', { query: lvQuery, limit: 30 })) ?? [];
      setLvItems(items);
    } catch (e) {
      setLvItems([]);
      setLvErr(e instanceof Error ? e.message : String(e));
    } finally {
      setLvLoading(false);
    }
  }, [lvQuery]);

  const doLvImport = useCallback(
    async (item: LibriVoxSearchItem) => {
      setLvImportingId(item.librivox_id);
      try {
        const row = await invoke<AudiobookRow>('librivox_import', {
          req: { librivox_id: item.librivox_id, title: item.title, author: item.author },
        });
        toast.ok(`已加入《${row.title}》（远程，仅存链接）`);
        await loadBooks();
      } catch (e) {
        toast.warn(e instanceof Error ? e.message : String(e));
      } finally {
        setLvImportingId(null);
      }
    },
    [loadBooks],
  );

  // ── 删除 / 改名 ─────────────────────────────────────────
  const doRemove = useCallback(
    async (book: AudiobookRow) => {
      const ok = window.confirm(
        `确定删除《${book.title}》？${book.source === 'local' ? '本地音频文件也会一并删除，且不可恢复。' : '远程记录会被移除（音频不在本机）。'}`,
      );
      if (!ok) return;
      try {
        await invoke('remove_audiobook', { id: book.id });
        toast.ok('已删除');
        if (openId === book.id) closeBook();
        await loadBooks();
      } catch (e) {
        toast.warn(e instanceof Error ? e.message : String(e));
      }
    },
    [openId, closeBook, loadBooks],
  );

  const startRename = useCallback(
    (book: AudiobookRow) => {
      setEditingId(book.id);
      setEditingTitle(book.title);
    },
    [],
  );

  const commitRename = useCallback(
    async (book: AudiobookRow) => {
      const t = editingTitle.trim();
      setEditingId(null);
      if (!t || t === book.title) return;
      try {
        await invoke('rename_audiobook', { id: book.id, title: t });
        setBooks((prev) => (prev ? prev.map((b) => (b.id === book.id ? { ...b, title: t } : b)) : prev));
        toast.ok('已改名');
      } catch (e) {
        toast.warn(e instanceof Error ? e.message : String(e));
      }
    },
    [editingTitle],
  );

  // ── 渲染 ────────────────────────────────────────────────
  const fmtDate = (ms: number) => {
    const d = new Date(ms);
    const p = (n: number) => String(n).padStart(2, '0');
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
  };

  const playerBar = currentChapter && (
    <div
      style={{
        position: 'sticky',
        top: 0,
        zIndex: 5,
        background: C.card,
        border: `1px solid ${C.line}`,
        borderRadius: 12,
        padding: 12,
        marginBottom: 14,
        backdropFilter: 'blur(6px)',
      }}
    >
      <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
        <Btn kind="primary" onClick={toggle} disabled={loading} title={playing ? '暂停' : '播放'}>
          {loading ? '加载中…' : playing ? '⏸ 暂停' : '▶ 播放'}
        </Btn>
        <Btn kind="ghost" onClick={() => stepChapter(-1)} title="上一章">⏮</Btn>
        <Btn kind="ghost" onClick={() => stepChapter(1)} title="下一章">⏭</Btn>
        <div style={{ flex: 1, minWidth: 0 }}>
          <div style={{ color: C.txt, fontWeight: 600, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
            {currentChapter.title}
          </div>
          <div style={{ color: C.dim, fontSize: 12 }}>
            第 {currentChapter.index_no + 1} 章 · {currentChapter.local_path ? '本地' : '远程'}
          </div>
        </div>
        {err && (
          <Tag color={C.red} title={err.hint}>
            {err.err}
          </Tag>
        )}
      </div>

      {/* 进度条 */}
      <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
        <span style={{ color: C.dim, fontSize: 12, width: 52, textAlign: 'right' }}>{fmtClock(curMs)}</span>
        <input
          type="range"
          min={0}
          max={durMs > 0 ? durMs : curMs + 1}
          step={500}
          value={Math.min(curMs, durMs > 0 ? durMs : curMs)}
          onChange={(e) => {
            setSeeking(true);
            seekTo(Number(e.target.value));
          }}
          onMouseUp={() => setSeeking(false)}
          onTouchEnd={() => setSeeking(false)}
          disabled={durMs <= 0}
          style={{ flex: 1, accentColor: C.cyan }}
        />
        <span style={{ color: C.dim, fontSize: 12, width: 52 }}>{durMs > 0 ? fmtClock(durMs) : '未知时长'}</span>
      </div>

      <div style={{ display: 'flex', alignItems: 'center', gap: 12, marginTop: 10, flexWrap: 'wrap' }}>
        {/* 音量 */}
        <label style={{ display: 'flex', alignItems: 'center', gap: 6, color: C.dim, fontSize: 12 }}>
          音量
          <input
            type="range"
            min={0}
            max={1}
            step={0.05}
            value={settings.volume}
            onChange={(e) => persistSettings({ ...settings, volume: Number(e.target.value) })}
            style={{ width: 90, accentColor: C.cyan }}
          />
        </label>
        {/* 倍速 */}
        <label style={{ display: 'flex', alignItems: 'center', gap: 6, color: C.dim, fontSize: 12 }}>
          倍速
          <select
            value={settings.rate}
            onChange={(e) => persistSettings({ ...settings, rate: Number(e.target.value) })}
            style={{ background: C.bg, color: C.txt, border: `1px solid ${C.line}`, borderRadius: 6, padding: '2px 6px' }}
          >
            {RATES.map((r) => (
              <option key={r} value={r}>
                {r}x
              </option>
            ))}
          </select>
        </label>
        {/* 续播开关 */}
        <label style={{ display: 'flex', alignItems: 'center', gap: 6, color: C.dim, fontSize: 12, cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={settings.resume}
            onChange={(e) => persistSettings({ ...settings, resume: e.target.checked })}
          />
          续播
        </label>
        {/* 连播 */}
        <label style={{ display: 'flex', alignItems: 'center', gap: 6, color: C.dim, fontSize: 12, cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={settings.autoNext}
            onChange={(e) => persistSettings({ ...settings, autoNext: e.target.checked })}
          />
          连播
        </label>
        {/* 睡眠定时 */}
        <label style={{ display: 'flex', alignItems: 'center', gap: 6, color: C.dim, fontSize: 12 }}>
          睡眠
          <select
            value={sleepDeadline === null ? 0 : sleepLeft ?? 0}
            onChange={(e) => {
              const m = Number(e.target.value);
              setSleepDeadline(m === 0 ? null : Date.now() + m * 60_000);
            }}
            style={{ background: C.bg, color: C.txt, border: `1px solid ${C.line}`, borderRadius: 6, padding: '2px 6px' }}
          >
            <option value={0}>关</option>
            {SLEEP_MINUTES.map((m) => (
              <option key={m} value={m}>
                {m} 分
              </option>
            ))}
          </select>
        </label>
      </div>

      {err && (
        <div style={{ marginTop: 10 }}>
          <Note kind="bad">{err.err}：{err.hint}</Note>
        </div>
      )}
    </div>
  );

  // ── 书架视图 ──
  const shelfView = (
    <div>
      <SectionTitle
        sub="导入本机音频文件夹（递归扫描），本地播放、续播、可听 LibriVox 公有领域有声书（仅存链接）。"
        right={
          <div style={{ display: 'flex', gap: 8 }}>
            <Btn kind={lvMode ? 'ghost' : 'plain'} onClick={() => setLvMode((v) => !v)} title="LibriVox 目录">
              🌐 LibriVox
            </Btn>
            <Btn kind="primary" onClick={() => void doImport()} disabled={importing} title="导入本机文件夹">
              {importing ? '导入中…' : '+ 导入文件夹'}
            </Btn>
          </div>
        }
      >
        有声书书架
      </SectionTitle>

      {/* ★ v4.145.0：本机收听统计（事实流水，不联网） */}
      {playStats && (
        <div style={{ display: 'flex', gap: 18, flexWrap: 'wrap', margin: '12px 0 4px', color: C.dim, fontSize: 12 }}>
          <span>累计收听 <b style={{ color: C.txt }}>{playStats.total_plays}</b> 次</span>
          <span>近 7 日 <b style={{ color: C.cyan }}>{playStats.plays_last7}</b> 次</span>
          <span>前 7 日 <b style={{ color: C.txt }}>{playStats.plays_prev7}</b> 次</span>
          {playStats.last_played_at > 0 && (
            <span>最近收听 <b style={{ color: C.txt }}>{new Date(playStats.last_played_at).toLocaleString('zh-CN')}</b></span>
          )}
        </div>
      )}

      {/* ★ v4.150.0：列表式最近收听（统一 media_plays 流水） */}
      <div style={{ marginTop: 8 }}>
        <PlayHistoryList kind="abook" limit={6} compact onReplay={replayAbook} />
      </div>

      {lvMode ? (
        <div style={{ marginTop: 14 }}>
          <div style={{ display: 'flex', gap: 8, marginBottom: 12 }}>
            <input
              value={lvQuery}
              onChange={(e) => setLvQuery(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && void doLvSearch()}
              placeholder="搜书名 / 作者（留空 = 最新书目）"
              style={{
                flex: 1,
                background: C.bg,
                color: C.txt,
                border: `1px solid ${C.line}`,
                borderRadius: 8,
                padding: '8px 10px',
              }}
            />
            <Btn kind="primary" onClick={() => void doLvSearch()} disabled={lvLoading}>
              {lvLoading ? '搜索中…' : '搜索'}
            </Btn>
          </div>
          <div style={{ marginBottom: 12 }}>
            <Note>
              LibriVox 是公有领域有声书库。本机只存元数据与章节直链，**不下载音频**；若在线音频在本机不可达（archive.org 被网络限制），界面会如实提示并可到官网收听。
            </Note>
          </div>
          {lvItems === null && lvLoading && <Skeleton rows={3} />}
          {lvErr !== '' && <LoadFailed what="LibriVox 搜索" err={lvErr} onRetry={() => void doLvSearch()} />}
          {lvItems !== null && lvErr === '' && lvItems.length === 0 && (
            <Empty icon="🔍" title="没有搜到书目" desc="换个关键词，或留空拉取最新书目。" />
          )}
          {lvItems !== null && lvErr === '' && lvItems.length > 0 && (
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(240px, 1fr))', gap: 12 }}>
              {lvItems.map((it) => (
                <Card key={it.librivox_id} pad={12}>
                  <div style={{ fontWeight: 600, color: C.txt, marginBottom: 4 }}>{it.title}</div>
                  <div style={{ color: C.dim, fontSize: 12, marginBottom: 6 }}>{it.author}</div>
                  {it.totaltime && (
                    <div style={{ marginBottom: 8 }}>
                      <Tag color={C.cyan}>时长 {it.totaltime}</Tag>
                    </div>
                  )}
                  <div style={{ display: 'flex', gap: 8, marginTop: 8 }}>
                    {it.url_librivox && (
                      <a href={it.url_librivox} target="_blank" rel="noreferrer" style={{ color: C.blue, fontSize: 12 }}>
                        官网
                      </a>
                    )}
                    <Btn
                      kind="ghost"
                      onClick={() => void doLvImport(it)}
                      disabled={lvImportingId === it.librivox_id}
                      title="加入书架（仅存链接）"
                    >
                      {lvImportingId === it.librivox_id ? '加入中…' : '加入书架'}
                    </Btn>
                  </div>
                </Card>
              ))}
            </div>
          )}
        </div>
      ) : (
        <div style={{ marginTop: 14 }}>
          {books === null && booksErr === '' && <Skeleton rows={3} />}
          {booksErr !== '' && <LoadFailed what="有声书书架" err={booksErr} onRetry={() => void loadBooks()} />}
          {books !== null && booksErr === '' && books.length === 0 && (
            <Empty
              icon="🎧"
              title="书架还是空的"
              desc="点右上角「+ 导入文件夹」选择本机的有声书目录（会递归扫描里面的音频文件）。"
              action={
                <Btn kind="primary" onClick={() => void doImport()} disabled={importing}>
                  {importing ? '导入中…' : '+ 导入文件夹'}
                </Btn>
              }
            />
          )}
          {books !== null && booksErr === '' && books.length > 0 && (
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fill, minmax(260px, 1fr))', gap: 12 }}>
              {books.map((b) => (
                <Card key={b.id} pad={14}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 8 }}>
                    {editingId === b.id ? (
                      <input
                        autoFocus
                        value={editingTitle}
                        onChange={(e) => setEditingTitle(e.target.value)}
                        onBlur={() => void commitRename(b)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') void commitRename(b);
                          if (e.key === 'Escape') setEditingId(null);
                        }}
                        style={{
                          flex: 1,
                          background: C.bg,
                          color: C.txt,
                          border: `1px solid ${C.line2}`,
                          borderRadius: 6,
                          padding: '4px 8px',
                        }}
                      />
                    ) : (
                      <div
                        style={{ fontWeight: 600, color: C.txt, fontSize: 15, lineHeight: 1.4, flex: 1 }}
                        onDoubleClick={() => startRename(b)}
                        title="双击改名"
                      >
                        {b.title}
                      </div>
                    )}
                    <Tag color={b.source === 'local' ? C.green : C.purple} solid={false}>
                      {b.source === 'local' ? '本地' : 'LibriVox'}
                    </Tag>
                  </div>
                  <div style={{ color: C.dim, fontSize: 12, margin: '6px 0' }}>{b.author ?? '佚名'}</div>
                  <div style={{ color: C.dim2, fontSize: 12, marginBottom: 10 }}>
                    {b.chapter_count} 章 · 入库 {fmtDate(b.created_at)}
                  </div>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <Btn kind="primary" onClick={() => void openBook(b.id)}>
                      打开
                    </Btn>
                    <Btn kind="ghost" onClick={() => startRename(b)} title="改名">
                      改名
                    </Btn>
                    <Btn kind="danger" onClick={() => void doRemove(b)} title="删除">
                      删除
                    </Btn>
                  </div>
                </Card>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  );

  // ── 章节阅读视图 ──
  const readerView = openId && (
    <div>
      <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 12 }}>
        <Btn kind="ghost" onClick={closeBook}>
          ← 返回书架
        </Btn>
        <div style={{ flex: 1, minWidth: 0 }}>
          {(() => {
            const b = books?.find((x) => x.id === openId);
            return b ? (
              <div>
                <div style={{ fontWeight: 700, color: C.txt, fontSize: 16 }}>{b.title}</div>
                <div style={{ color: C.dim, fontSize: 12 }}>
                  {b.author ?? '佚名'} · {b.chapter_count} 章
                  {b.url && (
                    <a href={b.url} target="_blank" rel="noreferrer" style={{ marginLeft: 8, color: C.blue }}>
                      官网
                    </a>
                  )}
                </div>
              </div>
            ) : null;
          })()}
        </div>
      </div>

      {playerBar}

      {chapters === null && chaptersErr === '' && <Skeleton rows={4} />}
      {chaptersErr !== '' && <LoadFailed what="章节列表" err={chaptersErr} onRetry={() => void openBook(openId)} />}
      {chapters !== null && chaptersErr === '' && chapters.length === 0 && (
        <Empty icon="📚" title="这本书没有章节" desc="本地书可能导入失败；远程书可能该条目没有可用音频。" />
      )}
      {chapters !== null && chaptersErr === '' && chapters.length > 0 && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
          {chapters.map((ch) => {
            const pct = chapterPct(ch.position_ms, ch.duration_ms);
            const isCur = ch.id === currentChapterId;
            return (
              <div
                key={ch.id}
                onClick={() => (isCur ? toggle() : void play(ch))}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 12,
                  padding: '10px 12px',
                  borderRadius: 10,
                  border: `1px solid ${isCur ? C.line2 : C.line}`,
                  background: isCur ? C.card2 : C.card,
                  cursor: 'pointer',
                }}
              >
                <span style={{ color: isCur && playing ? C.cyan : C.dim, fontSize: 16, width: 22, textAlign: 'center' }}>
                  {isCur && playing ? '♪' : ch.index_no + 1}
                </span>
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div
                    style={{
                      color: C.txt,
                      whiteSpace: 'nowrap',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                    }}
                  >
                    {ch.title}
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginTop: 4 }}>
                    <span style={{ color: C.dim, fontSize: 11 }}>
                      {ch.local_path ? '本地' : ch.url ? '远程' : '无音频'}
                      {ch.duration_ms ? ` · ${fmtClock(ch.duration_ms)}` : ' · 未知时长'}
                    </span>
                    {pct != null && pct > 0 && (
                      <div style={{ flex: 1, maxWidth: 160, height: 4, background: C.line, borderRadius: 2, overflow: 'hidden' }}>
                        <div style={{ width: `${pct}%`, height: '100%', background: C.cyan }} />
                      </div>
                    )}
                  </div>
                </div>
                <span style={{ color: C.dim2, fontSize: 11 }}>
                  {pct != null && pct > 0 ? `${pct}%` : ''}
                </span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );

  return (
    <div style={{ padding: '4px 2px' }}>
      {/* 单个隐藏的音频元素：所有章节共用一个播放器实例 */}
      <audio ref={audioRef} preload="metadata" style={{ display: 'none' }} />
      {openId ? readerView : shelfView}
    </div>
  );
}
