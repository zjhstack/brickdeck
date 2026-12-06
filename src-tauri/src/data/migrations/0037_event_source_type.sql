-- v4.66.0：为 game_events 增加 source_type 列，使「事件」的来源分级与
--   game_updates / guide_entries 两表保持一致（T-DOC-02 原意图的收口：
--   当时 game_events 没有该列，故只改了两表；现把第三表也补上）。
--
-- 列语义与另外两表完全一致（词汇见 core/guide.rs::SOURCE_TYPES）：
--   official      官方公告
--   wiki          资料站/Wiki
--   media         权威媒体
--   community     社区经验
--   ai_unverified AI 整理·未核实
--
-- 约定（与 game_updates / guide_entries 现有 DDL 一致）：
--   · 可空 —— 来源不明时不编造等级，保持 NULL；
--   · 无 CHECK 约束 —— 词汇校验在应用层（guide::is_valid_source）做，DDL 不重复拦。
--
-- 已入库事件的具体分级由 scripts/seed_fix_event_source_20261013.sql
-- 在每个版本启动时按 source_url 域名幂等回填（见 migrate.rs::seed_verified_content）。

ALTER TABLE game_events ADD COLUMN source_type TEXT;
