// v4.92.0 阶段 A（P0）：画廊板块 —— 存储迁移到 SQLite + 文件系统（C1/G1/G2）
//
// ★ 功能：保存图片（本地文件导入 / 网络 URL 导入）、删除、下载、设为软件背景。
//   主动补充：收藏（★）、标签分类与筛选（G2 导入/补打标签）、点击放大预览、导出/导入 JSON 备份。
//
// ★ 边界（与 docs/16 一致）：
//   - 本地图：压缩到 1600px 宽 JPEG 后，字节落 <LOCALAPPDATA>/BrickDeck/gallery/，DB 只存元数据 + 路径。
//   - 网络图：只存 source_url，原图仍不落盘（★ v4.136.0 A8）；
//     A8 起额外落一张 400px 缩略图供网格显示，预览/下载仍走 source_url。
//   - 数据经 Tauri invoke 落到 SQLite（与 brickdeck.db 同库），不再受 localStorage 5MB 天花板限制。
//   - 「设为背景」走 design/wallpaper.ts，由 ThemeBackdrop 渲染为最上层自定义背景。
import { memo, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties, type DragEvent } from 'react';
import { Btn, Card, Empty, LoadFailed, Modal, Note, SectionTitle, SkeletonBox, SkeletonGrid, Tag } from '../../design/ui';
import { ImageSourceBrowser } from './ImageSourceBrowser';
import { C } from '../../design/tokens';
import { toast } from '../../design/toast';
import {
  clearCustomWallpaper, getCustomWallpaper, setCustomWallpaper, updateCustomWallpaper,
} from '../../design/wallpaper';
import { invoke } from '@tauri-apps/api/core';
import { useVirtualGrid } from '../../design/useVirtualGrid';
import { httpUrl } from '../../design/validate';
import { downloadBlob, errText, failHint } from '../../design/feedback';

export interface GalleryImage {
  id: string;
  name: string;
  kind: 'local' | 'remote';
  sourceUrl?: string;
  tags: string[];
  favorite: boolean;
  width?: number;
  height?: number;
  sizeBytes?: number;
  createdAt: number;
  updatedAt: number;
  /** ★ v4.104.0（G4）：删除时间戳。仅回收站列表里有值。 */
  deletedAt?: number;
  /** ★ v4.114.0（G9）：作者。null/undefined = 没填（**不是**空字符串） */
  author?: string | null;
  /** ★ v4.114.0（G9）：来源（站点名 / 出处） */
  origin?: string | null;
}

/** ★ v4.110.0（G6）：名册里的一个角色（字段对齐后端 CharacterRow，只取用得到的几个） */
interface CharOpt {
  id: number;
  name: string;
  account_label: string;
  profession?: string | null;
}

// ★ 容量不再受 localStorage 5MB 限制（已迁 SQLite + 文件系统），提到 200 张足够个人使用
const MAX_IMAGES = 200;
const COMPRESS_MAX = 1600;
const COMPRESS_QUALITY = 0.82;
/** ★ v4.109.0（G3）：网格缩略图最大边。原图 1600px 只在预览/设背景时取，网格用这张小图省内存 */
const THUMB_MAX = 400;
const THUMB_QUALITY = 0.78;
/** ★ v4.112.0（C2）：网格几何。虚拟化用的 minCol/gap 必须与这里一致，否则切换窗口时跳版 */
const GRID_MIN = 150;
const GRID_GAP = 10;

interface Row {
  id: string;
  name: string;
  kind: string;
  source_url: string | null;
  mime: string;
  tags: string;
  favorite: boolean;
  width: number | null;
  height: number | null;
  size_bytes: number | null;
  created_at: number;
  updated_at: number;
  deleted_at: number | null;
  /** ★ v4.114.0（G9）：作者 / 来源（后端 0058 加的列，可空） */
  author: string | null;
  origin: string | null;
}

function parseTags(s: string): string[] {
  try {
    const a = JSON.parse(s);
    if (Array.isArray(a)) return a.filter((x) => typeof x === 'string').map((x) => x as string);
  } catch { /* 容错：坏数据当无标签 */ }
  return [];
}

function parseTagInput(s: string): string[] {
  return Array.from(
    new Set(
      s
        .split(/[,，\s\n]+/)
        .map((t) => t.trim())
        .filter(Boolean),
    ),
  );
}

/** 后端行 → 前端模型（画廊列表与回收站共用，避免两处映射漂移） */
function mapRow(r: Row): GalleryImage {
  return {
    id: r.id,
    name: r.name,
    kind: r.kind === 'remote' ? 'remote' : 'local',
    sourceUrl: r.source_url ?? undefined,
    tags: parseTags(r.tags),
    favorite: !!r.favorite,
    width: r.width ?? undefined,
    height: r.height ?? undefined,
    sizeBytes: r.size_bytes ?? undefined,
    createdAt: r.created_at,
    updatedAt: r.updated_at,
    deletedAt: r.deleted_at ?? undefined,
    author: r.author ?? null,
    origin: r.origin ?? null,
  };
}

function dataUrlToBytes(dataUrl: string): { bytes: number[]; mime: string } {
  const m = dataUrl.match(/^data:([^;]+);base64,(.*)$/s);
  if (!m) return { bytes: [], mime: 'image/jpeg' };
  const bin = atob(m[2]);
  const bytes: number[] = [];
  for (let i = 0; i < bin.length; i++) bytes.push(bin.charCodeAt(i) & 0xff);
  return { bytes, mime: m[1] };
}

/** canvas → JPEG 字节数组 */
function canvasToJpegBytes(canvas: HTMLCanvasElement, quality: number): Promise<number[]> {
  return new Promise((resolve, reject) => {
    canvas.toBlob(
      (blob) => {
        if (!blob) return reject(new Error('编码失败'));
        const fr = new FileReader();
        fr.onerror = () => reject(new Error('读取编码结果失败'));
        fr.onload = () => resolve(Array.from(new Uint8Array(fr.result as ArrayBuffer)));
        fr.readAsArrayBuffer(blob);
      },
      'image/jpeg',
      quality,
    );
  });
}

/**
 * 文件 → 压缩后的 JPEG（最大边 COMPRESS_MAX）+ 一张 400px 缩略图（G3）。
 * 返回原图字节/尺寸 + 缩略图字节，供落盘与数据库存储。
 */
async function compressImage(
  file: File,
  max = COMPRESS_MAX,
): Promise<{ bytes: number[]; width: number; height: number; thumb: number[] }> {
  const dataUrl = await new Promise<string>((resolve, reject) => {
    const r = new FileReader();
    r.onerror = () => reject(new Error('读文件失败'));
    r.onload = () => resolve(r.result as string);
    r.readAsDataURL(file);
  });
  const img = await new Promise<HTMLImageElement>((resolve, reject) => {
    const im = new Image();
    im.onerror = () => reject(new Error('图片解析失败'));
    im.onload = () => resolve(im);
    im.src = dataUrl;
  });
  const scale = Math.min(1, max / Math.max(img.width, img.height));
  const w = Math.max(1, Math.round(img.width * scale));
  const h = Math.max(1, Math.round(img.height * scale));
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('无法创建画布');
  ctx.drawImage(img, 0, 0, w, h);
  const bytes = await canvasToJpegBytes(canvas, COMPRESS_QUALITY);

  // 缩略图：同一张图画到小画布，网格用它显示
  const ts = Math.min(1, THUMB_MAX / Math.max(img.width, img.height));
  const tw = Math.max(1, Math.round(img.width * ts));
  const th = Math.max(1, Math.round(img.height * ts));
  const tcanvas = document.createElement('canvas');
  tcanvas.width = tw;
  tcanvas.height = th;
  const tctx = tcanvas.getContext('2d');
  let thumb: number[] = [];
  if (tctx) {
    tctx.drawImage(img, 0, 0, tw, th);
    thumb = await canvasToJpegBytes(tcanvas, THUMB_QUALITY);
  }
  return { bytes, width: w, height: h, thumb };
}

/** ★ v4.136.0（A8）：后端「取回字节」的返回体，供界面列出真实待补清单 */
interface RemoteThumbTarget {
  id: string;
  name: string;
  source_url: string;
}

/**
 * ★ v4.136.0（A8）：把后端取回的**同源 data URL** 压成 400px JPEG 缩略图字节。
 * 关键：入参必须是 data: URL（同源）。跨域 URL 画进 canvas 会被 taint，
 * toBlob 直接抛 SecurityError —— 这正是远程图以前做不出缩略图的根因。
 * 复用本地图同一组 THUMB_MAX / THUMB_QUALITY，全站只有一套缩略图标准。
 */
async function remoteThumbFromDataUrl(dataUrl: string): Promise<number[]> {
  const img = await new Promise<HTMLImageElement>((resolve, reject) => {
    const el = new Image();
    el.onerror = () => reject(new Error('图片解码失败'));
    el.onload = () => resolve(el);
    el.src = dataUrl;
  });
  const ts = Math.min(1, THUMB_MAX / Math.max(img.width, img.height));
  const c = document.createElement('canvas');
  c.width = Math.max(1, Math.round(img.width * ts));
  c.height = Math.max(1, Math.round(img.height * ts));
  const ctx = c.getContext('2d');
  if (!ctx) throw new Error('无法创建画布');
  ctx.drawImage(img, 0, 0, c.width, c.height);
  return canvasToJpegBytes(c, THUMB_QUALITY);
}

function triggerDownload(src: string, name: string) {
  if (src.startsWith('data:')) {
    const a = document.createElement('a');
    a.href = src;
    a.download = name || 'image.jpg';
    a.click();
    return;
  }
  // 网络图：12s 硬超时 + 失败降级新标签打开。
  // ★ v4.151.0：原 fetch 无 signal，网络挂起时既不 resolve 也不 reject，
  //   catch 永远不触发 —— 用户点了下载却零反馈。AbortController 保证一定有回执。
  const ctrl = new AbortController();
  const timer = window.setTimeout(() => ctrl.abort(), 12_000);
  fetch(src, { signal: ctrl.signal })
    .then((r) => (r.ok ? r.blob() : Promise.reject(new Error(`HTTP ${r.status}`))))
    .then((blob) => downloadBlob(blob, name || 'image'))
    .catch((e) => {
      // ★ v4.137.0：以前不管 404 / 超时 / 断网都一律归因为「跨域限制」，
      //   真实原因被藏住。现在如实带上原因，跨域只是其中一种可能。
      const why = ctrl.signal.aborted
        ? '下载原图超时（12 秒）'
        : `下载原图失败（${errText(e)}）`;
      toast.warn(`${why}，已改为在新标签打开`);
      window.open(src, '_blank', 'noopener');
    })
    .finally(() => window.clearTimeout(timer));
}

export function GalleryPanel() {
  const [images, setImages] = useState<GalleryImage[]>([]);
  const [dataByUrl, setDataByUrl] = useState<Record<string, string>>({});
  const [filter, setFilter] = useState<'all' | 'fav'>('all');
  const [tag, setTag] = useState<string>('');
  // ★ v4.110.0（G6）角色素材联动：角色名取自真实名册（list_characters），绝不臆造/手写
  const [chars, setChars] = useState<CharOpt[]>([]);
  const [preview, setPreview] = useState<GalleryImage | null>(null);
  const [urlText, setUrlText] = useState('');
  const [tagInput, setTagInput] = useState('');
  // ★ v4.114.0（G9）：来源 / 作者标注。本地图与网络图共用同一组输入。
  const [authorInput, setAuthorInput] = useState('');
  const [originInput, setOriginInput] = useState('');
  const [busy, setBusy] = useState(false);
  const [bg, setBg] = useState<{ src: string; name: string } | null>(() => {
    const c = getCustomWallpaper();
    return c ? { src: c.src, name: c.name } : null;
  });
  // ★ v4.107.0（G8）设背景微调：单图专属的模糊/压暗/位置，随预览实时生效
  const DEFAULT_TUNE = { blur: 2, dim: 0.62, pos: 'center' } as const;
  const [bgTune, setBgTune] = useState<{ blur: number; dim: number; pos: string }>(DEFAULT_TUNE);
  const [bgApplied, setBgApplied] = useState(false);
  const fileRef = useRef<HTMLInputElement | null>(null);
  // ★ v4.104.0（G4）回收站：删除先进这里，可恢复；彻底删除才真删。
  const [trash, setTrash] = useState<GalleryImage[]>([]);
  const [trashOpen, setTrashOpen] = useState(false);
  // ★ v4.150.0：图片源浏览/下载弹窗
  const [srcOpen, setSrcOpen] = useState(false);
  const [trashBusy, setTrashBusy] = useState(false);
  // ★ v4.105.0（G5）多选批量操作
  const [selectMode, setSelectMode] = useState(false);
  const [sel, setSel] = useState<Set<string>>(new Set());
  const [batchTag, setBatchTag] = useState('');
  const dragDepth = useRef(0);
  const [dragOver, setDragOver] = useState(false);
  // ★ v4.111.0（C3）：首屏三态 —— 转圈骨架 / 取不到（带原因）/ 有数据。
  //   以前只有一个「images.length === 0 → 画廊还是空的」，而**载入失败**也会落进这个分支，
  //   等于把「读取失败」说成「没内容」，用户会以为是自己没导入过图。
  const [loadState, setLoadState] = useState<'loading' | 'ok' | 'error'>('loading');
  const [loadErr, setLoadErr] = useState<string | null>(null);
  /** 只在**首次**载入时走骨架 —— 之后新增/删除后的刷新不再闪骨架，
      否则每删一张就整屏闪一下，比没有骨架更难看。 */
  const loadedOnce = useRef(false);
  // ★ v4.136.0（A8）远程图缩略图：待补列表是「查出来的真实状态」，不缓存推断；
  //   只在用户点「补齐」时才逐张联网取图，绝不后台自动抓取。
  const [thumbTargets, setThumbTargets] = useState<RemoteThumbTarget[]>([]);
  const [thumbBusy, setThumbBusy] = useState(false);
  const [thumbLog, setThumbLog] = useState<string[]>([]);
  /** 补齐成功后 +=1，通知网格重新取缩略图（不整页重载、不丢筛选状态） */
  const [thumbTick, setThumbTick] = useState(0);
  /** v4.137.0：待补清单读取失败时如实显示，不再伪装成「0 张待补」 */
  const [thumbErr, setThumbErr] = useState<string | null>(null);
  /** v4.137.0：网络图保存 / 本地图批量导入各一把 in-flight 锁，防连点与批量拖拽突破上限 */
  const urlAddInFlight = useRef(false);
  const filesInFlight = useRef(false);

  const load = useCallback(async () => {
    if (!loadedOnce.current) {
      setLoadState('loading');
      setLoadErr(null);
    }
    try {
      const rows = (await invoke<Row[]>('list_gallery_images')) ?? [];
      setImages(rows.map(mapRow));
      setLoadState('ok');
      loadedOnce.current = true;
      // ★ v4.102.0（P3 画廊懒加载）：不再于挂载时一次性取回全部本地图字节。
      //   原来这里把 200 张本地图全部包成 data URL，等于一个 60MB 级 IPC 回包尖峰
      //   + 一个巨型 JS 对象，且整页要等全部取回才显示。
      //   改为网格每格用 IntersectionObserver「滚到才取」单图（见 GalleryCell），
      //   逐格把取回的 data URL 经 onLoaded 汇进 dataByUrl，仅供给预览/设为背景/下载使用。
      //   导出仍是显式一次性动作，保留 get_gallery_images_data 批量路径（见 doExport）。
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      if (loadedOnce.current) {
        // 已经有内容了：刷新失败就别把现有图藏起来换成失败态，只提示一声。
        toast.err(`画廊刷新失败：${msg}`);
      } else {
        // 首次就没读到：就地展示失败态（含重试），不再只弹 toast 就把界面留在「空的」。
        setLoadErr(msg);
        setLoadState('error');
      }
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  // ★ v4.136.0（A8）：只查「还有几张没缩略图」，不下载任何像素。
  //   查询失败就显示 0 + 不编造数量，宁可少说也不假报。
  const loadThumbTargets = useCallback(async () => {
    try {
      const rows = (await invoke<RemoteThumbTarget[]>('list_remote_thumb_targets')) ?? [];
      setThumbTargets(rows);
      setThumbErr(null);
    } catch (e) {
      // ★ v4.137.0：原来查询失败就 setThumbTargets([])，界面显示「全部已生成」，
      //   把「读不出来」伪装成「都补齐了」。现在明确报出失败原因。
      setThumbTargets([]);
      setThumbErr(failHint('待补缩略图清单读取', e));
    }
  }, []);

  useEffect(() => {
    void loadThumbTargets();
  }, [loadThumbTargets, images]);

  // ★ v4.110.0（G6）：拉真实角色名册，用作「角色」快捷标签的候选。
  //   失败/无名册时保持空数组 —— 不编造任何角色名，也没有角色行。
  useEffect(() => {
    void (async () => {
      try {
        const r = await invoke<CharOpt[]>('list_characters', { accountId: 0 });
        // 同名角色（多账号）去重，避免两个一样的胶囊
        const seen = new Set<string>();
        const uniq: CharOpt[] = [];
        for (const c of r ?? []) {
          if (!c?.name || seen.has(c.name)) continue;
          seen.add(c.name);
          uniq.push(c);
        }
        setChars(uniq);
      } catch {
        setChars([]);
      }
    })();
  }, []);

  // ★ v4.104.0（G4）：回收站列表（用于显示数量与展开查看）。挂载即拉一次，删除/恢复后刷新。
  const loadTrash = useCallback(async () => {
    try {
      const rows = (await invoke<Row[]>('list_gallery_trash')) ?? [];
      setTrash(rows.map(mapRow));
    } catch (e) {
      toast.err(`回收站载入失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, []);

  useEffect(() => {
    void loadTrash();
  }, [loadTrash]);

  const srcOf = useCallback(
    (img: GalleryImage) => (img.kind === 'remote' ? img.sourceUrl ?? '' : dataByUrl[img.id] ?? ''),
    [dataByUrl],
  );

  const tags = useMemo(() => {
    const s = new Set<string>();
    images.forEach((i) => i.tags.forEach((t) => s.add(t)));
    return [...s];
  }, [images]);

  // ★ v4.110.0（G6）：「角色立绘库」索引 —— 只列**已经被打上对应角色标签**的角色，
  //   避免名册 18 个角色全铺开、其中十几个点进去是空的（空入口 = 界面在骗人）。
  const charIndex = useMemo(() => {
    const count = new Map<string, number>();
    for (const i of images) {
      for (const t of i.tags) count.set(t, (count.get(t) ?? 0) + 1);
    }
    return chars
      .filter((c) => (count.get(c.name) ?? 0) > 0)
      .map((c) => ({ ...c, n: count.get(c.name) ?? 0 }))
      .sort((a, b) => b.n - a.n || a.name.localeCompare(b.name, 'zh-Hans-CN'));
  }, [images, chars]);

  const visible = useMemo(() => {
    return images
      .filter((i) => (filter === 'fav' ? i.favorite : true))
      .filter((i) => (tag ? i.tags.includes(tag) : true))
      .sort((a, b) => b.createdAt - a.createdAt);
  }, [images, filter, tag]);

  // ★ v4.102.0：稳定的 onCellLoaded，避免父级每次重渲染都让所有未加载格重挂 IntersectionObserver。
  //   函数式更新 + prev[id] === s 守卫，自身不依赖任何外部状态，故依赖数组为空。
  const onCellLoaded = useCallback((id: string, s: string) => {
    setDataByUrl((prev) => (prev[id] === s ? prev : { ...prev, [id]: s }));
  }, []);

  // ★ v4.112.0（C2 虚拟滚动）：条目多到一定程度才窗口化渲染。
  //   count 用**筛选后**的条数 —— 筛完只剩 10 张时没必要虚拟化。
  const VIRTUAL_MIN = 120;
  const grid = useVirtualGrid({
    count: visible.length,
    minCol: GRID_MIN,
    gap: GRID_GAP,
    threshold: VIRTUAL_MIN,
  });

  // 窗口内的行号列表（只渲染这些行，其余用上下两块占位撑出滚动条）
  const gridRows = useMemo(() => {
    if (!grid.active || grid.last < grid.first) return [];
    const out: number[] = [];
    for (let r = grid.first; r <= grid.last; r++) {
      if (r * grid.cols >= visible.length) break;
      out.push(r);
    }
    return out;
  }, [grid.active, grid.first, grid.last, grid.cols, visible.length]);

  const tailRows = grid.active
    ? Math.max(0, Math.ceil(visible.length / grid.cols) - grid.last - 1)
    : 0;

  const addFiles = useCallback(
    async (files: FileList | null) => {
      if (!files || files.length === 0) return;
      if (images.length >= MAX_IMAGES) {
        toast.warn(`最多存 ${MAX_IMAGES} 张`);
        return;
      }
      // ★ v4.137.0：与「导入本地图片」按钮共用一把锁。连续两次拖拽时，
      //   第二次会拿同一份旧的 images.length 计算剩余额度，突破 200 张上限。
      if (filesInFlight.current) { toast.warn('上一批图片还在导入中，请稍候'); return; }
      filesInFlight.current = true;
      const pending = parseTagInput(tagInput);
      setBusy(true);
      try {
        const slice = Array.from(files).slice(0, MAX_IMAGES - images.length);
        let added = 0;
        for (const f of slice) {
          if (!f.type.startsWith('image/')) {
            toast.warn(`${f.name} 不是图片，已跳过`);
            continue;
          }
          const { bytes, width, height, thumb } = await compressImage(f);
          const name = f.name.replace(/\.[a-z0-9]+$/i, '');
          await invoke('add_gallery_image', {
            req: {
              id: `g${Date.now()}${Math.floor(Math.random() * 1e4)}`,
              name,
              kind: 'local',
              data: bytes,
              thumb,
              mime: 'image/jpeg',
              tags: JSON.stringify(pending),
              width,
              height,
              size_bytes: bytes.length,
              author: authorInput.trim() || null,
              origin: originInput.trim() || null,
            },
          });
          added++;
        }
        if (added) {
          toast.ok(`已保存 ${added} 张`);
          await load();
        }
      } catch (e) {
        toast.err(`导入失败：${e instanceof Error ? e.message : String(e)}`);
      } finally {
        filesInFlight.current = false;
        setBusy(false);
      }
    },
    [images.length, tagInput, load],
  );

  // ── 拖拽导入（G7）：把文件拖进画廊面板即导入，与「导入本地图片」共用 addFiles ──
  const onDragEnterPanel = useCallback((e: DragEvent<HTMLDivElement>) => {
    const dt = e.dataTransfer;
    if (!dt || !Array.from(dt.types).includes('Files')) return;
    e.preventDefault();
    dragDepth.current += 1;
    setDragOver(true);
  }, []);
  const onDragOverPanel = useCallback((e: DragEvent<HTMLDivElement>) => {
    const dt = e.dataTransfer;
    if (!dt || !Array.from(dt.types).includes('Files')) return;
    e.preventDefault();
    dt.dropEffect = 'copy';
  }, []);
  const onDragLeavePanel = useCallback((e: DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    dragDepth.current = Math.max(0, dragDepth.current - 1);
    if (dragDepth.current === 0) setDragOver(false);
  }, []);
  const onDropPanel = useCallback(
    (e: DragEvent<HTMLDivElement>) => {
      e.preventDefault();
      dragDepth.current = 0;
      setDragOver(false);
      const files = e.dataTransfer?.files;
      if (files && files.length) void addFiles(files);
    },
    [addFiles],
  );

  const addUrl = useCallback(async () => {
    // ★ v4.137.0：网络取图是异步的，连点两次 / 连按两次回车会把同一地址存两遍。
    if (urlAddInFlight.current) { toast.warn('上一张网络图还在保存中，请稍候'); return; }
    const u = urlText.trim();
    if (!u) return;
    const checked = httpUrl(u);
    if (!checked.ok) { toast.err(checked.reason); return; }
    if (images.length >= MAX_IMAGES) {
      toast.warn(`最多存 ${MAX_IMAGES} 张`);
      return;
    }
    urlAddInFlight.current = true;
    setBusy(true);
    const pending = parseTagInput(tagInput);
    const name = (() => {
      try {
        const seg = new URL(u).pathname.split('/').filter(Boolean).pop() ?? '';
        return decodeURIComponent(seg) || '网络图片';
      } catch {
        return '网络图片';
      }
    })();
    // ★ v4.136.0（A8）：先尽力取一次字节压 400px 缩略图。
    //   失败**绝不阻断保存** —— 防盗链 / 超时 / 非图片都如实告知，图仍按「仅地址」入库，
    //   之后可用下方「补齐缩略图」重试。不让一张图取不到就什么都存不了。
    let thumb: number[] | undefined;
    let thumbNote = '';
    try {
      const dataUrl = await invoke<string>('fetch_remote_image_data', { url: u });
      thumb = await remoteThumbFromDataUrl(dataUrl);
    } catch (e) {
      thumbNote = e instanceof Error ? e.message : String(e);
    }
    try {
      await invoke('add_gallery_image', {
        req: {
          id: `g${Date.now()}${Math.floor(Math.random() * 1e4)}`,
          name,
          kind: 'remote',
          source_url: u,
          ...(thumb && thumb.length > 0 ? { thumb } : {}),
          tags: JSON.stringify(pending),
          author: authorInput.trim() || null,
          origin: originInput.trim() || null,
        },
      });
      setUrlText('');
      setTagInput('');
      toast.ok(
        thumb && thumb.length > 0
          ? '已保存网络图（含本地 400px 缩略图；原图仍走网络，不落本机）'
          : `已按网络图保存（仅存地址；缩略图不可用：${thumbNote}）`,
      );
      await load();
      await loadThumbTargets();
    } catch (e) {
      toast.err(`保存失败：${errText(e)}`);
    } finally {
      urlAddInFlight.current = false;
      setBusy(false);
    }
  }, [images.length, tagInput, urlText, load, loadThumbTargets]);

  /** ★ v4.136.0（A8）：逐张串行补齐，绝不并发打爆图床；每张成功/失败都如实列出。 */
  const fillRemoteThumbs = useCallback(async () => {
    if (thumbBusy || thumbTargets.length === 0) return;
    setThumbBusy(true);
    setThumbLog([]);
    const log: string[] = [];
    let ok = 0;
    for (const t of thumbTargets) {
      try {
        const dataUrl = await invoke<string>('fetch_remote_image_data', { url: t.source_url });
        const thumb = await remoteThumbFromDataUrl(dataUrl);
        await invoke('set_gallery_remote_thumb', { id: t.id, thumb });
        ok += 1;
        log.push(`✅ ${t.name}：已生成 400px 缩略图`);
      } catch (e) {
        log.push(`⚠️ ${t.name}：缩略图不可用 —— ${e instanceof Error ? e.message : String(e)}`);
      }
    }
    log.push(`完成：成功 ${ok} 张 / 失败 ${thumbTargets.length - ok} 张`);
    setThumbLog(log);
    await loadThumbTargets();
    setThumbTick((v) => v + 1); // 让网格重新取缩略图，不必整页重载
    setThumbBusy(false);
  }, [thumbBusy, thumbTargets, loadThumbTargets]);

  const remove = useCallback(
    async (id: string) => {
      try {
        await invoke('remove_gallery_image', { id });
        setPreview(null);
        await load();
        await loadTrash();
        toast.ok('已移入回收站（可在「回收站」恢复）');
      } catch (e) {
        toast.err(`删除失败：${e instanceof Error ? e.message : String(e)}`);
      }
    },
    [load, loadTrash],
  );

  // ★ v4.104.0（G4）回收站操作
  const restore = useCallback(
    async (id: string) => {
      try {
        await invoke('restore_gallery_image', { id });
        await load();
        await loadTrash();
        toast.ok('已恢复到画廊');
      } catch (e) {
        toast.err(`恢复失败：${e instanceof Error ? e.message : String(e)}`);
      }
    },
    [load, loadTrash],
  );

  const purge = useCallback(
    async (id: string) => {
      if (!window.confirm('彻底删除这张图？此操作不可恢复（不同于移入回收站）。')) return;
      try {
        await invoke('purge_gallery_image', { id });
        await loadTrash();
      } catch (e) {
        toast.err(`彻底删除失败：${e instanceof Error ? e.message : String(e)}`);
      }
    },
    [loadTrash],
  );

  const emptyTrash = useCallback(async () => {
    if (trash.length === 0) return;
    if (!window.confirm(`清空回收站里的 ${trash.length} 张图？此操作不可恢复。`)) return;
    setTrashBusy(true);
    try {
      const n = await invoke<number>('empty_gallery_trash');
      toast.ok(`已清空回收站（${n} 张）`);
      await loadTrash();
    } catch (e) {
      toast.err(`清空失败：${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setTrashBusy(false);
    }
  }, [trash.length, loadTrash]);

  // ★ v4.105.0（G5）批量操作
  const exitSelect = useCallback(() => {
    setSelectMode(false);
    setSel(new Set());
  }, []);

  const toggleSel = useCallback((id: string) => {
    setSel((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  const selectAllVisible = useCallback(() => {
    setSel(new Set(visible.map((v) => v.id)));
  }, [visible]);

  const batchFav = useCallback(
    async (fav: boolean) => {
      const ids = [...sel];
      if (ids.length === 0) return;
      try {
        for (const id of ids) {
          await invoke('update_gallery_image', { req: { id, favorite: fav } });
        }
        setImages((prev) => prev.map((i) => (sel.has(i.id) ? { ...i, favorite: fav } : i)));
        toast.ok(`已${fav ? '收藏' : '取消收藏'} ${ids.length} 张`);
      } catch (e) {
        toast.err(`批量收藏失败：${e instanceof Error ? e.message : String(e)}`);
        await load();
      }
    },
    [sel, load],
  );

  const batchAddTags = useCallback(async () => {
    const add = parseTagInput(batchTag);
    if (add.length === 0) {
      toast.warn('先填要加的标签');
      return;
    }
    const ids = [...sel];
    if (ids.length === 0) return;
    try {
      for (const id of ids) {
        const img = images.find((i) => i.id === id);
        if (!img) continue;
        const merged = Array.from(new Set([...img.tags, ...add]));
        await invoke('update_gallery_image', { req: { id, tags: JSON.stringify(merged) } });
      }
      setImages((prev) =>
        prev.map((i) => (sel.has(i.id) ? { ...i, tags: Array.from(new Set([...i.tags, ...add])) } : i)),
      );
      setBatchTag('');
      toast.ok(`已给 ${ids.length} 张加标签：${add.join('、')}`);
    } catch (e) {
      toast.err(`批量加标签失败：${e instanceof Error ? e.message : String(e)}`);
      await load();
    }
  }, [batchTag, images, sel, load]);

  const batchRemove = useCallback(async () => {
    const ids = [...sel];
    if (ids.length === 0) return;
    if (!window.confirm(`把选中的 ${ids.length} 张移入回收站？（可在「回收站」恢复）`)) return;
    try {
      for (const id of ids) {
        await invoke('remove_gallery_image', { id });
      }
      setSel(new Set());
      await load();
      await loadTrash();
      toast.ok(`已移入回收站 ${ids.length} 张`);
    } catch (e) {
      toast.err(`批量删除失败：${e instanceof Error ? e.message : String(e)}`);
      await load();
      await loadTrash();
    }
  }, [sel, load, loadTrash]);

  const toggleFav = useCallback(
    async (id: string) => {
      const img = images.find((i) => i.id === id);
      if (!img) return;
      try {
        await invoke('update_gallery_image', { req: { id, favorite: !img.favorite } });
        setImages((prev) => prev.map((i) => (i.id === id ? { ...i, favorite: !i.favorite } : i)));
      } catch (e) {
        toast.err(`操作失败：${e instanceof Error ? e.message : String(e)}`);
      }
    },
    [images],
  );

  const saveTags = useCallback(
    async (id: string, newTags: string[]) => {
      try {
        await invoke('update_gallery_image', { req: { id, tags: JSON.stringify(newTags) } });
        setImages((prev) => prev.map((i) => (i.id === id ? { ...i, tags: newTags } : i)));
      } catch (e) {
        toast.err(`标签保存失败：${e instanceof Error ? e.message : String(e)}`);
      }
    },
    [],
  );

  /**
   * ★ v4.114.0（G9）：保存来源 / 作者。
   *   与后端语义一致：不传的字段不动，传空串才是显式清空 ——
   *   所以这里只把**用户实际编辑过的那一项**放进 patch。
   */
  const saveMeta = useCallback(
    async (id: string, patch: { author?: string; origin?: string }) => {
      try {
        await invoke('update_gallery_image', { req: { id, ...patch } });
        setImages((prev) =>
          prev.map((i) =>
            i.id === id
              ? {
                  ...i,
                  author: patch.author !== undefined ? patch.author || null : i.author,
                  origin: patch.origin !== undefined ? patch.origin || null : i.origin,
                }
              : i,
          ),
        );
        toast.ok('标注已保存');
      } catch (e) {
        toast.err(`标注保存失败：${e instanceof Error ? e.message : String(e)}`);
      }
    },
    [],
  );

  const setAsBg = useCallback(
    (img: GalleryImage) => {
      const src = srcOf(img);
      if (!src) {
        toast.err('图片还没有加载出来，稍候再试');
        return;
      }
      setCustomWallpaper(src, img.name, bgTune);
      setBg({ src, name: img.name });
      setBgApplied(true);
      toast.ok(`已将「${img.name}」设为软件背景`);
    },
    [srcOf, bgTune],
  );

  /**
   * ★ v4.113.0（C4）：取回原图字节（仅在缺失时）。
   *   从 openPreview 里抽出来，给 ← → 切换复用 —— 否则翻到下一张会停在缩略图占位上。
   */
  const ensureFull = useCallback(
    async (img: GalleryImage) => {
      if (img.kind !== 'local' || dataByUrl[img.id]) return;
      try {
        const full = await invoke<string | null>('get_gallery_image_data', { id: img.id, thumb: false });
        if (full) setDataByUrl((m) => ({ ...m, [img.id]: full }));
      } catch {
        /* 取原图失败：预览退回缩略图占位，不阻断 */
      }
    },
    [dataByUrl],
  );

  // 打开预览时，把当前自定义背景的微调参数作为初始值（没有则用默认）
  const openPreview = useCallback(
    async (img: GalleryImage) => {
      const c = getCustomWallpaper();
      if (c) {
        setBgTune({
          blur: c.blur ?? DEFAULT_TUNE.blur,
          dim: c.dim ?? DEFAULT_TUNE.dim,
          pos: c.pos ?? DEFAULT_TUNE.pos,
        });
      } else {
        setBgTune(DEFAULT_TUNE);
      }
      // ★ v4.109.0（G3）：网格只加载了缩略图；预览/设背景要原图。
      //   本地图若 dataByUrl 里还没有原图，先取回再开预览，避免预览显示成糊的缩略图。
      await ensureFull(img);
      setBgApplied(!!(c && srcOf(img) === c.src));
      setPreview(img);
    },
    [srcOf, ensureFull],
  );

  // ★ v4.112.0（C2）：单格渲染抽出来，虚拟化窗口与普通网格共用同一份，
  //   两条路径渲染出的格子必须一模一样（否则一越阈值就跳版）。
  const renderCell = useCallback(
    (img: GalleryImage) => (
      <GalleryCell
        key={img.id}
        img={img}
        selectMode={selectMode}
        selected={sel.has(img.id)}
        onToggleSel={() => toggleSel(img.id)}
        onLoaded={onCellLoaded}
        onOpen={() => openPreview(img)}
        onToggleFav={() => void toggleFav(img.id)}
        onRemove={() => void remove(img.id)}
        thumbTick={thumbTick}
      />
    ),
    [selectMode, sel, toggleSel, onCellLoaded, openPreview, toggleFav, remove, thumbTick],
  );

  // ★ v4.113.0（C4）画廊快捷键：只在**预览打开时**生效。
  //   为什么不给网格态绑键：网格里没有「当前图」的可见焦点，绑 Delete 就是误删；
  //   而预览态看着的就是那一张，← → / F / Delete 的语义毫无歧义。
  //   与音乐页一样跳过 INPUT/TEXTAREA/SELECT，不抢输入框的键。
  useEffect(() => {
    if (!preview) return;
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (t && /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName)) return;
      const idx = visible.findIndex((i) => i.id === preview.id);
      switch (e.code) {
        case 'ArrowLeft':
        case 'ArrowRight': {
          if (visible.length < 2) return;
          e.preventDefault();
          const d = e.code === 'ArrowRight' ? 1 : -1;
          const base = idx >= 0 ? idx : 0;
          const n = (base + d + visible.length) % visible.length;
          setPreview(visible[n]);
          // 与点开预览一致：翻到的这张若还没取过原图，补取一张（否则停在缩略图占位上）
          void ensureFull(visible[n]);
          break;
        }
        case 'KeyF': {
          e.preventDefault();
          void toggleFav(preview.id);
          break;
        }
        case 'Delete':
        case 'Backspace': {
          e.preventDefault();
          // 进的是回收站，可恢复 —— 所以敢绑在 Delete 上（remove 自己会关预览）
          void remove(preview.id);
          break;
        }
        case 'Escape': {
          e.preventDefault();
          setPreview(null);
          break;
        }
        default:
          break;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [preview, visible, toggleFav, remove, ensureFull]);

  // 拖动滑块/选位置：实时改写当前自定义背景的微调（若已设为背景立即生效预览）
  const tuneLive = useCallback(
    (patch: Partial<{ blur: number; dim: number; pos: string }>) => {
      setBgTune((t) => {
        const next = { ...t, ...patch };
        updateCustomWallpaper({ blur: next.blur, dim: next.dim, pos: next.pos });
        return next;
      });
    },
    [],
  );

  const clearBgFromPreview = useCallback(() => {
    clearCustomWallpaper();
    setBg(null);
    setBgApplied(false);
  }, []);

  const clearBg = useCallback(() => {
    clearCustomWallpaper();
    setBg(null);
    toast.ok('已取消自定义背景');
  }, []);

  const doExport = useCallback(async () => {
    if (images.length === 0) return toast.warn('画廊是空的');
    try {
      const localIds = images.filter((i) => i.kind === 'local').map((i) => i.id);
      const map = localIds.length
        ? await invoke<Record<string, string>>('get_gallery_images_data', { ids: localIds })
        : {};
      const payload = {
        v: 2,
        exportedAt: new Date().toISOString(),
        images: images.map((i) => ({
          id: i.id,
          name: i.name,
          kind: i.kind,
          sourceUrl: i.sourceUrl,
          tags: i.tags,
          favorite: i.favorite,
          width: i.width,
          height: i.height,
          dataUrl: i.kind === 'local' ? map[i.id] : undefined,
        })),
      };
      const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
      downloadBlob(blob, `brickdeck-gallery-${images.length}.json`);
      toast.ok(`已导出 ${images.length} 张（本地图含像素数据）`);
    } catch (e) {
      toast.err(`导出失败：${errText(e)}`);
    }
  }, [images]);

  const doImport = useCallback(
    async (file: File) => {
      const reader = new FileReader();
      reader.onload = async () => {
        try {
          const o = JSON.parse(String(reader.result));
          const arr = Array.isArray(o) ? o : Array.isArray(o?.images) ? o.images : null;
          if (!arr) return toast.err('文件里没有画廊图片');
          let added = 0;
          for (const t of arr) {
            if (typeof t?.id !== 'string' || typeof t?.name !== 'string') continue;
            const kind: 'local' | 'remote' = t.kind === 'remote' ? 'remote' : 'local';
            if (kind === 'local' && typeof t.dataUrl === 'string') {
              const { bytes, mime } = dataUrlToBytes(t.dataUrl);
              if (!bytes.length) continue;
              await invoke('add_gallery_image', {
                req: {
                  id: t.id,
                  name: t.name,
                  kind: 'local',
                  data: bytes,
                  mime,
                  tags: JSON.stringify(Array.isArray(t.tags) ? t.tags : []),
                },
              });
              added++;
            } else if (typeof t.sourceUrl === 'string' && /^https?:\/\//i.test(t.sourceUrl)) {
              await invoke('add_gallery_image', {
                req: {
                  id: t.id,
                  name: t.name,
                  kind: 'remote',
                  source_url: t.sourceUrl,
                  tags: JSON.stringify(Array.isArray(t.tags) ? t.tags : []),
                },
              });
              added++;
            }
          }
          if (added) {
            toast.ok(`导入 ${added} 张`);
            await load();
          } else {
            toast.warn('没有可导入的图片');
          }
        } catch (e) {
          toast.err(`解析失败：${e instanceof Error ? e.message : String(e)}`);
        }
      };
      reader.onerror = () => toast.err('读文件失败');
      reader.readAsText(file);
    },
    [load],
  );

  const inp: CSSProperties = {
    background: 'rgba(255,255,255,.04)',
    border: `1px solid ${C.line}`,
    borderRadius: 8,
    color: C.txt,
    padding: '8px 10px',
  };

  return (
    <div
      style={{ display: 'flex', flexDirection: 'column', gap: 12 }}
      onDragEnter={onDragEnterPanel}
      onDragOver={onDragOverPanel}
      onDragLeave={onDragLeavePanel}
      onDrop={onDropPanel}
    >
      {dragOver && (
        <div
          style={{
            position: 'fixed',
            inset: 0,
            zIndex: 50,
            pointerEvents: 'none',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            background: 'rgba(0,0,0,.45)',
          }}
        >
          <div
            style={{
              border: `3px dashed ${C.blue}`,
              borderRadius: 16,
              padding: '40px 60px',
              color: C.txt,
              fontSize: 18,
              fontWeight: 700,
              background: 'rgba(20,20,30,.85)',
            }}
          >
            📥 松开鼠标，导入到画廊
          </div>
        </div>
      )}
      <SectionTitle
        sub="保存 / 删除 / 下载图片，并一键设为软件背景。主动补充：收藏、标签筛选、放大预览、JSON 备份、回收站（误删可恢复）"
        right={
          <span style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
            <span style={{ fontSize: 12, color: C.dim }}>{images.length}/{MAX_IMAGES} 张</span>
            <Btn
              kind={srcOpen ? 'primary' : 'ghost'}
              onClick={() => setSrcOpen(true)}
              title="图片源：Met / Cleveland / NASA 官方公版图库，可检索、存入画廊、下载"
            >
              🌐 图源
            </Btn>
            <Btn
              kind={trashOpen ? 'primary' : 'ghost'}
              onClick={() => {
                setTrashOpen((v) => !v);
                void loadTrash();
              }}
              title="回收站：删除的图先放这里，可恢复或彻底删除"
            >
              🗑 回收站{trash.length > 0 ? ` (${trash.length})` : ''}
            </Btn>
          </span>
        }
      >
        画廊
      </SectionTitle>

      {srcOpen && (
        <ImageSourceBrowser onClose={() => setSrcOpen(false)} onSaved={() => void load()} />
      )}

      {/* 导入区 */}
      <Card>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <input
            value={urlText}
            onChange={(e) => setUrlText(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && void addUrl()}
            placeholder="网络图片地址：https://…/xxx.jpg"
            style={{ ...inp, flex: 1, minWidth: 220 }}
          />
          <input
            value={tagInput}
            onChange={(e) => setTagInput(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && void addUrl()}
            placeholder="标签（逗号/空格分隔，如 角色 立绘）"
            style={{ ...inp, width: 200 }}
            title="导入时给这批图打上的标签，用于后续筛选"
          />
          <Btn kind="primary" onClick={() => void addUrl()} disabled={!urlText.trim()}>＋ 保存网络图</Btn>
          {/* ★ v4.114.0（G9）：来源 / 作者标注。本地图与网络图共用同一组输入，
              导完不清空 —— 一批图往往同一出处，逐张重填才是折磨。 */}
          <input
            value={authorInput}
            onChange={(e) => setAuthorInput(e.target.value)}
            placeholder="作者（可空）"
            style={{ ...inp, width: 130 }}
            title="画这张图的人。可空 —— 不知道就留空，不猜"
          />
          <input
            value={originInput}
            onChange={(e) => setOriginInput(e.target.value)}
            placeholder="来源（可空）"
            style={{ ...inp, width: 130 }}
            title="从哪存的（站点名 / 出处）。下载被跨域挡住时，这行是唯一的溯源线索"
          />
          <input
            ref={fileRef}
            type="file"
            accept="image/*"
            multiple
            style={{ display: 'none' }}
            onChange={(e) => {
              void addFiles(e.target.files);
              e.target.value = '';
            }}
          />
          <Btn kind="ghost" onClick={() => fileRef.current?.click()} disabled={busy}>
            {busy ? '处理中…' : '导入本地图片'}
          </Btn>
          <Btn kind="ghost" onClick={() => void doExport()} title="把画廊（含本地图像素）存成 JSON">导出</Btn>
          <input
            type="file"
            accept="application/json,.json"
            style={{ display: 'none' }}
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) void doImport(f);
              e.target.value = '';
            }}
            id="gl-import"
          />
          <Btn kind="ghost" onClick={() => document.getElementById('gl-import')?.click()}>导入</Btn>
        </div>
        <div style={{ fontSize: 12, color: C.dim2, marginTop: 8, lineHeight: 1.7 }}>
          本地图会压缩到 1600px 宽再存到本机（SQLite 元数据 + 独立图片文件），不再受浏览器 5MB 上限限制。
          网络图只存地址、<b>原图不落本机</b>；会自动尝试生成一张 400px 缩略图供网格显示，取不到就如实标注「缩略图不可用」。
          打标签后可用下方「#标签」筛选。也可直接把图片<b>拖进本面板</b>批量导入。
        </div>
        {/* ★ v4.136.0（A8）远程图缩略图：真实状态 + 用户点才跑，绝不后台自动抓取 */}
        <div
          style={{
            marginTop: 8,
            paddingTop: 8,
            borderTop: '1px solid rgba(127,127,127,0.16)',
            display: 'flex',
            gap: 8,
            alignItems: 'center',
            flexWrap: 'wrap',
          }}
        >
          <span style={{ fontSize: 12, color: C.dim }}>
            🖼 远程图缩略图：{thumbErr ? '状态未知' : thumbTargets.length === 0 ? '全部已生成' : `${thumbTargets.length} 张待补`}
          </span>
          <Btn
            kind="ghost"
            onClick={() => void fillRemoteThumbs()}
            disabled={thumbBusy || thumbTargets.length === 0}
          >
            {thumbBusy ? '补齐中…' : '补齐缩略图'}
          </Btn>
          <span style={{ fontSize: 11, color: C.dim2 }}>
            只取字节压成 400px 小图，不下载原图到本机；逐张串行，失败逐条列原因
          </span>
        </div>
        {thumbErr && <div className="cp-hint" style={{ marginTop: 6 }}>{thumbErr}</div>}
        {thumbLog.length > 0 && (
          <div
            style={{
              marginTop: 6,
              fontSize: 11.5,
              color: C.dim,
              lineHeight: 1.6,
              maxHeight: 140,
              overflowY: 'auto',
            }}
          >
            {thumbLog.map((line, i) => (
              <div key={i}>{line}</div>
            ))}
          </div>
        )}
      </Card>

      {/* 当前背景状态 */}
      <Card>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
          <span style={{ fontSize: 13, color: C.txt, fontWeight: 600 }}>软件背景</span>
          {bg ? (
            <>
              <Tag color={C.green} solid>已设置：{bg.name}</Tag>
              <Btn kind="danger" onClick={clearBg}>取消背景</Btn>
            </>
          ) : (
            <span style={{ fontSize: 12, color: C.dim2 }}>尚未设置 —— 在下方任意图片上点「设为背景」即可</span>
          )}
          <span style={{ fontSize: 11.5, color: C.dim2, marginLeft: 'auto' }}>
            模糊/压暗/位置在图片「预览」里调
          </span>
        </div>
      </Card>

      {/* 筛选 */}
      {images.length > 0 && (
        <Card>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <Btn kind={filter === 'all' ? 'primary' : 'ghost'} onClick={() => setFilter('all')}>全部</Btn>
            <Btn kind={filter === 'fav' ? 'primary' : 'ghost'} onClick={() => setFilter('fav')}>★ 收藏</Btn>
            {tags.map((t) => (
              <Btn key={t} kind={tag === t ? 'primary' : 'ghost'} onClick={() => setTag(tag === t ? '' : t)}>
                #{t}
              </Btn>
            ))}
            {tag && <Btn kind="ghost" onClick={() => setTag('')}>清除标签</Btn>}
            <span style={{ marginLeft: 'auto' }}>

              <Btn
                kind={selectMode ? 'primary' : 'ghost'}
                onClick={() => {
                  if (selectMode) exitSelect();
                  else {
                    setSelectMode(true);
                    setSel(new Set());
                  }
                }}
                title="进入多选：批量收藏 / 加标签 / 移入回收站"
              >
                {selectMode ? '退出多选' : '多选'}
              </Btn>
            </span>
          </div>
          {/* ★ v4.110.0（G6）角色素材联动：按真实名册里的角色筛选（角色名即标签） */}
          {charIndex.length > 0 && (
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 6,
                flexWrap: 'wrap',
                marginTop: 8,
                paddingTop: 8,
                borderTop: `1px solid ${C.line}`,
              }}
            >
              <span style={{ fontSize: 12, color: C.dim2, flexShrink: 0 }}>角色：</span>
              {charIndex.map((c) => (
                <Btn
                  key={c.id}
                  kind={tag === c.name ? 'primary' : 'ghost'}
                  onClick={() => setTag(tag === c.name ? '' : c.name)}
                  title={`${c.account_label}${c.profession ? ` · ${c.profession}` : ''} · ${c.n} 张`}
                >
                  🎭 {c.name} {c.n}
                </Btn>
              ))}
            </div>
          )}
        </Card>
      )}

      {/* ★ v4.105.0（G5）批量操作条 */}
      {selectMode && images.length > 0 && (
        <Card>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
            <span style={{ fontSize: 13, fontWeight: 600, color: C.txt }}>已选 {sel.size} 张</span>
            <Btn kind="ghost" onClick={selectAllVisible}>全选可见（{visible.length}）</Btn>
            <Btn kind="ghost" onClick={() => setSel(new Set())} disabled={sel.size === 0}>清空选择</Btn>
            <span style={{ width: 1, height: 18, background: C.line }} />
            <Btn kind="ghost" onClick={() => void batchFav(true)} disabled={sel.size === 0}>★ 收藏</Btn>
            <Btn kind="ghost" onClick={() => void batchFav(false)} disabled={sel.size === 0}>取消收藏</Btn>
            <input
              value={batchTag}
              onChange={(e) => setBatchTag(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void batchAddTags();
              }}
              placeholder="加标签（逗号/空格分隔）"
              style={{ ...inp, width: 180 }}
              title="给选中的图追加这些标签（与已有标签合并）"
            />
            <Btn kind="ghost" onClick={() => void batchAddTags()} disabled={sel.size === 0 || !batchTag.trim()}>
              应用标签
            </Btn>
            <Btn kind="danger" onClick={() => void batchRemove()} disabled={sel.size === 0}>
              移入回收站
            </Btn>
            <Btn kind="ghost" onClick={exitSelect}>退出多选</Btn>
          </div>
        </Card>
      )}

      {/* ★ v4.111.0（C3）三态：骨架 / 读取失败 / 空 / 有内容 —— 顺序不能反，
          否则「失败」会被「空」吃掉，界面把故障说成没内容。 */}
      {loadState === 'loading' ? (
        <Card>
          <SkeletonGrid n={12} min={150} h={110} />
          <div style={{ fontSize: 12, color: C.dim2, marginTop: 10 }}>正在读取画廊…</div>
        </Card>
      ) : loadState === 'error' ? (
        <Card>
          <LoadFailed what="画廊" err={loadErr} onRetry={() => void load()} />
        </Card>
      ) : images.length === 0 ? (
        <Card>
          <Empty
            icon="🖼"
            title="画廊还是空的"
            desc="导入本地图片（自动压缩），或粘贴网络图片地址并打标签。点图片可放大、下载、设为背景。也可直接把图片拖进本面板。"
            action={
              <Btn kind="primary" onClick={() => fileRef.current?.click()}>
                选择图片导入
              </Btn>
            }
          />
        </Card>
      ) : visible.length === 0 ? (
        <Card>
          <Empty
            icon="🔍"
            title="没有匹配的图片"
            desc="换个筛选条件，或清除标签。"
            action={
              <Btn
                kind="plain"
                onClick={() => {
                  setTag('');
                  setFilter('all');
                }}
              >
                清除筛选
              </Btn>
            }
          />
        </Card>
      ) : grid.active ? (
        // ★ v4.112.0（C2 虚拟滚动）：只渲染窗口内的**行**，上下各留一块占位撑出滚动条。
        //   行高是实测的（量第一行），不是写死的常数 —— 写死必然与 CSS 漂移，
        //   漂移的结果就是滚到一半出现空白。overscan 上下各 2 行，宁可多渲染也不漏。
        <div ref={grid.boxRef} style={{ display: 'flex', flexDirection: 'column', gap: GRID_GAP }}>
          {grid.first > 0 && (
            <div style={{ height: grid.first * grid.rowH }} aria-hidden="true" />
          )}
          {gridRows.map((r) => (
            <div
              key={r}
              ref={r === grid.first ? grid.rowRef : undefined}
              style={{
                display: 'grid',
                gridTemplateColumns: `repeat(${grid.cols}, 1fr)`,
                gap: GRID_GAP,
              }}
            >
              {visible
                .slice(r * grid.cols, Math.min(visible.length, (r + 1) * grid.cols))
                .map(renderCell)}
            </div>
          ))}
          {tailRows > 0 && <div style={{ height: tailRows * grid.rowH }} aria-hidden="true" />}
        </div>
      ) : (
        <div
          style={{
            display: 'grid',
            gridTemplateColumns: `repeat(auto-fill, minmax(${GRID_MIN}px, 1fr))`,
            gap: GRID_GAP,
          }}
        >
          {visible.map(renderCell)}
        </div>
      )}

      {/* ★ v4.104.0（G4）回收站：删除先这里，可恢复 / 彻底删除 / 清空 */}
      {trashOpen && (
        <Card>
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 8, flexWrap: 'wrap' }}>
            <span style={{ fontSize: 13, fontWeight: 600, color: C.txt }}>回收站</span>
            <span style={{ fontSize: 11.5, color: C.dim2 }}>
              {trash.length} 张 —— 删除的图先放这里，可恢复；彻底删除才真删
            </span>
            <span style={{ marginLeft: 'auto', display: 'flex', gap: 6 }}>
              <Btn kind="danger" onClick={() => void emptyTrash()} disabled={trash.length === 0 || trashBusy}>
                {trashBusy ? '清空中…' : '清空回收站'}
              </Btn>
              <Btn kind="ghost" onClick={() => setTrashOpen(false)}>收起</Btn>
            </span>
          </div>
          {trash.length === 0 ? (
            <div style={{ fontSize: 12, color: C.dim2 }}>回收站是空的。</div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
              {trash.map((img) => (
                <div
                  key={img.id}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: 8,
                    padding: '6px 8px',
                    borderRadius: 8,
                    background: 'rgba(127,127,127,0.06)',
                  }}
                >
                  <span style={{ fontSize: 13, flexShrink: 0 }}>{img.kind === 'remote' ? '🌐' : '🖼'}</span>
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <div
                      style={{ fontSize: 13, color: C.txt, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                      title={img.name}
                    >
                      {img.name}
                    </div>
                    <div style={{ fontSize: 11, color: C.dim2 }}>
                      {img.deletedAt ? `删除于 ${new Date(img.deletedAt).toLocaleString()}` : '已删除'}
                      {img.tags.length > 0 ? ` · #${img.tags.join(' #')}` : ''}
                    </div>
                  </div>
                  <Btn kind="ghost" onClick={() => void restore(img.id)}>恢复</Btn>
                  <Btn kind="danger" onClick={() => void purge(img.id)}>彻底删除</Btn>
                </div>
              ))}
            </div>
          )}
        </Card>
      )}

      <Note kind="info">
        画廊数据存到<b>本机应用目录</b>（SQLite 元数据 + 独立图片文件，与 brickdeck.db 同库），
        不再依赖浏览器 local 空间，清浏览器数据也不会丢。重要图片仍建议用「导出」另存一份。
      </Note>

      {/* ★ v4.113.0（C4）：快捷键只在预览打开时存在，说清楚适用范围，别让人在网格里乱按 */}
      <div style={{ fontSize: 11.5, color: C.dim2, marginTop: -2 }}>
        快捷键（<b>仅在放大预览打开时</b>）：<b>← →</b> 上一张/下一张 · <b>F</b> 收藏 ·{' '}
        <b>Delete</b> 移入回收站（可恢复）· <b>Esc</b> 关闭
      </div>

      {/* ★ v4.113.0（C4）：key=preview.id —— 用 ← → 翻图时强制重挂弹窗，
          否则内部 state（标签草稿等）还留着上一张的值，输入框会说谎 */}
      {preview && (
        <PreviewModal
          key={preview.id}
          img={preview}
          src={srcOf(preview)}
          onClose={() => setPreview(null)}
          onSetBg={() => setAsBg(preview)}
          onDownload={() => triggerDownload(srcOf(preview), preview.name)}
          onToggleFav={() => void toggleFav(preview.id)}
          onSaveTags={(tags) => void saveTags(preview.id, tags)}
          onSaveMeta={(patch) => void saveMeta(preview.id, patch)}
          onRemove={() => void remove(preview.id)}
          bgTune={bgTune}
          bgApplied={bgApplied}
          onTune={tuneLive}
          onClearBg={clearBgFromPreview}
          chars={chars}
        />
      )}
    </div>
  );
}

const GalleryCell = memo(function GalleryCell({
  img,
  selectMode,
  selected,
  onToggleSel,
  onLoaded,
  onOpen,
  onToggleFav,
  onRemove,
  thumbTick,
}: {
  img: GalleryImage;
  selectMode: boolean;
  selected: boolean;
  onToggleSel: () => void;
  onLoaded: (id: string, src: string) => void;
  onOpen: () => void;
  onToggleFav: () => void;
  onRemove: () => void;
  thumbTick: number;
}) {
  const ref = useRef<HTMLDivElement | null>(null);
  // 本地图初始为空，待进入视口再懒取；网络图直接用 source_url。
  const [src, setSrc] = useState<string>(() =>
    img.kind === 'remote' ? (img.sourceUrl ?? '') : '',
  );

  // ★ v4.102.0（P3 画廊懒加载）：进入视口（含下方 300px 预取区）才取这张图的字节，
  // 取回后既驱动本格显示，也经 onLoaded 汇进父级 dataByUrl 供预览/设为背景使用。
  useEffect(() => {
    if (img.kind !== 'local' || src) return;
    const el = ref.current;
    if (!el) return;
    let cancelled = false;
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (e.isIntersecting) {
            io.disconnect();
            void (async () => {
              try {
                // ★ v4.109.0（G3）：网格优先取 400px 缩略图（省内存）；
                //   没缩略图（老图）或取失败 → 回退原图，并把原图汇进 dataByUrl 供预览/设背景。
                const t = await invoke<string | null>('get_gallery_image_data', {
                  id: img.id,
                  thumb: true,
                });
                if (cancelled) return;
                if (t) {
                  setSrc(t);
                  return;
                }
                const s = await invoke<string | null>('get_gallery_image_data', { id: img.id, thumb: false });
                if (!cancelled && s) {
                  setSrc(s);
                  onLoaded(img.id, s);
                }
              } catch {
                /* 单图加载失败：保留占位，不阻断整页 */
              }
            })();
          }
        }
      },
      { rootMargin: '300px' },
    );
    io.observe(el);
    return () => {
      cancelled = true;
      io.disconnect();
    };
  }, [img.kind, img.id, src, onLoaded]);

  // ★ v4.136.0（A8）：远程图优先用本机的 400px 缩略图。
  //   初始值仍是 source_url（首屏立刻出图），**取到缩略图才替换**；
  //   没有缩略图 / 取失败就保持原样回退，行为与 A8 之前完全一致。
  //   thumbTick 由「补齐缩略图」按钮递增，用来重取，不整页重载。
  useEffect(() => {
    if (img.kind !== 'remote') return;
    let cancelled = false;
    void (async () => {
      try {
        const t = await invoke<string | null>('get_gallery_image_data', {
          id: img.id,
          thumb: true,
        });
        if (!cancelled && t) setSrc(t);
      } catch {
        /* 没有缩略图：继续用 source_url，不阻断整页 */
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [img.kind, img.id, thumbTick]);

  return (
    <div
      className="ui-card"
      style={{
        padding: 8,
        display: 'flex',
        flexDirection: 'column',
        gap: 6,
        outline: selected ? `2px solid ${C.green}` : 'none',
        outlineOffset: -2,
        borderRadius: 10,
        // ★ v4.150.0：屏幕外的格子跳过渲染/布局，200 张图滚动更稳（图片本身仍懒加载）。
        contentVisibility: 'auto',
        containIntrinsicSize: '260px',
      }}
    >
      <div
        ref={ref}
        onClick={selectMode ? onToggleSel : onOpen}
        style={{ position: 'relative', cursor: 'pointer', borderRadius: 8, overflow: 'hidden', aspectRatio: '1 / 1', background: 'rgba(0,0,0,.3)' }}
      >
        {src ? (
          <img
            src={src}
            alt={img.name}
            loading="lazy"
            decoding="async"
            style={{ width: '100%', height: '100%', objectFit: 'cover', display: 'block' }}
          />
        ) : (
          // ★ v4.111.0（C3）：图片字节未到时给微光占位块，不是一行「加载中…」文字。
          //   这里确实在等（IntersectionObserver 命中后才取单图字节），骨架不是装的。
          <SkeletonBox h="100%" r={8} />
        )}
        {img.favorite && (
          <span style={{ position: 'absolute', top: 4, left: 6, color: C.orange, fontSize: 14 }}>★</span>
        )}
        {selectMode && (
          <span
            style={{
              position: 'absolute',
              top: 2,
              right: 6,
              fontSize: 18,
              lineHeight: 1,
              color: selected ? C.green : C.dim2,
            }}
          >
            {selected ? '☑' : '☐'}
          </span>
        )}
      </div>
      <div style={{ fontSize: 11.5, color: C.dim, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }} title={img.name}>
        {img.name}
      </div>
      {!selectMode && (
        <div style={{ display: 'flex', gap: 4 }}>
          <button className="ui-btn ghost" onClick={onToggleFav} title="收藏" type="button">
            {img.favorite ? '★' : '☆'}
          </button>
          <button className="ui-btn ghost" onClick={onOpen} title="预览/更多" type="button">⋯</button>
          <button className="ui-btn danger" onClick={onRemove} title="移入回收站（可恢复）" type="button">🗑</button>
        </div>
      )}
    </div>
  );
});

function PreviewModal({
  img,
  src,
  onClose,
  onSetBg,
  onDownload,
  onToggleFav,
  onSaveTags,
  onRemove,
  bgTune,
  bgApplied,
  onTune,
  onClearBg,
  chars,
  onSaveMeta,
}: {
  img: GalleryImage;
  src: string;
  onClose: () => void;
  onSetBg: () => void;
  onDownload: () => void;
  onToggleFav: () => void;
  onSaveTags: (tags: string[]) => void;
  onRemove: () => void;
  bgTune: { blur: number; dim: number; pos: string };
  bgApplied: boolean;
  onTune: (patch: Partial<{ blur: number; dim: number; pos: string }>) => void;
  onClearBg: () => void;
  chars: CharOpt[];
  /** ★ v4.114.0（G9）：保存来源/作者。传空串 = 显式清空 */
  onSaveMeta: (patch: { author?: string; origin?: string }) => void;
}) {
  const [draft, setDraft] = useState(img.tags.join(', '));
  // ★ v4.114.0（G9）：来源/作者草稿。父级用 key=img.id 重挂本弹窗，换图自动重置。
  const [authorDraft, setAuthorDraft] = useState(img.author ?? '');
  const [originDraft, setOriginDraft] = useState(img.origin ?? '');
  const POS: { label: string; v: string }[] = [
    { label: '居中', v: 'center' },
    { label: '上', v: 'center top' },
    { label: '下', v: 'center bottom' },
    { label: '左', v: 'left center' },
    { label: '右', v: 'right center' },
  ];
  return (
    <Modal
      title={img.name}
      onClose={onClose}
      footer={
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <Btn kind="primary" onClick={onSetBg}>设为背景</Btn>
          <Btn kind="ghost" onClick={onDownload}>下载</Btn>
          <Btn kind="ghost" onClick={onToggleFav}>
            {img.favorite ? '★ 取消收藏' : '☆ 收藏'}
          </Btn>
          <Btn kind="danger" onClick={onRemove}>移入回收站</Btn>
          <Btn kind="ghost" onClick={onClose}>关闭</Btn>
        </div>
      }
    >
      <div style={{ display: 'flex', justifyContent: 'center', background: 'rgba(0,0,0,.25)', borderRadius: 10, padding: 8 }}>
        <img
          src={src}
          alt={img.name}
          style={{ maxWidth: '100%', maxHeight: '60vh', borderRadius: 8, objectFit: 'contain' }}
        />
      </div>
      <div style={{ marginTop: 10 }}>
        <div style={{ fontSize: 12, color: C.dim, marginBottom: 4 }}>
          标签（逗号/空格分隔，回车保存 · # 可筛选）
        </div>
        <input
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') onSaveTags(parseTagInput(draft));
          }}
          style={{ ...{ background: 'rgba(255,255,255,.04)', border: `1px solid ${C.line}`, borderRadius: 8, color: C.txt, padding: '8px 10px' }, width: '100%' }}
        />
        {/* ★ v4.110.0（G6）：点角色名即打/取消该角色标签，不用手打（名册里的真名，不会拼错） */}
        {chars.length > 0 && (
          <div style={{ display: 'flex', gap: 6, marginTop: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <span style={{ fontSize: 11.5, color: C.dim2 }}>角色：</span>
            {chars.map((c) => {
              const on = parseTagInput(draft).includes(c.name);
              return (
                <Btn
                  key={c.id}
                  kind={on ? 'primary' : 'ghost'}
                  onClick={() => {
                    const cur = parseTagInput(draft);
                    const next = cur.includes(c.name)
                      ? cur.filter((x) => x !== c.name)
                      : [...cur, c.name];
                    setDraft(next.join(' '));
                    onSaveTags(next);
                  }}
                  title={`${c.account_label}${c.profession ? ` · ${c.profession}` : ''}`}
                >
                  🎭 {c.name}
                </Btn>
              );
            })}
          </div>
        )}
        {img.tags.length > 0 && (
          <div style={{ display: 'flex', gap: 6, marginTop: 8, flexWrap: 'wrap' }}>
            {img.tags.map((t) => (
              <Tag key={t} color={C.cyan}>#{t}</Tag>
            ))}
          </div>
        )}
      </div>

      {/* ★ v4.114.0（G9）来源 / 作者：可改可清。
          为什么值得两个输入框：网络图只存了个 URL，过几个月根本想不起是谁画的、从哪存的；
          下载被跨域挡住只能浏览器打开原图时，这行就是唯一的溯源线索。 */}
      <div style={{ marginTop: 12 }}>
        <div style={{ fontSize: 12, color: C.dim, marginBottom: 6 }}>来源 / 作者（回车保存，留空即清除）</div>
        <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
          <input
            value={authorDraft}
            onChange={(e) => setAuthorDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') onSaveMeta({ author: authorDraft.trim() });
            }}
            placeholder="作者（可空）"
            style={{ ...{ background: 'rgba(255,255,255,.04)', border: `1px solid ${C.line}`, borderRadius: 8, color: C.txt, padding: '8px 10px' }, flex: 1, minWidth: 140 }}
          />
          <input
            value={originDraft}
            onChange={(e) => setOriginDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') onSaveMeta({ origin: originDraft.trim() });
            }}
            placeholder="来源（可空）"
            style={{ ...{ background: 'rgba(255,255,255,.04)', border: `1px solid ${C.line}`, borderRadius: 8, color: C.txt, padding: '8px 10px' }, flex: 1, minWidth: 140 }}
          />
          <Btn
            kind="ghost"
            onClick={() => onSaveMeta({ author: authorDraft.trim(), origin: originDraft.trim() })}
          >
            保存标注
          </Btn>
        </div>
        {/* 有值才显示标签条 —— 不摆一排永远写着「未知」的空标签 */}
        {(img.author || img.origin) && (
          <div style={{ display: 'flex', gap: 6, marginTop: 8, flexWrap: 'wrap' }}>
            {img.author ? <Tag color={C.purple}>✍ {img.author}</Tag> : null}
            {img.origin ? <Tag color={C.green}>🔗 {img.origin}</Tag> : null}
          </div>
        )}
      </div>

      {/* G8 设背景微调：模糊 / 压暗 / 位置，拖动即实时生效（已设为背景时） */}
      <div style={{ marginTop: 14, padding: 12, borderRadius: 10, background: 'rgba(127,127,127,0.06)' }}>
        <div style={{ fontSize: 12, color: C.dim, marginBottom: 8 }}>
          软件背景微调{bgApplied ? '（已实时生效，可继续调）' : '（点「设为背景」后实时生效）'}
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
          <span style={{ fontSize: 12, color: C.txt, width: 48, flexShrink: 0 }}>模糊</span>
          <input
            type="range" min={0} max={20} step={1} value={bgTune.blur}
            onChange={(e) => onTune({ blur: Number(e.target.value) })}
            style={{ flex: 1 }}
          />
          <span style={{ fontSize: 12, color: C.dim2, width: 34, textAlign: 'right' }}>{bgTune.blur}px</span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBottom: 8 }}>
          <span style={{ fontSize: 12, color: C.txt, width: 48, flexShrink: 0 }}>压暗</span>
          <input
            type="range" min={0} max={0.9} step={0.02} value={bgTune.dim}
            onChange={(e) => onTune({ dim: Number(e.target.value) })}
            style={{ flex: 1 }}
          />
          <span style={{ fontSize: 12, color: C.dim2, width: 34, textAlign: 'right' }}>{bgTune.dim.toFixed(2)}</span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap' }}>
          <span style={{ fontSize: 12, color: C.txt, width: 48, flexShrink: 0 }}>位置</span>
          {POS.map((p) => (
            <Btn
              key={p.v}
              kind={bgTune.pos === p.v ? 'primary' : 'ghost'}
              onClick={() => onTune({ pos: p.v })}
            >
              {p.label}
            </Btn>
          ))}
        </div>
        {bgApplied && (
          <div style={{ marginTop: 10 }}>
            <Btn kind="danger" onClick={onClearBg}>
              取消当前背景
            </Btn>
          </div>
        )}
      </div>
    </Modal>
  );
}
