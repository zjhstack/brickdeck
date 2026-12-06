// 整台音量契约守卫（v4.134.0 · A4）
//
// ★ 守的是什么：
//   A4 给源库补「按电台批量调音量」。三个最容易踩、且踩了**不报错**的坑：
//   ① 优先级链写反 —— 整台值盖掉单源专属值，v4.113.0（M8）白做；
//   ② 整台实现逐条写进该台的几十个频道 —— 数据膨胀，以后想清也清不净；
//   ③ 入口塞进分组条件渲染里 —— 平铺视图看不见（v4.129 之前的老坑复刻）。
//   下面每条断言各钉一个风险。测试只读源码文本（与 musicCharts 同模式），
//   命令名一律不写 invoke('...' 完整字面量（后端「前端 invoke 参数键」守卫会误扫）。

import { describe, expect, it } from 'vitest';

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

describe('A4 整台音量：三层优先级 单源专属 > 电台整台 > 全局', () => {
  it('当前曲所属电台经 current.channel → findChannel 取 station（本地曲没有整台层）', () => {
    expect(PANEL).toContain(
      'const curStation = current?.channel ? findChannel(current.channel)?.station : undefined;',
    );
  });

  it('取值链顺序钉死：volById ?? curStationVol ?? store.volume（不许颠倒）', () => {
    // ⚠️ 顺序颠倒 = 整台值盖掉单源专属值。断言必须含完整链，
    //    防止有人「重构」成两步赋值悄悄换了先后。
    expect(PANEL).toContain('volById[current.id] ?? curStationVol ?? store.volume');
  });

  it('整台值必须是「数字才算」，未设置如实回退（不许把 0 弄丢）', () => {
    // typeof 检查是刻意的：stationVol 是 Record<string, number>，
    // 直接真值判断会把 0（静音）当成"没设"，静音曲会被错误抬回全局音量。
    expect(PANEL).toContain("curStation !== undefined && typeof stationVol[curStation] === 'number'");
  });

  it('存储键与 M8 每源音量分离，读入走 validateVol 容错', () => {
    expect(PANEL).toContain("const STATION_VOL_K = 'brickdeck.music.stationvol.v1';");
    expect(PANEL).toContain(
      '() => readLocal<Record<string, number>>(STATION_VOL_K, {}, validateVol)',
    );
    // 不许并成 VOL_K 一份（两件事必须两个键，清其中一个不能波及另一个）
    expect(PANEL).toContain("const VOL_K = 'brickdeck.music.vol.v1';");
  });

  it('写整台 = 只写「电台 id → 数字」1 个键，绝不逐条写频道', () => {
    const iSet = PANEL.indexOf('const setStationVolume = useCallback(');
    const iClear = PANEL.indexOf('const clearStationVolume = useCallback(');
    expect(iSet).toBeGreaterThan(0);
    expect(iClear).toBeGreaterThan(iSet);
    const setFn = PANEL.slice(iSet, iClear);
    expect(setFn).toContain('clamp(v, 0, 1)');
    expect(setFn).toContain('{ ...prev, [st]: val }');
    expect(setFn).toContain('writeLocal(STATION_VOL_K, next)');
  });

  it('清整台只删该电台一个键（删的是 next[st]，不是整个映射）', () => {
    const iClear = PANEL.indexOf('const clearStationVolume = useCallback(');
    // 函数体边界：clearStationVolume 到它后面第一个注释（v4.95.0 B4 isLive）为止
    const iAfter = PANEL.indexOf('/** ★ v4.95.0（B4）', iClear);
    expect(iClear).toBeGreaterThan(0);
    expect(iAfter).toBeGreaterThan(iClear);
    const clearFn = PANEL.slice(iClear, iAfter);
    expect(clearFn).toContain('delete next[st];');
    expect(clearFn).toContain('writeLocal(STATION_VOL_K, next)');
  });
});

describe('A4 整台音量：入口与视图无关（分组 / 平铺都能看到）', () => {
  const iStvol = PANEL.indexOf('bd-stvol');

  it('bd-stvol 必须位于 空态 / 分组网格 / 平铺网格 之前（条件渲染之外）', () => {
    expect(iStvol).toBeGreaterThan(0);
    // 空态与两条 bd-src-grid（分组视图 + 平铺视图各自的渲染点）都得在它后面
    expect(PANEL.indexOf('bd-src-empty')).toBeGreaterThan(iStvol);
    expect(PANEL.indexOf('bd-src-grid')).toBeGreaterThan(iStvol);
    expect(PANEL.lastIndexOf('bd-src-grid')).toBeGreaterThan(iStvol);
  });

  it('展开条遍历 SOURCE_STATIONS 登记表，不是筛当前视图的源', () => {
    const block = PANEL.slice(iStvol, PANEL.indexOf('bd-src-empty'));
    expect(block).toContain('{SOURCE_STATIONS.map((s) => {');
    // aria-label 逐台可命名（无障碍 + 断言双保险）
    expect(block).toContain('「${s.name}」整台音量');
  });

  it('未设值如实显示「跟随全局」，滑条位置回退全局值（不伪造整台专属值）', () => {
    const block = PANEL.slice(iStvol, PANEL.indexOf('bd-src-empty'));
    expect(block).toContain('value={sv ?? store.volume}');
    expect(block).toContain("'跟随全局'");
  });

  it('清除钮只在已设值时出现（不摆一个永远灰着的按钮）', () => {
    const block = PANEL.slice(iStvol, PANEL.indexOf('bd-src-empty'));
    expect(block).toContain('onClick={() => clearStationVolume(s.id)}');
  });

  it('已设台数角标 + 展开钮（展开态是临时态，故意不持久化）', () => {
    expect(PANEL).toContain('const [stVolOpen, setStVolOpen] = useState(false);');
    expect(PANEL).toContain('Object.keys(stationVol).length');
  });
});

describe('A4 整台音量：主音量滑条如实告知当前生效层', () => {
  it('title 三态：本源专属 / 整台 / 全局（不许只说「专属音量」）', () => {
    // 三层各自命中一条文案
    expect(PANEL).toContain('curStationVol !== undefined && curStation !== undefined');
    expect(PANEL).toContain('「${SOURCE_STATION_MAP[curStation]?.name ?? curStation}」整台音量');
    expect(PANEL).toContain('全局音量（本源与整台都未单独设置）');
  });
});
