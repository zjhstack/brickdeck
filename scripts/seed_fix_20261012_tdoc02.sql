-- ★ T-DOC-02（2026-10-12）：来源等级新增第 4 档「权威媒体」。
--   修复既有库里的误标：媒体来源（巴哈姆特 GNN 等）此前被塞进 'official'。
--
-- 幂等：只动 source_type='official' 的行，已是 'media' 的不动；重复执行零副作用。
-- 由 migrate.rs::seed_verified_content() 在每个版本启动后执行（不是一次性迁移），
-- 因此老用户库会在下次启动时自动收到修正，无需重装。
--
-- 说明：game_events 表没有 source_type 列（只有 confidence/source_url），
-- 本档的第 4 档只作用于 game_updates 与 guide_entries 两表，故下面只修这两表。

-- ① 精确锁定 PoE2 1.0 那一行（按唯一来源链接命中，绝不误伤其他 official 行）。
UPDATE game_updates
SET source_type = 'media'
WHERE source_url = 'https://gnn.gamer.com.tw/detail.php?sn=310469'
  AND source_type = 'official';

-- ② 反模式清理（guide_entries）：凡是标了 official 却没有 source_url 的，
--    本质是不可核实的外部来源，降级为 media 更诚实（有 URL 才配叫 official 公告）。
UPDATE guide_entries
SET source_type = 'media'
WHERE source_type = 'official'
  AND (source_url IS NULL OR source_url = '');
