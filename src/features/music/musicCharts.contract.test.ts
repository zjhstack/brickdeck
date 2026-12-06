// 音乐榜单契约守卫（v4.96.0 · B1）
//
// ★ 守的是什么：
//   B1 把「本机热播 / 新入 / 飙升 + 电台热榜 + CC 授权榜」接进音乐页。
//   三个最容易踩、且踩了**不报错**的坑：
//   ① 「取不到」被画成「没有上榜内容」—— 故障伪装成空榜单；
//   ② CC 未配置 client_id 被画成空榜单 / 报错 —— 两件不同的事混成一件事；
//   ③ 播放计数漏接线或只在加入歌单时记 —— 榜单永远是空壳，还不报错。
//   下面每条断言各钉住一个风险。测试只读源码文本（与 radioDirectory 同模式），
//   命令名一律不写 invoke('...' 完整字面量。

import { describe, expect, it } from 'vitest';

import { CHART_REGIONS, fmtDur } from './MusicPlayerPanel';

const SOURCES = import.meta.glob('../../**/*.{ts,tsx}', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>;

function srcOf(name: string): string {
  for (const [path, src] of Object.entries(SOURCES)) {
    if (path.endsWith(name)) return src;
  }
  throw new Error(`找不到 ${name}，契约测试静默匹配到空集等于全空转`);
}

const PANEL = srcOf('MusicPlayerPanel.tsx');

describe('榜单：取不到就必须显示取不到，绝不伪装成空榜单', () => {
  it('调用了 list_music_charts / record_music_play / set_chart_client_id 三条命令', () => {
    // ⚠️ 只断言命令名，不写 invoke('...' 完整字面量
    expect(PANEL).toContain("'list_music_charts'");
    expect(PANEL).toContain("'record_music_play', { trackId: t.id }");
    expect(PANEL).toContain("'set_chart_client_id', { value: ccIdDraft.trim() }");
  });

  it('播放计数接在 playTrack 里（真的开始播了才记，不是加入歌单时）', () => {
    // 🔴 守坑③：record_music_play 必须出现在 playTrack 函数体内，
    //    且紧跟 persist（最近播放）之后 —— 记的是"点播放"这个动作。
    //    ⚠️ 断言必须精确到主调用那一段（含 .catch((e: unknown)）：函数体内
    //    还有一行重试调用，只断言 'record_music_play', { trackId: t.id }
    //    会被重试行满足 → 删掉主调用仍然全绿（v4.96.0 变异验证实测踩到）。
    //    ⚠️ 另有一个坑：断言文本里不能出现裸 invoke('record_music_play')
    //    （无参形式）—— 后端「前端 invoke 参数键」守卫会扫描测试源码，
    //    把字符串里的无参 invoke 当成真实调用点判红（v4.96.0 实测踩到）。
    //    所以调用文本统一先进变量，indexOf 也用变量比。
    const playTrackBody = PANEL.slice(PANEL.indexOf('const playTrack = useCallback('));
    const nextFn = playTrackBody.indexOf('\n  const next = useCallback(');
    const body = nextFn > 0 ? playTrackBody.slice(0, nextFn) : playTrackBody;
    const mainCall = "void invoke('record_music_play', { trackId: t.id }).catch((e: unknown) => {";
    const persistCall = 'persist({ ...s, lastId: t.id, recent });';
    expect(body).toContain(mainCall);
    // persist（最近播放落库）必须在本函数内、记录之前出现
    expect(body).toContain(persistCall);
    expect(body.indexOf(mainCall)).toBeGreaterThan(body.indexOf(persistCall));
    // 重试逻辑也必须在同一函数体内（竞态补偿是主调用的一部分，拆到别处会漏）
    expect(body).toContain('let tries = 0;');
    expect(body).toContain('if (tries > 3) {');
  });

  it('刚加入的曲目落库有竞态 → 记录失败有界重试，不静默丢第一播', () => {
    // persist 的写库是异步的：add→play 同一 tick 时曲目行可能还没落库。
    // 后端校验曲目存在（防幽灵流水），所以前端对"不存在"补一次重试。
    // ★ v4.161.0：重试改成**有界**（最多 3 次、间隔递增），且失败**必须可见** ——
    //   旧版是 `.catch(() => {})`，彻底吞错，用户看到播放量不涨却没有任何提示。
    expect(PANEL).toContain('/不存在|已删除/.test(msg)');
    expect(PANEL).toContain('let tries = 0;');
    expect(PANEL).toContain('if (tries > 3) {');
    expect(PANEL).toContain('window.setTimeout(() => {');
    expect(PANEL).toContain('800 * tries');
    // 失败必须可见（toast.warn），不许再出现静默吞错
    expect(PANEL).toContain('播放流水没记上');
    // ⚠️ 只在**播放流水这一段**里查静默 catch：全文件还有别处的
    //    `.catch(() => {})`（如 settings_set 记忆上次收听），那是另一条链路，
    //    用全文件级断言会误伤（v4.161.0 实测踩到）。
    // ⚠️ 还必须**剥掉注释**再查：说明文字里会引用 `.catch(() => {})` 这个旧写法，
    //    直接对源码 substring 匹配会命中注释（v4.161.0 实测踩到）。
    const body = PANEL.slice(PANEL.indexOf('const playTrack = useCallback('));
    const nextFn = body.indexOf('\n  const next = useCallback(');
    const fn = nextFn > 0 ? body.slice(0, nextFn) : body;
    const codeOnly = fn
      .split('\n')
      .filter((l) => !l.trim().startsWith('//') && !l.trim().startsWith('*'))
      .join('\n');
    expect(codeOnly).not.toContain('.catch(() => {})');
    // 重试也必须有可见兜底（不能只重试不报告）
    expect(fn).toContain('toast.warn');
  });

  it('单分区失败只显示该分区取不到，不当成空榜单', () => {
    // 后端 status='error' 的分区：错误态文案 + 明说"其他分区照常可用"
    expect(PANEL).toContain('其他分区照常可用；这不是"没有上榜内容"，是数据源暂时连不上。');
    // 整体 IPC 失败与单分区失败是两条路径，文案不同
    expect(PANEL).toContain('<b>榜单取不到</b>');
    expect(PANEL).toContain('<b>{sec.title}取不到</b>');
  });
});

describe('榜单：hidden（未配置）与 error（取不到）是两件事，不许混', () => {
  it('页签只列非 hidden 分区，CC 未配置时不显示页签', () => {
    expect(PANEL).toContain("charts.filter((s) => s.status !== 'hidden')");
    // 选中项被过滤掉时回落第一个可见分区，不许渲染一个空面板冒充榜单
    expect(PANEL).toContain('visible.some((s) => s.code === prev) ? prev : visible[0].code');
  });

  it('CC 未配置时常驻配置入口，并说明白"不填就一直隐藏"', () => {
    expect(PANEL).toContain('CC 榜（热歌 / 新歌）未配置');
    expect(PANEL).toContain('不会拿空列表冒充"没有上榜曲目"');
    // 配置入口只在 hidden 时出现
    expect(PANEL).toMatch(/charts\.find\(\(s\) => s\.code === 'cc_top'\)\?\.status === 'hidden' &&/);
    // 已配置时给清除入口（清完重新隐藏）
    expect(PANEL).toContain('清除配置');
  });

  it('七个分区 code 与后端一一对应（v4.115.0 起）', () => {
    for (const code of [
      'local_hot',
      'local_new',
      'local_surge',
      'radio_top',
      'radio_region',
      'cc_top',
      'cc_new',
    ]) {
      expect(PANEL).toContain(`'${code}'`);
    }
  });
});

describe('榜单：数字区不伪造数据', () => {
  it('metric_label 为空就不显示数字（没有 0 冒充有数据）', () => {
    // CC 榜没有热度数字：后端给空 metric_label，前端据此整块不渲染
    expect(PANEL).toContain('{e.metric_label ? (');
    expect(PANEL).toContain(') : null}');
  });

  it('delta 只在有值时渲染，且正负用颜色区分', () => {
    expect(PANEL).toContain('{typeof e.delta === \'number\' && (');
    // 涨红跌绿（本项目财经惯例）
    expect(PANEL).toContain('color: e.delta >= 0 ? C.red : C.green');
    expect(PANEL).toContain("较前7日");
  });

  it('直播榜目标直播角标（电台榜全是直播流）', () => {
    expect(PANEL).toContain('{e.live && <Tag color={C.cyan}>直播</Tag>}');
  });

  it('空数据与取不到是两句不同的话', () => {
    // 真空榜单（刚装好还没播过）是合法结果，文案与故障态分开
    expect(PANEL).toContain('近 7 天没有播放记录，飙升榜为空');
    expect(PANEL).not.toContain('榜单取不到（0 条）');
  });
});

describe('榜单：点击条目能播', () => {
  it('本机条目按 id 在歌单里找，找不到如实提示', () => {
    expect(PANEL).toContain("store.tracks.find((x) => x.id === e.id)");
    expect(PANEL).toContain('该曲目已不在歌单里');
  });

  it('电台条目走 playRadioStation（先加后播），CC 条目用固定 id 防重复加', () => {
    expect(PANEL).toContain('playRadioStation(st);');
    // CC 条目 id = `cc:<jamendo id>`，与后端 ChartEntry.id 对齐 → 重复点击不重复加歌单
    expect(PANEL).toContain('const existing = store.tracks.find((x) => x.id === e.id);');
    expect(PANEL).toContain('这个条目没有可播地址');
  });
});

// ══════════════════════════════════════════════════════════════
// v4.115.0：地区榜 / CC 新歌榜 / 时长·封面·出处三字段
// ══════════════════════════════════════════════════════════════
describe('v4.115.0 地区榜：地区码写库失败必须回滚界面', () => {
  it('调用 set_chart_radio_region，参数键与后端签名一致', () => {
    // ⚠️ 与上面同规矩：不写 invoke('...' 完整字面量，避免被 lib.rs 的
    //    「前端 invoke 参数键」守卫当成真实调用点误扫
    expect(PANEL).toContain("'set_chart_radio_region', { value: next }");
  });

  it('乐观更新 + 失败回滚（写库失败时不许停在新地区上骗人）', () => {
    const body = PANEL.slice(PANEL.indexOf('const saveRegion = useCallback('));
    const end = body.indexOf('\n  // 挂载时拉榜单');
    const fn = end > 0 ? body.slice(0, end) : body;
    // 「失败分支必须回滚到旧值」—— 下面第二条断言确认它确实在 catch 里
    expect(fn).toContain('setRegion(prev ?? null);');
    // 回滚必须在 catch 里（写在 try 里等于白写）
    const catchAt = fn.indexOf('} catch (e) {');
    expect(catchAt).toBeGreaterThan(0);
    expect(fn.slice(catchAt)).toContain('setRegion(prev ?? null);');
  });

  it('地区码从 settings 读，且「没配过」与「主动清空」分开处理', () => {
    expect(PANEL).toContain("'chart.radio.region'");
    // 没配过（null）→ 后端默认 CN；存的是空串 → ''（关掉地区榜）
    expect(PANEL).toContain("raw === null ? 'CN' : raw.trim().toUpperCase()");
  });

  it('地区预设白名单：空码表示关掉地区榜，港澳台带中国前缀', () => {
    const codes = CHART_REGIONS.map((r) => r.code);
    expect(codes).toContain('');
    expect(codes).toContain('CN');
    // 空码必须存在且只有一条（否则关不掉）
    expect(codes.filter((c) => c === '')).toHaveLength(1);
    const label = (c: string) => CHART_REGIONS.find((r) => r.code === c)?.label;
    expect(label('HK')).toBe('中国香港');
    expect(label('TW')).toBe('中国台湾');
    expect(label('')).toBe('不显示地区榜');
  });
});

describe('v4.115.0 条目三字段：没有就什么都不显示，不编', () => {
  it('fmtDur：没有/非法/非正数 → 空串（不渲染 0:00）', () => {
    expect(fmtDur(undefined)).toBe('');
    expect(fmtDur(0)).toBe('');
    expect(fmtDur(-5)).toBe('');
    expect(fmtDur(NaN)).toBe('');
    expect(fmtDur(Infinity)).toBe('');
    expect(fmtDur(59)).toBe('0:59');
    expect(fmtDur(60)).toBe('1:00');
    expect(fmtDur(215)).toBe('3:35');
    expect(fmtDur(3600)).toBe('60:00');
  });

  it('时长拼进副标题（与已有的 subtitle 用 · 连接，缺项不留空壳）', () => {
    expect(PANEL).toContain('[e.subtitle, dur].filter(Boolean).join(\' · \')');
  });

  it('封面：有图才 <img>，没图/加载失败渲染占位块（不留洞、不出破图）', () => {
    expect(PANEL).toContain('function ChartCover(');
    expect(PANEL).toContain('const show = url.length > 0 && !broken;');
    expect(PANEL).toContain('onError={() => setBroken(true)}');
    // 回退到占位符号，而不是空 div
    expect(PANEL).toContain("'♪'");
    expect(PANEL).toContain('<ChartCover src={e.image || e.favicon} />');
  });

  it('出处按钮只在有 detail_url 时渲染，且是「复制链接」不是假装能跳转', () => {
    expect(PANEL).toContain('{e.detail_url && (');
    expect(PANEL).toContain('navigator.clipboard.writeText(u)');
    // 必须写清为什么不是跳转（否则下一个人会以为漏做了跳转）
    expect(PANEL).toContain('本项目没装 opener 插件');
  });

  it('收藏只能加在本机条目上（电台/CC 得先加进歌单，没有确定的 fav 状态）', () => {
    expect(PANEL).toContain("const localTrack = e.kind === 'local' ? store.tracks.find((x) => x.id === e.id) : undefined;");
    expect(PANEL).toContain('{localTrack && (');
  });
});

// ══════════════════════════════════════════════════════════════
// v4.128.0：热门榜维度（播放量 / 收藏 / 评分）+ 评分控件（StarRating / setRating）
// ══════════════════════════════════════════════════════════════
describe('v4.128.0 热门榜维度：播放量/收藏/评分三档', () => {
  it('维度选择器只在 local_hot 分区出现（其他榜维度无意义），且提供三档', () => {
    // 门控：仅 local_hot 渲染维度切换器
    expect(PANEL).toContain("sec.code === 'local_hot'");
    // 三档缺一不可
    expect(PANEL).toContain("['play', '播放量']");
    expect(PANEL).toContain("['fav', '收藏']");
    expect(PANEL).toContain("['rating', '评分']");
    // 高亮当前维度（active 态）
    expect(PANEL).toContain('chartHotMetric === v');
  });

  it('切换维度会重拉榜单，并把维度以 camelCase 键 hotMetric 传给后端', () => {
    // 选档时：先记 state，再带维度重拉（state 异步更新，必须传参而非读旧值）
    expect(PANEL).toContain('setChartHotMetric(v);');
    expect(PANEL).toContain('void loadCharts(v);');
    // ⚠️ Tauri v2 按 camelCase 绑定命令形参（hot_metric → hotMetric）；
    //    键名写错会被 lib.rs 的「前端 invoke 参数键」守卫判红、整页白屏。
    //    这里钉死 camelCase，防止有人改回 snake_case。
    expect(PANEL).toContain("'list_music_charts', { hotMetric: metric }");
    // loadCharts 内部也确实取了 hotMetric（默认回退 ref 里的最新值，避免身份随 metric 变化而重建）
    const body = PANEL.slice(PANEL.indexOf('const loadCharts = useCallback('));
    expect(body).toContain('const metric = hotMetric ?? chartHotMetricRef.current;');
  });

  it('后端 list_music_charts 真接到了维度参数（契约：命令名 + 形参名）', () => {
    // ⚠️ 只断言命令名与形参命名，不写 invoke('...' 完整字面量，避免被守卫误扫
    expect(PANEL).toContain("'list_music_charts'");
    // 后端形参是 hot_metric（snake），Tauri 自动转 hotMetric（camel）——
    // 这条断言与 Rust 端 list_music_charts(db, hot_metric) 签名对得上
    expect(PANEL).toContain('hotMetric: metric');
  });
});

describe('v4.128.0 评分控件：StarRating 可原地打分并落库', () => {
  it('StarRating 组件存在，并在歌单行与榜单本机条目上都接了 setRating', () => {
    expect(PANEL).toContain('function StarRating(');
    // 歌单行：收藏键后面紧跟打分控件
    expect(PANEL).toContain('onChange={(v) => setRating(t.id, v)}');
    // 榜单：本机条目也能原地打分（与歌单 STAR 行为一致）
    expect(PANEL).toContain('onChange={(v) => setRating(localTrack.id, v)}');
  });

  it('setRating 把评分夹回 0~5 整数，并走 persist → syncTracks 落库', () => {
    const body = PANEL.slice(PANEL.indexOf('const setRating = useCallback('));
    // 越界/非整数必须夹回范围（负数/小数/6 星都归位）
    expect(body).toContain('Math.max(0, Math.min(5, Math.trunc(val)))');
    // 落库链路：setRating → persist → syncTracks（评分一起写进 add/update_music_track）
    expect(PANEL).toContain('rating: t.rating ?? 0');
    // syncTracks 的 add/update 两条分支都把 rating 带出去（缺任一都会丢评分）
    const syncBody = PANEL.slice(PANEL.indexOf('const syncTracks = useCallback('));
    expect(syncBody).toContain('rating: t.rating ?? 0');
  });

  it('评分只在 1~5 时展示、0 视为未评（绝不显示 0 冒充有评分）', () => {
    // 榜单评分模式：rating=0 时 metric_label 为空 → 前端整块不渲染数字
    expect(PANEL).toContain('e.metric_label ? (');
    // StarRating 自身：value>0 才在 title 里说"评分 X 星"，0 说"点击打分"
    expect(PANEL).toContain('value > 0 ? `评分 ${value} 星（点击改/清零）` : \'点击打分（0~5 星）\'');
  });
});



// ══════════════════════════════════════════════════════════════
// v4.131.0（A1）：本地音频播放走 asset 协议直读盘（convertFileSrc），不再 base64
// ══════════════════════════════════════════════════════════════
describe('v4.131.0 本地音频播放：asset 协议直读盘，不回 base64 data URL', () => {
  it('本地分支用 get_music_track_path + convertFileSrc（直读盘，不把整份文件塞进内存）', () => {
    // 与 audiobook / video 契约同构：只断言关键调用片段，不写 invoke('...' 完整字面量
    // （避免被 lib.rs 的「前端 invoke 参数键」守卫当成真实调用点误扫）
    const body = PANEL.slice(PANEL.indexOf('const playTrack = useCallback('));
    const nextFn = body.indexOf('\n  const next = useCallback(');
    const fn = nextFn > 0 ? body.slice(0, nextFn) : body;
    expect(fn).toContain("'get_music_track_path'");
    expect(fn).toContain('convertFileSrc(abs)');
  });

  it('@tauri-apps/api/core 已引入 convertFileSrc', () => {
    expect(PANEL).toContain("import { invoke, convertFileSrc } from '@tauri-apps/api/core';");
  });

  it('盘上文件缺失时回退 base64 data URL（极老记录仍可播，不是静默丢）', () => {
    // 兜底分支必须还在：get_music_track_data 作为 fallback
    expect(PANEL).toContain("'get_music_track_data'");
  });
});


// ══════════════════════════════════════════════════════════════
// v4.132.0（A2 + A3 + A6）：「正在播」拆艺人 / ICY 覆盖手贴直链 / 歌单不再双写
// ══════════════════════════════════════════════════════════════
describe('v4.132.0 · A2 在播曲名拆成「艺人 + 曲名」', () => {
  it('前端状态拿到的是结构体，不是一整条字符串', () => {
    // 后端 icy_now_playing 现在返回 { artist, title }；前端类型必须同步，
    // 否则渲染时会拿到 [object Object] 或 undefined（不报错，只是界面空着）
    expect(PANEL).toContain(
      "useState<{ artist: string | null; title: string } | null>(null)",
    );
  });

  it('渲染区分艺人（加粗）与曲名，且没有艺人时不画多余分隔符', () => {
    expect(PANEL).toContain('{nowPlaying.artist}');
    expect(PANEL).toContain('{nowPlaying.title}');
    // 旧实现把整串直接打印出来 —— 拆开之后这里必须已经不存在
    expect(PANEL).not.toContain('♫ 正在播：{nowPlaying}');
    // 分隔符挂在 artist 分支内部：artist 为 null 时整段（含 —）都不渲染
    const idx = PANEL.indexOf('♫ 正在播：');
    const seg = PANEL.slice(idx, idx + 700);
    expect(seg).toContain('nowPlaying.artist &&');
  });

  it('后端返回空 title 时不显示（不是把空串当曲名挂出去）', () => {
    expect(PANEL).toContain('setNowPlaying(np && np.title ? np : null)');
  });
});

describe('v4.132.0 · A3 ICY 不再只管源库电台', () => {
  it('轮询条件不再依赖 channel（手贴的直链也要能显示在播）', () => {
    const i = PANEL.indexOf('const icyUrl =');
    expect(i).toBeGreaterThan(0);
    const seg = PANEL.slice(i, i + 500);
    // 旧门槛：必须有 channel 才轮询 —— 手贴 kind='remote' 的流永远拿不到曲名
    expect(seg).not.toContain('current.channel');
    // 新门槛：非本地 + http(s) 直链（asset://、data: 这些一律不轮询）
    expect(seg).toContain("!String(current.kind ?? '').includes('local')");
    // 正则里全是反斜杠，直接写成字面量会被 JS 的字符串转义吃掉一层，故拆两段断言
    expect(seg).toContain('/^https?:');
    expect(seg).toContain("test(current.url ?? '')");
  });
});

describe('v4.132.0 · A6 歌单只在写库失败时落 localStorage', () => {
  it('persist 不再无条件把整份歌单写进 localStorage', () => {
    expect(PANEL).not.toContain('writeLocal(K, next); // 仍写一份到 localStorage');
    expect(PANEL).toContain('const settings: Partial<Store> = { ...next };');
    expect(PANEL).toContain('delete settings.tracks;');
  });

  it('写库失败时才把整份快照退回 localStorage（唯一救命副本）', () => {
    expect(PANEL).toContain('void syncTracks(next.tracks, () => writeLocal(K, next));');
    // syncTracks 的 catch 里必须真的调到这个回调，否则兜底等于不存在
    const body = PANEL.slice(PANEL.indexOf('const syncTracks = useCallback('));
    const catchIdx = body.indexOf('同步歌单到数据库失败');
    expect(catchIdx).toBeGreaterThan(0);
    expect(body.slice(catchIdx, catchIdx + 200)).toContain('onFail?.()');
  });

  it('排序落库不再顺手写一份歌单影子副本', () => {
    expect(PANEL).not.toContain('writeLocal(K, { ...storeRef.current, tracks: next })');
  });

  it('「没有 tracks」的 blob 不能把上次播到哪首剪掉', () => {
    // validate 里必须区分「blob 完全没有 tracks」与「tracks 是空数组」
    expect(PANEL).toContain('const tracksKnown = Array.isArray(r.tracks);');
    expect(PANEL).toContain('!tracksKnown || ids.has(k)');
    expect(PANEL).toContain('!tracksKnown || ids.has(r.lastId)');
    // 合并数据库真实歌单后再裁一次（否则 pos 会随删歌无限膨胀）
    expect(PANEL).toContain('pruneToTracks(base, rows.map(rowToTrack))');
    expect(PANEL).toContain('function pruneToTracks(');
  });
});
