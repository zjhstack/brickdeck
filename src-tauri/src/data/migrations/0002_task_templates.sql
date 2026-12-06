-- T-TASK-01 任务模板数据库与数据溯源机制
-- 设计依据：docs/11_任务模板数据库与数据溯源机制.md
-- 核心：双轨数据模型 —— task_templates 存官方规则，player_observations 存玩家实测样本
-- 自动填入四级取值：用户滚动均值 → 用户自定义 → 模板估算（带过期角标）→ 留空绝不编造

-- ============ 任务模板（官方规则域）============
CREATE TABLE IF NOT EXISTS task_templates (
  id                  INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid                TEXT UNIQUE NOT NULL,
  game_id             INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  task_code           TEXT NOT NULL,
  name                TEXT NOT NULL,
  cycle               TEXT NOT NULL,          -- daily|weekly|monthly|seasonal|once|unlimited
  reset_at            TEXT,                   -- '06:00'；NULL 表示官方未确认，禁止硬编码
  reset_confidence    TEXT NOT NULL DEFAULT 'unconfirmed',  -- confirmed|estimate|unconfirmed
  prerequisites_json  TEXT,                   -- [{"type":"level","value":115,"confidence":"confirmed"}]
  limits_json         TEXT,                   -- [{"scope":"character","period":"weekly","max":7}]
  costs_json          TEXT,                   -- [{"item":"疲劳","unit":"点","per_room":1}]
  rewards_json        TEXT,                   -- ★每项必须含 confidence/as_of/source_type/sample_size
  duration_estimate_min INTEGER,
  confidence          TEXT NOT NULL DEFAULT 'unconfirmed',  -- confirmed|estimate|unconfirmed
  is_official_task    INTEGER NOT NULL DEFAULT 0,           -- 官方任务=1；社区推荐循环=0
  version_locked      INTEGER NOT NULL DEFAULT 1,           -- 版本更新后需重新验证
  applicable_version  TEXT,
  sources_json        TEXT,
  last_verified_at    INTEGER,
  expires_at          INTEGER,                -- 估算值过期时间（默认 as_of + 7 天）
  archived_at         INTEGER,
  created_at          INTEGER NOT NULL,
  updated_at          INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tpl_game_cycle ON task_templates(game_id, cycle);
CREATE INDEX IF NOT EXISTS idx_tpl_code ON task_templates(game_id, task_code);

-- ============ 任务完成记录（自动填入落点）============
CREATE TABLE IF NOT EXISTS task_completions (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid           TEXT UNIQUE NOT NULL,
  template_id    INTEGER REFERENCES task_templates(id) ON DELETE SET NULL,
  account_id     INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  character_id   INTEGER REFERENCES characters(id) ON DELETE SET NULL,
  cycle_key      TEXT NOT NULL,               -- 日=YYYY-MM-DD / 周=YYYY-Www / 月=YYYY-MM
  completed_at   INTEGER NOT NULL,
  duration_ms    INTEGER,
  -- ★ 自动填入来源追踪
  fill_source    TEXT NOT NULL,               -- user_rolling_avg|user_custom|template_estimate|manual
  fill_confidence TEXT NOT NULL,              -- observed|custom|estimate|stale|unknown
  is_draft       INTEGER NOT NULL DEFAULT 1,  -- 草稿未确认
  confirmed_at   INTEGER,                     -- 用户确认/修正后写入
  outputs_json   TEXT NOT NULL,               -- [{"item_code":"gold","qty":430000,"source":"..."}]
  note           TEXT,
  created_at     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_completion_lookup ON task_completions(template_id, account_id, cycle_key);
CREATE INDEX IF NOT EXISTS idx_completion_time ON task_completions(completed_at DESC);
-- ★ 同一账号同一周期同一任务只能完成一次
CREATE UNIQUE INDEX IF NOT EXISTS idx_completion_unique ON task_completions(template_id, account_id, character_id, cycle_key)
  WHERE character_id IS NOT NULL;

-- ============ 玩家观测样本（自校准数据源）============
CREATE TABLE IF NOT EXISTS player_observations (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  game_id      INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  template_id  INTEGER REFERENCES task_templates(id) ON DELETE SET NULL,
  item_code    TEXT NOT NULL,
  qty          INTEGER NOT NULL,              -- 实际观测到的真实数量
  observed_at  INTEGER NOT NULL,
  server_id    INTEGER REFERENCES servers(id) ON DELETE SET NULL,
  character_id INTEGER REFERENCES characters(id) ON DELETE SET NULL,
  context_json TEXT,                          -- {"level":115,"fame":34000,"version":"千海天"}
  source_type  TEXT NOT NULL DEFAULT 'runtime_sample',
  is_outlier   INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_obs_rollup ON player_observations(template_id, item_code, observed_at DESC);

-- ============ 用户自定义校准值（第 2 级取值）============
CREATE TABLE IF NOT EXISTS user_calibrations (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  template_id INTEGER NOT NULL REFERENCES task_templates(id) ON DELETE CASCADE,
  item_code   TEXT NOT NULL,
  custom_min  INTEGER,
  custom_max  INTEGER,
  default_qty INTEGER,
  scope       TEXT NOT NULL DEFAULT 'global',  -- global|game|account|character
  scope_ref   INTEGER,
  updated_at  INTEGER NOT NULL,
  UNIQUE(template_id, item_code, scope, scope_ref)
);

-- ============ 游戏事件与倒计时（公告驱动，禁止周期假设）============
CREATE TABLE IF NOT EXISTS game_events (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  event_type    TEXT NOT NULL,   -- maintenance|season_start|season_end|activity|milestone|launch|announcement
  name          TEXT NOT NULL,
  start_at      INTEGER,
  end_at        INTEGER,
  claim_end_at  INTEGER,         -- ★奖励领取截止，与活动结束不同，不可混为一个字段
  client_version TEXT,
  confidence    TEXT NOT NULL DEFAULT 'unconfirmed',
  source_url    TEXT,
  remind_json   TEXT,            -- [{"offset_min":30},{"offset_min":10}]
  created_at    INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_events_game_time ON game_events(game_id, start_at);
