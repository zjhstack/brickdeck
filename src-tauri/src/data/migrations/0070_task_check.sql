-- v4.158.0：通用任务打卡栏（不绑定游戏板块，适配任意使用场景）
--
-- 与 0059 的「统一打卡栏」区别：
--   · 0059 checkin_* 面向游戏板块，提交必须带 game_id、必须填角色名/账号；
--   · 本表面向「任何需要按天打卡的任务」（学习、健身、开发、生活事务……），
--     任务项由用户自由添加，不预置、不绑游戏、不写任何角色数据。
--
-- ★ 迁移纪律：只建表/索引，零 INSERT。空表 = 用户还没有任务，
--   前端显示「添加第一个任务」的下一步，不伪造示例任务。

CREATE TABLE IF NOT EXISTS task_check_items (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  title       TEXT    NOT NULL,                 -- 任务名（用户自定义）
  note        TEXT,                             -- 说明（可空）
  sort_order  INTEGER NOT NULL DEFAULT 0,        -- 手动排序（1 起）
  archived    INTEGER NOT NULL DEFAULT 0,        -- 1 = 归档（保留记录，不进今日清单）
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS task_check_logs (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  item_id     INTEGER NOT NULL,                 -- task_check_items.id
  day         TEXT    NOT NULL,                 -- 本地日期 YYYY-MM-DD（前端生成，后端只校验格式）
  done        INTEGER NOT NULL DEFAULT 1,
  created_at  INTEGER NOT NULL,
  UNIQUE (item_id, day)
);

CREATE INDEX IF NOT EXISTS idx_task_check_logs_day ON task_check_logs(day);
