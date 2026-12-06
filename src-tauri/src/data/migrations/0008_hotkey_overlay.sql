-- T-UI-12 快捷键与只读浮窗
--
-- ⚠️ 红线提醒（本模块最容易踩）：
--   热键【只监听】，绝不回放、绝不向任何窗口（含游戏）发送按键。
--   浮窗【必须 click-through】，鼠标穿透到游戏，只做显示不做输入。

-- ═══════════ 快捷键配置 ═══════════
CREATE TABLE IF NOT EXISTS hotkeys (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid        TEXT UNIQUE NOT NULL,
  -- 动作标识
  action      TEXT NOT NULL UNIQUE,
  -- 按键组合，如 "F1" / "Ctrl+Shift+B"
  combo       TEXT NOT NULL,
  -- 是否全局（游戏在前台也能响应）
  is_global   INTEGER NOT NULL DEFAULT 1,
  enabled     INTEGER NOT NULL DEFAULT 1,
  label       TEXT NOT NULL,
  description TEXT,
  -- 是否内置（内置项不可删除，只能改键或禁用）
  is_builtin  INTEGER NOT NULL DEFAULT 1,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);

-- 内置快捷键：三秒记账 + 常用操作
INSERT OR IGNORE INTO hotkeys (uuid, action, combo, is_global, enabled, label, description, is_builtin, created_at, updated_at)
VALUES
 ('hk-start',   'session_start',   'F1', 1, 1, '开始计时',   '记录一次游戏时段开始', 1, strftime('%s','now')*1000, strftime('%s','now')*1000),
 ('hk-stop',    'session_stop',    'F2', 1, 1, '结束计时',   '结束当前游戏时段',     1, strftime('%s','now')*1000, strftime('%s','now')*1000),
 ('hk-quick',   'quick_log',       'F3', 1, 1, '快速记一笔', '不打开主界面直接记账', 1, strftime('%s','now')*1000, strftime('%s','now')*1000),
 ('hk-overlay', 'toggle_overlay',  'F4', 1, 1, '切换浮窗',   '显示/隐藏只读浮窗',   1, strftime('%s','now')*1000, strftime('%s','now')*1000),
 ('hk-emerg',   'emergency_stop',  'Ctrl+Shift+Q', 1, 1, '紧急停止', '停止一切后台活动（计时/浮窗）', 1, strftime('%s','now')*1000, strftime('%s','now')*1000);

-- ═══════════ 浮窗配置 ═══════════
-- ★ 只存显示配置，不含任何输入相关字段
CREATE TABLE IF NOT EXISTS overlay_config (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  -- 浮窗开启
  enabled      INTEGER NOT NULL DEFAULT 0,
  -- ★ 鼠标穿透：必须恒为 1。这是"只读"的物理保证
  click_through INTEGER NOT NULL DEFAULT 1,
  -- 位置与尺寸
  x            INTEGER NOT NULL DEFAULT 100,
  y            INTEGER NOT NULL DEFAULT 100,
  width        INTEGER NOT NULL DEFAULT 320,
  height       INTEGER NOT NULL DEFAULT 120,
  -- 透明度 0-100
  opacity      INTEGER NOT NULL DEFAULT 85,
  -- 始终置顶
  always_on_top INTEGER NOT NULL DEFAULT 1,
  -- 显示内容开关
  show_timer     INTEGER NOT NULL DEFAULT 1,
  show_today_income INTEGER NOT NULL DEFAULT 1,
  show_next_task INTEGER NOT NULL DEFAULT 1,
  show_quota     INTEGER NOT NULL DEFAULT 0,
  -- 仅当游戏在前台时显示
  only_in_game  INTEGER NOT NULL DEFAULT 1,
  updated_at    INTEGER NOT NULL
);
INSERT OR IGNORE INTO overlay_config
  (enabled, click_through, x, y, width, height, opacity, always_on_top,
   show_timer, show_today_income, show_next_task, show_quota, only_in_game, updated_at)
VALUES (0, 1, 100, 100, 320, 120, 85, 1, 1, 1, 1, 0, 1, strftime('%s','now')*1000);

-- ═══════════ 热键触发日志 ═══════════
-- 只记"哪个动作在什么时间被触发"，不记录任何按键内容
CREATE TABLE IF NOT EXISTS hotkey_log (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  action     TEXT NOT NULL,
  triggered_at INTEGER NOT NULL,
  -- 触发结果
  result     TEXT NOT NULL   -- ok|ignored|error
);
CREATE INDEX IF NOT EXISTS idx_hotkey_log ON hotkey_log(triggered_at DESC);
