-- 0028 把类别式副本模板归位（归档旧的、改名保留已停用的）
--
-- ★ 与 0027 拆成两个文件，不是洁癖，是为了**可测**：
--   0027 里有 ALTER TABLE ADD COLUMN，重复执行会报 duplicate column name，
--   所以"老库现场 → 跑迁移 → 断言结果"这条测试没法在 0027 上做。
--   数据搬迁（本文件）是幂等的 UPDATE，可以独立重放 —— 这正是能钉住它的前提。
--   0027 = 加列建表，0028 = 搬数据。schema 与 data 分开，各自可独立验证。
--
-- ★ 为什么必须用迁移、而不是只改 data/tasks/zsx.json：
--   seed 是 INSERT OR IGNORE + uuid 唯一（uuid = 'tt-' + game_code + '-' + task_id）。
--   改 JSON 只对**新库**生效；老库里旧行还在，会出现
--     「每周五人困难本」旧行 archived_at IS NULL（还显示）
--     ＋ 5 条新行（也显示）→ 界面变成 1 + 5 = 6 列，用户会更懵。
--   ⚠️ 本轮 task_code **变了**（zsx_w_5ren → zsx_w_5r_*），uuid 随之变，
--      这正是"新旧各一条"最容易发生的情形（0026 已经踩过一次）。
--
-- ★ 打卡记录：旧行上的记录由 seed **之后**的 SPLIT_COMPLETION_FIXUP 转移。
--   本文件跑在 seed 之前，那时新 task_code 还不存在，在这里转移会把 template_id 写成 NULL。
-- ============ 3. 归档 S4 已拆分的旧模板 ============
UPDATE task_templates
   SET archived_at = CAST(strftime('%s','now') AS INTEGER) * 1000,
       updated_at  = CAST(strftime('%s','now') AS INTEGER) * 1000
 WHERE archived_at IS NULL
   AND task_code IN (
        -- 「每日普通副本」是"所有普通本的合计"→ 拆成 5 条 zsx_d_5n_*
        'zsx_d_putong',
        -- 一列塞 5 个副本 → 拆成 zsx_w_5r_huanyue / _zhanhen / _huta / _xueling / _fanjing
        'zsx_w_5ren',
        -- 名字是难度档不是动作 → 拆成 zsx_w_dt_lingzun / zsx_w_dt_youque（动态困难）
        --   以及 zsx_w_raid_lingzun10 / zsx_w_raid_youque10（10 人困难）
        'zsx_w_dongtai',
        -- 名字是类别 → 拆成 zsx_w_raid_lingzun10 / _youque10 / _youjie
        'zsx_w_raid'
   );

-- ★ 归档这 4 条时，它们上面的打卡记录由 SPLIT_COMPLETION_FIXUP（seed 之后）转移到新 task_code。
--   这**不是可选的清理**：core/earnings.rs::summarize() 的 SQL 带
--     JOIN task_templates t ... AND t.archived_at IS NULL
--   归档模板上的记录不再计入收益汇总。这 4 条里 zsx_d_putong / zsx_w_5ren / zsx_w_dongtai
--   都有 confirmed 的银两产出（10000 / 20000 / 20000），不转移就是**用户的钱凭空消失**。

-- ============ 4. 「5人噩梦副本」：不归档，改标注 + 归入「已停用」栏 ============
--   ★ 这里故意与上面 4 条**处理方式不同**，理由值得写下来：
--     噩梦难度在 S4 已被官方删除（公告：「不再开放噩梦难度，仅设普通与困难两档」），
--     所以它不该继续混在"本周要做的事"里 —— 但**也不该消失**：
--       · 用户会先看到"少了一列"，而不是"这玩法没了"，两者都是困惑，后者更糟；
--       · 归档还要额外确认它的历史记录不会带走收益（本条恰好无数值产出，
--         所以归档不会掉钱 —— 但那是**运气**，不是设计。少一个"恰好"就多一处静默损失）。
--     正确做法是**改标注 + 单列一栏**：用户看得见、知道为什么不用做、记录一分不动。
--   ⚠️ 只改 name 与 category，**绝不动 task_code** ——
--     uuid = 'tt-' + game_code + '-' + task_id，改 task_code 会让 uuid 变，
--     老库就会"旧行还在 + 新行插入"→ 界面出现两个「5人噩梦副本」（0026 已经踩过一次）。
UPDATE task_templates
   SET name       = '5人噩梦副本（S4 已不开放，保留显示）',
       category   = 'dungeon_legacy',
       updated_at = CAST(strftime('%s','now') AS INTEGER) * 1000
 WHERE task_code = 'zsx_w_5nightmare';

-- 新 task_code 的行由 seed_task_templates.sql 无条件插入（幂等）；
-- 老行的新列由 seed_task_meta_backfill.sql 回填（只在三列全 NULL 时）。
