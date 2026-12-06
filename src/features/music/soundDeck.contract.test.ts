// v4.143.0 声场甲板 / Magnatune 可播榜 / 播放队列 契约守卫
//
// 守的是用户这轮三条反馈对应的客观事实：
//   ① 音乐界面必须是原创的（不再有任何第三方开源播放器的类名 / 主题 / 竖栏）；
//   ② 排行榜里必须有「真能播」的条目，且来源、授权、水印口径逐条可查；
//   ③ 播放能力补齐（队列 / 静音 / 当前音源信息），不动既有播放逻辑与 13 分区契约。
//
// ⚠️ 只读源码文本/纯数据；不写 invoke('...' 完整字面量（后端守卫会扫测试源码）。

import { describe, expect, it } from 'vitest';

// ★ 项目没装 @types/node（tsc 会报 TS2307），一律用 Vite 的 ?raw / import.meta.glob。
//   .css 走样式模块管线，?raw 值会拿不到内容，但**路径键**仍可用于存在性断言；
//   类名是否有定义由 scripts/check_classes.cjs 双向核对。
const FILES = {
  ...(import.meta.glob('../../**/*.{ts,tsx,css}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
  ...(import.meta.glob('../../../src-tauri/src/**/*.{rs,sql}', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
  ...(import.meta.glob('../../../data/**/*.json', { query: '?raw', import: 'default', eager: true }) as Record<string, string>),
};

function srcOf(name: string): string {
  for (const [path, src] of Object.entries(FILES)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const PANEL = srcOf('MusicPlayerPanel.tsx');
const MT = srcOf('magnatune.rs');
const MIG = srcOf('0066_magnatune_charts.sql');
const CHARTS = srcOf('charts.rs');
const IPC = srcOf('ipc/music.rs');
const MOD = srcOf('core/mod.rs');
const BOARD = srcOf('content_board.rs');
const SPEC = JSON.parse(srcOf('api_spec.json')) as {
  commands: { count: number; list: string[]; by_module: Record<string, string[]> };
};

describe('v4.143.0 原创「声场甲板」界面', () => {
  it('面板里不再有任何第三方播放器主题痕迹', () => {
    expect(PANEL).not.toContain('lx-');
    expect(PANEL).not.toContain('LX Music');
    expect(PANEL).not.toContain('lx-music.css');
    expect(PANEL).toContain("import './deck-music.css'");
    expect(Object.keys(FILES).some((p) => p.endsWith('deck-music.css'))).toBe(true);
    expect(Object.keys(FILES).some((p) => p.endsWith('lx-music.css'))).toBe(false);
  });

  it('顶部横向工作条 + 玻璃播放甲板 + 青/琥珀配色', () => {
    expect(PANEL).toContain('className="dk-deck"');
    expect(PANEL).toContain('<header className="dk-nav">');
    expect(PANEL).toContain('SOUND DECK · 声场甲板');
    expect(PANEL).toContain('className="dk-player-bar"');
    expect(PANEL).toContain("className={`dk-pb-cover ${playing ? 'is-playing' : ''}`}");
    // 主题类名是否有定义由 check_classes.cjs 保证；这里锁住「不是旧的绿意主题」。
    expect(PANEL).not.toContain('--lx-green');
    expect(PANEL).toContain('dk-nav-title');
    expect(PANEL).toContain('dk-pb-status');
    expect(PANEL).toContain('dk-queue-add');
  });
});

describe('v4.143.0 Magnatune keyless CC 可播榜', () => {
  it('官方依据 / 授权 / 水印口径都写在源码里', () => {
    expect(MT).toContain('https://magnatune.com/info/api');
    expect(MT).toContain('https://creativecommons.org/licenses/by-nc-sa/1.0/');
    expect(MT).toContain('CC BY-NC-SA 1.0');
    expect(MT).toContain('120 requests a minute');
    expect(MT).toContain('口播水印');
    expect(MT).toContain('preview_mp3');
    expect(MT).toContain('不下载、不缓存音频字节、不 re-host');
  });

  it('四类清单 + 按类分别判新鲜期 + 失败退避', () => {
    expect(MT).toContain('sort=popular&limit=40');
    expect(MT).toContain('sort=new&limit=40');
    expect(MT).toContain('q=chinese&limit=40');
    expect(MT).toContain('genre=world&sort=popular&limit=40');
    expect(MT).toContain('fn fresh(conn: &Connection, code: &str, now: i64)');
    expect(MT).toContain('if !force && fresh(conn, code, now)');
    expect(MT).toContain('THROTTLE_MS * 2');
  });

  it('音频与封面只认官方域名（不收第三方直链）', () => {
    expect(MT).toContain('!audio.starts_with(AUDIO_HOST)');
    expect(MT).toContain('const AUDIO_HOST: &str = "https://magnatune.com/";');
  });

  it('可播条目 kind=cc 带真实直链与署名，绝不冒充元数据', () => {
    expect(MT).toContain('kind: "cc".into()');
    expect(MT).toContain('url: r.audio_url.clone()');
    expect(MT).toContain('license: format!("{} · 署名 Magnatune", LICENSE)');
    expect(MT).toContain('detail_url: r.web_url.clone()');
  });

  it('迁移 0066 只建表零 INSERT / UPDATE / DELETE', () => {
    expect(MIG).toContain('CREATE TABLE IF NOT EXISTS magnatune_snapshots');
    expect(MIG).not.toMatch(/^\s*INSERT\s/mi);
    expect(MIG).not.toMatch(/^\s*UPDATE\s/mi);
    expect(MIG).not.toMatch(/^\s*DELETE\s/mi);
  });

  it('四处分合并可播条目，MV 榜仍保持仅元数据', () => {
    expect(CHARTS).toContain('magnatune::entries(conn, "popular", limit, "")');
    expect(CHARTS).toContain('magnatune::entries(conn, "new", limit, "")');
    expect(CHARTS).toContain('magnatune::surge_entries(conn, limit)');
    expect(CHARTS).toContain('中式古典近似 · 非专名古风曲库');
    expect(CHARTS).toContain('World 近似 · 非专名古风曲库');
    expect(CHARTS).toContain('entries.extend(base)');
  });

  it('★ v4.144.0：联网在独立后台模块触发，list_music_charts 纯读秒开', () => {
    const PREFETCH = srcOf('chart_prefetch.rs');
    // 联网调用全部搬到后台预热模块，且用独立连接（不占主 DB 锁）。
    expect(PREFETCH).toContain('magnatune::ensure_fresh(&conn, false)');
    expect(PREFETCH).toContain('magnatune::refresh_now(&conn)');
    expect(PREFETCH).toContain('external_charts::ensure_fresh(&conn)');
    expect(PREFETCH).toContain('external_charts::refresh_now(&conn)');
    expect(PREFETCH).toContain('Connection::open(&path)'); // 独立连接
    expect(PREFETCH).toContain('CHARTS_UPDATED_EVENT'); // 拉完通知前端
    // 主 IPC 不再出现任何同步联网调用，只 kickoff + 纯读。
    expect(IPC).not.toContain('magnatune::ensure_fresh');
    expect(IPC).not.toContain('external_charts::ensure_fresh');
    expect(IPC).toContain('chart_prefetch::kickoff(&app, false)');
    expect(IPC).toContain('chart_prefetch::kickoff(&app, true)');
    expect(MOD).toContain('pub mod magnatune;');
    expect(MOD).toContain('pub mod chart_prefetch;');
    expect(BOARD).toContain('src_magnatune');
  });

  it('★ v4.144.0：首开/切歌卡顿修复的前端证据', () => {
    // 事件监听自动重拉 + ended 防抖 + onLoaded 清超时定时器。
    expect(PANEL).toContain("listen('charts-updated'");
    expect(PANEL).toContain('endedLockRef');
    expect(PANEL).toContain('if (endedLockRef.current) return;');
    expect(PANEL).toContain('if (timerRef.current) clearTimeout(timerRef.current);');
  });

  it('前端给出「可播 · CC」徽标与授权说明，抖音空态指向可播替代', () => {
    expect(PANEL).toContain("e.id.startsWith('mt:') && <Tag color={C.green}>可播 · CC</Tag>");
    expect(PANEL).toContain('Magnatune 官方 JSON API（keyless / CC BY-NC-SA 1.0 / 真实 MP3 直链）');
    expect(PANEL).toContain('想现在就听歌，请切到「热门歌曲榜」');
  });

  it('★ v4.145.0：曲风榜/语种榜——官方分类近似归集，全部可播，如实标注授权与水印', () => {
    const MT = srcOf('magnatune.rs');
    expect(MT).toContain('pub fn genre_entries(conn: &Connection, limit: usize)');
    expect(MT).toContain('pub fn lang_entries(conn: &Connection, limit: usize)');
    expect(MT).toContain('genre=jazz&sort=popular&limit=40');
    expect(MT).toContain('genre=classical&sort=popular&limit=40');
    expect(MT).toContain('genre=rock&sort=popular&limit=40');
    expect(MT).toContain('q=japanese&limit=40');
    // 「近似」如实标注，绝不冒充精确榜单
    expect(MT).toContain('近似语种');
    expect(MT).toContain('官方关键词检索');
    const CH = srcOf('charts.rs');
    expect(CH).toContain('magnatune::genre_entries(conn, limit)');
    expect(CH).toContain('magnatune::lang_entries(conn, limit)');
    expect(CH).toContain('"cc_genre"');
    expect(CH).toContain('"lang_region"');
    expect(PANEL).toContain("sec.code === 'cc_genre'");
    expect(PANEL).toContain("sec.code === 'lang_region'");
    expect(PANEL).toContain('并非中文流行歌曲'); // ★ v4.146.0：名称如实修正，不再冒充中文流行榜
  });
});

// ── ★ v4.146.0：中文可播曲库（酷我/酷狗官方公开接口）────────────────
describe('v4.146.0 中文曲库', () => {
  const CORE = srcOf('online_music.rs');
  it('后端只走酷我/酷狗官方接口，纯联网只读不落盘', () => {
    expect(CORE).toContain('search.kuwo.cn/r.s');
    expect(CORE).toContain('mobi.kuwo.cn/mobi.s');
    expect(CORE).toContain('mobilecdn.kugou.com/api/v3/rank/song');
    expect(CORE).toContain('data.url');
    // 三态纪律：取不到如实报错，不伪造条目
    expect(CORE).toContain('没有搜到歌曲');
    expect(CORE).toContain('酷我未返回播放地址');
  });
  it('3 个 IPC 命令注册，签名用完整 core 路径', () => {
    // ★ v4.149.0：这 3 个联网命令已改 async + spawn_blocking（首开卡死修复），
    //   断言用宽松的「fn 名」匹配，兼容 pub fn / pub async fn 两种形态。
    expect(IPC).toMatch(/pub (async )?fn search_online_music\b/);
    expect(IPC).toMatch(/pub (async )?fn resolve_online_music_url\b/);
    expect(IPC).toMatch(/pub (async )?fn list_chinese_rank\b/);
    expect(IPC).toContain('crate::core::online_music::search');
    expect(IPC).toContain('crate::core::online_music::resolve_url');
  });
  it('前端中文曲库页签：搜索/榜单/点播三件套 + 来源透明', () => {
    expect(PANEL).toContain("useState<'rank' | 'search'>");
    expect(PANEL).toContain("invoke<string>('resolve_online_music_url'");
    expect(PANEL).toContain("invoke<typeof zhTracks>('search_online_music'");
    expect(PANEL).toContain("invoke<typeof zhTracks>('list_chinese_rank'");
    expect(PANEL).toContain('中文曲库');
    expect(PANEL).toContain('只在线播放不下载');
  });
  it('后端东方器乐榜不再冒充语种金曲榜', () => {
    expect(CHARTS).toContain('东方器乐榜（近似）');
    expect(CHARTS).not.toContain('"语种金曲榜"');
  });
});

describe('v4.143.0 播放能力补齐', () => {
  it('队列是可选字段，载入与裁剪都兼容老配置', () => {
    expect(PANEL).toContain('queue?: string[];');
    expect(PANEL).toContain('queue: [],');
    expect(PANEL).toContain('queue: (s.queue ?? []).filter((id) => ids.has(id))');
  });

  it('切歌优先消费队首，且同步 storeRef 防重复', () => {
    expect(PANEL).toContain('const q = storeRef.current.queue ?? [];');
    expect(PANEL).toContain('storeRef.current = s;');
    expect(PANEL).toContain('void playTrack(t);');
  });

  it('队列面板 / 排队键 / 静音 / 当前音源信息条齐全', () => {
    expect(PANEL).toContain('id="dk-sec-queue"');
    expect(PANEL).toContain('const enqueue = useCallback(');
    expect(PANEL).toContain('const queueClear = useCallback(');
    expect(PANEL).toContain('className="dk-queue-add"');
    expect(PANEL).toContain('const [muted, setMuted] = useState(false)');
    expect(PANEL).toContain('if (a) a.muted = muted;');
    expect(PANEL).toContain('ctrlKey'); // 占位：快捷键守卫不因新增按钮而失效
    expect(PANEL).toContain('const deckSrcLabel = current');
    expect(PANEL).toContain('Magnatune · CC BY-NC-SA 1.0 · 免费版每 30 秒口播水印');
  });

  it('接口台账命令数双向一致（v4.158.0 任务打卡 +5 命令）', () => {
    expect(SPEC.commands.count).toBe(SPEC.commands.list.length);
    // ★ v4.149.0：在线 MV 新增 3 命令（search_online_mv / list_hot_mv / resolve_online_mv_url），369 → 372。
    // ★ v4.150.0：影音中心 7 + 播放流水 4 + 图片源 6 = 17，372 → 389。
    // ★ v4.158.0：通用任务打卡 5 命令（board/save/delete/reorder/toggle），389 → 394。
    // ★ v4.162.0：AI 生成中止 1 命令（ai_cancel），394 → 395。
    // ★ v4.163.0：AI 流式对话 1 命令（ai_chat_stream），395 → 396。
    // ★ v4.167.0：AI 板块整体移除 −20（ai_* 17 + guide_ai_draft/update_ai_draft 2
    //   + skill 的 get/set_ai_config 2），guide_digest −1（原仅供 AI 上下文），
    //   ai_cancel 已被上面的 17 条覆盖计数，实际 396 → 374。
    expect(SPEC.commands.count).toBe(374);
  });
});
