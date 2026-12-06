-- T-MAINT-11 公告流抓取
--
-- 目的：官方公告（维护/赛季/活动）自动入库，省掉手填。
--
-- ⚠️ 三条硬约束：
--   1. 只抓【官方】公告源。禁止抓取第三方交易平台行情（合规风险 + 数据不可靠）。
--   2. 解析结果一律进 announcement_candidates【待确认】，绝不直接写 game_events。
--      自动解析必然有误，未经人眼确认的时间不许进倒计时。
--   3. 不覆盖用户已确认的数据：user_confirmed=1 的事件不会被自动更新。

-- ═══════════ 公告源 ═══════════
CREATE TABLE IF NOT EXISTS announcement_sources (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid         TEXT UNIQUE NOT NULL,
  game_id      INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  name         TEXT NOT NULL,
  url          TEXT NOT NULL,
  -- 源类型：official_web|official_rss|official_api
  kind         TEXT NOT NULL DEFAULT 'official_web',
  -- 抓取方式：rss|html_list|json_api
  fetch_mode   TEXT NOT NULL DEFAULT 'html_list',
  -- 列表选择器（CSS selector 或 JSON path，按 fetch_mode 解释）
  list_selector TEXT,
  title_selector TEXT,
  link_selector  TEXT,
  date_selector  TEXT,
  enabled      INTEGER NOT NULL DEFAULT 1,
  -- 抓取间隔（分钟）
  interval_min INTEGER NOT NULL DEFAULT 120,
  last_fetched_at INTEGER,
  last_status  TEXT,           -- ok|error|empty
  last_error   TEXT,
  note         TEXT,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ann_src ON announcement_sources(game_id, enabled);

-- ═══════════ 抓取到的原始公告 ═══════════
CREATE TABLE IF NOT EXISTS announcement_raw (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid         TEXT UNIQUE NOT NULL,
  source_id    INTEGER NOT NULL REFERENCES announcement_sources(id) ON DELETE CASCADE,
  game_id      INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  title        TEXT NOT NULL,
  url          TEXT,
  -- 正文（用于时间解析）
  content      TEXT,
  published_at INTEGER,
  -- 来源侧的唯一标识，用于去重
  external_id  TEXT,
  fetched_at   INTEGER NOT NULL,
  -- 是否已解析出候选
  parsed       INTEGER NOT NULL DEFAULT 0,
  UNIQUE(source_id, external_id)
);
CREATE INDEX IF NOT EXISTS idx_ann_raw ON announcement_raw(game_id, fetched_at DESC);

-- ═══════════ 解析出的候选事件（★ 待用户确认）═══════════
CREATE TABLE IF NOT EXISTS announcement_candidates (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  raw_id        INTEGER NOT NULL REFERENCES announcement_raw(id) ON DELETE CASCADE,
  game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  -- 解析结果
  event_type    TEXT NOT NULL,      -- maintenance|season_start|activity|milestone|launch
  name          TEXT NOT NULL,
  start_at      INTEGER,
  end_at        INTEGER,
  claim_end_at  INTEGER,            -- ★奖励领取截止，与活动结束分开
  client_version TEXT,
  -- 解析置信度
  confidence    TEXT NOT NULL DEFAULT 'unconfirmed',
  -- 解析出的原文片段，供用户核对
  matched_text  TEXT,
  -- 时间解析方式：explicit_range|single_time|date_only|inferred
  parse_method  TEXT,
  -- 用户处理状态
  status        TEXT NOT NULL DEFAULT 'pending',  -- pending|accepted|rejected|edited
  accepted_event_id INTEGER REFERENCES game_events(id) ON DELETE SET NULL,
  user_note     TEXT,
  created_at    INTEGER NOT NULL,
  resolved_at   INTEGER
);
CREATE INDEX IF NOT EXISTS idx_cand_status ON announcement_candidates(game_id, status, created_at DESC);

-- 默认设置
INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES
 ('announce_auto_accept', '0', strftime('%s','now')*1000),  -- ★ 默认绝不自动入库
 ('announce_fetch_enabled', '0', strftime('%s','now')*1000);
