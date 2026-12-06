-- T-COST-01 成本反摊与真实时薪
-- T-RATE-01 藏宝阁/交易行汇率台账
-- T-HEALTH-01 账号健康度看板

-- ══════════════ 成本项 ══════════════
-- 点卡/月卡/电费/硬件折旧统一登记，按角色按小时反摊
CREATE TABLE IF NOT EXISTS cost_items (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  name          TEXT NOT NULL,
  -- 成本类型
  kind          TEXT NOT NULL,  -- time_card|subscription|electricity|hardware|software|other
  -- 金额（分，避免浮点误差）
  amount_cents  INTEGER NOT NULL,
  -- 计费周期
  period        TEXT NOT NULL,  -- one_time|daily|weekly|monthly|yearly
  -- 分摊范围
  scope         TEXT NOT NULL DEFAULT 'global',  -- global|game|account|character
  scope_ref     INTEGER,
  -- 关联游戏（scope=game 时）
  game_id       INTEGER REFERENCES games(id) ON DELETE CASCADE,
  -- 生效区间
  start_at      INTEGER,
  end_at        INTEGER,
  -- 硬件折旧专用
  useful_life_months INTEGER,
  note          TEXT,
  enabled       INTEGER NOT NULL DEFAULT 1,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_cost_scope ON cost_items(scope, scope_ref);

-- ══════════════ 游戏时长记录 ══════════════
-- 用于把成本按实际游戏时长反摊（不做自动探测，由用户或只读感知记录）
CREATE TABLE IF NOT EXISTS play_sessions (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid         TEXT UNIQUE NOT NULL,
  account_id   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  character_id INTEGER REFERENCES characters(id) ON DELETE SET NULL,
  started_at   INTEGER NOT NULL,
  ended_at     INTEGER,
  duration_min INTEGER,
  -- 记录方式：manual|focus_watch（只读窗口焦点，不操作游戏）
  source       TEXT NOT NULL DEFAULT 'manual',
  revenue_cents INTEGER,      -- 本时段内入账的收益（分）
  note         TEXT,
  created_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_session_time ON play_sessions(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_session_account ON play_sessions(account_id);

-- ══════════════ 汇率台账 ══════════════
-- 藏宝阁/交易行成交价，算真实到手（扣手续费）
CREATE TABLE IF NOT EXISTS exchange_rates (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  server_id     INTEGER REFERENCES servers(id) ON DELETE SET NULL,
  -- 币种：如 dnf 的 gold / mhxy 的 mhbar
  currency_code TEXT NOT NULL,
  -- 单位：1 单位 = 多少人民币（分）
  -- 例：100万金币 = 30元 → 1金币 = 0.00003元 = 0.003分
  cents_per_unit REAL NOT NULL,
  -- 报价形式（便于展示）
  units_per_yuan REAL,        -- 1 元能买多少单位
  -- 手续费（千分比）
  fee_permille  INTEGER NOT NULL DEFAULT 0,
  -- 数据来源
  source        TEXT NOT NULL DEFAULT 'user_input',  -- user_input|platform|currency_trade
  source_note   TEXT,
  platform      TEXT,          -- 藏宝阁|交易行|金币寄售|第三方
  observed_at   INTEGER NOT NULL,
  confidence    TEXT NOT NULL DEFAULT 'unconfirmed',
  created_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_rate_lookup ON exchange_rates(game_id, currency_code, observed_at DESC);

-- 平台手续费规则（不同平台/不同报价偏离度费率不同）
CREATE TABLE IF NOT EXISTS fee_rules (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid         TEXT UNIQUE NOT NULL,
  game_id      INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  platform     TEXT NOT NULL,
  -- 报价偏离均价的比例区间
  ratio_min    REAL NOT NULL,
  ratio_max    REAL NOT NULL,
  fee_permille INTEGER NOT NULL,
  -- -1 表示无法上架
  is_rejected  INTEGER NOT NULL DEFAULT 0,
  note         TEXT,
  confidence   TEXT NOT NULL DEFAULT 'unconfirmed',
  created_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_fee_rule ON fee_rules(game_id, platform);

-- ══════════════ 账号健康度 ══════════════
-- 每日体检快照，用于趋势与异常告警
CREATE TABLE IF NOT EXISTS account_health_daily (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  date           TEXT NOT NULL,          -- YYYY-MM-DD
  -- 活跃度
  active_minutes INTEGER NOT NULL DEFAULT 0,
  tasks_done     INTEGER NOT NULL DEFAULT 0,
  tasks_total    INTEGER NOT NULL DEFAULT 0,
  -- 收益（分）
  revenue_cents  INTEGER NOT NULL DEFAULT 0,
  -- 风险指标
  quota_used     INTEGER,                -- DNF 额度已用（金币）
  quota_limit    INTEGER,                -- DNF 额度上限（金币）
  -- 告警（JSON 数组）
  alerts_json    TEXT,
  created_at     INTEGER NOT NULL,
  UNIQUE(account_id, date)
);
CREATE INDEX IF NOT EXISTS idx_health_date ON account_health_daily(date DESC);
CREATE INDEX IF NOT EXISTS idx_health_account ON account_health_daily(account_id, date DESC);
