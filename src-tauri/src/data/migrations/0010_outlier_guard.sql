-- T-DATA-11 异常值二次确认
--
-- 目的：防止一次手误污染长期均值。
--   你手滑多打一个 0，滚动均值就被拉歪，之后所有自动填入都是错的。
--
-- ⚠️ 设计原则：只【标记】不【丢弃】。
--    异常值仍会入库，但打上 pending 标记；用户确认后才参与均值计算。
--    绝不静默删数据——那会让你不知道自己错过什么。

-- ═══════════ 异常检测规则 ═══════════
CREATE TABLE IF NOT EXISTS outlier_rules (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  -- 适用道具（NULL = 该游戏全部道具）
  item_key      TEXT,
  -- 检测方式：mad|ratio|absolute
  method        TEXT NOT NULL DEFAULT 'mad',
  -- mad：偏离中位数超过 N 个 MAD
  mad_threshold REAL NOT NULL DEFAULT 6.0,
  -- ratio：与历史均值的倍数上限（如 10 倍）
  ratio_max     REAL NOT NULL DEFAULT 10.0,
  ratio_min     REAL NOT NULL DEFAULT 0.1,
  -- absolute：绝对上下限（该游戏的币值量级）
  abs_max       INTEGER,
  abs_min       INTEGER,
  -- 最少样本数：样本不足时不做检测（否则第一条数据就会被判异常）
  min_samples   INTEGER NOT NULL DEFAULT 3,
  enabled       INTEGER NOT NULL DEFAULT 1,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
);

-- ═══════════ 异常记录（待确认）════════════
CREATE TABLE IF NOT EXISTS outliers (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid         TEXT UNIQUE NOT NULL,
  -- 来源样本 id
  observation_id INTEGER REFERENCES player_observations(id) ON DELETE SET NULL,
  game_id      INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  item_key     TEXT NOT NULL,
  -- 录入的值
  value        INTEGER NOT NULL,
  -- 历史参照
  hist_median  INTEGER,
  hist_mad     REAL,
  hist_mean    REAL,
  hist_count   INTEGER,
  -- 判定
  method       TEXT NOT NULL,
  -- 偏离程度（便于排序展示）
  deviation    REAL,
  reason       TEXT NOT NULL,
  -- 用户处理：pending|confirmed|rejected
  status       TEXT NOT NULL DEFAULT 'pending',
  -- 用户确认时改成的正确值（若是手误）
  corrected_value INTEGER,
  user_note    TEXT,
  created_at   INTEGER NOT NULL,
  resolved_at  INTEGER
);
CREATE INDEX IF NOT EXISTS idx_outlier_status ON outliers(status, created_at DESC);

-- 默认规则：七款游戏都开 MAD 检测
INSERT OR IGNORE INTO outlier_rules (game_id, item_key, method, mad_threshold, ratio_max, ratio_min, min_samples, enabled, created_at, updated_at)
SELECT id, NULL, 'mad', 6.0, 10.0, 0.1, 3, 1, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games;
