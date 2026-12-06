// v4.31.0 金价行情面板 —— v4.34.0 加入：定时自动刷新 + 本地快照 + 涨跌提示
//
// ★ 诚实纪律（本项目命根子）：
//   面板**只显示后端真实采集到的结果**。
//   抓到的显示真实价格；抓不到的显示「取不到」+ 原因，绝不补 0、绝不补估算值。
//   涨跌幅只有**两期快照都在**时才显示；只有一期就明说「再刷新一次才能比」，
//   绝不显示「0.0%（没变化）」—— 那是在编造。
//
// ★ 自动刷新由本页签的定时器驱动（不是后端起线程）：
//   页面没打开时不去打扰站点，出网失败也只有一个用户看得见的角标，
//   不至于留下一堆没人看的后台错误日志。

import { downloadBlob } from '../../design/feedback';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Card, Empty, Note, SectionTitle, Tag, Btn } from '../../design/ui';
import { LineChart } from '../../design/chart';
import { toast } from '../../design/toast';
import { C, fmt, fmtGold } from '../../design/tokens';
import { GoldRateBridge } from './GoldRateBridge';

export interface GoldQuote {
  game_code: string;
  game_name: string;
  source: string;
  source_url: string;
  listed_price_cny: number | null;
  currency_per_yuan: number | null;
  yuan_per_currency: number | null;
  currency_unit: string | null;
  status: string;
  message: string;
  as_of_ms: number;
}

interface GoldDelta {
  delta_currency: number;
  delta_pct: number;
  direction: string; // up = 币变少(涨) / down = 币变多(跌) / flat
  prev_currency_per_yuan: number;
  prev_as_of_ms: number;
}

interface GoldMovement {
  game_code: string;
  game_name: string;
  source: string;
  source_url: string;
  currency_unit: string | null;
  listed_price_cny: number | null;
  currency_per_yuan: number | null;
  yuan_per_currency: number | null;
  as_of_ms: number;
  prev_as_of_ms: number;
  delta: GoldDelta | null;
  status: string;
  message: string;
}

interface SnapshotStats {
  rows: number;
  games: number;
  first_ms: number | null;
  last_ms: number | null;
}

interface RefreshCfg {
  enabled: boolean;
  interval_min: number;
}

interface LineupCoverage {
  lineup_code: string;
  lineup_name: string;
  dd373_page: string | null;
  dd373_name: string | null;
  reason: string;
}

/** v4.133.0 取价入口：这款游戏去哪看价、是自动采还是人工取 */
interface PriceEntry {
  game_code: string;
  game_name: string;
  platform: string;
  /** auto 自动采集 / manual 官方渠道需登录 / blocked 技术不可采 / na 客观无出口 */
  kind: string;
  url: string;
  note: string;
  verified_at: string;
}

/** v4.133.0 平台可采性台账：8 家平台各自的实测结论与证据 */
interface PlatformAudit {
  platform: string;
  /** collectable / login_required / encrypted / unreachable / out_of_scope */
  verdict: string;
  scope: string;
  evidence: string;
  url: string;
  verified_at: string;
}

/** 日线上的一天一个点（后端已按北京时间自然日聚合，每天取当天最后一次采集） */
interface GoldPoint {
  date: string;
  saved_ms: number;
  as_of_ms: number;
  currency_per_yuan: number | null;
  bare_per_yuan: number | null;
  listed_price_cny: number | null;
  status: string;
  source: string;
}

interface SeriesChange {
  from_date: string;
  from_bare: number;
  to_date: string;
  to_bare: number;
  delta_bare: number;
  delta_pct: number;
  /** up = 1元能买的币变少（币升值、金价涨）；down = 变多（币贬值、金价跌）；flat */
  direction: string;
  span_days: number;
}

interface GoldSeries {
  game_code: string;
  game_name: string;
  currency_unit: string | null;
  points: GoldPoint[];
  unavailable_days: number;
  change: SeriesChange | null;
}

const INTERVAL_OPTIONS = [5, 15, 30, 60, 180, 360, 720];
const TREND_DAY_OPTIONS = [7, 30, 90];

/** 2026-10-18 → 10-18（图表横轴标签用，年份已在标题里说清） */
function shortDate(d: string): string {
  return d.length >= 10 ? d.slice(5) : d;
}

/**
 * v4.133.0 kind → 展示口径。四种 kind 与后端 core::gold_source 的判定一一对应，
 * 不允许前端自造第五种（后端单测会拦）。
 */
const ENTRY_KIND: Record<string, { label: string; color: string; hint: string }> = {
  auto: { label: '自动采集', color: C.green, hint: '程序直接采，上方行情列表就是它的结果' },
  manual: {
    label: '人工取价',
    color: C.orange,
    hint: '官方渠道需登录才看得到挂牌：点开取价，回来用「手动记一笔」录入',
  },
  blocked: { label: '不可采集', color: C.red, hint: '站能打开，但列表由 JS 加密/签名拉取，不做逆向' },
  na: { label: '无可用源', color: C.dim, hint: '客观上没有人民币出口或尚未上线，留白不编价' },
};

/** 距离文案：只按真实毫秒算，不到 1 分钟就写「刚刚」 */function ago(ms: number | null): string {
  if (!ms) return '—';
  const s = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (s < 60) return '刚刚';
  if (s < 3600) return `${Math.floor(s / 60)} 分钟前`;
  if (s < 86400) return `${Math.floor(s / 3600)} 小时前`;
  return `${Math.floor(s / 86400)} 天前`;
}

export function GoldSourcePanel() {
  const [rows, setRows] = useState<GoldQuote[]>([]);
  const [moves, setMoves] = useState<GoldMovement[]>([]);
  const [stats, setStats] = useState<SnapshotStats | null>(null);
  const [cfg, setCfg] = useState<RefreshCfg | null>(null);
  const [lineup, setLineup] = useState<LineupCoverage[]>([]);
  // v4.133.0：取价入口 + 平台台账（都是后端常量表，sync 命令，不联网）
  const [entries, setEntries] = useState<PriceEntry[]>([]);
  const [audits, setAudits] = useState<PlatformAudit[]>([]);
  const [auditOpen, setAuditOpen] = useState(false);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState('');
  const [auto, setAuto] = useState(false);
  const [nextAt, setNextAt] = useState<number | null>(null);
  // v4.77.0 日线走势：读**本地已落盘的快照**，不联网、不补数据
  const [trendName, setTrendName] = useState('');
  const [trendDays, setTrendDays] = useState(30);
  const [trend, setTrend] = useState<GoldSeries | null>(null);
  const [trendErr, setTrendErr] = useState('');
  // 定时器句柄存在 ref 里：只认最后一个循环期间，切页签/改配置都能精确清掉。
  const timer = useRef<number | null>(null);

  /** 取价入口按游戏分组（保持后端给的阵容顺序，不排序、不合并同名的不同款） */
  const entryGroups = useMemo(() => {
    const out: { code: string; name: string; items: PriceEntry[] }[] = [];
    for (const e of entries) {
      let g = out.find((x) => x.code === e.game_code);
      if (!g) {
        g = { code: e.game_code, name: e.game_name, items: [] };
        out.push(g);
      }
      g.items.push(e);
    }
    return out;
  }, [entries]);

  /** 台账复核日：后端给的是同一批实测日期，直接取第一条，没有就写「—」 */
  const auditDate = audits[0]?.verified_at || entries[0]?.verified_at || '—';

  // ── P2-1：手动记价 / 文件导入（manual + file 两态，零合规风险） ──
  // 选游戏：从 21 款阵容里选（带出 code），或选「自定义」自己填名
  const [manualSel, setManualSel] = useState('');
  const [manualCustom, setManualCustom] = useState('');
  // 选「自定义」时 manualSel === '__custom__'，否则是 lineup_name
  const manualName = manualSel === '__custom__' ? manualCustom.trim() : manualSel;
  const manualCode =
    manualSel === '__custom__'
      ? ''
      : lineup.find((l) => l.lineup_name === manualSel)?.lineup_code ?? '';
  const [manualUnit, setManualUnit] = useState('');
  const [manualBasis, setManualBasis] = useState<'per_yuan' | 'yuan_per'>('per_yuan');
  const [manualPrice, setManualPrice] = useState('');
  const [manualListed, setManualListed] = useState('');
  const [manualDate, setManualDate] = useState(() => {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  });
  const [manualNote, setManualNote] = useState('');
  const [manualMsg, setManualMsg] = useState('');
  const [manualBusy, setManualBusy] = useState(false);

  /** 把 YYYY-MM-DD（北京时间）转成毫秒（取当天 12:00 北京，避开午夜跨日边界） */
  const dateToBeijingNoonMs = useCallback((s: string): number => {
    const d = new Date(s + 'T12:00:00+08:00');
    return d.getTime();
  }, []);

  /** 手动记一笔后，只刷新「快照类」数据（涨跌 / 统计 / 趋势窗口），不重新联网采集 */
  const reloadSnapshots = useCallback(async () => {
    try {
      setMoves(await invoke<GoldMovement[]>('gold_snapshot_movements'));
    } catch {
      /* 涨跌拿不到不影响其它 */
    }
    try {
      setStats(await invoke<SnapshotStats>('gold_snapshot_stats'));
    } catch {
      /* 同上 */
    }
  }, []);

  /** 单笔录入（source='manual'） */
  const submitManual = useCallback(async () => {
    if (!manualName) {
      setManualMsg('请选择或填写游戏名');
      return;
    }
    if (!manualUnit.trim()) {
      setManualMsg('请填写游戏币单位（如 万金 / 金 / meso）');
      return;
    }
    const price = parseFloat(manualPrice);
    if (!isFinite(price) || price <= 0) {
      setManualMsg('请填写有效的单价（1元=N币 或 1币=N元）');
      return;
    }
    const item = {
      game_code: manualCode,
      game_name: manualName,
      source: 'manual',
      source_url: null,
      listed_price_cny: manualListed.trim() ? parseFloat(manualListed) : null,
      currency_per_yuan: manualBasis === 'per_yuan' ? price : null,
      yuan_per_currency: manualBasis === 'yuan_per' ? price : null,
      currency_unit: manualUnit.trim(),
      as_of_ms: manualDate ? dateToBeijingNoonMs(manualDate) : null,
      message: manualNote.trim() || null,
    };
    setManualBusy(true);
    setManualMsg('');
    try {
      const n = await invoke<number>('gold_manual_record', { item });
      setManualMsg(`已记录 ${n} 条（人工录入，未独立核实）`);
      setManualPrice('');
      setManualListed('');
      setManualNote('');
      await reloadSnapshots();
    } catch (e) {
      setManualMsg('记录失败：' + String(e));
    } finally {
      setManualBusy(false);
    }
  }, [manualName, manualCode, manualUnit, manualBasis, manualPrice, manualListed, manualDate, manualNote, dateToBeijingNoonMs, reloadSnapshots]);

  /** 从 CSV/JSON 文件批量导入（source='file'） */
  const importFile = useCallback(async (file: File) => {
    const text = await file.text();
    let parsed: Record<string, unknown>[] = [];
    if (file.name.toLowerCase().endsWith('.json')) {
      const j = JSON.parse(text);
      parsed = Array.isArray(j) ? (j as Record<string, unknown>[]) : ((j as any).items ?? []);
    } else {
      const lines = text.split(/\r?\n/).filter((l) => l.trim());
      if (lines.length < 2) {
        setManualMsg('CSV 至少需要表头 + 1 行数据');
        return;
      }
      const header = lines[0].split(',').map((h) => h.trim());
      parsed = lines.slice(1).map((line) => {
        const cells = line.split(',').map((c) => c.trim());
        const o: Record<string, unknown> = {};
        header.forEach((h, i) => (o[h] = cells[i] ?? ''));
        return o;
      });
    }
    const items = parsed
      .map((o) => ({
        game_code: String(o.game_code ?? ''),
        game_name: String(o.game_name ?? o.gameName ?? ''),
        source: 'file',
        source_url: o.source_url ? String(o.source_url) : null,
        listed_price_cny:
          o.listed_price_cny !== undefined && o.listed_price_cny !== '' ? parseFloat(String(o.listed_price_cny)) : null,
        currency_per_yuan:
          o.currency_per_yuan !== undefined && o.currency_per_yuan !== '' ? parseFloat(String(o.currency_per_yuan)) : null,
        yuan_per_currency:
          o.yuan_per_currency !== undefined && o.yuan_per_currency !== '' ? parseFloat(String(o.yuan_per_currency)) : null,
        currency_unit: o.currency_unit ? String(o.currency_unit) : null,
        as_of_ms: o.as_of
          ? typeof o.as_of === 'number'
            ? o.as_of
            : Date.parse(String(o.as_of))
          : null,
        message: o.message ? String(o.message) : null,
      }))
      .filter((it) => it.game_name && it.currency_unit);
    if (items.length === 0) {
      setManualMsg('文件里没有可导入的行（需要 game_name 与 currency_unit）');
      return;
    }
    setManualBusy(true);
    setManualMsg('');
    try {
      const n = await invoke<number>('gold_manual_record_batch', { items });
      setManualMsg(`已从文件导入 ${n} 条（人工录入，未独立核实）`);
      await reloadSnapshots();
    } catch (e) {
      setManualMsg('导入失败：' + String(e));
    } finally {
      setManualBusy(false);
    }
  }, [reloadSnapshots]);

  /** 采集一轮 + 落快照（自动刷新走这条） */
  const refreshAndRecord = useCallback(async () => {
    setLoading(true);
    setErr('');
    try {
      const q = await invoke<GoldQuote[]>('gold_refresh', { record: true });
      setRows(q || []);
      try {
        setMoves(await invoke<GoldMovement[]>('gold_snapshot_movements'));
      } catch {
        /* 涨跌拿不到不影响行情本体，保持上一次的列表 */
      }
      try {
        setStats(await invoke<SnapshotStats>('gold_snapshot_stats'));
      } catch {
        /* 同上 */
      }
    } catch (e) {
      setErr(String(e));
    } finally {
      setLoading(false);
      setNextAt(Date.now() + (cfg?.interval_min ?? 30) * 60_000);
    }
  }, [cfg]);

  /** 导出当前日线为 CSV（沿用 TrendPanel 的 BOM + Blob 通道，Excel 双击即开） */
  const exportTrendCsv = useCallback(() => {
    if (!trend || trend.points.length === 0) return;
    const unit = trend.currency_unit || '游戏币';
    const rows = [
      ['日期', '挂牌价(元)', `1元能买(${unit})`, '折算裸币(仅用于比较)', '状态'],
      ...trend.points.map((p) => [
        p.date,
        p.listed_price_cny === null ? '' : String(p.listed_price_cny),
        p.currency_per_yuan === null ? '' : String(p.currency_per_yuan),
        p.bare_per_yuan === null ? '' : String(p.bare_per_yuan),
        p.status,
      ]),
    ];
    const csv = '\uFEFF' + rows.map((r) => r.map((c) => `"${c}"`).join(',')).join('\r\n');
    const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' });
    const first = trend.points[0].date;
    const last = trend.points[trend.points.length - 1].date;
    downloadBlob(blob, `BrickDeck金价日线_${trend.game_name}_${first}_${last}.csv`);
    toast.ok('金价日线 CSV 已导出');
  }, [trend]);

  /** 读日线走势（纯本地快照，不联网）。没选游戏时不请求。 */
  const loadTrend = useCallback(async () => {
    if (!trendName) {
      setTrend(null);
      setTrendErr('');
      return;
    }
    try {
      setTrend(await invoke<GoldSeries>('gold_price_trend', { gameName: trendName, days: trendDays }));
      setTrendErr('');
    } catch (e) {
      setTrendErr(String(e));
      setTrend(null);
    }
  }, [trendName, trendDays]);

  /* 选了游戏就拉一次；另外**每次落新快照后**再拉一次（stats 换了就说明刚采过一轮）。
     ★ 刻意不塞进 refreshAndRecord：那个函数是自动刷新定时器的依赖，
       把它跟「趋势窗口」绑一起会导致改一次天数就把采集闹钟重置掉。 */
  useEffect(() => {
    void loadTrend();
  }, [loadTrend, stats]);

  const loadLight = useCallback(async () => {
    setLoading(true);
    try {
      setRows((await invoke<GoldQuote[]>('gold_quotes')) || []);
    } catch (e) {
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  /* 一次性装载：配置 + 覆盖清单 + 心跳（含涨跌/统计） */
  useEffect(() => {
    let alive = true;
    invoke<RefreshCfg>('gold_refresh_cfg_get')
      .then((c) => {
        if (!alive) return;
        setCfg(c);
        setAuto(c.enabled);
      })
      .catch(() => undefined);
    invoke<LineupCoverage[]>('gold_lineup_coverage')
      .then((l) => alive && setLineup(l || []))
      .catch(() => undefined);
    invoke<PriceEntry[]>('gold_price_entry_points')
      .then((e) => alive && setEntries(e || []))
      .catch(() => undefined);
    invoke<PlatformAudit[]>('gold_platform_audit')
      .then((a) => alive && setAudits(a || []))
      .catch(() => undefined);
    loadLight();
    return () => {
      alive = false;
    };
  }, [loadLight]);

  /* 自动刷新循环：以闹钟为准（setTimeout 递归），页面休眠回来不会一次性连打十次 */
  useEffect(() => {
    if (timer.current !== null) window.clearTimeout(timer.current);
    if (!auto) {
      setNextAt(null);
      return;
    }
    const wait = (cfg?.interval_min ?? 30) * 60_000;
    setNextAt(Date.now() + wait);
    timer.current = window.setTimeout(() => {
      void refreshAndRecord();
    }, wait);
    return () => {
      if (timer.current !== null) window.clearTimeout(timer.current);
      timer.current = null;
    };
  }, [auto, cfg, refreshAndRecord]);

  /* 倒计时（每秒走一格，只为给用户一个「还有多久」的真实读数） */
  useEffect(() => {
    if (!auto || nextAt === null) return;
    const t = window.setInterval(() => {
      if (nextAt <= Date.now()) setNextAt(Date.now() + (cfg?.interval_min ?? 30) * 60_000);
    }, 1000);
    return () => window.clearInterval(t);
  }, [auto, nextAt, cfg]);

  const ok = rows.filter((r) => r.status === 'ok');
  const bad = rows.filter((r) => r.status !== 'ok');
  const noPrice = (v: number | null) => (v === null || v === undefined ? '—' : fmt(v));
  // 单位原文（金 / 金币 / 万金 / 万金币 / 亿金 / 铜钱 / 基纳 / 个）
  // ——站上不同游戏写法不同，必须原样显示；归一成「金」会让「1元=94.999万金币」
  //   变成「1元=94.999金」，读数直接差三位数。
  const unitOf = (r: GoldQuote) => r.currency_unit || '游戏币';
  const moveOf = (name: string) => moves.find((m) => m.game_name === name) || null;

  // —— 日线走势（v4.77.0）——
  // 候选游戏名直接取自「已落盘快照」推导出的 moves，而不是采集结果 rows：
  // 没存过快照的游戏查出来必然是空序列，列在下拉里只会让人白选一次。
  const trendNames = useMemo(
    () =>
      Array.from(new Set(moves.map((m) => m.game_name))).sort((a, b) => a.localeCompare(b, 'zh-CN')),
    [moves],
  );
  useEffect(() => {
    if (!trendName && trendNames.length > 0) setTrendName(trendNames[0]);
  }, [trendName, trendNames]);
  // ★ 只画**真取到报价**的日子：bare_per_yuan 为 null 的日子不进 data（绝不补 0 点），
  //   缺口改由下方文字说清。补 0 会把"那天没取到"画成"那天金价归零"。
  const trendPts = useMemo(
    () =>
      (trend?.points ?? [])
        .filter((p) => p.bare_per_yuan !== null && p.bare_per_yuan !== undefined)
        .map((p, i) => ({ x: i, y: p.bare_per_yuan as number, label: shortDate(p.date) })),
    [trend],
  );
  const trendUnit = trend?.currency_unit || '游戏币';
  // 这一段日线的数据来源（dd373 / manual / file …），让用户一眼看清哪些是自动抓的、哪些是自己记的
  const trendSources = useMemo(
    () => Array.from(new Set((trend?.points ?? []).map((p) => p.source))).sort(),
    [trend],
  );
  // 「今天」按本机时区取（与后端 UTC+8 自然日在国内机器上一致）；
  // 只用来提示「今天还没采集」，不参与任何计算，差一天也不会算错数。
  const todayStr = useMemo(() => {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  }, []);
  const hasToday = trend?.points.some((p) => p.date === todayStr) ?? false;

  const deltaTag = (m: GoldMovement | null) => {
    if (!m) return <Tag color={C.dim}>未记录</Tag>;
    if (!m.delta) {
      return (
        <Tag color={C.dim} title={m.message}>
          暂无涨跌 · {ago(m.prev_as_of_ms) === '刚刚' ? '仅 1 期' : ago(m.prev_as_of_ms)}
        </Tag>
      );
    }
    // ★ 用后端给的 direction 定红绿，而不是拿 delta_pct 的正负号：
    //   delta_pct 说的是「1 元能买多少**币**」的变化，跟「金价」方向正好相反 ——
    //   直接拿它的正负号上色，会把「金价涨」画成绿色，与「中国习惯 涨=红、跌=绿」相反
    //   （这是 v4.34.0 以来的既有缺陷，本版一并修正）。
    // ★ 显示的百分比也换算成**金价**涨跌幅：(1/末 - 1/首) / (1/首) = 首/末 - 1。
    const up = m.delta.direction === 'up';
    const down = m.delta.direction === 'down';
    const color = up ? C.red : down ? C.green : C.dim;
    const arrow = up ? '▲' : down ? '▼' : '＝';
    const prev = m.delta.prev_currency_per_yuan;
    const now = prev + m.delta.delta_currency;
    // 首末都得是正数才谈得上"涨跌幅"；否则只给方向不编数字
    const pct = prev > 0 && now > 0 ? (prev / now - 1) * 100 : null;
    return (
      <Tag color={color} title="金价涨跌幅（1 单位游戏币折合人民币的变化）">
        {arrow} {pct === null ? '—' : `${pct > 0 ? '+' : ''}${fmt(pct)}%`}
      </Tag>
    );
  };

  /** 区间涨跌徽标（与 deltaTag 同一套口径：红=金价涨、绿=金价跌） */
  const changeTag = (ch: SeriesChange | null) => {
    if (!ch) return null;
    const up = ch.direction === 'up';
    const down = ch.direction === 'down';
    const color = up ? C.red : down ? C.green : C.dim;
    const arrow = up ? '▲' : down ? '▼' : '＝';
    const pct = ch.from_bare > 0 && ch.to_bare > 0 ? (ch.from_bare / ch.to_bare - 1) * 100 : null;
    return (
      <Tag color={color} title="金价涨跌幅（首末两个有报价的点相比）">
        {arrow} {pct === null ? '—' : `${pct > 0 ? '+' : ''}${fmt(pct)}%`}
      </Tag>
    );
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
      <SectionTitle>金价行情（自动采集 + 本地快照）</SectionTitle>
      <Note>
        数据由本程序直接访问公开游戏币页采集（服务端渲染、无需登录）。抓不到就明说是「取不到」，
        不会编造价格。每次采集都会在本地留一条快照，涨跌幅由「本期 vs 上一期」真实比对得出；
        只剩一期时只显示当期值，不给涨跌。
      </Note>

      {/* ── 首访引导：本地快照 0 条时（v4.81.0 P2-3） ──
          ★ 只在 stats 已加载且**确认为 0 条**时出现；采到第一条后自动消失，不常驻。
          ★ 按钮直接调 refreshAndRecord（与工具栏「立即采集并存档」同一个真实采集动作）——
            放在这里是让第一次进来的人一眼知道该点什么，而不是对着一堆空卡发呆。
          ★ 「3 个点才画得出线」是 LineChart 的 minPts 事实（不足时留白提示，不画假线）：
            必须明说，否则用户采了一天没看到线，会以为功能坏了而不是数据还不够。
          ★ 不涉任何编造：文案只说「去采」和「要采几次」，没有一个假价格。 */}
      {!loading && stats && stats.rows === 0 && (
        <Card>
          <div className="pr-hd" style={{ marginBottom: 6 }}>
            <span className="pr-hd-n">第一次来？先采一轮</span>
            <Tag color={C.dim}>本地快照 0 条</Tag>
          </div>
          <div style={{ fontSize: 13, lineHeight: 1.75 }}>
            日线走势画的是<b>本机自己采到并存下来的快照</b>，你现在还一条都没有。三步开始：
            <ol style={{ margin: '6px 0 10px', paddingLeft: 20 }}>
              <li>点下面这颗按钮采第一轮 —— 只 GET 服务端渲染的公开页面，不登录、不留言；</li>
              <li>
                攒够 <b>3 个点</b>才画得出线（每天最多存 1 个点，最快 3 天）；
                不够的时候这里会留白说明，<b>绝不画假线</b>；
              </li>
              <li>想让它每天自己攒，把下方工具栏里的「自动刷新」打开（默认关，绝不偷偷联网）。</li>
            </ol>
            <div style={{ display: 'flex', gap: 10, alignItems: 'center', flexWrap: 'wrap' }}>
              <button
                style={{ cursor: 'pointer', padding: '5px 16px', fontWeight: 600 }}
                onClick={() => void refreshAndRecord()}
              >
                立即采集并存档
              </button>
              <span style={{ opacity: 0.7, fontSize: 12 }}>
                采不到的时刻会如实写明原因，不补 0、不补估算值。
              </span>
            </div>
          </div>
        </Card>
      )}

      {/* ── 自动刷新控制 ── */}
      <Card>
        <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 10 }}>
          <span style={{ fontWeight: 600 }}>自动刷新</span>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            <input
              type="checkbox"
              checked={auto}
              onChange={(e) => {
                const on = e.target.checked;
                setAuto(on);
                invoke<RefreshCfg>('gold_refresh_cfg_set', { enabled: on, intervalMin: cfg?.interval_min ?? 30 })
                  .then(setCfg)
                  .catch((x) => setErr(String(x)));
              }}
            />
            开启
          </label>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            间隔
            <select
              value={cfg?.interval_min ?? 30}
              disabled={!auto}
              onChange={(e) => {
                const v = Number(e.target.value);
                invoke<RefreshCfg>('gold_refresh_cfg_set', { enabled: auto, intervalMin: v })
                  .then((c) => {
                    setCfg(c);
                    setAuto(c.enabled);
                  })
                  .catch((x) => setErr(String(x)));
              }}
              style={{ padding: '2px 6px' }}
            >
              {INTERVAL_OPTIONS.map((m) => (
                <option key={m} value={m}>
                  {m} 分钟
                </option>
              ))}
            </select>
          </label>
          <button
            style={{ cursor: 'pointer', padding: '2px 10px' }}
            onClick={() => void refreshAndRecord()}
            disabled={loading}
          >
            {loading ? '采集中…' : '立即采集并存档'}
          </button>
          <button style={{ cursor: 'pointer', padding: '2px 10px' }} onClick={() => void loadLight()}>
            只看当前（不存档）
          </button>
          <span style={{ marginLeft: 'auto', opacity: 0.7, fontSize: 12 }}>
            {auto ? (
              nextAt ? (
                <>
                  下次刷新：<b>{ago(nextAt)}前</b> 之后约 {cfg?.interval_min ?? 30} 分钟
                </>
              ) : (
                '已开启，等待第一轮'
              )
            ) : (
              '未开启（默认关，绝不偷偷联网）'
            )}
          </span>
        </div>
        {stats && (
          <div style={{ marginTop: 6, opacity: 0.75, fontSize: 12 }}>
            本地快照 {stats.rows} 条 · 覆盖 {stats.games} 款 · 最早 {ago(stats.first_ms)} · 最近{' '}
            {ago(stats.last_ms)}
          </div>
        )}
        {err && <div style={{ marginTop: 6, color: C.red, fontSize: 12 }}>错误：{err}</div>}
      </Card>

      {/* ── 行情本体 + 涨跌 ── */}
      <Card>
        <div className="pr-hd" style={{ marginBottom: 6 }}>
          <span className="pr-hd-n">已取到的真实报价</span>
          <Tag color={C.green}>{ok.length} 条</Tag>
        </div>
        {loading && <Empty
            title="正在采集公开金价页面…"
            desc="只发 GET、不带登录态的公开页面，需要几秒。失败或取不到时会如实写明原因，不会拿估算值充数。"
          />}
        {!loading && ok.length === 0 && <Empty
            title="这一轮没取到任何报价"
            desc="原因见下方说明。多数情况是页面改版或需要登录态 —— 那就说明这条自动路走不通，改用「汇率到手」手动记一笔真实成交价更可靠。"
          />}
        {!loading &&
          ok.map((r) => {
            const m = moveOf(r.game_name);
            return (
              <div
                key={r.source + r.game_name}
                style={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  gap: 12,
                  alignItems: 'center',
                  padding: '6px 0',
                  borderBottom: '1px solid rgba(128,128,128,0.25)',
                }}
              >
                <b style={{ minWidth: 130 }}>{r.game_name}</b>
                <span>挂牌价：¥{noPrice(r.listed_price_cny)}</span>
                <span>
                  1 元 = {noPrice(r.currency_per_yuan)} {unitOf(r)}
                </span>
                <span>
                  1 {unitOf(r)} = ¥{noPrice(r.yuan_per_currency)}
                </span>
                {deltaTag(m)}
                <Tag color={C.green}>{r.source}</Tag>
                <span style={{ marginLeft: 'auto', opacity: 0.65, fontSize: 12 }}>
                  {m?.message || r.message}
                </span>
              </div>
            );
          })}
      </Card>

      {bad.length > 0 && (
        <Card>
          <div className="pr-hd" style={{ marginBottom: 6 }}>
            <span className="pr-hd-n">取不到（如实展示，不编造）</span>
            <Tag color={C.red}>{bad.length} 条</Tag>
          </div>
          {bad.map((r) => (
            <div key={r.source + r.game_name} className="pr-h-note" style={{ marginBottom: 4 }}>
              来源 {r.source} · {r.game_name}：{r.message}
            </div>
          ))}
        </Card>
      )}

      {/* ── v4.117.0：把行情写进汇率（金价 → 收益折算的桥）
          ★ 为什么放在行情本体后面：他先看见「采到了什么」，才谈得上「写不写进汇率」。
            这一段不自动联网（要他自己点），口径是平台参考价，不覆盖手填价。 */}
      <GoldRateBridge />

      {/* ── P2-1：手动记价 / 文件导入（行情可插拔源的 manual + file 两态） ──
          ★ 合规边界：这是**用户自己的成交记录**，后端只落盘 + 口径换算，绝不替用户校验真伪；
            每条自动打标「人工录入，未独立核实」。不动自动抓取源（dd373）。
          ★ 录入的成交价会进「涨跌」比对与「日线走势」（按成交当天归桶，不是录入当天）。 */}
      <Card>
        <div className="pr-hd" style={{ marginBottom: 6 }}>
          <span className="pr-hd-n">手动记一笔真实成交价 / 导入文件</span>
          <Tag color={C.dim}>manual · file</Tag>
        </div>
        <Note>
          自动抓取（DD373）走不通时（页面改版 / 需登录态 / 该作无公开页），你可以在这里
          <b>手动填一笔自己确凿的成交价</b>，或<b>从 CSV/JSON 导入</b>自己记的价。
          这些价会进入「涨跌」和「日线走势」对比。每条都标注「人工录入，未独立核实」——
          本程序不替你校验真伪，也不碰任何游戏。
        </Note>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10, alignItems: 'center', marginTop: 8 }}>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            游戏
            <select
              value={manualSel}
              onChange={(e) => setManualSel(e.target.value)}
              style={{ padding: '2px 6px', minWidth: 150 }}
            >
              <option value="">（请选择 / 自定义）</option>
              {lineup.map((l) => (
                <option key={l.lineup_code} value={l.lineup_name}>
                  {l.lineup_name}
                </option>
              ))}
              <option value="__custom__">（自定义游戏名…）</option>
            </select>
          </label>
          {manualSel === '__custom__' && (
            <input
              placeholder="游戏名（如 冒险岛经典世界）"
              value={manualCustom}
              onChange={(e) => setManualCustom(e.target.value)}
              style={{ padding: '3px 6px', minWidth: 180 }}
            />
          )}
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            单位
            <input
              placeholder="万金 / 金 / meso"
              value={manualUnit}
              onChange={(e) => setManualUnit(e.target.value)}
              style={{ padding: '3px 6px', width: 110 }}
            />
          </label>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            口径
            <select
              value={manualBasis}
              onChange={(e) => setManualBasis(e.target.value as 'per_yuan' | 'yuan_per')}
              style={{ padding: '2px 6px' }}
            >
              <option value="per_yuan">1 元 = N 币</option>
              <option value="yuan_per">1 币 = N 元</option>
            </select>
          </label>
          <input
            placeholder="如 95.5"
            value={manualPrice}
            onChange={(e) => setManualPrice(e.target.value)}
            style={{ padding: '3px 6px', width: 90 }}
          />
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            挂牌价(元)
            <input
              placeholder="选填"
              value={manualListed}
              onChange={(e) => setManualListed(e.target.value)}
              style={{ padding: '3px 6px', width: 80 }}
            />
          </label>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            成交日期
            <input
              type="date"
              value={manualDate}
              onChange={(e) => setManualDate(e.target.value)}
              style={{ padding: '2px 6px' }}
            />
          </label>
        </div>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10, alignItems: 'center', marginTop: 8 }}>
          <input
            placeholder="备注（选填，留空自动标「人工录入，未独立核实」）"
            value={manualNote}
            onChange={(e) => setManualNote(e.target.value)}
            style={{ padding: '3px 6px', flex: 1, minWidth: 220 }}
          />
          <button
            style={{ cursor: 'pointer', padding: '3px 14px', fontWeight: 600 }}
            onClick={() => void submitManual()}
            disabled={manualBusy}
          >
            {manualBusy ? '记录中…' : '记一笔'}
          </button>
          <label
            style={{ cursor: 'pointer', padding: '3px 14px', fontWeight: 600, border: '1px solid rgba(128,128,128,0.4)', borderRadius: 4 }}
          >
            导入 CSV / JSON
            <input
              type="file"
              accept=".csv,.json,text/csv,application/json"
              style={{ display: 'none' }}
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) void importFile(f);
                e.target.value = '';
              }}
            />
          </label>
          <span style={{ fontSize: 12, opacity: 0.7 }}>
            CSV 表头：game_code,game_name,currency_unit,currency_per_yuan,yuan_per_currency,listed_price_cny,as_of,source_url
          </span>
        </div>
        {manualMsg && (
          <div style={{ marginTop: 6, fontSize: 12, color: manualMsg.startsWith('记录失败') || manualMsg.startsWith('导入失败') ? C.red : C.green }}>
            {manualMsg}
          </div>
        )}
      </Card>

      {/* ── 日线走势（本地快照，v4.77.0） ── */}
      <Card>
        <div className="pr-hd" style={{ marginBottom: 6 }}>
          <span className="pr-hd-n">金价日线走势（本地快照）</span>
          <Tag color={C.dim}>近 {trendDays} 天</Tag>
          {trendSources.length > 0 && (
            <span style={{ display: 'inline-flex', gap: 4, alignItems: 'center' }}>
              {trendSources.map((s) => (
                <Tag key={s} color={s === 'dd373' ? C.dim : C.orange}>
                  来源 {s}
                </Tag>
              ))}
            </span>
          )}
        </div>
        <Note>
          读的是<b>本机自己采到并存下来的快照</b>，不联网、不补数据：没采集过的日子不出点，
          采集了但没取到报价的日子也不补成 0（补 0 会被误读成「那天金价归零」）。
          每天只取当天<b>最后一次</b>采集，等于「收盘价」。
          纵轴是把「万 / 亿」量级折算成裸币后的读数，**只为让不同天的数能放在同一把尺子上**；
          横轴标签是日期，具体报价请看上方「1 元 = ? {trendUnit}」的原文单位。
        </Note>
        <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: 10, margin: '8px 0' }}>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            游戏
            <select
              value={trendName}
              onChange={(e) => setTrendName(e.target.value)}
              disabled={trendNames.length === 0}
              style={{ padding: '2px 6px', minWidth: 140 }}
            >
              {trendNames.length === 0 ? (
                <option value="">（还没有快照）</option>
              ) : (
                trendNames.map((n) => (
                  <option key={n} value={n}>
                    {n}
                  </option>
                ))
              )}
            </select>
          </label>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
            窗口
            <select
              value={trendDays}
              onChange={(e) => setTrendDays(Number(e.target.value))}
              style={{ padding: '2px 6px' }}
            >
              {TREND_DAY_OPTIONS.map((d) => (
                <option key={d} value={d}>
                  近 {d} 天
                </option>
              ))}
            </select>
          </label>
          <button
            style={{ cursor: 'pointer', padding: '2px 10px' }}
            onClick={exportTrendCsv}
            disabled={!trend || trend.points.length === 0}
          >
            导出日线 (CSV)
          </button>
          {trend?.change && (
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
              <span style={{ opacity: 0.7, fontSize: 12 }}>
                区间金价（{trend.change.from_date} → {trend.change.to_date}，{trend.change.span_days} 天）
              </span>
              {changeTag(trend.change)}
            </span>
          )}
        </div>

        {trend && trend.points.length > 0 && !hasToday && (
          <div style={{ marginBottom: 6, opacity: 0.8, fontSize: 12 }}>
            今天（{todayStr}）还没采集 —— 点上方「立即采集并存档」就能补上今天这一点。
            没采的日子不会被当成 0，只是图上少一天。
          </div>
        )}
        {trend && trend.points.length > 0 && trend.change === null && (
          <div style={{ marginBottom: 6, opacity: 0.8, fontSize: 12 }}>
            这段时间只有 1 天有报价，**比不出涨跌**（一个点算不出变化，这里不给 0 冒充「没变化」）。
            再采一天就能比了。
          </div>
        )}

        {trendNames.length === 0 && (
          <Empty
            title="本地还没有任何金价快照"
            desc="点「立即采集并存档」采一轮，快照落盘后这里就会出现走势。攒够 3 个点才画得出线（每天最多 1 个点，最快 3 天）—— 不够时会留白说明，不画假线。若想让它自己攒曲线，把「自动刷新」打开即可 —— 默认是关的，绝不偷偷联网。"
          />
        )}
        {trendNames.length > 0 && trend && trend.points.length === 0 && (
          <Empty
            title={`近 ${trendDays} 天没有「${trend.game_name}」的快照`}
            desc="可能是这几天没采过，也可能是快照被保留上限滚掉了（每款游戏只留最近 500 条）。"
          />
        )}
        {trendPts.length > 0 && (
          <LineChart
            data={trendPts}
            h={190}
            color={C.cyan}
            fmtY={(v) => fmtGold(v)}
            yLabel={`1 元能买多少（折算成裸 ${trendUnit}）`}
          />
        )}
        {trend && trend.points.length > 0 && (
          <div style={{ marginTop: 6, opacity: 0.75, fontSize: 12 }}>
            {trend.points[0].date} ~ {trend.points[trend.points.length - 1].date}：共{' '}
            {trend.points.length} 天有采集记录
            {trend.unavailable_days > 0 && (
              <>
                ，其中 <b>{trend.unavailable_days} 天没取到报价</b>
                （这些天在图上断开，不是 0）
              </>
            )}
            。没出现在这段区间里的日子 = 那天没采集过，同样不按 0 计入。
          </div>
        )}
        {trendErr && <div style={{ marginTop: 6, color: C.red, fontSize: 12 }}>走势读取失败：{trendErr}</div>}
      </Card>

      {/* ── 21 款阵容覆盖清单 ── */}
      {lineup.length > 0 && (
        <Card>
          <div className="pr-hd" style={{ marginBottom: 6 }}>
            <span className="pr-hd-n">21 款阵容的行情源覆盖</span>
            <Tag color={C.dim}>{lineup.length} 款</Tag>
          </div>
          <Note>
            有源 = 已在上方实际采集；无源 = DD373 确实没有该作的游戏币页或走官方渠道，
            逐款写明原因，不会出现「这一格凭空消失」。
          </Note>
          {lineup.map((l) => (
            <div
              key={l.lineup_code}
              style={{
                display: 'flex',
                flexWrap: 'wrap',
                gap: 10,
                alignItems: 'center',
                padding: '4px 0',
                borderBottom: '1px solid rgba(128,128,128,0.18)',
              }}
            >
              <b style={{ minWidth: 150 }}>{l.lineup_name}</b>
              {l.dd373_page ? (
                <>
                  <Tag color={C.green}>有源</Tag>
                  <span style={{ opacity: 0.8 }}>
                    DD373「{l.dd373_name ?? '—'}」· {l.dd373_page}
                  </span>
                </>
              ) : (
                <>
                  <Tag color={C.dim}>无源</Tag>
                  <span style={{ opacity: 0.7, flex: 1, minWidth: 240 }}>{l.reason}</span>
                </>
              )}
            </div>
          ))}
        </Card>
      )}

      {/* ── v4.133.0 取价入口：每款游戏到底去哪看价 ── */}
      {entryGroups.length > 0 && (
        <Card>
          <div className="pr-hd" style={{ marginBottom: 6 }}>
            <span className="pr-hd-n">去哪取价：逐款入口清单</span>
            <Tag color={C.dim}>{entryGroups.length} 款 / {entries.length} 条</Tag>
          </div>
          <Note>
            「无源」不等于「没办法」。有自动源的直接采；官方渠道要登录的走人工取价——点开看一眼挂牌价，
            回来用上面的「手动记一笔」录入（程序不会替你编一个价格）。标「不可采集」的是{' '}
            {auditDate} 逐站实测过的结论，不是没去找。
          </Note>
          {entryGroups.map((g) => (
            <div
              key={g.code || g.name}
              style={{
                display: 'flex',
                flexWrap: 'wrap',
                gap: 8,
                alignItems: 'flex-start',
                padding: '6px 0',
                borderBottom: '1px solid rgba(128,128,128,0.18)',
              }}
            >
              <b style={{ minWidth: 150 }}>{g.name}</b>
              <div style={{ flex: 1, minWidth: 260, display: 'grid', gap: 4 }}>
                {g.items.map((e) => {
                  const k = ENTRY_KIND[e.kind] ?? ENTRY_KIND.na;
                  return (
                    <div key={`${e.game_code}-${e.platform}`} style={{ fontSize: 12.5 }}>
                      <Tag color={k.color}>{k.label}</Tag>
                      <span style={{ marginLeft: 6, opacity: 0.85 }}>{e.platform}</span>
                      {e.url && (
                        <span
                          onClick={() => {
                            void navigator.clipboard?.writeText(e.url).then(
                              () => toast.info('链接已复制：' + e.url),
                              () => toast.err('复制失败，请手动选中链接'),
                            );
                          }}
                          title="点击复制链接（本程序不替你打开外部浏览器）"
                          style={{
                            marginLeft: 8,
                            color: C.cyan,
                            cursor: 'pointer',
                            wordBreak: 'break-all',
                          }}
                        >
                          {e.url}
                        </span>
                      )}
                      <div style={{ opacity: 0.68, marginTop: 2 }}>
                        {k.hint}
                        {e.note ? ` · ${e.note}` : ''}
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          ))}
        </Card>
      )}

      {/* ── v4.133.0 平台可采性台账：为什么只有 DD373 有数据 ── */}
      {audits.length > 0 && (
        <Card>
          <div className="pr-hd" style={{ marginBottom: 6 }}>
            <span className="pr-hd-n">平台可采性台账</span>
            <Tag color={C.dim}>{audits.length} 家 · 实测 {auditDate}</Tag>
            <Btn kind="ghost" onClick={() => setAuditOpen((v) => !v)}>
              {auditOpen ? '收起' : '展开证据'}
            </Btn>
          </div>
          <Note>
            当前能自动采集的只有 DD373 一家。其余平台的结论是逐站实测出来的（需要登录 / 参数加密 /
            网络不可达 / 与人民币无关），不是没做——证据在下面，能复核。
          </Note>
          {audits.map((a) => {
            const v =
              a.verdict === 'collectable'
                ? { label: '可采集', color: C.green }
                : a.verdict === 'login_required'
                  ? { label: '需登录', color: C.orange }
                  : a.verdict === 'encrypted'
                    ? { label: '参数加密', color: C.red }
                    : a.verdict === 'unreachable'
                      ? { label: '不可达', color: C.yellow }
                      : { label: '不适用', color: C.dim };
            return (
              <div
                key={a.platform}
                style={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  gap: 10,
                  alignItems: 'center',
                  padding: '4px 0',
                  borderBottom: '1px solid rgba(128,128,128,0.18)',
                }}
              >
                <b style={{ minWidth: 130 }}>{a.platform}</b>
                <Tag color={v.color}>{v.label}</Tag>
                <span style={{ opacity: 0.75, flex: 1, minWidth: 240 }}>
                  {a.scope}
                  {auditOpen && <div style={{ marginTop: 3, opacity: 0.85 }}>{a.evidence}</div>}
                </span>
              </div>
            );
          })}
        </Card>
      )}
    </div>
  );
}
