-- v4.124.0：统一可配置「打卡栏」子系统
--
-- 为什么要有这一套（独立于既有的 task_templates / task_completions 主线）：
--   原打卡主链路是按「每款游戏 seed 各自 task_templates」的思路建的，
--   没有一个「全局默认 + 板块覆盖」的单一配置点，也没有独立的
--   「角色名 / 角色账号」输入字段（原 accounts/characters 是角色名录，不是打卡栏内字段）。
--   本需求要求：① 所有游戏板块共用一套可配置的打卡栏；② 每个板块默认预生成
--   「角色名」「角色账号」两个必填输入项；③ 字段定义 / 校验规则 / 任务项 / 顺序
--   集中在一处（本表），便于统一调整扩展；④ 提交记录必须带上所属游戏板块标识。
--
-- ★ 设计要点（诚实红线 & 集中配置）：
--   · 全局默认配置用 game_id = NULL 的行表示（模板），绝不可被「删除」——只能被某游戏的
--     覆盖行「shadow」（同 game_id 的覆盖行胜出；builtin 全局默认想在某游戏里隐藏时，
--     落一条 disabled=1 的覆盖行，而非真删全局行）。
--   · 某游戏自己的新增字段 / 任务，用 game_id = 该游戏 id 的行表示（新增，可真删）。
--   · 绝不写入任何硬编码的角色数据：种子只写「字段定义」与「任务类型模板」，
--     角色名/账号的真实值是用户每次提交时录入的，落在 checkin_submissions。
--   · 三个 UNIQUE 约束都带 game_id；game_id 为 NULL 时 SQLite 视 NULL 互异，
--     故全局默认种子一律用 WHERE NOT EXISTS 保证幂等（迁移只跑一次，双保险）。

CREATE TABLE IF NOT EXISTS checkin_field_defs (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  game_id       INTEGER,                          -- NULL = 全局默认；非 NULL = 某游戏的覆盖/新增
  field_key     TEXT    NOT NULL,                 -- 语义键（char_name / char_account / custom_*）
  label         TEXT    NOT NULL,                 -- 显示标签
  placeholder   TEXT,                             -- 占位提示
  required      INTEGER NOT NULL DEFAULT 0,        -- 1 = 必填（非空校验）
  input_type    TEXT    NOT NULL DEFAULT 'text',   -- 输入形态（目前仅 text，预留）
  sort_order    INTEGER NOT NULL DEFAULT 0,        -- 排序（0 = 未手动排过 → 排末尾）
  builtin       INTEGER NOT NULL DEFAULT 0,        -- 1 = 系统标准字段（角色名/角色账号），不可真删
  disabled      INTEGER NOT NULL DEFAULT 0,        -- 覆盖行置 1 → 该游戏下隐藏这条（shadow 全局默认）
  created_at    INTEGER,
  updated_at    INTEGER,
  UNIQUE (game_id, field_key)
);

CREATE TABLE IF NOT EXISTS checkin_task_defs (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  game_id       INTEGER,                          -- NULL = 全局默认任务类型；非 NULL = 某游戏覆盖/新增
  task_code     TEXT    NOT NULL,                 -- 语义键（师门/悬赏/日常副本…）
  name          TEXT    NOT NULL,                 -- 任务显示名
  description   TEXT,                             -- 说明（可空）
  sort_order    INTEGER NOT NULL DEFAULT 0,
  builtin       INTEGER NOT NULL DEFAULT 0,        -- 1 = 全局默认任务类型，不可真删
  disabled      INTEGER NOT NULL DEFAULT 0,        -- 覆盖行置 1 → 该游戏下隐藏这条
  created_at    INTEGER,
  updated_at    INTEGER,
  UNIQUE (game_id, task_code)
);

CREATE TABLE IF NOT EXISTS checkin_submissions (
  id              INTEGER PRIMARY KEY AUTOINCREMENT,
  game_id         INTEGER NOT NULL,               -- ★ 所属游戏板块标识（需求⑤：记录必须带板块归属）
  character_name  TEXT    NOT NULL,               -- 标准字段·角色名（必填）
  character_account TEXT NOT NULL,                -- 标准字段·角色账号（必填）
  field_values_json TEXT,                         -- 其他自定义字段值（JSON 对象，可空）
  tasks_done_json   TEXT    NOT NULL,             -- 本次勾选完成的任务（JSON 数组，存 id/code/name 快照）
  tasks_done_count  INTEGER NOT NULL DEFAULT 0,   -- 完成任务数（冗余计数，便于列表展示）
  note            TEXT,                           -- 备注（可空）
  created_at      INTEGER NOT NULL                -- 提交时间戳（ms）
);

-- ★ 全局默认字段（game_id = NULL）：系统标准的两项必填输入「角色名」「角色账号」。
--   用 WHERE NOT EXISTS 保证幂等；这两行 builtin=1，任何游戏都预生成、不可被真删。
INSERT INTO checkin_field_defs (game_id, field_key, label, placeholder, required, input_type, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'char_name', '角色名', '请输入本次打卡的角色名', 1, 'text', 1, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_field_defs WHERE game_id IS NULL AND field_key = 'char_name');

INSERT INTO checkin_field_defs (game_id, field_key, label, placeholder, required, input_type, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'char_account', '角色账号', '请输入该角色所在的账号', 1, 'text', 2, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_field_defs WHERE game_id IS NULL AND field_key = 'char_account');

-- ★ 全局默认任务类型（game_id = NULL）：11 类通用搬砖日常，覆盖主流游戏的共性打卡场景
--   （师门/悬赏/日常本/周常本/世界BOSS/生活采集/生活制造/跑商押镖/帮派/限时活动/签到）。
--   全部 builtin=1、不写任何收益与金价数字、不绑定具体游戏角色——只是「任务类型模板」。
INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'mentor', '师门/门派日常', '门派/师门每日循环任务', 1, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'mentor');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'bounty', '悬赏/抓鬼', '悬赏、抓鬼、讨伐等随机日常', 2, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'bounty');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'daily_dungeon', '日常副本（普通）', '每日可刷的普通难度副本', 3, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'daily_dungeon');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'elite_dungeon', '日常副本（困难）', '每日/每周次数的困难难度副本', 4, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'elite_dungeon');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'weekly_dungeon', '周常副本', '每周重置的团队/精英副本', 5, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'weekly_dungeon');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'world_boss', '世界BOSS/团队本', '世界BOSS、团队raid等协作内容', 6, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'world_boss');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'life_gather', '生活·采集/挖矿', '采集、采矿、钓鱼等原材料获取', 7, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'life_gather');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'life_craft', '生活·制造/制药', '制造、制药、烹饪等加工产出', 8, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'life_craft');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'trade_run', '跑商/押镖', '跑商、押镖、运输类循环任务', 9, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'trade_run');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'guild', '帮派任务', '帮派日常、帮派贡献类任务', 10, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'guild');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'event_signin', '限时活动/签到', '限时活动、每日签到等时效性内容', 11, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'event_signin');
