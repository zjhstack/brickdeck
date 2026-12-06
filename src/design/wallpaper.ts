// 自定义软件背景 —— 画廊「设为背景」与主题壁纸之间的桥梁
//
// ★ 为什么单独抽一层：
//   主题壁纸走 wallpapers/themes.json 的槽位体系（按板块配图，需改配置+放图）。
//   画廊要的是「任意一张用户存的图，一键变成全软件背景」，不该去动主题配置。
//   所以这里只是一个 localStorage 里的「当前自定义背景」，GalleryPanel 写、ThemeBackdrop 读。
//
// ★ 设计：仅一处真源 + 订阅。
//   任何面板（画廊/主题）写这里，ThemeBackdrop 通过 subscribe 自动刷新，无需层层传 props。
//   背景图可以是 data URL（导入的文件）或 https URL（网络图）—— 显示层用 background-image 都能吃。

export interface CustomWallpaper {
  /** 图片地址：data URL 或 https 直链 */
  src: string;
  /** 展示用名字（文件名 / 用户起的名） */
  name: string;
  /** 设置时间 */
  since: number;
  /** 模糊半径(px)，不填用全局主题默认值 */
  blur?: number;
  /** 压暗强度(0~1)，不填用全局主题默认值 */
  dim?: number;
  /** 背景位置（CSS background-position），不填居中 */
  pos?: string;
}

const K = 'brickdeck.wallpaper.custom.v1';

function read(): CustomWallpaper | null {
  try {
    const s = localStorage.getItem(K);
    if (!s) return null;
    const o = JSON.parse(s) as Partial<CustomWallpaper>;
    if (typeof o.src === 'string' && o.src) {
      return { src: o.src, name: typeof o.name === 'string' ? o.name : '自定义背景', since: o.since ?? Date.now() };
    }
    return null;
  } catch {
    return null;
  }
}

function write(v: CustomWallpaper | null): void {
  try {
    if (v) localStorage.setItem(K, JSON.stringify(v));
    else localStorage.removeItem(K);
  } catch {
    /* 隐私模式 / 配额满：静默失败，由调用方提示 */
  }
}

const listeners = new Set<(v: CustomWallpaper | null) => void>();

/** 设置自定义背景（GalleryPanel / 主题页调用）。opts 可带单图专属的模糊/压暗/位置微调 */
export function setCustomWallpaper(
  src: string,
  name: string,
  opts?: { blur?: number; dim?: number; pos?: string },
): void {
  const v: CustomWallpaper = {
    src,
    name,
    since: Date.now(),
    blur: opts?.blur,
    dim: opts?.dim,
    pos: opts?.pos,
  };
  write(v);
  listeners.forEach((cb) => cb(v));
}

/** 仅更新当前自定义背景的微调参数（模糊/压暗/位置），不换图 */
export function updateCustomWallpaper(
  patch: Partial<Pick<CustomWallpaper, 'blur' | 'dim' | 'pos'>>,
): void {
  const cur = read();
  if (!cur) return;
  const next: CustomWallpaper = { ...cur, ...patch };
  write(next);
  listeners.forEach((cb) => cb(next));
}

/** 取消自定义背景 */
export function clearCustomWallpaper(): void {
  write(null);
  listeners.forEach((cb) => cb(null));
}

/** 读取当前自定义背景（非响应式，仅供一次性初始化） */
export function getCustomWallpaper(): CustomWallpaper | null {
  return read();
}

/** 订阅变化，返回取消订阅函数 */
export function subscribeCustomWallpaper(cb: (v: CustomWallpaper | null) => void): () => void {
  listeners.add(cb);
  return () => listeners.delete(cb);
}
