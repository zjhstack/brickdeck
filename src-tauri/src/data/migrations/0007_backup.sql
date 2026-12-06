-- T-DATA-10 导出 / 备份 / 迁移 / 恢复
--
-- ★ 隐私底线：本库【从不存储账号密码、token、cookie】。
--   导出与备份因此天然不含任何凭证。导出前再做一次字段名扫描兜底。

-- ═══════════ 备份记录 ═══════════
CREATE TABLE IF NOT EXISTS backups (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid         TEXT UNIQUE NOT NULL,
  -- 备份文件路径（相对 app data dir）
  file_path    TEXT NOT NULL,
  -- 备份类型
  kind         TEXT NOT NULL,   -- manual|auto|pre_migration|pre_restore|export
  -- 文件大小（字节）
  size_bytes   INTEGER,
  -- 备份时的统计快照，便于用户选择恢复点
  games_count     INTEGER,
  accounts_count  INTEGER,
  tasks_count     INTEGER,
  events_count    INTEGER,
  completions_count INTEGER,
  -- 应用版本与 schema 版本（跨版本恢复时校验）
  app_version     TEXT,
  schema_version  INTEGER,
  note            TEXT,
  created_at      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_backup_time ON backups(created_at DESC);

-- ═══════════ 导出任务记录 ═══════════
CREATE TABLE IF NOT EXISTS exports (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid        TEXT UNIQUE NOT NULL,
  -- 导出范围
  scope       TEXT NOT NULL,      -- all|game|date_range
  scope_ref   INTEGER,
  -- 格式
  format      TEXT NOT NULL,      -- csv|json|sqlite
  -- 输出路径
  file_path   TEXT NOT NULL,
  row_count   INTEGER,
  size_bytes  INTEGER,
  -- 导出内容（JSON 数组：tasks/completions/observations/rates/costs/health）
  tables_json TEXT,
  created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_export_time ON exports(created_at DESC);

-- ═══════════ 恢复记录 ═══════════
-- 每次恢复都留痕，可追溯"数据是被谁、什么时候、从哪个备份点还原的"
CREATE TABLE IF NOT EXISTS restore_log (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  backup_id     INTEGER REFERENCES backups(id) ON DELETE SET NULL,
  restored_at   INTEGER NOT NULL,
  -- 恢复前是否自动做了安全备份
  safety_backup_id INTEGER REFERENCES backups(id) ON DELETE SET NULL,
  result        TEXT NOT NULL,   -- success|failed|rolled_back
  message       TEXT,
  created_at    INTEGER NOT NULL
);

-- 默认设置
INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES
 ('backup_auto_enabled', '1',      strftime('%s','now')*1000),
 ('backup_auto_interval_hours', '24', strftime('%s','now')*1000),
 ('backup_keep_count', '10',       strftime('%s','now')*1000),
 ('backup_dir', '',                strftime('%s','now')*1000);
