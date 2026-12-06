-- T-MARKET-20 行情采集引擎
--
-- 目的：把「通用行情源抓取」真正做出来——之前 announcement_sources 设计了全套抓取字段，
--       但全仓从未实现任何真实 HTTP 抓取，且前端 fetch 被 CSP 拦死，那条路径永远不工作。
--       这里新开一套【行情源】配置与抓取落库表，做成只读、可溯源、默认关闭的通用抓取器。
--
-- ⚠️ 三条硬约束（违反即废）：
--   1. 本模块只发 GET 请求，绝不产生游戏输入、绝不读游戏内存/进程（红线 R1/R2）。
--   2. 无数据必须留空（NULL），绝不填 0；解析不到的值写 None，不伪装成空成功。
--   3. 所有源默认 enabled=0（默认关闭），不做后台自动轮询；只有用户显式开启 + 点「立即抓取」才发请求。
--
-- ★ 只预置官方源（kind=official_*）；第三方交易平台域名（dd373/7881/5173/taobao 等 RMT 站）
--   一律不预置——预置等于产品背书。第三方源由用户自己在界面添加（kind='user_defined'）并勾选知情同意。

-- ═══════════ 行情源配置 ═══════════
CREATE TABLE IF NOT EXISTS market_sources (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  name          TEXT NOT NULL,
  url           TEXT NOT NULL,
  -- 源类型：official_web|official_api|official_rss|user_defined
  kind          TEXT NOT NULL DEFAULT 'official_web',
  -- 抓取方式：json_api|html_list|rss
  fetch_mode    TEXT NOT NULL DEFAULT 'json_api',
  -- 选择器（按 fetch_mode 解释；本项目不引 HTML 解析器，html_list 用保守 regex 提取）
  list_selector TEXT,
  item_selector TEXT,
  title_selector TEXT,
  value_selector TEXT,
  -- 字段映射（JSON）：把解析出的字段映射到标准字段，供 json_api 使用
  field_map_json TEXT,
  -- 是否启用（默认关闭，绝不自动轮询）
  enabled       INTEGER NOT NULL DEFAULT 0,
  -- 是否需要用户知情同意（第三方源为 1）
  requires_consent INTEGER NOT NULL DEFAULT 0,
  -- 用户是否已勾选知情同意
  consent_ack   INTEGER NOT NULL DEFAULT 0,
  -- 抓取间隔（分钟）
  interval_min  INTEGER NOT NULL DEFAULT 120,
  last_fetched_at INTEGER,
  last_status   TEXT,            -- ok|empty|skipped|error
  last_error    TEXT,
  note          TEXT,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_market_source_game ON market_sources(game_id, enabled);

-- ═══════════ 抓到的行情点 ═══════════
CREATE TABLE IF NOT EXISTS market_quotes (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  source_id     INTEGER NOT NULL REFERENCES market_sources(id) ON DELETE CASCADE,
  game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  -- 区服（可为空；NULL 不放入唯一键，本项目已知「NULL 唯一键失效」坑 BUG-31）
  server_id     INTEGER REFERENCES servers(id) ON DELETE SET NULL,
  currency_code TEXT NOT NULL,
  -- 报价方向：buy|sell|mid|unknown
  quote_kind    TEXT NOT NULL DEFAULT 'unknown',
  -- 价值二选一：1 元能买多少单位 / 1 单位值多少分；另一个一律 NULL，绝不写 0
  units_per_yuan REAL,
  cents_per_unit REAL,
  volume        INTEGER,
  raw_text      TEXT,
  -- 来源类型：official|user_defined
  source_type   TEXT NOT NULL DEFAULT 'official',
  -- 抓取来的数据一律 unconfirmed（抓取 ≠ 已核实）
  confidence    TEXT NOT NULL DEFAULT 'unconfirmed',
  -- 时间戳两个都要写
  as_of         INTEGER NOT NULL,
  as_of_ms      INTEGER NOT NULL,
  created_at    INTEGER NOT NULL
);
-- ★ server_id 可能是 NULL，别放进唯一键（BUG-31）
CREATE UNIQUE INDEX IF NOT EXISTS idx_market_quote_unique ON market_quotes(source_id, currency_code, quote_kind, as_of_ms);
CREATE INDEX IF NOT EXISTS idx_market_quote_game ON market_quotes(game_id, currency_code, as_of_ms DESC);

-- ═══════════ 抓取流水（排障 + 限频取证）═══════════
CREATE TABLE IF NOT EXISTS market_fetch_log (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  source_id     INTEGER NOT NULL REFERENCES market_sources(id) ON DELETE CASCADE,
  fetched_at    INTEGER NOT NULL,
  -- 状态：ok|empty|skipped|error（skipped=未到间隔不打网络；error=失败不伪装成功）
  status        TEXT NOT NULL,
  http_status   INTEGER,
  bytes         INTEGER,
  parsed_count  INTEGER NOT NULL DEFAULT 0,
  accepted_count INTEGER NOT NULL DEFAULT 0,
  error         TEXT,
  created_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_market_log_source ON market_fetch_log(source_id, fetched_at DESC);
