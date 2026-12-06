-- BrickDeck 核心表（账号 / 角色 / 区服 / 物品 / 设置）
-- ⚠️ 不含任何账号密码、token、cookie。角色名称由用户自行录入。

CREATE TABLE IF NOT EXISTS games (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  code          TEXT UNIQUE NOT NULL,
  name_cn       TEXT NOT NULL,
  vendor        TEXT,
  risk_level    TEXT NOT NULL DEFAULT 'medium',  -- low|medium|high|critical
  base_currency TEXT,
  policy_note   TEXT,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS servers (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid        TEXT UNIQUE NOT NULL,
  game_id     INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  region      TEXT,
  is_official INTEGER NOT NULL DEFAULT 1,
  created_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS accounts (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid       TEXT UNIQUE NOT NULL,
  game_id    INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  server_id  INTEGER REFERENCES servers(id) ON DELETE SET NULL,
  label      TEXT NOT NULL,
  status     TEXT NOT NULL DEFAULT 'active',   -- active|idle|warn|banned
  note       TEXT,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_accounts_game ON accounts(game_id);

CREATE TABLE IF NOT EXISTS characters (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid        TEXT UNIQUE NOT NULL,
  account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  level       INTEGER,
  power       INTEGER,        -- 名望 / 战力 / 评分
  profession  TEXT,
  is_main     INTEGER NOT NULL DEFAULT 0,
  status      TEXT NOT NULL DEFAULT 'active',
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_characters_account ON characters(account_id);

CREATE TABLE IF NOT EXISTS items (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid        TEXT UNIQUE NOT NULL,
  game_id     INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  code        TEXT NOT NULL,
  name_cn     TEXT NOT NULL,
  category    TEXT,
  is_currency INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL,
  UNIQUE(game_id, code)
);

CREATE TABLE IF NOT EXISTS settings (
  key        TEXT PRIMARY KEY,
  value      TEXT,
  updated_at INTEGER NOT NULL
);
