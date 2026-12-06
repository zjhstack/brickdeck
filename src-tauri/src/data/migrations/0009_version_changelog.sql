-- T-CORE-13 版本体系 / 更新日志 / 开发日志
--
-- 目的：
--   1. 每次版本更新后【首次启动】弹出更新说明（版本号 + 更新了什么）
--   2. 软件内置开发日志，交给其他 AI 时它能直接看到进度与注意事项
--
-- ⚠️ 设计原则：日志数据 seed 进库，界面直接读。
--    这样把软件交给任何 AI，它打开就能看到"做到哪了、下一步做什么、有哪些坑"。

-- ═══════════ 应用版本 ═══════════
CREATE TABLE IF NOT EXISTS app_versions (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  version        TEXT NOT NULL UNIQUE,      -- 如 "0.10.0"
  -- 语义化版本三段
  major          INTEGER NOT NULL,
  minor          INTEGER NOT NULL,
  patch          INTEGER NOT NULL,
  -- 渠道标签，如 beta / rc / stable
  channel        TEXT NOT NULL DEFAULT 'beta',
  codename       TEXT,                      -- 版本代号，纯展示
  released_at    INTEGER NOT NULL,
  -- ★ 是否为重要更新（界面高亮）
  is_major       INTEGER NOT NULL DEFAULT 0,
  -- 更新摘要（一句话）
  summary        TEXT NOT NULL,
  -- 升级注意（破坏性变更 / 需手动操作的事项）
  upgrade_note   TEXT,
  created_at     INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ver_time ON app_versions(released_at DESC);

-- ═══════════ 更新条目（CHANGELOG）═══════════
CREATE TABLE IF NOT EXISTS changelog_entries (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  version     TEXT NOT NULL REFERENCES app_versions(version) ON DELETE CASCADE,
  -- 类别：feature|fix|improve|perf|security|breaking|docs
  category    TEXT NOT NULL,
  title       TEXT NOT NULL,
  detail      TEXT,
  -- 影响的模块（用于筛选）
  module      TEXT,
  -- 排序权重（越大越靠前）
  sort_order  INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_cl_ver ON changelog_entries(version, sort_order DESC);

-- ═══════════ 更新弹窗已读标记 ═══════════
-- ★ 关键：每个版本只在【首次启动】弹一次，看过就不再弹
CREATE TABLE IF NOT EXISTS changelog_seen (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  version    TEXT NOT NULL UNIQUE,
  seen_at    INTEGER NOT NULL,
  -- 当时的应用版本（用于统计升级路径）
  from_version TEXT
);

-- ═══════════ 开发日志（★ 给 AI 看的）═══════════
CREATE TABLE IF NOT EXISTS devlog_entries (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  -- 任务卡号，如 T-TASK-01
  task_id     TEXT,
  -- 模块：core|ipc|ui|data|infra|docs
  module      TEXT NOT NULL,
  title       TEXT NOT NULL,
  -- 状态：done|wip|todo|blocked
  status      TEXT NOT NULL,
  -- 负责人（哪个 AI / 谁）
  owner       TEXT,
  -- 完成时间
  done_at     INTEGER,
  -- 产出文件（JSON 数组）
  files_json  TEXT,
  -- ★ 留给下一个 AI 的注意事项
  notes       TEXT,
  -- ★ 已知坑 / 修过的 bug
  pitfalls    TEXT,
  sort_order  INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_devlog ON devlog_entries(module, sort_order);

-- ═══════════ 下一步待办（★ 给 AI 的接力清单）═══════════
CREATE TABLE IF NOT EXISTS devlog_todos (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  task_id    TEXT,
  title      TEXT NOT NULL,
  -- 优先级：P0|P1|P2
  priority   TEXT NOT NULL DEFAULT 'P1',
  -- 依赖（完成哪些才能做）
  depends_on TEXT,
  -- 预估工时
  estimate   TEXT,
  -- ★ 为什么必须做 / 不做会怎样
  rationale  TEXT,
  -- 需要的环境（如 Windows 实机 / cargo）
  needs      TEXT,
  status     TEXT NOT NULL DEFAULT 'todo',
  sort_order INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);

-- 设置项
INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES
 ('show_changelog_on_update', '1', strftime('%s','now')*1000),
 ('last_launch_version', '',   strftime('%s','now')*1000);
