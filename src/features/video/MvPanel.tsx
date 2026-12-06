// ★ v4.97.0（B3 本地 MV）本地视频播放器 —— 导入本机视频文件，本地播放
//
// ══════════════════════════════════════════════════════════════
// ★★ 改动前必读的三条（都是踩过或差点踩的坑）★★
//
// 1. **字节永远不过 IPC。**
//    Tauri v2 的 invoke 载荷整体走 JSON.stringify（tauri scripts/process-ipc-message-fn.js：
//    replacer 把 Uint8Array `Array.from` 展开成数字数组）—— 几百 MB 的视频会
//    序列化成上 GB 的 JSON 字符串，直接炸内存。所以导入通道是
//    「dialog 插件 open() 取**路径** → 后端 import_video_path → fs::copy」，
//    本文件只传路径字符串。同理播放也不走 base64 data URL（内存膨胀 33% 且
//    Chromium 不对 data: 媒体发 range 请求，进度条拖不动），走 asset 协议：
//    convertFileSrc(绝对路径) → WebView2 直接读盘。
//
// 2. **CSP 必须放行 asset 协议（已配，别删）。**
//    tauri.conf.json 的 media-src 含 `asset: http://asset.localhost`；
//    assetProtocol.enable = true 且 scope 只开 $APPLOCALDATA/**（不开全盘）。
//
// 3. **失败必须分类到人能看懂。**
//    HTMLMediaElement 只给一个 1~4 的错误码，直接显示「播放失败」等于没说。
//    本文件把 4 个码 + 加载超时 + autoplay 拦截分别翻成具体原因与下一步动作。
//
// ★ 边界：只做**本地文件**。不抓取、不解析任何在线视频源
//   （B 站 / 腾讯视频 / YouTube / 抖音一律不做，docs/24 · B3 一级红线）。
//
// ★ 诚实口径（两条，都是「界面在说谎」纪律的直接应用）：
//   · duration_secs 为 NULL = 还没播过、没拿到元数据 → 显示「未知时长」，
//     **绝不显示 0 秒**冒充已知；
//   · 清晰度只有一档（就是导入文件本身的分辨率），不虚构多档切换入口。
//
// ★ 存储口径：视频字节落 %LOCALAPPDATA%\com.brickdeck.app\video\<id>.<ext>，
//   **不在 brickdeck.db 备份里**（库只存元数据 + 相对文件名）。换机/重装时
//   要把 video/ 目录连同 .db 一起复制，界面底部有常驻说明。
// ══════════════════════════════════════════════════════════════

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import { Btn, Card, Empty, LoadFailed, Note, SectionTitle, Skeleton, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import { PlayHistoryList } from '../media/PlayHistoryList';
import { recordMediaPlay, type MediaPlay } from '../media/mediaApi';
import { toast } from '../../design/toast';
import { readLocal, writeLocal } from '../../design/localStore';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
// ★ v4.149.0：在线 MV（酷狗官方公开接口，只在线播放不落盘）
import { OnlineMvSection } from './OnlineMvSection';

// ── 类型 ────────────────────────────────────────────────────────
/** 一行视频（字段与后端 VideoRow 的 snake_case 序列化一一对应） */
export interface VideoItem {
  id: string;
  title: string;
  mime: string;
  size_bytes: number;
  /** 总时长（秒）。null = 还没播过、没拿到元数据 → 界面显示「未知时长」 */
  duration_secs: number | null;
  /** 续播位置（秒） */
  position_secs: number;
  favorite: boolean;
  created_at: number;
  updated_at: number;
}

/** 播放偏好（体量极小，走 localStorage；进度与元数据在 SQLite） */
interface MvSettings {
  volume: number;
  rate: number;
  /** 是否记住并恢复播放位置 */
  resume: boolean;
  /** 仅听声音：隐藏画面，声音继续（省显卡/省电，挂着听个响） */
  audioOnly: boolean;
  /** 播完自动下一部 */
  autoNext: boolean;
}

const K = 'brickdeck.mv.v1';
const DEF: MvSettings = {
  volume: 0.8,
  rate: 1,
  resume: true,
  audioOnly: false,
  autoNext: false,
};

const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));

function validate(o: unknown): MvSettings | null {
  if (typeof o !== 'object' || o === null) return null;
  const r = o as Record<string, unknown>;
  return {
    volume: typeof r.volume === 'number' && Number.isFinite(r.volume) ? clamp(r.volume, 0, 1) : DEF.volume,
    rate: typeof r.rate === 'number' && Number.isFinite(r.rate) ? clamp(r.rate, 0.5, 2) : DEF.rate,
    resume: typeof r.resume === 'boolean' ? r.resume : DEF.resume,
    audioOnly: typeof r.audioOnly === 'boolean' ? r.audioOnly : DEF.audioOnly,
    autoNext: typeof r.autoNext === 'boolean' ? r.autoNext : DEF.autoNext,
  };
}

// ── 常量 ────────────────────────────────────────────────────────
/** 加载超时：有些失效文件既不报错也不响应，事件永远不触发。
 *  没有这个兜底，界面就会永远停在「加载中」—— 同样是「界面在说谎」。 */
const LOAD_TIMEOUT_MS = 20_000;

/** 续播起播阈值：短于 5 秒就当没看过；长于「总长-5 秒」说明已经看完了 */
const RESUME_MIN_SEC = 5;

/** 进度回写节流（毫秒）。timeupdate 每秒触发多次，每次都写库太吵 */
const PROGRESS_THROTTLE_MS = 5_000;

/** 倍速档位 */
const RATES = [0.5, 0.75, 1, 1.25, 1.5, 2];

/** 睡眠定时档位（分钟） */
const SLEEP_MINUTES = [15, 30, 45, 60, 90];

/** dialog 过滤器的扩展名（与后端 VIDEO_EXTS 白名单一致；
 *  不在表内的后端会回落 mp4，这里照实列，别把用户能选的范围写窄了） */
const IMPORT_EXTS = ['mp4', 'mkv', 'webm', 'mov', 'm4v', 'avi', 'flv', 'wmv', 'ts', '3gp'];

/** 秒 → mm:ss（超过 1 小时 h:mm:ss）。NaN/负数 → '--:--'（绝不显示 00:00 冒充已知） */
const fmtTime = (s: number | null | undefined): string => {
  if (s == null || !Number.isFinite(s) || s < 0) return '--:--';
  const t = Math.floor(s);
  const h = Math.floor(t / 3600);
  const m = Math.floor((t % 3600) / 60);
  const sec = t % 60;
  const mm = String(m).padStart(2, '0');
  const ss = String(sec).padStart(2, '0');
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
};

/** 字节 → 人话（KB/MB/GiB，二进制单位，与资源管理器一致） */
const fmtBytes = (n: number): string => {
  if (!Number.isFinite(n) || n < 0) return '大小未知';
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  return `${(n / 1024 / 1024 / 1024).toFixed(2)} GiB`;
};

/** epoch 毫秒 → YYYY-MM-DD（本地时区） */
const fmtDate = (ms: number): string => {
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
};

/** 秒 → mm:ss（睡眠倒计时用；>1 小时带小时） */
const fmtSleep = (sec: number | null): string => {
  if (sec === null) return '';
  const h = Math.floor(sec / 3600);
  const m = Math.floor((sec % 3600) / 60);
  const s = sec % 60;
  const mm = String(m).padStart(2, '0');
  const ss = String(s).padStart(2, '0');
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
};

/** 把 MediaError.code 翻成人能看懂的原因 + 下一步（★ 见文件头第 3 条）。
 *  与音乐版同族，但措辞全部换成视频口径（本地文件没有「直链过期」一说）。 */
function describeVideoError(code: number | null, src: string): { err: string; hint: string } {
  switch (code) {
    case 1:
      return {
        err: '加载被中止',
        hint: '通常是切换了视频或加载被取消。再点一次播放即可。',
      };
    case 2:
      return {
        err: '网络错误',
        hint: '播放本地文件不该出现网络错误。如果刚换过视频文件的位置，重新导入一次。',
      };
    case 3:
      return {
        err: '视频解码失败 —— 格式不支持或文件损坏',
        hint:
          '这个文件浏览器解不动。常见原因：① 编码/容器太新（如 HEVC 10bit，本机 WebView2 可能不带解码器）；② 文件本身损坏。可以先用格式工具转成 H.264 + MP4 再导入。',
      };
    case 4:
      return {
        err: '视频源无法加载 —— 文件不见了或格式不被支持',
        hint:
          '最常见的原因：① 文件被外部移动/删除了（可以删掉这条记录重新导入）；② 容器格式不被 WebView2 支持（MKV/FLV/WMV 在部分 Windows 上播不了，建议转 MP4/WebM）。',
      };
    default:
      return {
        err: '播放失败（未知原因）',
        hint: `浏览器没有给出具体错误码。当前播放地址：${src}`,
      };
  }
}

// ── 面板 ────────────────────────────────────────────────────────
export function MvPanel() {
  // ★ v4.149.0：二级视图切换（本地 MV / 在线 MV）。在线用酷狗官方公开接口，
  //   只在用户主动切过去时才挂载联网组件，本地视图的默认行为完全不变。
  const [subView, setSubView] = useState<'local' | 'online'>('local');

  // 列表三态：items=null 且 listErr='' = 加载中；listErr 非空 = 读取失败（可重试）；
  // items=[] = 合法空结果（还没导入过）。三者绝不清一色成「没有视频」。
  const [items, setItems] = useState<VideoItem[] | null>(null);
  const [listErr, setListErr] = useState('');
  const [importing, setImporting] = useState(false);
  /** 批量导入里失败的条目（路径 + 原因），常驻显示，不走 toast 一闪而过 */
  const [importFails, setImportFails] = useState<{ path: string; why: string }[]>([]);

  const [settings, setSettings] = useState<MvSettings>(DEF);
  const settingsRef = useRef<MvSettings>(DEF);
  settingsRef.current = settings;
  const persistSettings = useCallback((next: MvSettings) => {
    setSettings(next);
    settingsRef.current = next;
    writeLocal(K, next);
  }, []);

  const [currentId, setCurrentId] = useState<string | null>(null);
  const [playing, setPlaying] = useState(false);
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState<{ err: string; hint: string } | null>(null);
  const [dur, setDur] = useState(0);
  const [cur, setCur] = useState(0);
  const [seeking, setSeeking] = useState(false);
  /** 全屏中（浏览器 fullscreenchange 驱动，用于把视频撑满视口） */
  const [fsActive, setFsActive] = useState(false);

  const videoRef = useRef<HTMLVideoElement | null>(null);
  const fsWrapRef = useRef<HTMLDivElement | null>(null);
  /** 等 loadedmetadata 之后再 seek 的目标秒数（续播用） */
  const pendingSeekRef = useRef<number | null>(null);
  /** 加载超时定时器 */
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** 上次进度回写的时间戳（节流） */
  const lastWriteRef = useRef(0);
  /** 当前播放的视频 id（供清理函数读最新值，避免闭包读到旧值） */
  const curIdRef = useRef<string | null>(null);
  curIdRef.current = currentId;
  /** 当前已知总时长（供清理函数回写；0 = 还没拿到元数据） */
  const durRef = useRef(0);
  durRef.current = dur;

  /** ★ v4.93.0（M3）睡眠定时器：存**截止时间戳**而不是剩余秒数 ——
   *  窗口最小化时 setInterval 会被浏览器节流（可能几十秒才走一次），
   *  若用「每秒减一」的倒计时会越走越慢、明显不准；按时间戳算则随时恢复都精确。 */
  const [sleepDeadline, setSleepDeadline] = useState<number | null>(null);
  const [sleepLeft, setSleepLeft] = useState<number | null>(null);

  const [q, setQ] = useState('');
  const [favOnly, setFavOnly] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  // ★ v4.150.0：本地 MV 也写统一播放记录
  const [historyKey, setHistoryKey] = useState(0);
  const recordedMv = useRef('');
  const [editingTitle, setEditingTitle] = useState('');

  // ── 载入偏好 ────────────────────────────────────────────────
  useEffect(() => {
    setSettings(readLocal(K, DEF, validate));
  }, []);

  // 卸载时清定时器 + 落最后一次进度（切页签 = 面板卸载，位置不能丢）
  useEffect(
    () => () => {
      if (timerRef.current) clearTimeout(timerRef.current);
      const v = videoRef.current;
      const id = curIdRef.current;
      if (v && id && !v.paused && v.currentTime > 0) {
        void invoke('set_video_progress', {
          id,
          positionSecs: v.currentTime,
          durationSecs: durRef.current > 0 ? durRef.current : null,
        }).catch(() => {});
      }
    },
    [],
  );

  // ── 列表加载（三态纪律）────────────────────────────────────
  const load = useCallback(async () => {
    setListErr('');
    setItems(null);
    try {
      const rows = (await invoke<VideoItem[]>('list_videos')) ?? [];
      setItems(rows);
    } catch (e) {
      // 🔴 读取失败 ≠ 没有视频：失败态带原因 + 重试，绝不回落成空列表
      setItems([]);
      setListErr(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  // ── 导入（dialog 取路径 → 后端 fs::copy）────────────────────
  const doImport = useCallback(async () => {
    let picked: string | string[] | null = null;
    try {
      picked = await open({
        multiple: true,
        // ★ 只列视频扩展名（与后端白名单一致）。不过滤也行 —— 后端会拒绝
        //   不认识的容器，这里过滤只是少让用户选到 .txt。
        filters: [{ name: '视频', extensions: IMPORT_EXTS }],
      });
    } catch (e) {
      setImportFails([{ path: '（打开文件选择框失败）', why: e instanceof Error ? e.message : String(e) }]);
      return;
    }
    // 用户取消 = null，不是错误，不弹提示吓人
    if (picked == null) return;
    const paths = Array.isArray(picked) ? picked : [picked];
    if (paths.length === 0) return;

    setImporting(true);
    setImportFails([]);
    const fails: { path: string; why: string }[] = [];
    let ok = 0;
    for (const p of paths) {
      try {
        await invoke<VideoItem>('import_video_path', { path: p });
        ok++;
      } catch (e) {
        // 单条失败不中断批量：剩下的照常导，失败的在下面列出来
        fails.push({ path: p, why: e instanceof Error ? e.message : String(e) });
      }
    }
    setImporting(false);
    setImportFails(fails);
    await load();
    if (ok > 0) toast.ok(`已导入 ${ok} 个视频${fails.length ? `，${fails.length} 个失败` : ''}`);
    if (ok === 0 && fails.length === 0) toast.warn('没有导入任何视频');
  }, [load]);

  // ── 进度回写（节流；失败静默，下次 timeupdate 还会再写）──────
  const writeProgress = useCallback((id: string, pos: number, d: number, force = false) => {
    const now = Date.now();
    if (!force && now - lastWriteRef.current < PROGRESS_THROTTLE_MS) return;
    lastWriteRef.current = now;
    void invoke('set_video_progress', {
      id,
      positionSecs: Number.isFinite(pos) && pos > 0 ? pos : 0,
      durationSecs: Number.isFinite(d) && d > 0 ? d : null,
    }).catch(() => {
      // 记不上不影响播（用户资产级别的丢失由 pause/ended/unmount 的 force 写兜底）
    });
  }, []);

  /** 本地 patch 一行（导入/删除/回写后同步列表，不整表重拉） */
  const patchItem = useCallback((id: string, patch: Partial<VideoItem>) => {
    setItems((prev) => (prev ? prev.map((v) => (v.id === id ? { ...v, ...patch } : v)) : prev));
  }, []);

  // ── 播放 ────────────────────────────────────────────────────
  const play = useCallback(
    async (item: VideoItem, opts?: { fromStart?: boolean }) => {
      const v = videoRef.current;
      if (!v) return;
      // 换视频前把上一个的进度落盘（不等节流）
      const prevId = curIdRef.current;
      if (prevId && prevId !== item.id && v.currentTime > 0) {
        writeProgress(prevId, v.currentTime, durRef.current, true);
      }

      setErr(null);
      setLoading(true);
      setCur(0);
      setDur(0);
      if (timerRef.current) clearTimeout(timerRef.current);
      timerRef.current = setTimeout(() => {
        // 到点还没拿到元数据 = 既不成功也不报错，必须自己判死
        if (v.readyState < 1) {
          setLoading(false);
          setPlaying(false);
          setErr({
            err: `加载超时（${LOAD_TIMEOUT_MS / 1000} 秒没响应）`,
            hint: '这个文件既不返回画面也不报错。可能是文件损坏，或存放在读取很慢的位置（网络盘/移动硬盘）。',
          });
        }
      }, LOAD_TIMEOUT_MS);

      let abs: string;
      try {
        abs = await invoke<string>('get_video_path', { id: item.id });
      } catch (e) {
        setLoading(false);
        setPlaying(false);
        if (timerRef.current) clearTimeout(timerRef.current);
        setErr({
          err: '视频文件取不到',
          hint: e instanceof Error ? e.message : String(e),
        });
        return;
      }

      // 续播：上次看到哪儿就从哪儿继续（除非显式要求从头播）
      const saved = item.position_secs;
      const knownDur = item.duration_secs;
      pendingSeekRef.current =
        settingsRef.current.resume &&
        !opts?.fromStart &&
        saved > RESUME_MIN_SEC &&
        (knownDur == null || saved < knownDur - RESUME_MIN_SEC)
          ? saved
          : null;

      setCurrentId(item.id);
      v.src = convertFileSrc(abs);
      v.playbackRate = settingsRef.current.rate;
      v.volume = settingsRef.current.volume;
      v.play().catch((e: unknown) => {
        setLoading(false);
        setPlaying(false);
        const msg = e instanceof Error ? e.message : String(e);
        // NotAllowedError = 浏览器自动播放策略拦截（用户还没交互过）
        if (/NotAllowed|not allowed/i.test(msg)) {
          setErr({
            err: '浏览器拦截了自动播放',
            hint: '再点一次播放按钮即可 —— 这是浏览器的自动播放策略，需要你先有一次点击交互。',
          });
        } else {
          setErr({ err: `无法开始播放：${msg}`, hint: '请确认文件完好，或换一个视频试试。' });
        }
      });
    },
    [writeProgress],
  );

  // v4.153：本机 MV 历史可点回放。文件可能被移走，play() 会如实报「文件不见了」。
  const replayLocal = useCallback(
    (row: MediaPlay) => {
      if (row.kind !== 'video') return;
      const it = items?.find((v) => v.id === row.item_id) ?? {
        id: row.item_id,
        title: row.title,
        mime: '',
        size_bytes: 0,
        duration_secs: row.duration_secs || null,
        position_secs: row.position_secs,
        favorite: false,
        created_at: 0,
        updated_at: 0,
      };
      void play(it);
    },
    [items, play],
  );

  const current = useMemo(
    () => items?.find((v) => v.id === currentId) ?? null,
    [items, currentId],
  );
  const curIdx = current ? (items ?? []).findIndex((v) => v.id === current.id) : -1;

  const toggle = useCallback(() => {
    const v = videoRef.current;
    if (!v) return;
    if (!current) {
      setErr({ err: '还没有选中视频', hint: '在下面的列表里点一个视频，或先导入一个。' });
      return;
    }
    if (!v.src) {
      void play(current);
      return;
    }
    if (v.paused) {
      v.play().catch(() => undefined);
    } else {
      v.pause();
    }
  }, [current, play]);

  const seekTo = useCallback((sec: number) => {
    const v = videoRef.current;
    if (!v) return;
    try {
      v.currentTime = sec;
      setCur(sec);
    } catch {
      // 某些容器不支持 seek，忽略即可（不弹错吓人）
    }
  }, []);

  /** 上一部 / 下一部（按列表顺序，就是导入的倒序 = 最新在前） */
  const step = useCallback(
    (dir: 1 | -1) => {
      const list = items ?? [];
      if (list.length === 0) return;
      const i = curIdx < 0 ? 0 : (curIdx + dir + list.length) % list.length;
      void play(list[i]);
    },
    [curIdx, items, play],
  );

  // ── 视频元素事件 ────────────────────────────────────────────
  useEffect(() => {
    const v = videoRef.current;
    if (!v) return;
    const onLoaded = () => {
      setLoading(false);
      setErr(null);
      setDur(v.duration);
      // ★ 续播必须等元数据到手 —— 在那之前设 currentTime 会被浏览器忽略
      const pend = pendingSeekRef.current;
      if (pend != null) {
        if (Number.isFinite(v.duration) && pend < v.duration - RESUME_MIN_SEC) {
          try {
            v.currentTime = pend;
            setCur(pend);
          } catch {
            // 不支持 seek 就算了
          }
        }
        pendingSeekRef.current = null;
      }
    };
    const onTime = () => {
      if (!seeking) setCur(v.currentTime);
      // 节流回写（force=false）。id 用 ref 读最新值，避免闭包旧值
      const id = curIdRef.current;
      if (id && !v.paused) writeProgress(id, v.currentTime, v.duration);
    };
    const onPlay = () => {
      setPlaying(true);
      const id = curIdRef.current;
      if (!id || recordedMv.current === id) return;
      recordedMv.current = id;
      const it = (items ?? []).find((x) => x.id === id);
      if (!it) return;
      recordMediaPlay({
        kind: 'video',
        item_id: it.id,
        title: it.title,
        subtitle: '本机 MV',
        source: '本机',
        url: '',
        position_secs: Math.round(v.currentTime || 0),
        duration_secs: Number.isFinite(v.duration) ? Math.round(v.duration) : 0,
      })
        .then(() => setHistoryKey((k) => k + 1))
        .catch((e) => toast.warn(`播放记录未保存：${String(e)}`));
    };
    const onPause = () => {
      setPlaying(false);
      const id = curIdRef.current;
      // 暂停即落盘（不等节流）—— 用户很可能就此走开/切页签
      if (id) writeProgress(id, v.currentTime, v.duration, true);
    };
    const onError = () => {
      setLoading(false);
      setPlaying(false);
      if (timerRef.current) clearTimeout(timerRef.current);
      const code = v.error ? v.error.code : null;
      setErr(describeVideoError(code, v.currentSrc || v.src));
    };
    const onWaiting = () => setLoading(true);
    const onPlaying = () => {
      setLoading(false);
      setErr(null);
    };
    const onEnded = () => {
      const id = curIdRef.current;
      // 看完了：位置归零（下次从头播），「看到 mm:ss」标记一并消失
      if (id) writeProgress(id, 0, v.duration, true);
      if (id) patchItem(id, { position_secs: 0, duration_secs: Number.isFinite(v.duration) ? v.duration : null });
      setCur(0);
      setPlaying(false);
      // 连播：自动接下一部（没开就停在这儿，不偷偷播）
      if (settingsRef.current.autoNext) {
        const list = items ?? [];
        if (list.length > 0) {
          const i = curIdx < 0 ? 0 : (curIdx + 1) % list.length;
          void play(list[i]);
        }
      }
    };
    v.addEventListener('loadedmetadata', onLoaded);
    v.addEventListener('durationchange', onLoaded);
    v.addEventListener('timeupdate', onTime);
    v.addEventListener('play', onPlay);
    v.addEventListener('pause', onPause);
    v.addEventListener('error', onError);
    v.addEventListener('waiting', onWaiting);
    v.addEventListener('playing', onPlaying);
    v.addEventListener('ended', onEnded);
    return () => {
      v.removeEventListener('loadedmetadata', onLoaded);
      v.removeEventListener('durationchange', onLoaded);
      v.removeEventListener('timeupdate', onTime);
      v.removeEventListener('play', onPlay);
      v.removeEventListener('pause', onPause);
      v.removeEventListener('error', onError);
      v.removeEventListener('waiting', onWaiting);
      v.removeEventListener('playing', onPlaying);
      v.removeEventListener('ended', onEnded);
    };
  }, [curIdx, items, patchItem, play, seeking, writeProgress]);

  // 音量 / 倍速写回视频元素
  useEffect(() => {
    if (videoRef.current) videoRef.current.volume = settings.volume;
  }, [settings.volume]);
  useEffect(() => {
    if (videoRef.current) videoRef.current.playbackRate = settings.rate;
  }, [settings.rate]);

  // ── 睡眠定时器 ──────────────────────────────────────────────
  // 到点自动暂停（不是关软件）。挂着看/听着睡着了自动停 —— 常见刚需。
  useEffect(() => {
    if (sleepDeadline === null) {
      setSleepLeft(null);
      return;
    }
    const tick = () => {
      const left = Math.round((sleepDeadline - Date.now()) / 1000);
      if (left <= 0) {
        const v = videoRef.current;
        if (v) v.pause();
        setPlaying(false);
        setSleepDeadline(null);
        setSleepLeft(null);
        toast.ok('睡眠定时器到点，已停止播放');
      } else {
        setSleepLeft(left);
      }
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  }, [sleepDeadline]);

  // ── 全屏状态跟踪 ────────────────────────────────────────────
  useEffect(() => {
    const onFs = () => setFsActive(document.fullscreenElement === fsWrapRef.current);
    document.addEventListener('fullscreenchange', onFs);
    return () => document.removeEventListener('fullscreenchange', onFs);
  }, []);

  const toggleFullscreen = useCallback(() => {
    const el = fsWrapRef.current;
    if (!el) return;
    if (document.fullscreenElement) {
      void document.exitFullscreen().catch(() => undefined);
    } else {
      el.requestFullscreen().catch((e: unknown) => {
        toast.err(`全屏失败：${e instanceof Error ? e.message : String(e)}`);
      });
    }
  }, []);

  // ── 键盘快捷键（仅本页挂载期间生效 —— App 只渲染当前页签的面板）──
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      // 正在输入框里打字时不抢键
      if (t && /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName)) return;
      const v = videoRef.current;
      switch (e.code) {
        case 'Space':
          e.preventDefault();
          toggle();
          break;
        case 'ArrowLeft':
          if (e.ctrlKey || e.metaKey) {
            e.preventDefault();
            step(-1);
          } else if (v && dur) {
            e.preventDefault();
            seekTo(Math.max(0, v.currentTime - 5));
          }
          break;
        case 'ArrowRight':
          if (e.ctrlKey || e.metaKey) {
            e.preventDefault();
            step(1);
          } else if (v && dur) {
            e.preventDefault();
            seekTo(Math.min(dur, v.currentTime + 5));
          }
          break;
        case 'ArrowUp':
          if (v) {
            e.preventDefault();
            persistSettings({ ...settingsRef.current, volume: clamp(settingsRef.current.volume + 0.05, 0, 1) });
          }
          break;
        case 'ArrowDown':
          if (v) {
            e.preventDefault();
            persistSettings({ ...settingsRef.current, volume: clamp(settingsRef.current.volume - 0.05, 0, 1) });
          }
          break;
        case 'KeyF':
          e.preventDefault();
          toggleFullscreen();
          break;
        case 'KeyM':
          e.preventDefault();
          persistSettings({ ...settingsRef.current, audioOnly: !settingsRef.current.audioOnly });
          break;
        default:
          break;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [persistSettings, seekTo, step, toggle, toggleFullscreen]);

  // ── 列表操作 ────────────────────────────────────────────────
  const toggleFav = useCallback(
    (item: VideoItem) => {
      const fav = !item.favorite;
      patchItem(item.id, { favorite: fav });
      void invoke('update_video', { req: { id: item.id, favorite: fav } }).catch((e: unknown) => {
        // 失败回滚本地状态（乐观更新的标准收尾）
        patchItem(item.id, { favorite: item.favorite });
        toast.err(`收藏状态没存上：${e instanceof Error ? e.message : String(e)}`);
      });
    },
    [patchItem],
  );

  const doRemove = useCallback(
    (item: VideoItem) => {
      // 若正在播的就是它，先停
      if (currentId === item.id && videoRef.current) {
        videoRef.current.pause();
        setPlaying(false);
        setCur(0);
        setDur(0);
        setCurrentId(null);
      }
      // 乐观移除，失败回滚
      const snapshot = items;
      setItems((prev) => (prev ? prev.filter((v) => v.id !== item.id) : prev));
      void invoke('remove_video', { id: item.id })
        .then(() => {
          toast.ok(`已删除「${item.title}」（你的原文件还在原处，需要可以再导入）`);
        })
        .catch((e: unknown) => {
          if (snapshot) setItems(snapshot);
          toast.err(`删除失败：${e instanceof Error ? e.message : String(e)}`);
        });
    },
    [currentId, items],
  );

  const commitRename = useCallback(() => {
    if (!editingId) return;
    const id = editingId;
    const name = editingTitle.trim();
    setEditingId(null);
    setEditingTitle('');
    if (!name) return; // 空名字 = 放弃修改（后端也会拒，这里直接当取消）
    const old = (items ?? []).find((v) => v.id === id);
    if (!old || old.title === name) return;
    patchItem(id, { title: name });
    void invoke('update_video', { req: { id, title: name } }).catch((e: unknown) => {
      patchItem(id, { title: old.title });
      toast.err(`改名没存上：${e instanceof Error ? e.message : String(e)}`);
    });
  }, [editingId, editingTitle, items, patchItem]);

  // ── 过滤 ────────────────────────────────────────────────────
  const visible = useMemo(() => {
    const list = items ?? [];
    const s = q.trim().toLowerCase();
    return list.filter((v) => {
      if (favOnly && !v.favorite) return false;
      if (!s) return true;
      return v.title.toLowerCase().includes(s) || v.mime.toLowerCase().includes(s);
    });
  }, [favOnly, items, q]);

  const inp: CSSProperties = {
    background: 'rgba(255,255,255,.04)',
    border: `1px solid ${C.line}`,
    borderRadius: 8,
    color: C.txt,
    padding: '8px 10px',
  };

  const savedPos = current && settings.resume ? current.position_secs : 0;

  // 视频表面：仅听声音时整体隐藏（Chromium 里 display:none 的视频照常出声）
  const videoStyle: CSSProperties = settings.audioOnly
    ? { display: 'none' }
    : {
        width: '100%',
        background: '#000',
        borderRadius: 10,
        maxHeight: fsActive ? 'none' : '56vh',
        ...(fsActive ? { height: '100%' } : {}),
      };

  // ★ v4.149.0：在线 MV 视图（独立组件，挂载时才联网；三态 + 官方源标注）
  if (subView === 'online') {
    return (
      <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
        <MvViewSwitch value={subView} onChange={setSubView} />
        <OnlineMvSection />
      </div>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
      <MvViewSwitch value={subView} onChange={setSubView} />
      {subView === 'local' && (
        <PlayHistoryList kind="video" limit={6} refreshKey={historyKey} compact onReplay={replayLocal} />
      )}
      <SectionTitle
        sub="导入本机视频文件，本地播放。字节不走 IPC、不过 base64，走系统文件框 + asset 协议直读盘。想在线看官方 MV 请切到「在线 MV」"
        right={
          <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
            {items && <span style={{ fontSize: 12, color: C.dim }}>{items.length} 部</span>}
            <Btn kind="primary" onClick={() => void doImport()} disabled={importing} title="打开系统文件选择框，选本机视频文件（可多选）">
              {importing ? '⏳ 导入中' : '＋ 导入视频'}
            </Btn>
          </div>
        }
      >
        本地 MV
      </SectionTitle>

      {/* ── 导入失败明细（常驻，不走 toast 一闪而过）── */}
      {importFails.length > 0 && (
        <Note kind="bad">
          <b>{importFails.length} 个文件没导入成功</b>
          {importFails.map((f) => (
            <div key={f.path} style={{ marginTop: 4, color: C.dim, lineHeight: 1.6 }}>
              {f.path}
              <br />
              <span style={{ color: C.dim2 }}>原因：{f.why}</span>
            </div>
          ))}
        </Note>
      )}

      {/* ── 播放器 ── */}
      <div ref={fsWrapRef} style={fsActive ? { background: '#000', padding: 8 } : undefined}>
        <Card>
          <div style={{ position: 'relative' }}>
            <video ref={videoRef} style={videoStyle} playsInline preload="metadata" />
            {settings.audioOnly && (
              <div
                style={{
                  padding: '28px 12px',
                  textAlign: 'center',
                  color: C.dim,
                  background: 'rgba(255,255,255,.03)',
                  borderRadius: 10,
                  border: `1px dashed ${C.line}`,
                }}
              >
                <div style={{ fontSize: 22 }}>🎧</div>
                <div style={{ marginTop: 6, fontSize: 13 }}>仅听声音中 —— 画面已隐藏，声音继续播放</div>
                <div style={{ marginTop: 4, fontSize: 11.5, color: C.dim2 }}>
                  按 M 或点上面的「仅听声音」恢复画面
                </div>
              </div>
            )}
            {!settings.audioOnly && !current && (
              <div
                style={{
                  padding: '28px 12px',
                  textAlign: 'center',
                  color: C.dim,
                  background: 'rgba(255,255,255,.03)',
                  borderRadius: 10,
                  border: `1px dashed ${C.line}`,
                }}
              >
                <div style={{ fontSize: 22 }}>🎬</div>
                <div style={{ marginTop: 6, fontSize: 13 }}>还没有选中视频</div>
                <div style={{ marginTop: 4, fontSize: 11.5, color: C.dim2 }}>
                  导入后在下面点一部开始播放
                </div>
              </div>
            )}
          </div>

          {/* 控制条 */}
          <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap', marginTop: 10 }}>
            <Btn kind="ghost" onClick={() => step(-1)} disabled={(items ?? []).length === 0} title="上一部（Ctrl+←）">
              ⏮
            </Btn>
            <Btn kind="primary" onClick={toggle} disabled={!current} title="播放 / 暂停（空格）">
              {playing ? '⏸ 暂停' : loading ? '⏳ 加载中' : '▶ 播放'}
            </Btn>
            <Btn kind="ghost" onClick={() => step(1)} disabled={(items ?? []).length === 0} title="下一部（Ctrl+→）">
              ⏭
            </Btn>
            <Btn
              kind={settings.autoNext ? 'primary' : 'ghost'}
              onClick={() => persistSettings({ ...settings, autoNext: !settings.autoNext })}
              title="一部播完自动接下一部；关着则播完停下"
            >
              {settings.autoNext ? '✓ ' : ''}连播
            </Btn>
            <Btn
              kind="ghost"
              onClick={() => {
                const i = RATES.indexOf(settings.rate);
                persistSettings({ ...settings, rate: RATES[(i + 1) % RATES.length] });
              }}
              title="播放倍速"
            >
              {settings.rate}×
            </Btn>
            <Btn
              kind={settings.audioOnly ? 'primary' : 'ghost'}
              onClick={() => persistSettings({ ...settings, audioOnly: !settings.audioOnly })}
              title="隐藏画面只留声音（M）"
            >
              🎧 仅听声音
            </Btn>
            <Btn kind="ghost" onClick={toggleFullscreen} disabled={!current} title="全屏（F；Esc 退出）">
              {fsActive ? '⤢ 退出全屏' : '⤢ 全屏'}
            </Btn>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginLeft: 'auto' }}>
              <span style={{ fontSize: 12, color: C.dim }}>音量</span>
              <input
                type="range"
                min={0}
                max={1}
                step={0.01}
                value={settings.volume}
                onChange={(e) => persistSettings({ ...settings, volume: Number(e.target.value) })}
                style={{ width: 110 }}
                title="音量（↑/↓ 也可调）"
              />
              <span style={{ fontSize: 12, color: C.dim2, width: 34 }}>{Math.round(settings.volume * 100)}</span>
            </div>
          </div>

          {/* 进度条（只有拿到总时长才画 —— 没有时长画一条假进度条等于界面在说谎） */}
          {dur > 0 && (
            <div style={{ display: 'flex', gap: 10, alignItems: 'center', marginTop: 12 }}>
              <span style={{ fontSize: 12, color: C.dim, width: 52 }}>{fmtTime(cur)}</span>
              <input
                type="range"
                min={0}
                max={dur}
                step={0.1}
                value={Math.min(cur, dur)}
                onMouseDown={() => setSeeking(true)}
                onMouseUp={() => setSeeking(false)}
                onTouchStart={() => setSeeking(true)}
                onTouchEnd={() => setSeeking(false)}
                onChange={(e) => seekTo(Number(e.target.value))}
                style={{ flex: 1 }}
              />
              <span style={{ fontSize: 12, color: C.dim, width: 52, textAlign: 'right' }}>{fmtTime(dur)}</span>
            </div>
          )}

          {/* 当前视频信息 */}
          <div style={{ marginTop: 10, fontSize: 13, color: C.txt }}>
            {current ? (
              <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                <span style={{ fontWeight: 600 }}>{current.title}</span>
                <Tag color={playing ? C.green : C.dim2}>{playing ? '播放中' : loading ? '加载中' : '已暂停'}</Tag>
                {curIdx >= 0 && (
                  <span style={{ fontSize: 12, color: C.dim2 }}>
                    第 {curIdx + 1} / {(items ?? []).length} 部
                  </span>
                )}
                {typeof savedPos === 'number' && savedPos > RESUME_MIN_SEC && (
                  <Btn
                    kind="ghost"
                    onClick={() => void play(current, { fromStart: true })}
                    title="放弃续播，从头开始"
                  >
                    从头播（上次看到 {fmtTime(savedPos)}）
                  </Btn>
                )}
              </div>
            ) : (
              <span style={{ color: C.dim }}>还没有选中视频 —— 在下面点一部，或先导入一个文件。</span>
            )}
          </div>

          {/* ★ 诚实口径：来源与清晰度如实标注，不虚构多档切换 */}
          {current && (
            <div style={{ marginTop: 6, fontSize: 11.5, color: C.dim2, lineHeight: 1.7 }}>
              来源：本机文件（导入时原样拷贝，未转码）· 容器：{current.mime} · 清晰度：单一清晰度（就是这个文件本身的分辨率，不提供多档切换）
              {current.duration_secs == null && ' · 总时长：未知（播放一次后回写）'}
            </div>
          )}

          {/* 设置行 */}
          <div
            style={{
              display: 'flex',
              gap: 8,
              alignItems: 'center',
              flexWrap: 'wrap',
              marginTop: 12,
              paddingTop: 10,
              borderTop: `1px solid ${C.line}`,
            }}
          >
            <Btn
              kind={settings.resume ? 'primary' : 'ghost'}
              onClick={() => persistSettings({ ...settings, resume: !settings.resume })}
              title="重开或换视频时从上次的位置继续（位置存在本机数据库里）"
            >
              {settings.resume ? '✓ ' : ''}记住播放进度
            </Btn>
            <span style={{ fontSize: 11.5, color: C.dim2, marginLeft: 'auto' }}>
              快捷键：空格 播放/暂停 · ←/→ 快退快进 5 秒 · Ctrl+←/→ 上/下一部 · ↑/↓ 音量 · F 全屏 · M 仅听声音
            </span>
          </div>

          {/* 睡眠定时 */}
          <div
            style={{
              display: 'flex',
              gap: 8,
              alignItems: 'center',
              flexWrap: 'wrap',
              marginTop: 10,
              paddingTop: 10,
              borderTop: `1px solid ${C.line}`,
            }}
          >
            <span style={{ fontSize: 12.5, color: C.dim }}>睡眠定时</span>
            {SLEEP_MINUTES.map((m) => (
              <Btn
                key={m}
                kind="ghost"
                onClick={() => setSleepDeadline(Date.now() + m * 60_000)}
                title={`${m} 分钟后自动停止播放`}
              >
                {m} 分
              </Btn>
            ))}
            {sleepDeadline !== null ? (
              <>
                <Tag color={C.cyan}>剩余 {fmtSleep(sleepLeft)}</Tag>
                <Btn kind="ghost" onClick={() => setSleepDeadline(null)} title="取消定时">
                  取消
                </Btn>
              </>
            ) : (
              <span style={{ fontSize: 11.5, color: C.dim2 }}>挂在后台看/听，到点自动停</span>
            )}
          </div>

          {err && (
            <div style={{ marginTop: 10 }}>
              <Note kind="bad">
                <b>{err.err}</b>
                <div style={{ marginTop: 4, color: C.dim, lineHeight: 1.7 }}>{err.hint}</div>
              </Note>
            </div>
          )}
        </Card>
      </div>

      {/* ── 视频库 ── */}
      <Card>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <div style={{ fontSize: 15, fontWeight: 700, color: C.txt }}>视频库</div>
          {(items ?? []).length > 0 && (
            <>
              <input
                value={q}
                onChange={(e) => setQ(e.target.value)}
                placeholder="搜名称或容器，如「mv」「webm」"
                style={{ ...inp, width: 200, padding: '5px 8px' }}
              />
              <Btn
                kind={favOnly ? 'primary' : 'ghost'}
                onClick={() => setFavOnly(!favOnly)}
                title="只看收藏"
              >
                {favOnly ? '✓ ' : ''}只看收藏
              </Btn>
              <div style={{ marginLeft: 'auto' }}>
                <Btn kind="ghost" onClick={() => void load()} disabled={items === null} title="重新读取列表">
                  ↻ 刷新
                </Btn>
              </div>
            </>
          )}
        </div>

        {/* 三态：加载中 / 读取失败（可重试）/ 合法空 */}
        {items === null && listErr === '' && (
          <div style={{ marginTop: 12 }}>
            <Skeleton rows={3} h={18} />
            <div style={{ fontSize: 12, color: C.dim2, marginTop: 6 }}>正在读取视频库…</div>
          </div>
        )}
        {listErr !== '' && (
          <div style={{ marginTop: 12 }}>
            <LoadFailed what="视频库" err={listErr} onRetry={() => void load()} />
          </div>
        )}
        {items !== null && listErr === '' && items.length === 0 && (
          <div style={{ marginTop: 12 }}>
            <Empty
              icon="🎬"
              title="还没有导入视频"
              desc="点右上角「＋ 导入视频」，在系统文件框里选本机视频文件（可多选）。支持 mp4 / mkv / webm / mov / m4v / avi / flv / wmv / ts / 3gp；文件会拷贝进本机应用数据目录，删除记录不会动你的原文件。"
            />
          </div>
        )}
        {items !== null && items.length > 0 && visible.length === 0 && (
          <div style={{ marginTop: 12 }}>
            <Empty
              icon="🔍"
              title={`没有匹配「${q.trim()}」的视频`}
              desc="换个关键词，或清空搜索框看全部。"
            />
          </div>
        )}

        {visible.length > 0 && (
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fill, minmax(215px, 1fr))',
              gap: 10,
              marginTop: 10,
            }}
          >
            {visible.map((v) => {
              const on = v.id === currentId;
              const editing = editingId === v.id;
              const watched = v.position_secs > RESUME_MIN_SEC;
              return (
                <div
                  key={v.id}
                  className="ui-card"
                  style={{
                    padding: 10,
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 6,
                    borderColor: on ? C.line2 : undefined,
                  }}
                >
                  <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                    <Btn kind="ghost" onClick={() => void play(v)} title="播放这一部">
                      {on && playing ? '⏸' : '▶'}
                    </Btn>
                    <div style={{ flex: 1, minWidth: 0 }}>
                      {editing ? (
                        <input
                          autoFocus
                          value={editingTitle}
                          onChange={(e) => setEditingTitle(e.target.value)}
                          onBlur={commitRename}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') commitRename();
                            if (e.key === 'Escape') {
                              setEditingId(null);
                              setEditingTitle('');
                            }
                          }}
                          style={{ ...inp, width: '100%', padding: '4px 8px' }}
                        />
                      ) : (
                        <div
                          style={{
                            fontSize: 13.5,
                            fontWeight: on ? 700 : 500,
                            color: on ? C.cyan : C.txt,
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                            whiteSpace: 'nowrap',
                          }}
                          title={`${v.title}（双击改名）`}
                          onDoubleClick={() => {
                            setEditingId(v.id);
                            setEditingTitle(v.title);
                          }}
                        >
                          {v.title}
                        </div>
                      )}
                    </div>
                    <Btn
                      kind={v.favorite ? 'primary' : 'ghost'}
                      onClick={() => toggleFav(v)}
                      title={v.favorite ? '取消收藏' : '收藏'}
                    >
                      {v.favorite ? '★' : '☆'}
                    </Btn>
                  </div>
                  <div style={{ fontSize: 11.5, color: C.dim2 }}>
                    {fmtBytes(v.size_bytes)} · {v.duration_secs == null ? '未知时长' : fmtTime(v.duration_secs)} ·{' '}
                    {v.mime}
                  </div>
                  <div style={{ fontSize: 11.5, color: C.dim2 }}>加入于 {fmtDate(v.created_at)}</div>
                  {watched && (
                    <div>
                      <Tag color={C.orange} title="上次看到的位置；点播放会从这儿继续（除非点「从头播」）">
                        看到 {fmtTime(v.position_secs)}
                      </Tag>
                    </div>
                  )}
                  <div style={{ display: 'flex', gap: 6, marginTop: 'auto' }}>
                    <Btn
                      kind="ghost"
                      onClick={() => {
                        setEditingId(v.id);
                        setEditingTitle(v.title);
                      }}
                      title="改名"
                    >
                      ✎
                    </Btn>
                    <Btn kind="danger" onClick={() => doRemove(v)} title="从视频库删除（同时删掉拷贝的文件；你的原文件不受影响）">
                      删除
                    </Btn>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </Card>

      {/* ── 存储口径（常驻说明，别让用户以为备份了 .db 就备份了视频）── */}
      <Note kind="info">
        <b>关于备份与占用</b>
        <div style={{ marginTop: 4, color: C.dim, lineHeight: 1.8 }}>
          视频字节存放在 <code>%LOCALAPPDATA%\com.brickdeck.app\video\</code>，元数据（标题/大小/时长/续播位置/收藏）在 brickdeck.db 里 ——
          <b>备份 .db 不包含视频文件本身</b>。换机或重装时，请把 video\ 目录连同 .db 一起复制。
          单个视频导入上限 2 GiB（超出会直接拒绝并说明原因）；播放走的系统解码器，遇到解不动的编码（如部分 HEVC）会明确告诉你，而不是黑屏无声。
        </div>
      </Note>
    </div>
  );
}

// ★ v4.149.0：本地 / 在线 MV 二级切换条
function MvViewSwitch({ value, onChange }: { value: 'local' | 'online'; onChange: (v: 'local' | 'online') => void }) {
  const base: CSSProperties = {
    padding: '7px 14px', borderRadius: 8, border: `1px solid ${C.line}`,
    background: 'transparent', color: C.dim, fontSize: 13, cursor: 'pointer',
  };
  const active: CSSProperties = { ...base, background: C.card2, color: C.cyan, borderColor: C.line2, fontWeight: 600 };
  return (
    <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
      <button type="button" style={value === 'local' ? active : base} onClick={() => onChange('local')}>📁 本地 MV</button>
      <button type="button" style={value === 'online' ? active : base} onClick={() => onChange('online')}>🌐 在线 MV</button>
      <span style={{ fontSize: 11, color: C.dim2, marginLeft: 4 }}>在线源：酷狗官方公开接口 · 只在线播放不缓存</span>
    </div>
  );
}
