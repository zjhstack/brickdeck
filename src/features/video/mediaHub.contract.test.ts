// ★ v4.150.0 影音中心契约守卫
//
// 钉住这一版最容易「以后改坏」的几条：
//   1. 联网 IPC 必须 async + spawn_blocking（v4.149 首开卡死真凶，回退即红）。
//   2. 迁移只建表，不许往里灌业务数据。
//   3. 不可用的图片源永远不能默认开启，且必须写清原因（不装假源）。
//   4. 图片源只允许官方 CDN 白名单，存入画廊前必须校验。
//   5. 视频 / 直播 / 短视频 三板块都在，且所有播放板块都有列表式播放记录。
//   6. 分辨率档位必须来自真实源（NASA 官方资产 / HLS master / 酷狗 hd-sd），不伪造像素。
//   7. hls.js 必须动态 import（不进首屏包）。

import { describe, expect, it } from 'vitest';

const FE = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;
const RS = import.meta.glob('../../../src-tauri/src/**/*.{rs,sql}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function fe(suffix: string): string {
  const k = Object.keys(FE).find((p) => p.endsWith(suffix));
  if (!k) throw new Error(`找不到前端源码：${suffix}`);
  return FE[k];
}
function rs(suffix: string): string {
  const k = Object.keys(RS).find((p) => p.endsWith(suffix));
  if (!k) throw new Error(`找不到后端源码：${suffix}`);
  return RS[k];
}

/** 取一个 Rust 函数体（从 `pub async fn name` / `pub fn name` / 私有 `fn name` 到配对的 `}`） */
function fnBody(src: string, name: string): string {
  const re = new RegExp(String.raw`(?:^|\n)\s*(?:pub\s+)?(?:async\s+)?fn\s+${name}\s*\(`);
  const m = re.exec(src);
  if (!m) return '';
  const start = m.index;
  const open = src.indexOf('{', start);
  if (open < 0) return '';
  let depth = 0;
  for (let i = open; i < src.length; i += 1) {
    if (src[i] === '{') depth += 1;
    else if (src[i] === '}') {
      depth -= 1;
      if (depth === 0) return src.slice(start, i + 1);
    }
  }
  return src.slice(start);
}

describe('v4.150 影音中心：联网 IPC 不冻结 UI', () => {
  const ipc = rs('/ipc/media.rs');

  const net = ['search_nasa_videos', 'list_featured_videos', 'resolve_nasa_video', 'list_live_channels', 'probe_media_url', 'open_in_external_player', 'search_image_source', 'resolve_image_source_full', 'save_image_source_to_gallery', 'check_image_source'];

  it.each(net)('%s 是 async 且走 spawn_blocking', (name) => {
    const body = fnBody(ipc, name);
    expect(body, `${name} 必须存在`).toBeTruthy();
    expect(body).toContain('pub async fn');
    expect(body).toContain('spawn_blocking');
  });

  it('IPC 层不直接使用 reqwest::blocking（会把主线程冻住）', () => {
    expect(ipc).not.toContain('reqwest::blocking::Client');
  });

  it('图片源检索先释放 DB 锁再联网（短锁取值 → spawn_blocking）', () => {
    const body = fnBody(ipc, 'search_image_source');
    const lockAt = body.indexOf('lock_db');
    const spawnAt = body.indexOf('spawn_blocking');
    expect(lockAt).toBeGreaterThan(-1);
    expect(spawnAt).toBeGreaterThan(lockAt);
  });
});

describe('v4.150 迁移纪律', () => {
  it('0068/0069 只建表，不含 INSERT', () => {
    for (const f of ['/0068_media_plays.sql', '/0069_image_sources.sql']) {
      const sql = rs(f).toUpperCase();
      expect(sql).not.toContain('INSERT INTO');
      expect(sql).toContain('CREATE TABLE');
    }
  });

  it('media_plays 的 kind 白名单覆盖六个板块', () => {
    const src = rs('/core/media_plays.rs');
    expect(src).toContain('pub const KINDS');
    for (const k of ['video', 'live', 'short', 'mv', 'music', 'abook']) {
      expect(src).toContain(`"${k}"`);
    }
  });

  it('音乐 / 有声书播放会同步写统一流水', () => {
    // ★ v4.161.0：统一流水的**唯一写入方是前端**（recordMediaPlay，带真实的
    //   续播位置 position_secs）。后端 charts.rs / audiobook.rs 旧版会再写一次
    //   且 position_secs=0，media_plays 的 30 分钟去重策略是 UPDATE 原行 ——
    //   于是续播位置被抹成 0（用户下次续播从头开始，界面看起来"位置记录坏了"）。
    //   现在后端只管各自板块的播放计数表（music_plays / audiobook_plays）。
    const charts = rs('/core/charts.rs');
    const abook = rs('/core/audiobook.rs');
    expect(charts).not.toContain('core::media_plays::record_play');
    expect(abook).not.toContain('core::media_plays::record_play');
    // 前端两个板块都必须用 recordMediaPlay 写统一流水
    expect(fe('MusicPlayerPanel.tsx')).toContain('recordMediaPlay');
    expect(fe('AudiobookPanel.tsx')).toContain('recordMediaPlay');
    // 且必须带上真实的续播位置（不是 0）
    expect(fe('MusicPlayerPanel.tsx')).toContain('position_secs: Math.round(pendingSeekRef.current ?? 0)');
    expect(fe('AudiobookPanel.tsx')).toContain('position_secs: Math.round((pendingSeekRef.current ?? 0) * 1000) / 1000');
  });
});

describe('v4.150 图片源合规', () => {
  const src = rs('/core/image_sources.rs');

  it('不可用源标记 available:false 且带原因，且默认不启用', () => {
    expect(src).toContain('available: false');
    expect(src).toContain('Cloudflare 403');
    expect(src).toContain('API_KEY_MISSING');
    expect(src).toContain('None => (d.available, d.default_query.to_string())');
  });

  it('启用不可用源必须报错而不是静默成功', () => {
    const body = fnBody(src, 'set_source');
    expect(body).toContain('if !d.available');
    expect(body).toContain('return Err');
  });

  it('官方 CDN 白名单只含三家，且存入前校验', () => {
    expect(src).toContain('"images.metmuseum.org"');
    expect(src).toContain('"openaccess-cdn.clevelandart.org"');
    expect(src).toContain('"images-assets.nasa.gov"');
    const body = fnBody(src, 'save_to_gallery');
    expect(body).toContain('host_allowed');
    expect(body).toContain('return Err');
  });

  it('Met 用 v1.1（v1 已于 2026-10-01 退役 410）', () => {
    expect(src).toContain('collection/v1.1/search');
  });
});

describe('v4.150 视频 / 直播 / 短视频 三板块', () => {
  it('影音中心挂载三个独立板块', () => {
    const hub = fe('./VideoHubPanel.tsx');
    expect(hub).toContain('LongVideoSection');
    expect(hub).toContain('LiveSection');
    expect(hub).toContain('ShortVideoSection');
    expect(hub).toContain("useState<Sec>('video')");
  });

  it('页签注册五处齐全', () => {
    const app = fe('../../App.tsx');
    const cp = fe('../design/CommandPalette.tsx');
    expect(app).toContain('videoHub: lazy(');
    expect(app).toContain("{ key: 'videoHub'");
    expect(app).toContain('videoHub: ');
    expect(app).toContain("tab === 'videoHub'");
    expect(cp).toContain("key: 'videoHub'");
  });

  it('所有播放板块都有列表式播放记录', () => {
    const panels = ['./LongVideoSection.tsx', './LiveSection.tsx', './ShortVideoSection.tsx', './MvPanel.tsx', '../music/MusicPlayerPanel.tsx', '../audiobook/AudiobookPanel.tsx'];
    for (const p of panels) {
      expect(fe(p), `${p} 缺 PlayHistoryList`).toContain('PlayHistoryList');
    }
  });

  it('播放记录读取失败必须可重试，不伪装空', () => {
    const list = fe('../media/PlayHistoryList.tsx');
    expect(list).toContain('<LoadFailed');
    expect(list).toContain('onRetry');
    expect(list).toContain('还没有播放记录');
  });
});

describe('v4.150 分辨率与回退', () => {
  it('NASA 档位来自官方资产清单，像素未知就写 0 而不是编一个', () => {
    const src = rs('/core/media_hub.rs');
    expect(src).toContain('~orig');
    expect(src).toContain('~large');
    expect(src).toContain('width: 0');
    expect(src).toContain('官方清单未给分辨率');
  });

  it('直播档位从 master playlist 的 RESOLUTION 解析', () => {
    const src = rs('/core/media_hub.rs');
    expect(src).toContain('parse_hls_master');
    expect(src).toContain('RESOLUTION=');
    const ui = fe('./LiveSection.tsx');
    expect(ui).toContain('currentLevel');
  });

  it('在线 MV 保留 hd/sd 全部直链并可自动回退', () => {
    const core = rs('/core/online_mv.rs');
    expect(core).toContain('pub variants: Vec<MvVariant>');
    expect(core).toContain('backupdownurl');
    const ui = fe('./OnlineMvSection.tsx');
    expect(ui).toContain('vIdx + 1 < variants.length');
    expect(ui).toContain('画质档位');
  });

  it('本地 MV 仍如实标注单一清晰度，不摆假档位', () => {
    const mv = fe('./MvPanel.tsx');
    expect(mv).toContain('不提供多档切换');
  });
});

describe('v4.150 性能与兜底', () => {
  it('hls.js 只动态 import，不进首屏包', () => {
    const live = fe('./LiveSection.tsx');
    expect(live).toContain("await import('hls.js')");
    expect(live).not.toMatch(/import\s+Hls\s+from\s+'hls\.js'/);
  });

  it('外部播放器只允许公网 http(s) 或视频库内本地文件', () => {
    const src = rs('/core/media_hub.rs');
    const body = fnBody(src, 'open_in_external');
    expect(body).toContain('is_public_http');
    expect(body).toContain('只允许用外部播放器打开视频库内的本地文件');
    expect(body).toContain('canon.starts_with(&root)');
  });

  it('联网结果有进程内 TTL 缓存（切板块不重复打接口）', () => {
    expect(rs('/core/media_hub.rs')).toContain('fn cache_get');
    expect(rs('/core/image_sources.rs')).toContain('CACHE.get_or_init');
    expect(rs('/core/online_mv.rs')).toContain('fn cached_text');
  });

  it('画廊滚动用 content-visibility 跳过屏外格子', () => {
    expect(fe('../gallery/GalleryPanel.tsx')).toContain("contentVisibility: 'auto'");
  });
});

// 🔴 2026-11-23 实机踩到的坑：NASA ntv1 的 master.m3u8 返回 200，但它引用的
// master_500/700/2000 三个档位全是 404。只按 master 判可用 ⇒ 界面摆一个点下去
// 没反应的假 ON AIR。这组守卫钉死「master 200 不等于能播」。
describe('v4.150 直播可用性二级校验', () => {
  it('档位必须逐个拉子播放列表验证，全不通就判 error', () => {
    const src = rs('/core/media_hub.rs');
    expect(src).toContain('fn playable_variants');
    expect(src).toContain('fn child_playlist');
    expect(src).toContain("t.contains(\"#EXTM3U\")");
    const body = fnBody(src, 'live_channel');
    expect(body).toContain('playable_variants(parse_hls_master');
    // 不能只解析不验证就置 ok
    expect(body).not.toMatch(/let vs = parse_hls_master\(&text, def\.master\);\s*if vs\.is_empty\(\)/);
  });

  it('已停播频道保留条目但必须写原因、且不发网络请求', () => {
    const src = rs('/core/media_hub.rs');
    expect(src).toContain('nasa-tv-1');
    expect(src).toContain('master_500/700/2000');
    const body = fnBody(src, 'live_channel');
    expect(body).toMatch(/if !def\.live\s*\{[\s\S]*?return ch;/);
  });

  it('子播放列表探测有独立短超时，不拖慢整条频道', () => {
    expect(rs('/core/media_hub.rs')).toContain('http_get_text(url, 5, 64 * 1024)');
  });
});

// ★ v4.155：直播加载优化 + 分类体系。慢的根因是后端串行探测 + 前端全量阻塞；
// 并发后总耗时≈最慢单频道，不再累加；分类按内容主题派生，无源分类如实空态。
describe('v4.155 直播并发探测与分类', () => {
  it('list_live_channels 并发探测并按索引保序（不再串行累加耗时）', () => {
    const src = rs('/core/media_hub.rs');
    const body = fnBody(src, 'list_live_channels');
    expect(body).toContain('thread::scope');
    expect(body).toContain('s.spawn');
    expect(body).toContain('slots[i] = Some(ch)'); // 按原始索引回填，UI 顺序稳定
    expect(body).not.toMatch(/LIVE_DEFS\.iter\(\)\.map\(live_channel\)\.collect\(\)/);
  });

  it('并发探测有界退出 + panic 兜底为 error，绝不伪装 ok', () => {
    const body = fnBody(rs('/core/media_hub.rs'), 'list_live_channels');
    expect(body).toContain('Err(_) => break'); // 通道关闭有界退出
    expect(body).toContain('unwrap_or_else'); // 槽位缺失兜底
    expect(body).toContain('探测线程异常'); // 兜底状态是 error
  });

  it('缓存 TTL 拉长（master 120s / 子列表 180s），但探测超时仍 5s', () => {
    const src = rs('/core/media_hub.rs');
    expect(src).toContain('cached_get(def.master, 120,');
    expect(src).toContain('Duration::from_secs(180)');
    expect(src).toContain('http_get_text(url, 5, 64 * 1024)');
  });

  it('直播分类按内容主题映射频道；无频道分类返回空（不放假频道）', () => {
    const live = fe('./LiveSection.tsx');
    expect(live).toContain('channelsForLiveCategory');
    expect(live).toContain("'live-sports':  ['redbull-tv']");
    expect(live).toContain("'live-news':    ['nhk-world-japan']");
    expect(live).toContain("'live-music':   []");
    expect(live).toContain('该分类暂无可播频道');
  });

  it('点播与直播都挂载从注册表派生的 CategoryBar', () => {
    const long = fe('./LongVideoSection.tsx');
    const live = fe('./LiveSection.tsx');
    for (const [name, src] of [['长视频', long], ['直播', live]] as const) {
      expect(src, `${name} 缺 CategoryBar`).toContain('<CategoryBar');
      expect(src, `${name} 缺分类说明`).toContain('catbar-note');
    }
    const bar = fe('../media/CategoryBar.tsx');
    expect(bar).toContain("categoriesFor(scope)");
    expect(bar).toContain("c.availability === 'none'"); // none 分类不可点
  });
});

// 🔴 2026-11-23 实机真因：CSP 只写了 img-src / media-src，没写 connect-src ⇒ 退回
// default-src 'self' ⇒ hls.js 用 XHR 拉 m3u8 被拦（fetch 直接 Failed to fetch），
// 于是档位能显示、LIVE 标签也在，但 <video> 永远 readyState=0。MP4 走 media-src
// 所以看不出问题——只有 HLS 会中招。
describe('v4.150 CSP 放行 HLS 但不挡 IPC', () => {
  const CONF = import.meta.glob('../../../src-tauri/tauri.conf.json', {
    query: '?raw',
    import: 'default',
    eager: true,
  }) as Record<string, string>;

  it('connect-src 必须存在并包含 ipc 与 https', () => {
    const conf = Object.values(CONF)[0] || '';
    const m = /"csp"\s*:\s*"([^"]+)"/.exec(conf);
    expect(m, 'tauri.conf.json 里必须有 csp').toBeTruthy();
    const csp = m![1];
    expect(csp).toContain('connect-src');
    expect(csp).toContain('ipc:');
    expect(csp).toContain('http://ipc.localhost');
    expect(csp).toContain('https:');
  });
});

// 🔴 2026-11-23 第二个实机坑：把 variants[0]（= master 里的最高档子播放列表，
// 单码率）直接喂给 hls.js，它只解析出 1 个 level ⇒ 下拉只有「档 1」、切档无效、
// ABR 失效。必须喂 master，让 hls.js 自己做档位管理。
describe('v4.150 直播必须用 master 起播', () => {
  it('LiveSection 用 ch.master 而不是 variants[0]', () => {
    const live = fe('./LiveSection.tsx');
    expect(live).toContain('ch.master || ch.variants[0].url');
    expect(live).not.toMatch(/const source = ch\.variants\[0\]\.url;/);
  });

  it('后端 LiveChannel 暴露 master 字段并在 status=ok 时填上', () => {
    const src = rs('/core/media_hub.rs');
    expect(src).toContain('pub master: String');
    expect(src).toContain('ch.master = def.master.to_string()');
  });
});

// v4.152：2026-11-23 二级探测实机确认 NHK World-Japan 官方东京节点可播，
// 同时治理短视频 / 外部播放器把「读取失败」伪装成「确实没有」的假空态。
describe('v4.152 直播源扩充与假空态治理', () => {
  it('NHK World-Japan 官方 HLS 作为第二条可播频道', () => {
    const src = rs('/core/media_hub.rs');
    expect(src).toContain('nhk-world-japan');
    expect(src).toContain('media-tyo.hls.nhkworld.jp/hls/w/live/master.m3u8');
    // 实测证据必须写进代码注释，不许只贴一个 URL
    expect(src).toContain('2026-11-23');
    const ui = fe('./LiveSection.tsx');
    const hub = fe('./VideoHubPanel.tsx');
    expect(ui).toContain('NHK World-Japan');
    expect(hub).toContain('NHK World-Japan');
  });

  it('短视频两个来源分别记错：失败不再混进「没有短片」', () => {
    const short = fe('./ShortVideoSection.tsx');
    expect(short).toContain('srcErr');
    expect(short).toContain('setSrcErr');
    expect(short).toContain('来源读取失败');
    // 两个 Promise 各自 catch，不能再把失败压成空数组
    expect(short).toContain('local');
    expect(short).toContain('kugou');
    expect(short).not.toContain('.catch(() => [])');
  });

  it('外部播放器列表读取失败必须可见，不能伪装成没有播放器', () => {
    const live = fe('./LiveSection.tsx');
    expect(live).toContain('playersErr');
    expect(live).toContain('外部播放器列表读取失败');
    expect(live).not.toContain('.catch(() => setPlayers([]))');
  });
});

// ★ v4.153 P0：审计发现「能力宣称 ≠ 真能做到」——回放按钮全不可达、假 ON AIR、
// 短视频滑动即写播放记录、取址失败仍高亮选中。以下守卫先注入旧写法判红。
describe('v4.153 P0 能力可达性与诚实状态', () => {
  const replayable = [
    './LongVideoSection.tsx',
    './LiveSection.tsx',
    './ShortVideoSection.tsx',
    './MvPanel.tsx',
    '../music/MusicPlayerPanel.tsx',
    '../audiobook/AudiobookPanel.tsx',
  ];

  it.each(replayable)('%s 的播放记录必须接上 onReplay', (p) => {
    const src = fe(p);
    expect(src, `${p} 的 PlayHistoryList 没有 onReplay，历史行全是禁用按钮`).toMatch(
      /<PlayHistoryList\b[^>]*\bonReplay=/s,
    );
  });

  it('全局历史没有回放能力时说明去向，不说「该板块不支持」', () => {
    const hub = fe('./VideoHubPanel.tsx');
    expect(hub).toContain('replayHint=');
    expect(hub).toContain('对应板块的最近播放');
    const list = fe('../media/PlayHistoryList.tsx');
    expect(list).toContain('replayHint');
    expect(list).toContain('disabled={!onReplay}');
  });

  it('短视频只在真正开始播放后写历史，且不是 cur 变化就写', () => {
    const short = fe('./ShortVideoSection.tsx');
    expect(short).toContain('onPlay={() =>');
    expect(short).not.toContain('当前条目变化：记录一次播放');
    const at = short.indexOf('function markPlayed(');
    expect(at, '必须把记录动作抽成 onPlay 可调用的 markPlayed').toBeGreaterThan(-1);
    const fn = short.slice(at, at + 1200);
    expect(fn).toContain('recordMediaPlay');
    expect(fn).toContain('currentSrc');
  });

  it('短视频提示的外部播放器能力必须真的接上', () => {
    const short = fe('./ShortVideoSection.tsx');
    expect(short).toContain('openInExternalPlayer');
    expect(short).toContain('listExternalPlayers');
  });

  it('直播运行期失败时 ON AIR 与 LIVE 必须熄灭', () => {
    const live = fe('./LiveSection.tsx');
    expect(live).toMatch(/vdl-onair[\s\S]{0,240}playErr/);
    expect(live).toMatch(/className="vdl-chip"[\s\S]{0,80}|!playErr/);
    expect(live).toMatch(/onPlay=\{\(\) => \{\s*setPlaying\(true\)/);
  });

  it('HLS fatal 保留 details 而不是压成通用文案', () => {
    const api = fe('../media/mediaApi.ts');
    expect(api).toContain('describeMediaError(code: number, isHls: boolean, detail = \'\')');
    expect(api).toContain('detail ?');
    const live = fe('./LiveSection.tsx');
    expect(live).toContain('data.details');
    expect(live).not.toContain('setPlayErr(describeMediaError(0, true))');
  });

  it('VideoStage 外部播放器探测失败可见，自动播放被拦有提示', () => {
    const stage = fe('../media/VideoStage.tsx');
    expect(stage).toContain('playersErr');
    expect(stage).not.toContain('.catch(() => setPlayers([]))');
    expect(stage).toContain('自动播放被浏览器拦下');
  });

  it('长视频取址失败有可见错误和重试，不是只弹 toast', () => {
    const long = fe('./LongVideoSection.tsx');
    expect(long).toContain('pickErr');
    expect(long).toContain('取播放地址失败');
    expect(long).toContain('重试取址');
  });

  it('真正的空结果返回 Ok(空数组)，不伪装成故障', () => {
    const hub = rs('/core/media_hub.rs');
    const nasa = fnBody(hub, 'nasa_search');
    expect(nasa).toContain('Ok(out)');
    expect(nasa).not.toContain('没有匹配');
    const img = rs('/core/image_sources.rs');
    expect(img).not.toContain('没有匹配的结果');
  });
});

// ★ v4.153 P1：从本机 BoxPlayer / PotPlayer / mpv / VLC 借鉴的可落地交互。
// 只取 HTML5 <video> + Web API 能做到的，不引入全局钩子/原生解码器/聚合源。
describe('v4.153 P1 播放器式交互', () => {
  const stage = fe('../media/VideoStage.tsx');

  it('播放器有键盘快捷键（空格 / 左右 / 上下 / f / m / p）', () => {
    expect(stage).toContain('onKeyDown={onKeyDown}');
    for (const key of ["' '", "'ArrowLeft'", "'ArrowRight'", "'ArrowUp'", "'ArrowDown'", "'f'", "'m'", "'p'"]) {
      expect(stage, `缺少快捷键 ${key}`).toContain(`case ${key}:`);
    }
    expect(stage).toContain('tabIndex={0}');
  });

  it('有画中画 / 全屏 / 音量 / OSD / A-B 循环', () => {
    expect(stage).toContain('requestPictureInPicture');
    expect(stage).toContain('requestFullscreen');
    expect(stage).toContain('aria-label="音量"');
    expect(stage).toContain('setOsd');
    expect(stage).toContain('abA');
    expect(stage).toContain('abB');
  });

  it('进度条有时间预览，点击才 seek（不摆假进度）', () => {
    expect(stage).toContain('onMouseMove={previewSeek}');
    expect(stage).toContain('previewSec');
    expect(stage).toContain('fmtDur(previewSec)');
    expect(stage).toContain('onClick={commitSeek}');
  });

  it('续播起点来自真实记录，不写死 0', () => {
    expect(stage).toContain('startAtSec');
    expect(stage).toContain('keep = startAtSec ?? cur');
    expect(fe('./LongVideoSection.tsx')).toContain('startAtSec={');
  });

  it('长视频有本机片库与连播开关，内容不只有两个在线源', () => {
    const long = fe('./LongVideoSection.tsx');
    expect(long).toContain("type Src = 'nasa' | 'kugou' | 'local'");
    expect(long).toContain("invoke<LocalVideo[]>('list_videos')");
    expect(long).toContain('autoNext');
    expect(long).toContain('import_video_path');
  });

  it('音乐与有声书必须真的写统一播放流水，历史回放才有条目', () => {
    const music = fe('../music/MusicPlayerPanel.tsx');
    const abook = fe('../audiobook/AudiobookPanel.tsx');
    expect(music).toContain("kind: 'music'");
    expect(music).toContain('recordMediaPlay({');
    expect(abook).toContain("kind: 'abook'");
    expect(abook).toContain('recordMediaPlay({');
  });
});

// ★ v4.154：新增 W3C 官方媒体镜像的 Blender 开放电影源。全部 URL 逐条 curl 实测 200，
// 时长/像素从 mp4 的 mvhd/tkhd 原子解析，授权来自 Blender 官方 About 页；
// 不写「也许」，也不拿未核实的条目凑数。
describe('v4.154 开放电影源与播放器增强', () => {
  it('开放电影源只用实测 URL、真实时长与 CC BY 3.0 署名', () => {
    const films = fe('../media/openFilms.ts');
    for (const u of [
      'https://media.w3.org/2010/05/sintel/trailer.mp4',
      'https://media.w3.org/2010/05/bunny/trailer.mp4',
      'https://media.w3.org/2010/05/bunny/movie.mp4',
    ]) {
      expect(films, `缺实测 URL：${u}`).toContain(u);
    }
    expect(films).toContain('CC BY 3.0');
    expect(films).toContain('52.21');
    expect(films).toContain('33');
    expect(films).toContain('596.48');
    expect(films).not.toContain("'http://");
  });

  it('长视频与短视频都接开放电影源，历史可按 open: 前缀回放', () => {
    const long = fe('./LongVideoSection.tsx');
    expect(long).toContain("type Src = 'nasa' | 'kugou' | 'local' | 'open'");
    expect(long).toContain('OPEN_FILMS');
    expect(long).toContain("startsWith('open:')");
    expect(long).toContain('playNext(true)');
    const short = fe('./ShortVideoSection.tsx');
    expect(short).toContain("'all' | 'local' | 'kugou' | 'open'");
    expect(short).toContain('OPEN_FILMS');
    expect(short).toContain('开放电影');
    expect(short).toContain('倍速');
  });

  it('播放器有睡眠定时、快捷键帮助与 ±10 秒跳转', () => {
    const stage = fe('../media/VideoStage.tsx');
    expect(stage).toContain('sleepUntil');
    expect(stage).toContain('sleepMin');
    expect(stage).toContain('快捷键');
    expect(stage).toContain("case '?':");
    expect(stage).toContain("case 'j':");
    expect(stage).toContain("case 'l':");
    expect(stage).toContain('睡眠');
  });
});


// ★ v4.156：扩充 CC BY 3.0 开放电影源（Tears of Steel HLS + test-videos 多分辨率）。
// 全部 URL/时长/分辨率来自本机 curl 实测 + 官方授权页；HLS 演示流只作点播，不冒充直播。
describe('v4.156 开放电影源扩充与 HLS 点播', () => {
  it('新源全部有官方授权 URL 与实测标记，不接授权不明的 Google demo 片', () => {
    const films = fe('../media/openFilms.ts');
    // Tears of Steel：Blender Mango 项目 CC BY 3.0（https://mango.blender.org/about/）
    expect(films).toContain('https://mango.blender.org/about/');
    expect(films).toContain('tears-of-steel.ism/.m3u8');
    expect(films).toContain('Tears of Steel');
    expect(films).toContain('1680');
    // test-videos.co.uk：站点明示 CC BY 3.0
    expect(films).toContain('https://test-videos.co.uk/');
    expect(films).toContain('Big_Buck_Bunny_1080_10s_1MB.mp4');
    expect(films).toContain('Sintel_720_10s_1MB.mp4');
    expect(films).toContain('Jellyfish_360_10s_1MB.mp4');
    // 授权不明/不可达的候选不能混进来
    expect(films).not.toContain('angel-one-hls');
    expect(films).not.toContain('commondatastorage.googleapis.com');
  });

  it('HLS 点播用独立播放器 + master 起播，不把子列表当档位', () => {
    const hlsStage = fe('../media/HlsVodStage.tsx');
    expect(hlsStage).toContain("import('hls.js')");
    expect(hlsStage).toContain('loadSource(master)');
    expect(hlsStage).toContain('waitVideoRef');
    expect(hlsStage).toContain('MANIFEST_PARSED');
    expect(hlsStage).toContain('hls.currentLevel');
    const long = fe('./LongVideoSection.tsx');
    expect(long).toContain('HlsVodStage');
    expect(long).toContain("container === 'hls'");
  });

  it('直播源不因「master 200」就接入；NASA 停播源继续如实标 error', () => {
    const hub = rs('/core/media_hub.rs');
    expect(hub).toContain('master_500.m3u8'); // 纵深：master 存在但子列表空
    expect(hub).toContain('live: false'); // NASA 停播标记
    expect(hub).toContain('thread::scope'); // 并发探测保留
  });

  it('分类注册表把新开放电影源自动归入电影/科幻分类', () => {
    const reg = fe('../media/categoryRegistry.ts');
    expect(reg).toContain('tears-of-steel');
    expect(reg).toContain('open-films');
    expect(reg).toContain('registerSource');
  });
});

// ★ v4.157：合规样片源 + 性能/异常态修复的防回退守卫。
describe('v4.157 播放源扩充与加载性能修复', () => {
  it('MDN CC0/CC BY 样片逐条带授权出处与实测 URL；授权不明直播不混入', () => {
    const films = fe('../media/openFilms.ts');
    for (const url of [
      'https://mdn.github.io/shared-assets/videos/flower.mp4',
      'https://mdn.github.io/shared-assets/videos/flower.webm',
      'https://mdn.github.io/shared-assets/videos/friday.mp4',
      'https://mdn.github.io/shared-assets/videos/sintel-short.mp4',
      'https://mdn.github.io/shared-assets/videos/tears-of-steel-battle-clip-medium.mp4',
    ]) {
      expect(films, `缺实测 URL ${url}`).toContain(url);
    }
    expect(films).toContain('https://github.com/mdn/shared-assets');
    expect(films).toContain('CC0 · MDN shared-assets');
    expect(films).toContain('CC BY 3.0 · Blender Foundation（MDN 镜像）');
    // 授权/可达性未确认的候选不得混入
    expect(films).not.toContain('virtual-channel.unified-streaming.com');
    expect(films).not.toContain('nesdis.noaa.gov');
  });

  it('MDN 源通过 registerSource 自动建 sample 分类并映射回开放片单', () => {
    const reg = fe('../media/categoryRegistry.ts');
    expect(reg).toContain("id: 'mdn-samples'");
    expect(reg).toContain("categories: ['sample']");
    expect(reg).toContain("sample: '开放样片'");
    const long = fe('./LongVideoSection.tsx');
    expect(long).toContain("sample:       { src: 'open', keyword: 'MDN' }");
  });

  it('HLS 失败重试是真重新加载，不是只清错误 state', () => {
    const stage = fe('../media/HlsVodStage.tsx');
    expect(stage).toContain('retryKey');
    expect(stage).toContain('[master, retryKey, destroyHls]');
    expect(stage).toContain('setErr(null); setRetryKey');
    expect(stage).toContain('播放记录未保存（写库失败）');
  });

  it('切源清空共享搜索词，首屏分类与实际内容一致', () => {
    const long = fe('./LongVideoSection.tsx');
    expect(long).toContain("if (s !== 'nasa') setQ('')");
    expect(long).toContain("useState('documentary')");
    expect(long).toContain('function openMatches(');
    expect(long).toContain('OPEN_FILMS.find((f) => openMatches(f, kw))');
    expect(long).toContain('loadSeq.current += 1');
    expect(long).toContain('if (mine !== loadSeq.current) return;');
  });

  it('播放记录统一走中央轮询 + 跨页签缓存；写操作后清缓存', () => {
    const list = fe('../media/PlayHistoryList.tsx');
    expect(list).toContain('usePoll(cacheKey, load');
    expect(list).toContain('clearAsyncCache()');
    expect(list).not.toContain('window.setInterval');
  });

  it('短视频换条清 resolving，本机取址也有 finally；直播缓存命中不重复起播', () => {
    const short = fe('./ShortVideoSection.tsx');
    expect(short).toContain('setResolving(false);');
    expect(short).toContain('get_video_path');
    const live = fe('./LiveSection.tsx');
    expect(live).toContain("'live:channels'");
    expect(live).toContain('autoPicked.current');
  });

  it('App 启动偏好/页签只解析一次，不在每次 render 重复读 localStorage', () => {
    const app = fe('../../App.tsx');
    expect(app).toContain('useMemo(() => loadPrefs(), [])');
    expect(app).toContain('useMemo(\n    () => resolveStartTab(');
  });

  it('后端缓存淘汰只清过期/最旧项，不清空热条目', () => {
    const hub = rs('/core/media_hub.rs');
    expect(hub).toContain('fn evict_cache(');
    expect(hub).toContain('g.retain(');
    expect(hub).toContain('缓存淘汰不清空刚写入的热条目');
    expect(hub).not.toContain('g.clear();');
  });
});
