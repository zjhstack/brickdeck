-- ★ v4.66.0：为 game_events 补 source_type，使「事件」的来源分级与
--   game_updates / guide_entries 保持一致（T-DOC-02 第三表的收口）。
--
-- 纪律（与 seed_fix_20261012_tdoc02.sql 同源）：
--   · 只在 source_type 为空、且 source_url 命中已知官方 / 权威媒体域名时才填，绝不编造；
--   · 无 source_url、或域名不在白名单的事件保持 NULL —— 不编等级（诚实红线）；
--   · 幂等：只对 source_type IS NULL 的行写，用户手动改过的不会被覆盖；重复执行零副作用；
--   · 每个版本启动后由 migrate.rs::seed_verified_content() 执行（位置在所有事件种子之后），
--     因此老库与新装库都会自动拿到分级，无需重装。
--
-- 域名白名单（词汇与 core/guide.rs::SOURCE_TYPES 一致）：
--   %.nc.com/         → official  （NCSoft 官方新闻室）
--   %.163.com/        → official  （网易系官网：梦幻 xyq / 大话 xy2 / 天下 tx3）
--   %blizzard.com/    → official  （暴雪官方）
--   %xoyo.com/        → official  （金山/西山居 剑网3 官方）
--   %pathofexile.com/ → official  （流放之路 官方论坛）
--   %gnn.gamer.com.tw/→ media     （巴哈姆特 GNN 权威媒体）

UPDATE game_events SET source_type = 'official'
 WHERE source_type IS NULL AND source_url LIKE '%.nc.com/%';

UPDATE game_events SET source_type = 'official'
 WHERE source_type IS NULL AND source_url LIKE '%.163.com/%';

UPDATE game_events SET source_type = 'official'
 WHERE source_type IS NULL AND source_url LIKE '%blizzard.com/%';

UPDATE game_events SET source_type = 'official'
 WHERE source_type IS NULL AND source_url LIKE '%xoyo.com/%';

UPDATE game_events SET source_type = 'official'
 WHERE source_type IS NULL AND source_url LIKE '%pathofexile.com/%';

UPDATE game_events SET source_type = 'media'
 WHERE source_type IS NULL AND source_url LIKE '%gnn.gamer.com.tw/%';
