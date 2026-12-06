// 行情采集页签（只读决策工具）
//
// ★ 三条铁律体现在界面上：
//   1. 无数据一律留空显示「—」，绝不显示 0（null 就是 —）。
//   2. 加载失败给独立错误态 + 重试按钮，绝不 setItems([]) 糊过去。
//   3. 异步加载走 useLatestAsync，run 引用稳定，避免 effect 无限重跑。
//
// 联网一律走 Rust 侧（market_* 命令），前端不出现任何 fetch / XHR。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useLatestAsync } from '../../design/useLatestAsync';
import { Btn, Empty, Note, Tag, Modal } from '../../design/ui';
import { toast } from '../../design/toast';

interface MarketSource {
  id: number;
  game_id: number;
  game_code: string;
  game_name: string;
  name: string;
  url: string;
  kind: 'official_web' | 'official_api' | 'official_rss' | 'user_defined';
  fetch_mode: 'json_api' | 'html_list' | 'rss';
  enabled: boolean;
  requires_consent: boolean;
  consent_ack: boolean;
  interval_min: number;
  last_fetched_at: number | null;
  last_status: string | null;
  last_error: string | null;
  note: string | null;
  is_official: boolean;
}

interface FetchOutcome {
  source_id: number;
  status: 'ok' | 'empty' | 'skipped' | 'error';
  http_status: number | null;
  bytes: number | null;
  parsed: number;
  accepted: number;
  error: string | null;
  message: string;
}

interface MarketQuote {
  id: number;
  source_id: number;
  source_name: string;
  game_id: number;
  game_code: string;
  server_id: number | null;
  server_name: string | null;
  currency_code: string;
  quote_kind: 'buy' | 'sell' | 'mid' | 'unknown';
  units_per_yuan: number | null;
  cents_per_unit: number | null;
  volume: number | null;
  raw_text: string | null;
  source_type: 'official' | 'user_defined';
  confidence: string;
  as_of: number;
  as_of_ms: number;
}

interface FetchLogRow {
  id: number;
  source_id: number;
  fetched_at: number;
  status: string;
  http_status: number | null;
  bytes: number | null;
  parsed_count: number;
  accepted_count: number;
  error: string | null;
}

interface GameOpt {
  id: number;
  code: string;
  name_cn: string;
}

const KIND_LABEL: Record<MarketSource['kind'], string> = {
  official_web: '官网',
  official_api: '官方API',
  official_rss: '官方RSS',
  user_defined: '自定义',
};

const FETCH_MODE_LABEL: Record<MarketSource['fetch_mode'], string> = {
  json_api: 'JSON 接口',
  html_list: '网页列表',
  rss: 'RSS',
};

const QUOTE_KIND_LABEL: Record<MarketQuote['quote_kind'], string> = {
  buy: '买入',
  sell: '卖出',
  mid: '中间价',
  unknown: '未识别',
};

const STATUS_LABEL: Record<string, string> = {
  ok: '成功',
  empty: '无数据',
  skipped: '跳过',
  error: '失败',
  pending: '待抓取',
};

const fmtTime = (ms: number | null | undefined): string => {
  if (ms === null || ms === undefined || ms === 0) return '—';
  return new Date(ms).toLocaleString('zh-CN', {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });
};

const DASH = (v: number | null | undefined): string => (v === null || v === undefined ? '—' : String(v));

// 单价的两种表示互为倒数，界面上都归一成「1 单位 ≈ ¥x」或「1 元 ≈ x 单位」两种读法。
// 两个字段都为 null 时返回 '—'（绝不显示 0 —— 0 会被误读成"白送"）。
const fmtPrice = (q: Pick<MarketQuote, 'units_per_yuan' | 'cents_per_unit'>): string => {
  if (q.units_per_yuan !== null) return `1 元 ≈ ${q.units_per_yuan} 单位`;
  if (q.cents_per_unit !== null) return `1 单位 ≈ ¥${(q.cents_per_unit / 100).toFixed(2)}`;
  return '—';
};

const CONSENT_TEXT =
  '我已确认该站点的 robots.txt 与服务条款允许抓取，且已知悉第三方交易平台涉及 RMT 风险（游戏官方普遍禁止 RMT，可能导致封号）。本功能只做只读价格记录，不涉及任何游戏操作。';

// JSON 接口的字段映射模板：给用户一个能直接改的起点，避免空的 textarea 让人无从下手。
// 字段含义见 docs/21_行情采集与源配置.md。解析不出数字的字段一律留空，不会填 0。
const FIELD_MAP_TEMPLATE = `{
  "items": "data.list",
  "currency": "currency",
  "price": "price",
  "price_is": "cents_per_unit",
  "kind": "mid",
  "as_of": "ts",
  "volume": "vol"
}`;

export function MarketBoard({ gameId }: { gameId: number | null }) {
  const run = useLatestAsync();

  // ── 区域 A：行情源 ──
  const [sources, setSources] = useState<MarketSource[]>([]);
  const [srcLoading, setSrcLoading] = useState(true);
  const [srcErr, setSrcErr] = useState(false);
  const [fetchingDue, setFetchingDue] = useState(false);
  const [showAdd, setShowAdd] = useState(false);
  const [delTarget, setDelTarget] = useState<MarketSource | null>(null);

  // ── 区域 B：最新行情 ──
  const [quotes, setQuotes] = useState<MarketQuote[]>([]);
  const [qLoading, setQLoading] = useState(true);
  const [qErr, setQErr] = useState(false);

  // ── 区域 C：抓取流水 ──
  const [logs, setLogs] = useState<FetchLogRow[]>([]);
  const [logLoading, setLogLoading] = useState(true);
  const [logErr, setLogErr] = useState(false);

  // ── 区域 D：行情历史（全部行情点，含被新值覆盖的旧点）──
  const [hist, setHist] = useState<MarketQuote[]>([]);
  const [histLoading, setHistLoading] = useState(true);
  const [histErr, setHistErr] = useState(false);
  const [histLimit, setHistLimit] = useState<number>(100);

  // ── 游戏列表（添加源用的下拉）──
  const [games, setGames] = useState<GameOpt[]>([]);

  const loadSources = useCallback(async () => {
    setSrcLoading(true);
    const res = await run(() => invoke<MarketSource[]>('market_list_sources'), setSources);
    if (res === 'ok') setSrcErr(false);
    else if (res === 'error') setSrcErr(true);
    if (res !== 'stale') setSrcLoading(false);
  }, [run]);

  const loadQuotes = useCallback(async () => {
    setQLoading(true);
    const res = await run(
      () => invoke<MarketQuote[]>('market_latest_quotes', { gameId }),
      setQuotes,
    );
    if (res === 'ok') setQErr(false);
    else if (res === 'error') setQErr(true);
    if (res !== 'stale') setQLoading(false);
  }, [run, gameId]);

  const loadLog = useCallback(async () => {
    setLogLoading(true);
    const res = await run(
      () => invoke<FetchLogRow[]>('market_fetch_log', { sourceId: null, limit: 50 }),
      setLogs,
    );
    if (res === 'ok') setLogErr(false);
    else if (res === 'error') setLogErr(true);
    if (res !== 'stale') setLogLoading(false);
  }, [run]);

  // 历史点：market_list_quotes 是「全部行情点」，与 market_latest_quotes 的区别在于
  // 前者不按 (game, currency, kind) 去重，用于回溯——判断现价请看「最新行情」。
  const loadHist = useCallback(async () => {
    setHistLoading(true);
    const res = await run(
      () => invoke<MarketQuote[]>('market_list_quotes', { gameId, limit: histLimit }),
      setHist,
    );
    if (res === 'ok') setHistErr(false);
    else if (res === 'error') setHistErr(true);
    if (res !== 'stale') setHistLoading(false);
  }, [run, gameId, histLimit]);

  useEffect(() => {
    loadSources();
    loadQuotes();
    loadLog();
    loadHist();
    (async () => {
      try {
        const g = await invoke<any[]>('list_games');
        setGames(g.map((x) => ({ id: x.id, code: x.code, name_cn: x.name_cn })));
      } catch {
        setGames([]);
      }
    })();
  }, [loadSources, loadQuotes, loadLog, loadHist]);

  const toggleSource = async (src: MarketSource, enabled: boolean) => {
    try {
      await invoke('market_set_source_enabled', { sourceId: src.id, enabled });
      await loadSources();
    } catch (e) {
      toast.err(String(e));
    }
  };

  const onFetchNow = async (src: MarketSource) => {
    try {
      const o: FetchOutcome = await invoke('market_fetch_now', { sourceId: src.id });
      if (o.status === 'error') toast.err(o.message || `抓取失败：${o.error ?? ''}`);
      else if (o.status === 'skipped') toast.info(o.message || '已跳过');
      else if (o.status === 'ok') toast.ok(o.message || '抓取成功');
      else toast.info(o.message || '本次无数据');
      // 抓取会产生新的行情点与新的流水，两个区域都要跟着刷新（只看 sources 会让下面两节停在旧值）。
      await Promise.all([loadSources(), loadLog(), loadHist()]);
    } catch (e) {
      toast.err(String(e));
    }
  };

  const onDelete = async () => {
    if (!delTarget) return;
    try {
      await invoke('market_delete_source', { sourceId: delTarget.id });
      toast.ok(`已删除「${delTarget.name}」及其行情点、抓取流水`);
      setDelTarget(null);
      await Promise.all([loadSources(), loadLog(), loadHist()]);
    } catch (e) {
      toast.err(String(e));
      setDelTarget(null);
    }
  };

  const onFetchDue = async () => {
    setFetchingDue(true);
    try {
      const outcomes: FetchOutcome[] = await invoke('market_fetch_due');
      const ok = outcomes.filter((o) => o.status === 'ok').length;
      const empty = outcomes.filter((o) => o.status === 'empty').length;
      const skipped = outcomes.filter((o) => o.status === 'skipped').length;
      const error = outcomes.filter((o) => o.status === 'error').length;
      const msg = `共 ${outcomes.length} 个到期源：ok ${ok} / empty ${empty} / skipped ${skipped} / error ${error}`;
      if (error > 0) {
        const fails = outcomes
          .filter((o) => o.status === 'error')
          .map((o) => {
            const name = sources.find((s) => s.id === o.source_id)?.name ?? `#${o.source_id}`;
            return `${name}：${o.error ?? o.message ?? '未知错误'}`;
          });
        toast.err(`${msg}。失败：${fails.join('；')}`);
      } else {
        toast.ok(msg);
      }
      await Promise.all([loadSources(), loadLog(), loadHist()]);
    } catch (e) {
      toast.err(String(e));
    } finally {
      setFetchingDue(false);
    }
  };

  // ── 渲染：区域 A ──
  const renderSources = () => {
    if (srcLoading) return <div className="mk-loading" role="status">加载中…</div>;
    if (srcErr)
      return (
        <div className="mk-loaderr" role="alert">
          行情源加载失败
          <Btn kind="primary" onClick={() => void loadSources()}>重试</Btn>
        </div>
      );
    if (sources.length === 0)
      return (
        <Empty
          icon="◌"
          title="还没有任何行情源"
          desc="先点「添加自定义源」登记一个第三方行情站点，或等待官方源预置。"
        />
      );
    return (
      <div className="mk-tbl-wrap">
        <table className="mk-tbl">
          <thead>
            <tr>
              <th className="mk-th">名称</th>
              <th className="mk-th">游戏</th>
              <th className="mk-th">类型</th>
              <th className="mk-th">地址</th>
              <th className="mk-th">间隔</th>
              <th className="mk-th">最近抓取</th>
              <th className="mk-th">最近状态</th>
              <th className="mk-th mk-th-act">操作</th>
            </tr>
          </thead>
          <tbody>
            {sources.map((s) => (
              <tr key={s.id}>
                <td className="mk-td">
                  <div className="mk-sname">{s.name}</div>
                  {s.note && <div className="mk-sub">{s.note}</div>}
                </td>
                <td className="mk-td">
                  <span className="mk-game">{s.game_name || s.game_code || '—'}</span>
                </td>
                <td className="mk-td">
                  {s.is_official ? (
                    <Tag color="#67E8F9">官方源</Tag>
                  ) : (
                    <Tag color="#B0BDD0">自定义源</Tag>
                  )}
                  <span className="mk-sub">{KIND_LABEL[s.kind] ?? s.kind}</span>
                </td>
                <td className="mk-td">
                  <a className="mk-url" href={s.url} onClick={(e) => e.preventDefault()} title={s.url}>
                    {s.url || '—'}
                  </a>
                </td>
                <td className="mk-td mk-num">{s.interval_min} 分</td>
                <td className="mk-td">{fmtTime(s.last_fetched_at)}</td>
                <td className="mk-td">
                  {s.last_status ? (
                    <span className={`mk-st mk-st-${s.last_status}`}>
                      {STATUS_LABEL[s.last_status] ?? s.last_status}
                    </span>
                  ) : (
                    '—'
                  )}
                  {s.last_error && <div className="mk-sub mk-err-txt">{s.last_error}</div>}
                </td>
                <td className="mk-td">
                  <div className="mk-row-acts">
                    <button
                      className={`mk-sw ${s.enabled ? 'on' : ''}`}
                      type="button"
                      onClick={() => void toggleSource(s, !s.enabled)}
                    >
                      {s.enabled ? '启用中' : '已停用'}
                    </button>
                    <Btn kind="plain" onClick={() => void onFetchNow(s)}>立即抓取</Btn>
                    <Btn kind="danger" onClick={() => setDelTarget(s)}>删除</Btn>
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  };

  // ── 渲染：区域 B ──
  const renderQuotes = () => {
    if (qLoading) return <div className="mk-loading" role="status">加载中…</div>;
    if (qErr)
      return (
        <div className="mk-loaderr" role="alert">
          最新行情加载失败
          <Btn kind="primary" onClick={() => void loadQuotes()}>重试</Btn>
        </div>
      );
    if (quotes.length === 0)
      return (
        <Empty
          icon="◌"
          title="还没有抓到任何行情"
          desc="启用并立即抓取某个行情源后，最新价格会出现在这里。"
        />
      );
    return (
      <div className="mk-tbl-wrap">
        <table className="mk-tbl">
          <thead>
            <tr>
              <th className="mk-th">游戏</th>
              <th className="mk-th">币种</th>
              <th className="mk-th">方向</th>
              <th className="mk-th">单价</th>
              <th className="mk-th">成交量</th>
              <th className="mk-th">来源</th>
              <th className="mk-th">观测时间</th>
              <th className="mk-th">置信度</th>
            </tr>
          </thead>
          <tbody>
            {quotes.map((q) => (
              <tr key={q.id}>
                <td className="mk-td">
                  <span className="mk-game">{q.game_code || '—'}</span>
                  {q.server_name && <span className="mk-sub">{q.server_name}</span>}
                </td>
                <td className="mk-td">{q.currency_code || '—'}</td>
                <td className="mk-td">{QUOTE_KIND_LABEL[q.quote_kind]}</td>
                <td className="mk-td mk-num">{fmtPrice(q)}</td>
                <td className="mk-td mk-num">{DASH(q.volume)}</td>
                <td className="mk-td">{q.source_name || '—'}</td>
                <td className="mk-td">{fmtTime(q.as_of_ms)}</td>
                <td className="mk-td">
                  {q.confidence === 'unconfirmed' ? (
                    <Tag color="#FDBA74">未核实</Tag>
                  ) : (
                    <Tag color="#B0BDD0">{q.confidence || '—'}</Tag>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  };

  // ── 渲染：区域 C ──
  const renderLog = () => {
    if (logLoading) return <div className="mk-loading" role="status">加载中…</div>;
    if (logErr)
      return (
        <div className="mk-loaderr" role="alert">
          抓取流水加载失败
          <Btn kind="primary" onClick={() => void loadLog()}>重试</Btn>
        </div>
      );
    if (logs.length === 0)
      return (
        <Empty
          icon="◌"
          title="还没有抓取流水"
          desc="抓取任意行情源后，这里会按时间倒序列出最近 50 条记录。"
        />
      );
    const nameOf = (id: number) =>
      sources.find((s) => s.id === id)?.name ?? `#${id}`;
    return (
      <div className="mk-tbl-wrap">
        <table className="mk-tbl">
          <thead>
            <tr>
              <th className="mk-th">时间</th>
              <th className="mk-th">源</th>
              <th className="mk-th">状态</th>
              <th className="mk-th">HTTP</th>
              <th className="mk-th">字节</th>
              <th className="mk-th">解析</th>
              <th className="mk-th">入库</th>
              <th className="mk-th">错误</th>
            </tr>
          </thead>
          <tbody>
            {logs.map((l) => (
              <tr key={l.id} className={l.error ? 'mk-errrow' : ''}>
                <td className="mk-td">{fmtTime(l.fetched_at)}</td>
                <td className="mk-td">{nameOf(l.source_id)}</td>
                <td className="mk-td">
                  <span className={`mk-st mk-st-${l.status}`}>
                    {STATUS_LABEL[l.status] ?? l.status}
                  </span>
                </td>
                <td className="mk-td mk-num">{DASH(l.http_status)}</td>
                <td className="mk-td mk-num">{DASH(l.bytes)}</td>
                <td className="mk-td mk-num">{DASH(l.parsed_count)}</td>
                <td className="mk-td mk-num">{DASH(l.accepted_count)}</td>
                <td className="mk-td mk-err-txt">{l.error ?? '—'}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  };

  // ── 渲染：区域 D ──
  const renderHistory = () => {
    if (histLoading) return <div className="mk-loading" role="status">加载中…</div>;
    if (histErr)
      return (
        <div className="mk-loaderr" role="alert">
          行情历史加载失败
          <Btn kind="primary" onClick={() => void loadHist()}>重试</Btn>
        </div>
      );
    if (hist.length === 0)
      return (
        <Empty
          icon="◌"
          title="还没有任何行情点"
          desc="抓取行情源后，每一次解析出的价格都会在这里留一条记录（含后来被新值覆盖的旧点）。"
        />
      );
    return (
      <div className="mk-tbl-wrap">
        <table className="mk-tbl">
          <thead>
            <tr>
              <th className="mk-th">观测时间</th>
              <th className="mk-th">游戏</th>
              <th className="mk-th">币种</th>
              <th className="mk-th">方向</th>
              <th className="mk-th">单价</th>
              <th className="mk-th">成交量</th>
              <th className="mk-th">来源</th>
              <th className="mk-th">置信度</th>
            </tr>
          </thead>
          <tbody>
            {hist.map((q) => (
              <tr key={q.id}>
                <td className="mk-td">{fmtTime(q.as_of_ms)}</td>
                <td className="mk-td">
                  <span className="mk-game">{q.game_code || '—'}</span>
                  {q.server_name && <span className="mk-sub">{q.server_name}</span>}
                </td>
                <td className="mk-td">{q.currency_code || '—'}</td>
                <td className="mk-td">{QUOTE_KIND_LABEL[q.quote_kind]}</td>
                <td className="mk-td mk-num">{fmtPrice(q)}</td>
                <td className="mk-td mk-num">{DASH(q.volume)}</td>
                <td className="mk-td">{q.source_name || '—'}</td>
                <td className="mk-td">
                  {q.confidence === 'unconfirmed' ? (
                    <Tag color="#FDBA74">未核实</Tag>
                  ) : (
                    <Tag color="#B0BDD0">{q.confidence || '—'}</Tag>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  };

  return (
    <div className="mk-board">
      <section className="mk-sec">
        <div className="mk-sec-hd">
          <div className="mk-sec-title">行情源</div>
          <div className="mk-sec-tools">
            <Btn onClick={() => void onFetchDue()} disabled={fetchingDue}>
              {fetchingDue ? '抓取中…' : '抓取全部到期源'}
            </Btn>
            <Btn kind="primary" onClick={() => setShowAdd(true)}>添加自定义源</Btn>
          </div>
        </div>
        <Note kind="info">
          抓取频率下限 30 分钟、同源两次抓取至少间隔一个 interval_min、且本工具只在用户点击时发请求，不做后台轮询。
        </Note>
        {renderSources()}
      </section>

      <section className="mk-sec">
        <div className="mk-sec-hd">
          <div className="mk-sec-title">最新行情</div>
        </div>
        <Note kind="warn">
          这些数字是平台挂牌参考价、未经核实，与实际成交价可能相差很大，请勿直接当作成交价使用。
        </Note>
        {renderQuotes()}
      </section>

      <section className="mk-sec">
        <div className="mk-sec-hd">
          <div className="mk-sec-title">抓取流水</div>
          <div className="mk-sec-tools">
            <Btn onClick={() => void loadLog()}>刷新</Btn>
          </div>
        </div>
        {renderLog()}
      </section>

      <section className="mk-sec">
        <div className="mk-sec-hd">
          <div className="mk-sec-title">行情历史</div>
          <div className="mk-sec-tools">
            <Btn onClick={() => setHistLimit(50)} disabled={histLimit === 50}>最近 50</Btn>
            <Btn onClick={() => setHistLimit(100)} disabled={histLimit === 100}>最近 100</Btn>
            <Btn onClick={() => setHistLimit(500)} disabled={histLimit === 500}>最近 500</Btn>
            <Btn onClick={() => void loadHist()}>刷新</Btn>
          </div>
        </div>
        <Note kind="info">
          这里是<b>全部行情点</b>：同一币种被新价格覆盖后，旧点仍保留，用于回溯价格变化；
          要看当前价请用上一节的「最新行情」（它按 币种 + 方向 只取最新一条）。
        </Note>
        {renderHistory()}
      </section>

      {showAdd && (
        <AddSourceModal
          games={games}
          defaultGameId={gameId}
          onClose={() => setShowAdd(false)}
          onDone={async () => {
            setShowAdd(false);
            await Promise.all([loadSources(), loadLog(), loadHist()]);
          }}
        />
      )}

      {delTarget && (
        <Modal
          title="删除行情源"
          onClose={() => setDelTarget(null)}
          footer={
            <>
              <Btn onClick={() => setDelTarget(null)}>取消</Btn>
              <Btn kind="danger" onClick={() => void onDelete()}>确认删除</Btn>
            </>
          }
        >
          <div className="mk-del-body">
            确认删除行情源「<b>{delTarget.name}</b>」？
            <br />
            删除后，该源抓到的所有行情点与抓取流水会被<b>一并清除（外键级联）</b>，此操作不可恢复。
          </div>
        </Modal>
      )}
    </div>
  );
}

function AddSourceModal({
  games,
  defaultGameId,
  onClose,
  onDone,
}: {
  games: GameOpt[];
  defaultGameId: number | null;
  onClose: () => void;
  onDone: () => void | Promise<void>;
}) {
  const [gameId, setGameId] = useState<number>(
    defaultGameId ?? games[0]?.id ?? 0,
  );
  const [name, setName] = useState('');
  const [url, setUrl] = useState('');
  const [fetchMode, setFetchMode] = useState<MarketSource['fetch_mode']>('json_api');
  // ★ 这三种抓取方式的解析配置**必须能填**，否则用户加出来的源永远解析不出数据：
  //   json_api 需要 field_map_json，html_list 需要 item/title/value 正则，rss 不需要。
  //   上一版表单没采集这几项 → 加完的源每次抓取都返回 empty，看起来像"站点没数据"。
  const [fieldMap, setFieldMap] = useState(FIELD_MAP_TEMPLATE);
  const [itemSel, setItemSel] = useState('');
  const [titleSel, setTitleSel] = useState('');
  const [valSel, setValSel] = useState('');
  const [intervalMin, setIntervalMin] = useState(120);
  const [note, setNote] = useState('');
  const [consent, setConsent] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const submit = async () => {
    setErr(null);
    if (!gameId) {
      setErr('请先选择游戏');
      return;
    }
    if (!name.trim()) {
      setErr('请填写名称');
      return;
    }
    if (!url.trim()) {
      setErr('请填写 URL');
      return;
    }
    if (!Number.isFinite(intervalMin) || intervalMin < 30) {
      setErr('间隔不得低于 30 分钟');
      return;
    }
    // ★ 解析配置必须齐：缺了它源能加上、也能抓，但永远解析不出数据（只返回 empty），
    //   用户会误以为"站点没行情"。宁可现在拦住，也不要让他事后对着空表格猜。
    if (fetchMode === 'json_api') {
      if (!fieldMap.trim()) {
        setErr('JSON 接口必须填「字段映射」：它负责把返回内容映射成币种与价格');
        return;
      }
      try {
        JSON.parse(fieldMap);
      } catch {
        setErr('字段映射不是合法 JSON，请检查大括号、引号与逗号');
        return;
      }
    }
    if (fetchMode === 'html_list' && (!itemSel.trim() || !valSel.trim())) {
      setErr('网页列表抓取需要同时填「条目正则」与「数值正则」，否则解析不出任何数据');
      return;
    }
    if (!consent) {
      setErr('请先勾选知情同意后再提交');
      return;
    }
    setBusy(true);
    try {
      // ★ 嵌套结构体的字段必须写 snake_case。
      //   Tauri 只把**顶层命令参数名**做 camelCase→snake_case（sourceId→source_id），
      //   `req` 里的字段是 serde 直接反序列化的，不认 camelCase。
      //   项目既有写法见 features/task/CompletionDialog.tsx:128（req 内用的是 template_id）。
      //   写成 gameId 会直接报 "missing field `game_id`"，而 tsc 查不出来（invoke 是无类型的）。
      await invoke('market_add_source', {
        req: {
          game_id: gameId,
          name: name.trim(),
          url: url.trim(),
          kind: 'user_defined',
          fetch_mode: fetchMode,
          interval_min: intervalMin,
          note: note.trim() || null,
          consent_ack: consent,
          item_selector: itemSel.trim() || null,
          title_selector: titleSel.trim() || null,
          value_selector: valSel.trim() || null,
          field_map_json: fieldMap.trim() || null,
        },
      });
      toast.ok(`已添加行情源「${name.trim()}」`);
      await onDone();
    } catch (e: any) {
      setErr(typeof e === 'string' ? e : String(e));
      setBusy(false);
    }
  };

  return (
    <Modal
      title="添加自定义行情源"
      onClose={onClose}
      footer={
        <>
          <Btn onClick={onClose}>取消</Btn>
          <Btn kind="primary" onClick={() => void submit()} disabled={busy || !consent}>
            {busy ? '提交中…' : '添加'}
          </Btn>
        </>
      }
    >
      <div className="mk-form">
        <div className="mk-form-row">
          <label className="mk-field">
            <span className="mk-label">游戏</span>
            <select
              className="mk-select"
              value={gameId}
              onChange={(e) => setGameId(Number(e.target.value))}
            >
              {games.length === 0 && <option value={0}>（无可用游戏）</option>}
              {games.map((g) => (
                <option key={g.id} value={g.id}>{g.name_cn}</option>
              ))}
            </select>
          </label>
          <label className="mk-field">
            <span className="mk-label">名称</span>
            <input
              className="mk-input"
              value={name}
              placeholder="如 某平台-DNF-金币"
              onChange={(e) => setName(e.target.value)}
            />
          </label>
        </div>

        <label className="mk-field">
          <span className="mk-label">URL（行情站点地址）</span>
          <input
            className="mk-input"
            value={url}
            placeholder="https://..."
            onChange={(e) => setUrl(e.target.value)}
          />
        </label>

        <div className="mk-form-row">
          <label className="mk-field">
            <span className="mk-label">抓取方式</span>
            <select
              className="mk-select"
              value={fetchMode}
              onChange={(e) => setFetchMode(e.target.value as MarketSource['fetch_mode'])}
            >
              <option value="json_api">{FETCH_MODE_LABEL.json_api}</option>
              <option value="html_list">{FETCH_MODE_LABEL.html_list}</option>
              <option value="rss">{FETCH_MODE_LABEL.rss}</option>
            </select>
          </label>
          <label className="mk-field">
            <span className="mk-label">抓取间隔（分钟，下限 30）</span>
            <input
              className="mk-input"
              type="number"
              min={30}
              value={intervalMin}
              onChange={(e) => setIntervalMin(Number(e.target.value))}
            />
          </label>
        </div>

        {fetchMode === 'json_api' && (
          <label className="mk-field">
            <span className="mk-label">字段映射（JSON，必填）</span>
            <textarea
              className="mk-textarea mk-mono"
              value={fieldMap}
              spellCheck={false}
              onChange={(e) => setFieldMap(e.target.value)}
            />
            <span className="mk-hint">
              items = 记录集合路径，填 "*" 时按根的形状自判（根是对象则整条算一条记录）。
              price_is 可选 cents_per_unit（1 单位多少分）或 units_per_yuan（1 元买多少单位）。
              解析不出数字的字段一律留空，不会填 0。
            </span>
          </label>
        )}

        {fetchMode === 'html_list' && (
          <>
            <label className="mk-field">
              <span className="mk-label">条目正则（必填）</span>
              <input
                className="mk-input mk-mono"
                value={itemSel}
                spellCheck={false}
                placeholder={'如 (?s)<div class="item">(.*?)</div>'}
                onChange={(e) => setItemSel(e.target.value)}
              />
            </label>
            <div className="mk-form-row">
              <label className="mk-field">
                <span className="mk-label">标题 / 币种正则</span>
                <input
                  className="mk-input mk-mono"
                  value={titleSel}
                  spellCheck={false}
                  placeholder="如 ([^ ]+) "
                  onChange={(e) => setTitleSel(e.target.value)}
                />
              </label>
              <label className="mk-field">
                <span className="mk-label">数值正则（必填）</span>
                <input
                  className="mk-input mk-mono"
                  value={valSel}
                  spellCheck={false}
                  placeholder="如 价格：([\d,]+)"
                  onChange={(e) => setValSel(e.target.value)}
                />
              </label>
            </div>
            <div className="mk-hint">
              这三项填的是正则表达式（不是 CSS 选择器）。只支持「每条记录一个块、块内有可识别前后标记」的页面；
              解析不出会记 empty，不会硬猜。
            </div>
          </>
        )}

        <label className="mk-field">
          <span className="mk-label">备注（选填）</span>
          <textarea
            className="mk-textarea"
            value={note}
            placeholder="补充说明，例如该站点的币种含义"
            onChange={(e) => setNote(e.target.value)}
          />
        </label>

        <label className="mk-check">
          <input
            type="checkbox"
            checked={consent}
            onChange={(e) => setConsent(e.target.checked)}
          />
          <span className="mk-check-txt">{CONSENT_TEXT}</span>
        </label>

        {err && <div className="mk-err">{err}</div>}
      </div>
    </Modal>
  );
}
