-- T-TASK-08 数据过期扫描与版本绑定检查
--
-- 核心问题：游戏一更新，之前填的产出值可能全变了。
-- 解决：把每条数据绑定到【客户端版本】+【核实时间】，版本变化时自动标记待复核。

-- ═══════════ 游戏版本记录 ═══════════
-- 每次客户端版本变化记一条，用于判定「数据是否跨版本失效」
CREATE TABLE IF NOT EXISTS game_versions (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid           TEXT UNIQUE NOT NULL,
  game_id        INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  version        TEXT NOT NULL,           -- 如 "1.0.3.15"
  released_at    INTEGER,                 -- 官方公布上线时间（毫秒），未公布为 NULL
  detected_at    INTEGER NOT NULL,        -- 用户录入/检测到该版本的时间
  is_current     INTEGER NOT NULL DEFAULT 1,
  -- 是否重大改版（赛季更新/资料片），重大改版会让更多数据失效
  is_major       INTEGER NOT NULL DEFAULT 0,
  note           TEXT,
  source_url     TEXT,
  confidence     TEXT NOT NULL DEFAULT 'unconfirmed',
  created_at     INTEGER NOT NULL,
  UNIQUE(game_id, version)
);
CREATE INDEX IF NOT EXISTS idx_ver_game ON game_versions(game_id, detected_at DESC);

-- ═══════════ 数据核实记录 ═══════════
-- 用户对某条数据做「我核对过了」的确认，重置过期计时
CREATE TABLE IF NOT EXISTS data_verifications (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid         TEXT UNIQUE NOT NULL,
  -- 目标：task_templates.id 或 game_events.id
  target_type  TEXT NOT NULL,   -- task_template|game_event|reward_item
  target_id    INTEGER NOT NULL,
  -- 核实内容（reward_item 时指定哪一项）
  item_key     TEXT,
  verified_at  INTEGER NOT NULL,
  -- 核实结果
  result       TEXT NOT NULL,   -- confirmed|corrected|invalid
  -- 若是修正，记下真实值
  actual_value INTEGER,
  note         TEXT,
  -- 核实当时的客户端版本
  game_version TEXT,
  created_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_verify_target ON data_verifications(target_type, target_id, verified_at DESC);

-- ═══════════ 过期扫描快照 ═══════════
-- 每次扫描的结果存档，用于观察趋势（数据是否在持续变陈旧）
CREATE TABLE IF NOT EXISTS staleness_scans (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  scanned_at   INTEGER NOT NULL,
  total_items  INTEGER NOT NULL,
  stale_count  INTEGER NOT NULL,
  expired_count INTEGER NOT NULL,
  review_count INTEGER NOT NULL,   -- 因版本变化需复核
  unknown_count INTEGER NOT NULL,  -- 无 as_of 的来源不明项
  detail_json  TEXT
);
CREATE INDEX IF NOT EXISTS idx_scan_time ON staleness_scans(scanned_at DESC);

-- 默认过期策略（可在设置中调整，单位天）
INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES
 ('stale_days_confirmed', '90',  strftime('%s','now')*1000),
 ('stale_days_estimate',  '7',   strftime('%s','now')*1000),
 ('stale_days_unconfirmed', '3', strftime('%s','now')*1000),
 ('version_review_enabled', '1', strftime('%s','now')*1000);
