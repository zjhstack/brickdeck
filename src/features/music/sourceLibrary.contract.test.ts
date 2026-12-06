// 播放源库契约守卫（v4.129.0）
//
// ★ 守的是什么 ★
//   源库是"别人家的公共流"，一旦写错就是**给用户一条死链**——而且不报错，
//   只表现为"这个台播不出来"，用户分不清是软件坏了还是源死了。
//   所以这里把 v4.93.0 / v4.129.0 两次踩坑换来的规矩逐条钉死：
//   ① id 唯一（去重键 / 失败标记键 / 换源查找键三处都靠它）
//   ② 每条源的直链非空、合法、且**不重复**
//   ③ 每个源所属电台**必须在登记表里**（否则分组展示出现无名分组）
//   ④ 节日台 / 非音乐台**不许进来**（只在圣诞季开播的频道，其余时间是死链）
//   ⑤ SomaFM 必须用官方 .pls 公布的那三台服务器，**不许用 ice1**（实测 ice1 最早开始返 403）
//   ⑥ M3U 导出必须覆盖每一条源（"新源统一接入各端"的载体，漏一条就漏一个端）
//   ⑦ 播电台的三条路径（源库卡片 / Radio Browser 目录 / 榜单条目）必须走同一个入口
//
// ⚠️ 断言只读源码文本与纯数据，不写 invoke('...' 完整字面量
//   （后端「前端 invoke 参数键」守卫会扫描测试源码，见 musicCharts.contract.test.ts 同款说明）。

import { describe, expect, it } from 'vitest';

import {
  EXTERNAL_CLIENTS,
  MAX_SUBS,
  SOURCE_LIBRARY,
  SOURCE_STATION_MAP,
  SOURCE_STATIONS,
  buildDirectUrls,
  buildM3U,
  channelsByIds,
  filterChannels,
  findChannel,
  genreTags,
  parseSubs,
  serializeSubs,
  stationOf,
} from './sourceLibrary';
import type { RadioChannel } from './sourceLibrary';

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
const LIB = srcOf('sourceLibrary.ts');

describe('源库：id 与直链的基本纪律', () => {
  it('id 全局唯一（重复 id = 歌单去重/失败标记/换源查找三处全乱）', () => {
    const ids = SOURCE_LIBRARY.map((c) => c.id);
    const dup = ids.filter((id, i) => ids.indexOf(id) !== i);
    expect(dup).toEqual([]);
    expect(new Set(ids).size).toBe(SOURCE_LIBRARY.length);
  });

  it('每条源都有 title / genre / station，且不为空串', () => {
    for (const c of SOURCE_LIBRARY) {
      expect(c.title.trim(), `源 ${c.id} 缺 title`).not.toBe('');
      expect(c.genre.trim(), `源 ${c.id} 缺 genre`).not.toBe('');
      expect(c.station.trim(), `源 ${c.id} 缺 station`).not.toBe('');
    }
  });

  it('直链至少一条、都是 http(s)、同一条源里不重复', () => {
    for (const c of SOURCE_LIBRARY) {
      expect(c.urls.length, `源 ${c.id} 没有直链`).toBeGreaterThan(0);
      expect(new Set(c.urls).size, `源 ${c.id} 的直链有重复`).toBe(c.urls.length);
      for (const u of c.urls) {
        expect(u, `源 ${c.id} 的直链不是 http(s)`).toMatch(/^https?:\/\//);
      }
    }
  });

  it('SomaFM 用的必须是官方 .pls 公布的那三台服务器（ice6/ice2/ice5），不许用 ice1', () => {
    // ⚠️ v4.129.0 修订：官方每频道 .pls（somafm.com/<slug>.pls）里写的是
    //    ice6 / ice2 / ice5 三台。旧版把 ice1 当主用 —— 实测 ice1 最早开始返 403。
    //    这条断言就是钉住"别再改回 ice1"。
    const hosts = new Set(['ice6.somafm.com', 'ice2.somafm.com', 'ice5.somafm.com']);
    for (const c of SOURCE_LIBRARY.filter((x) => x.station === 'SomaFM')) {
      expect(c.urls.length).toBe(3);
      for (const u of c.urls) {
        expect(hosts.has(new URL(u).host), `源 ${c.id} 用了非官方服务器 ${u}`).toBe(true);
        // 地址里的 slug 必须就是 id —— 拼错就是一个不存在的频道
        expect(u).toBe(`https://${new URL(u).host}/${c.id}-128-mp3`);
      }
    }
    expect(
      SOURCE_LIBRARY.filter((x) => x.station === 'SomaFM').flatMap((c) => c.urls).some((u) =>
        u.includes('ice1.somafm.com'),
      ),
      '还有源在用 ice1（官方 .pls 里没有这台）',
    ).toBe(false);
  });
});

describe('源库：电台必须登记、节日台不许进', () => {
  it('每个源的 station 都在 SOURCE_STATIONS 里登记过', () => {
    for (const c of SOURCE_LIBRARY) {
      expect(
        SOURCE_STATION_MAP[c.station],
        `源 ${c.id} 的电台「${c.station}」没有登记到 SOURCE_STATIONS`,
      ).toBeDefined();
    }
  });

  it('登记表的每一条都要有说明与官网（用户要能自己核实这不是编的）', () => {
    for (const s of SOURCE_STATIONS) {
      expect(s.name.trim()).not.toBe('');
      expect(s.note.trim(), `电台 ${s.id} 缺说明`).not.toBe('');
      expect(s.homepage, `电台 ${s.id} 缺官网`).toMatch(/^https?:\/\//);
    }
  });

  it('节日台与非音乐台一律不许进库（只在圣诞季开播 = 其余时间是死链）', () => {
    // v4.93.0 剔除的假阳性 + v4.129.0 按官网清单复核后仍排除的
    const banned = [
      'christmas',
      'xmasinfrisko',
      'xmasrocks',
      'jollysoul',
      'deptstore',
      'scanner',
      'sfinsf',
      'specials',
      'live',
      // v4.93.0 剔掉的 3 个"官方并不存在"的假 slug
      'metaldetector',
      'seveninch',
      'earwaves',
    ];
    const ids = SOURCE_LIBRARY.map((c) => c.id);
    for (const b of banned) expect(ids, `不该收录的频道：${b}`).not.toContain(b);
  });

  it('SomaFM 的收录集合 = 官网清单里除去节日台/非音乐台的那些', () => {
    // 官网 somafm.com/listen/ 共 51 个频道，其中 9 个按既有规则排除
    // （5 个节日台 + scanner/sfinsf/specials/live 四个活动或非音乐台）→ 42 个常驻音乐台。
    // 这个数字对不上 = 有人漏收或多收了源，必须回来核对官网。
    const soma = SOURCE_LIBRARY.filter((c) => c.station === 'SomaFM');
    expect(soma.length).toBe(42);
  });
});

describe('源库：M3U 导出是"新源统一接入各端"的载体，漏一条就漏一个端', () => {
  const m3u = buildM3U();

  it('有标准 #EXTM3U 头，每条源一条 #EXTINF', () => {
    expect(m3u.startsWith('#EXTM3U\n')).toBe(true);
    expect(m3u.split('\n').filter((l) => l.startsWith('#EXTINF:')).length).toBe(
      SOURCE_LIBRARY.length,
    );
  });

  it('每条源的主用直链都出现在导出文件里', () => {
    for (const c of SOURCE_LIBRARY) {
      expect(m3u, `导出里没有 ${c.id} 的直链`).toContain(c.urls[0]);
    }
  });

  it('备用直链也写进去（写成 # 注释，主流播放器会忽略，用户/脚本仍能拿到）', () => {
    for (const c of SOURCE_LIBRARY) {
      for (const alt of c.urls.slice(1)) {
        expect(m3u, `导出里没有 ${c.id} 的备用直链`).toContain(`#备用直链 ${alt}`);
      }
    }
  });

  it('按电台分组（#EXTGRP），且分组名来自登记表', () => {
    const groups = new Set(
      m3u.split('\n').filter((l) => l.startsWith('#EXTGRP:')).map((l) => l.slice('#EXTGRP:'.length)),
    );
    expect(groups.size).toBe(new Set(SOURCE_LIBRARY.map((c) => c.station)).size);
    for (const g of groups) expect(Object.values(SOURCE_STATION_MAP).some((s) => s.name === g)).toBe(true);
  });

  it('以换行结尾（少一个换行，部分播放器会吞掉最后一条）', () => {
    expect(m3u.endsWith('\n')).toBe(true);
  });

  it('外部客户端清单非空（要告诉用户能交给谁播）', () => {
    expect(EXTERNAL_CLIENTS.length).toBeGreaterThan(0);
    for (const c of EXTERNAL_CLIENTS) expect(c.name.trim()).not.toBe('');
  });
});

describe('v4.129.0 新增的源不许被悄悄删掉', () => {
  it('WFMU 四条 + Deutschlandfunk 两条都在库里', () => {
    for (const id of [
      'wfmu_freeform',
      'wfmu_drummer',
      'wfmu_rocknsoul',
      'wfmu_sheena',
      'dlf',
      'dlf_kultur',
    ]) {
      expect(findChannel(id), `源 ${id} 不见了`).toBeDefined();
    }
  });

  it('WFMU 走官网 .pls 里那两台服务器（stream0 / stream2）', () => {
    for (const id of ['wfmu_freeform', 'wfmu_drummer', 'wfmu_rocknsoul', 'wfmu_sheena']) {
      const c = findChannel(id)!;
      expect(c.urls.length).toBeGreaterThanOrEqual(2);
      expect(c.urls[0]).toContain('stream0.wfmu.org');
      expect(c.urls[1]).toContain('stream2.wfmu.org');
      // 每条都必须落在官网 .pls 公布过的路径上（不许自己编）
      for (const u of c.urls) expect(u).toMatch(/^https:\/\/stream[02]\.wfmu\.org\//);
    }
    // Freeform 的 .pls 列了 4 条（high.aac / 128k 各两台）—— 全收，换源多一层
    expect(findChannel('wfmu_freeform')!.urls.length).toBe(4);
    expect(findChannel('wfmu_freeform')!.urls).toContain('https://stream0.wfmu.org/freeform-128k');
  });

  it('Deutschlandfunk 两条各只有官方公布的那一个流（不编"备用地址"凑数）', () => {
    expect(findChannel('dlf')!.urls).toEqual(['https://st01.sslstream.dlf.de/dlf/01/128/mp3/stream.mp3']);
    expect(findChannel('dlf_kultur')!.urls).toEqual([
      'https://st02.sslstream.dlf.de/dlf/02/128/mp3/stream.mp3',
    ]);
  });
});

describe('v4.129.0：播电台的三条路径必须走同一个入口（各端行为一致）', () => {
  it('统一入口 playStation / addStation 存在且被两条路径调用', () => {
    expect(PANEL).toContain('const playStation = useCallback(');
    expect(PANEL).toContain('const addStation = useCallback(');
    // 内置源库路径
    expect(PANEL).toMatch(/const playLibrary = useCallback\([\s\S]{0,600}playStation\(\{/);
    // Radio Browser 在线目录路径
    expect(PANEL).toMatch(/const playRadioStation = useCallback\([\s\S]{0,600}playStation\(\{/);
  });

  it('换源按"还没试过的地址"逐个试（只排除当前那条会死循环）', () => {
    expect(PANEL).toContain('const errTriedRef = useRef<string[]>([]);');
    expect(PANEL).toContain('errTriedRef.current.push(tried)');
    expect(PANEL).toContain('ch?.urls.find((u) => !errTriedRef.current.includes(u))');
    // 换曲必须重置"已试过"清单，否则第二次播同一个台不会换源
    expect(PANEL).toContain('errTriedRef.current = [];');
  });

  it('外部客户端接入：复制直链 + 导出 M3U 都在，且不代为启动外部软件', () => {
    expect(PANEL).toContain('const copyDirectUrl = useCallback(');
    expect(PANEL).toContain('navigator.clipboard.writeText(url)');
    expect(PANEL).toContain('const doExportM3U = useCallback(');
    expect(PANEL).toContain('buildM3U(SOURCE_LIBRARY)');
    // 边界写清楚：只导出、不启动
    expect(PANEL).toContain('不会代为启动任何外部软件');
  });

  it('源库视图（分组 / 平铺）两种视图共用同一个卡片组件', () => {
    expect(PANEL).toContain('function SourceCard(');
    // 分组视图与平铺视图都渲染 <SourceCard
    expect((PANEL.match(/<SourceCard/g) || []).length).toBeGreaterThanOrEqual(2);
  });

  it('配置项落在 settings 表（跟着 .db 一起备份，不是 localStorage）', () => {
    expect(PANEL).toContain("'settings_get', { key: 'music.source.view' }");
    expect(PANEL).toContain("'settings_set', { key: 'music.source.view',");
    expect(PANEL).toContain("'settings_get', { key: 'music.source.last' }");
    expect(PANEL).toContain("'settings_set', { key: 'music.source.last',");
  });
});

describe('源库模块本身的边界（防止以后有人在这里加越界的东西）', () => {
  it('只允许公开直链：不出现任何商业曲库域名', () => {
    const banned = ['music.163.com', 'y.qq.com', 'kugou.com', 'kuwo.cn', 'bilibili.com', 'spotify.com'];
    for (const b of banned) {
      expect(LIB, `源库里出现了商业曲库域名 ${b}`).not.toContain(b);
    }
  });

  it('抓取 / 破解类字眼不许出现在源库模块里', () => {
    // 只允许"不抓取/不破解"这类否定表述，不允许真的去实现
    expect(LIB).not.toMatch(/fetch\(/);
    expect(LIB).not.toMatch(/XMLHttpRequest/);
  });
});

describe('v4.130.0：源库纯函数层（A7 批量 / M9 订阅）契约守卫', () => {
  // 用一份最小的样例源来跑边界，不依赖 56 条真库（真库改了不影响这里的逻辑断言）
  const sample: RadioChannel[] = [
    { id: 'a', title: 'A 台', genre: '氛围 / 慢摇', station: 'SomaFM', urls: ['https://x/a.mp3'] },
    { id: 'b', title: 'B 台', genre: '爵士', station: 'KEXP', urls: ['https://x/b.mp3'] },
  ];

  it('MAX_SUBS 是合理上限（容错上限不能太小也不能无限）', () => {
    expect(MAX_SUBS).toBeGreaterThanOrEqual(50);
    expect(MAX_SUBS).toBeLessThanOrEqual(500);
  });

  it('parseSubs 容错：null / 空 / 非法 JSON / 非数组 都返回空数组，不抛异常', () => {
    expect(parseSubs(null, sample)).toEqual([]);
    expect(parseSubs('', sample)).toEqual([]);
    expect(parseSubs('   ', sample)).toEqual([]);
    expect(parseSubs('{not json', sample)).toEqual([]);
    expect(parseSubs('123', sample)).toEqual([]);
    expect(parseSubs('{}', sample)).toEqual([]);
  });

  it('parseSubs 只保留真实存在、不重复的 id，并截断到 MAX_SUBS', () => {
    expect(parseSubs('["a","b","a","ghost"]', sample)).toEqual(['a', 'b']);
    const many = Array.from({ length: MAX_SUBS + 50 }, (_, i) => `id${i}`);
    const chs = many.map((id) => ({ id, title: id, genre: 'g', station: 'SomaFM', urls: ['x'] }));
    expect(parseSubs(JSON.stringify(many), chs).length).toBe(MAX_SUBS);
  });

  it('serializeSubs 按源库定义顺序输出 id 数组（避免每次写入产生无意义 diff）', () => {
    expect(JSON.parse(serializeSubs(['b', 'a'], sample))).toEqual(['a', 'b']);
  });

  it('genreTags 按 / 、, 拆分并去空', () => {
    expect(genreTags(sample[0])).toEqual(['氛围', '慢摇']);
  });

  it('filterChannels 搜索覆盖 title / genre / id / station / 标签，且 subscribedOnly 只看订阅', () => {
    expect(filterChannels(sample, { query: '爵士' }).map((c) => c.id)).toEqual(['b']);
    expect(filterChannels(sample, { query: 'som' }).map((c) => c.id)).toEqual(['a']);
    expect(filterChannels(sample, { station: 'KEXP' }).map((c) => c.id)).toEqual(['b']);
    expect(filterChannels(sample, { subscribedOnly: true, subs: ['a'] }).map((c) => c.id)).toEqual(['a']);
    expect(filterChannels(sample, {}).length).toBe(2);
  });

  it('channelsByIds 按传入顺序、去重、过滤不存在的 id', () => {
    expect(channelsByIds(['b', 'a', 'ghost', 'a'], sample).map((c) => c.id)).toEqual(['b', 'a']);
  });

  it('buildDirectUrls 每行一条主用 URL', () => {
    expect(buildDirectUrls(sample)).toBe('https://x/a.mp3\nhttps://x/b.mp3');
  });

  it('stationOf 返回登记信息，未登记返回 undefined', () => {
    expect(stationOf(sample[0])?.id).toBe('SomaFM');
    expect(stationOf({ id: 'x', title: 'x', genre: 'g', station: 'Nope', urls: ['x'] })).toBeUndefined();
  });

  it('订阅持久化落在 settings 表（music.source.subs），且读用 parseSubs 容错、写用 serializeSubs、筛选走 filterChannels', () => {
    expect(PANEL).toContain("'settings_get', { key: 'music.source.subs' }");
    expect(PANEL).toContain("'settings_set', { key: 'music.source.subs',");
    expect(PANEL).toContain('parseSubs(');
    expect(PANEL).toContain('serializeSubs(');
    expect(PANEL).toContain('filterChannels(SOURCE_LIBRARY');
  });
});
