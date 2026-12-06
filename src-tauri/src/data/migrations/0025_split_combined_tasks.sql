-- 0025 拆分「多活动合并」的任务模板
--
-- ★ 问题（用户实测反馈，2026-09-23）：
--   「今日打卡」矩阵里出现过「风云/邪枭/世界首领」这样的一列 ——
--   一条模板把 3 个**互相独立、根本不可能同时完成**的活动挤在同一格。
--   点一下等于 3 个活动一起打卡，不点等于 3 个都没打。
--   于是这一列既记不准，也没法反映真实进度；用户的原话是
--   「根本就没法操作啊，因为这些任务都不可能一起完成」。
--
-- ★ 拆分的判据（写下来，避免以后再犯）：
--   一条模板 == 一个「可以独立完成、也可以独立不做」的动作。
--   只要名字里用 / 或 、并列了多个**活动名**，就说明粒度太粗，必须拆。
--   ⚠️ 反例（名字里也有 / 但不该拆）：「10/20人团队副本」——
--      10/20 是人数范围，指的是同一个副本，拆了反而错。
--      这类靠 task_code / 名字白名单在守卫测试里放行。
--
-- ★ 为什么必须用迁移、不能只改 seed：
--   seed_task_templates.sql 是 INSERT OR IGNORE（uuid 唯一），
--   老库里旧模板已经存在，改 seed 只对新库生效 ——
--   老库那一列永远拆不开。历史数据修复属于迁移的职责。
--
-- ★ 打卡记录怎么办（这里踩过一次坑，写清楚）：
--   本迁移在 seed 之前执行（run()：先 MIGRATIONS 后 seed），此时拆分后的
--   子模板还没有被插入。若在这里写
--       UPDATE task_completions SET template_id = (SELECT id ... 新模板)
--   子查询会返回 NULL，把 template_id 写成 NULL —— 那是数据损坏，不是"尽力而为"。
--   所以转移放在 seed **之后**的 SPLIT_COMPLETION_FIXUP（见 data/migrate.rs），
--   那时子模板已就位，整段幂等。
--
--   ⚠️ 为什么非转移不可：
--      core/earnings.rs::summarize() 的 SQL 带 `AND t.archived_at IS NULL` ——
--      **归档模板上的打卡记录不再计入收益汇总**。
--      不转移的话，用户原来在「风云/邪枭/世界首领」上打过的卡，其收益会凭空消失。
--      归档是为了让那一列从矩阵里消失，不是为了抹掉已经赚到的钱。
--      （本轮最初误以为"汇总不 join 归档状态"，核对代码后改正 —— 并补了测试钉住。）

-- 归档旧的合并模板（不删 —— 原数值/来源/置信度仍可追溯，也可在模板页取消归档）
UPDATE task_templates
   SET archived_at = CAST(strftime('%s','now') AS INTEGER) * 1000,
       updated_at  = CAST(strftime('%s','now') AS INTEGER) * 1000
 WHERE archived_at IS NULL
   AND task_code IN (
        -- 诛仙世界
        'zsx_w_worldboss',    -- 风云/邪枭/世界首领  → zsx_w_fengyun · zsx_w_xiexiao · zsx_w_shijie
        'zsx_w_bangpai',      -- 帮派参悟/补灵/钓鱼  → zsx_w_canwu · zsx_w_buling · zsx_w_diaoyu
        'zsx_d_xingli',       -- 星历日常/每日修炼   → zsx_d_xingli_richang · zsx_d_xiulian
        'zsx_s_season',       -- 赛季副本/新剧情/神兵 → zsx_s_dungeon · zsx_s_story · zsx_s_shenbing
        -- 梦幻西游PC
        'mhxy_d_baotu',       -- 打宝图/强盗宝图      → mhxy_d_dabaotu · mhxy_d_qiangdaotu
        'mhxy_d_huoli',       -- 活力制造（烹饪/炼药/临时符）→ mhxy_d_pengren · mhxy_d_lianyao · mhxy_d_linfushi
        'mhxy_w_fuben',       -- 普通/侠士副本        → mhxy_w_fuben_putong · mhxy_w_fuben_xiashi
        'mhxy_w_bangpai',     -- 帮派任务/厢房/跑商   → mhxy_w_bangpai_rw · mhxy_w_xiangfang · mhxy_w_paoshang
        -- 流放之路2
        'poe2_d_ritual'       -- 推进剧情/Atlas 的 Ritual 节点 → poe2_d_story · poe2_d_ritual_node
   );

-- 拆分后的子任务模板不在本文件插入：由 seed_task_templates.sql 无条件执行
-- （uuid 唯一 + INSERT OR IGNORE，天然幂等；新库老库都能得到同一份数据）。
