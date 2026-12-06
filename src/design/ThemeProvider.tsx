// 主题 Provider —— 把 design/theme.ts 真正接到界面上
//
// ★ 为什么必须有这个文件：
//   theme.ts 早就写好了，但 App.tsx 从没 import 过它。
//   结果「主题」页签能改配置、能预览，主界面却一张壁纸都不显示 ——
//   典型的"配置存下来了，但没人消费"。这里就是那个消费方。
//
// ★ 两个刻意的设计：
//   1) 壁纸先 new Image() 预加载，加载完成才贴上去。
//      直接设 background-image 会先闪一下空白再出图，切页签时很难看。
//   2) 强调色走 CSS 变量 --accent / --accent2，写在 documentElement 上。
//      这样换主题时不用重渲染 25 个面板，改一个变量全站生效。
//
// ⚠️ 本模块只做视觉展示，不涉及任何游戏操作。

import {
  createContext, useCallback, useContext, useEffect, useMemo, useState,
  type ReactNode,
} from 'react';
import {
  THEME_ACCENT, THEME_ACCENT2, fileFor, loadTheme, pickRes, saveTheme,
  wallpaperUrl, type ThemeCfg, type ThemeConf, type ThemeId,
} from './theme';
import {
  getCustomWallpaper, subscribeCustomWallpaper, type CustomWallpaper,
} from './wallpaper';

type ThemeCtx = {
  conf: ThemeConf;
  cfg: ThemeCfg | null;
  cfgErr: string | null;
  res: string;
  accent: string;
  accent2: string;
  set: (p: Partial<ThemeConf>) => void;
  reset: () => void;
  fileOf: (slot: string) => string | null;
  urlOf: (slot: string) => string | null;
};

const Ctx = createContext<ThemeCtx | null>(null);

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [conf, setConf] = useState<ThemeConf>(loadTheme);
  const [cfg, setCfg] = useState<ThemeCfg | null>(null);
  const [cfgErr, setCfgErr] = useState<string | null>(null);

  // 只在启动时读一次配置表。壁纸目录缺失时不报错到界面上，
  // 只记在 cfgErr 里由主题页签提示，主界面照常可用（退化为纯色背景）。
  useEffect(() => {
    let alive = true;
    fetch('wallpapers/themes.json')
      .then((r) => {
        if (!r.ok) throw new Error(`HTTP ${r.status}`);
        return r.json() as Promise<ThemeCfg>;
      })
      .then((j) => { if (alive) { setCfg(j); setCfgErr(null); } })
      .catch((e) => { if (alive) setCfgErr(String(e?.message ?? e)); });
    return () => { alive = false; };
  }, []);

  const res = useMemo(
    () => pickRes(conf.res, Object.keys(cfg?.resolutions ?? {})),
    [conf.res, cfg],
  );

  const set = useCallback((p: Partial<ThemeConf>) => {
    setConf((c) => {
      const n = { ...c, ...p };
      saveTheme(n);
      return n;
    });
  }, []);

  const reset = useCallback(() => {
    setConf((c) => {
      const n = { ...c, theme: 'byuse' as ThemeId, blur: 2, dim: 0.62, res: 'auto' as const };
      saveTheme(n);
      return n;
    });
  }, []);

  // 写 CSS 变量：换主题 = 改两个变量，25 个面板不用重渲染
  useEffect(() => {
    const r = document.documentElement;
    const a = THEME_ACCENT[conf.theme] ?? THEME_ACCENT.byuse;
    const b = THEME_ACCENT2[conf.theme] ?? THEME_ACCENT2.byuse;
    r.style.setProperty('--accent', a);
    r.style.setProperty('--accent2', b);
    r.style.setProperty('--wall-dim', String(conf.dim));
    r.style.setProperty('--wall-blur', `${conf.blur}px`);
    r.dataset.theme = conf.theme;
    // ★ v2.24.0：导航栏款式写到 <html data-nav>，CSS 用 [data-nav="…"] 切换外观。
    //   这样切款式不用重渲染任何面板，和强调色走同一套机制。
    r.dataset.nav = conf.nav;
  }, [conf]);

  const fileOf = useCallback(
    (slot: string) => fileFor(cfg, conf.theme, slot),
    [cfg, conf.theme],
  );
  const urlOf = useCallback(
    (slot: string) => wallpaperUrl(fileFor(cfg, conf.theme, slot), res),
    [cfg, conf.theme, res],
  );

  const value = useMemo<ThemeCtx>(() => ({
    conf, cfg, cfgErr, res,
    accent: THEME_ACCENT[conf.theme] ?? THEME_ACCENT.byuse,
    accent2: THEME_ACCENT2[conf.theme] ?? THEME_ACCENT2.byuse,
    set, reset, fileOf, urlOf,
  }), [conf, cfg, cfgErr, res, set, reset, fileOf, urlOf]);

  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useTheme(): ThemeCtx {
  const v = useContext(Ctx);
  if (!v) throw new Error('useTheme 必须在 ThemeProvider 内使用');
  return v;
}

/**
 * 板块壁纸层。
 *
 * 固定定位铺满视口，随当前页签换图。图未加载完时不显示，
 * 避免出现"先白一下再出图"。
 */
export function ThemeBackdrop({ slot }: { slot: string }) {
  const { conf, urlOf } = useTheme();
  const url = urlOf(slot);
  const [shown, setShown] = useState<string | null>(null);

  // ★ v4.92.0：画廊「设为背景」写入的自定义壁纸，作为最上层背景覆盖主题壁纸。
  //   用订阅而非 props —— GalleryPanel 写、这里收，无需层层透传。
  const [custom, setCustom] = useState<CustomWallpaper | null>(() => getCustomWallpaper());
  useEffect(() => subscribeCustomWallpaper(setCustom), []);

  useEffect(() => {
    if (conf.theme === 'none' || !url) { setShown(null); return; }
    let alive = true;
    const im = new Image();
    im.onload = () => { if (alive) setShown(url); };
    im.onerror = () => { if (alive) setShown(null); };
    im.src = url;
    // 图已在缓存里时 onload 可能同步触发，兜一下
    if (im.complete) setShown(url);
    return () => { alive = false; };
  }, [url, conf.theme]);

  return (
    <>
      <div className={`app-bg${shown ? '' : ' app-bg-solid'}`} aria-hidden>
        {shown && (
          <>
            <div className="app-bg-img" style={{ backgroundImage: `url("${shown}")` }} />
            <div className="app-bg-mask" />
          </>
        )}
      </div>
      {/* 自定义背景：永远盖在主题壁纸之上；暗化/模糊复用 .app-bg-mask/.app-bg-img 的 CSS 变量 */}
      {custom && (
        <div className="app-bg" aria-hidden>
          <div
            className="app-bg-img"
            style={{
              backgroundImage: `url("${custom.src}")`,
              filter: `blur(${custom.blur ?? 2}px)`,
              backgroundPosition: custom.pos ?? 'center',
            }}
          />
          <div
            className="app-bg-mask"
            style={{ background: `rgba(8,11,20,${custom.dim ?? 0.62})` }}
          />
        </div>
      )}
    </>
  );
}
