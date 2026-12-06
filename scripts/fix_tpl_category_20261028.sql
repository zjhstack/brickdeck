-- ============================================================================
-- 修正脚本：2026-10-28 内容播种会话遗留的脏分类回补
-- 背景：上一轮内容会话（aion2g/ms/tli 模板 + migrate.rs 注册）直接把 16 条
--   模板的 category 填成中文占位「循环任务」，从未跑过 cargo test ⇒
--   ① 不在 13 值 snake_case 白名单内（触发 migrate::活跃模板的副本分类必须在白名单内 测试红）；
--   ② 已 apply 到用户真库的 16 行不会被 idempotent 种子的 WHERE NOT EXISTS 覆盖
--      （种子只追加不覆盖），所以真库至今仍是「循环任务」占位。
-- 本项目 2026-10-28 已把两个种子 SQL 的占位改回正确 snake_case，并对真库补本 UPDATE。
-- 纪律：
--   · 幂等：只在 category 仍为脏占位「循环任务」时改，已改过的行 WHERE 不再命中；
--   · 不覆盖用户手工改动：守卫 AND category='循环任务'，用户若已手动改过别的，不动；
--   · 每次启动执行（排在主种子之后，依赖行已存在）。
-- 分类映射（与 seed_aion2g_templates_20261028.sql / seed_ms_tli_templates_20261028.sql 一致）：
--   aion2g(11) / ms(2) / tli(3) 共 16 条。
-- ============================================================================

-- ---------- aion2g（id14，11 条） ----------
UPDATE task_templates SET category='daily_life'      WHERE task_code='aion2g_d_duty'        AND category='循环任务';
UPDATE task_templates SET category='dungeon_normal'  WHERE task_code='aion2g_d_nightmare'   AND category='循环任务';
UPDATE task_templates SET category='daily_life'      WHERE task_code='aion2g_d_shugo'       AND category='循环任务';
UPDATE task_templates SET category='daily_life'      WHERE task_code='aion2g_d_attendance'  AND category='循环任务';
UPDATE task_templates SET category='dungeon_weekly'  WHERE task_code='aion2g_w_ascension'   AND category='循环任务';
UPDATE task_templates SET category='dungeon_weekly'  WHERE task_code='aion2g_w_fissure'     AND category='循环任务';
UPDATE task_templates SET category='field'           WHERE task_code='aion2g_w_battlefield' AND category='循环任务';
UPDATE task_templates SET category='field'           WHERE task_code='aion2g_w_abyss'       AND category='循环任务';
UPDATE task_templates SET category='daily_life'      WHERE task_code='aion2g_w_supply'      AND category='循环任务';
UPDATE task_templates SET category='daily_life'      WHERE task_code='aion2g_w_morph'       AND category='循环任务';
UPDATE task_templates SET category='season'          WHERE task_code='aion2g_s_daeva'       AND category='循环任务';

-- ---------- ms（id3，2 条） ----------
UPDATE task_templates SET category='dungeon_weekly'  WHERE task_code='ms_w_zakum'           AND category='循环任务';
UPDATE task_templates SET category='dungeon_normal'  WHERE task_code='ms_d_papulatus'       AND category='循环任务';

-- ---------- tli（id6，3 条） ----------
UPDATE task_templates SET category='daily_life'      WHERE task_code='tli_d_daily_commission' AND category='循环任务';
UPDATE task_templates SET category='dungeon_weekly'  WHERE task_code='tli_w_weekly'         AND category='循环任务';
UPDATE task_templates SET category='daily_life'      WHERE task_code='tli_d_tower'          AND category='循环任务';
