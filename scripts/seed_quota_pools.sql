-- BrickDeck 周限配额池（由 scripts/gen_task_seed.cjs 生成，不要手改）
-- ★ 池上限是**跨副本共享**的：普通本每次 1 个、困难本每次 2 个、动态困难每次 2 个，
--   合计到 weekly_cap 为止，**打满后其余副本不再产出**。
-- ⚠️ INSERT OR IGNORE：用户改过池上限的话不会被覆盖。
INSERT OR IGNORE INTO quota_pools (code, game_id, name, unit, weekly_cap, reset_weekday, source_url, source_type, verified_at, confidence, note) SELECT 'zsx_silver_bag_1w', g.id, '大型银两袋（1 万银两）', '个', 10, NULL, 'https://m.weibo.cn/status/5318410472784864', 'official_weibo', '2026-09', 'confirmed', '官方微博 7/8 原文：「大型银两袋（开启后获取 10000 银两，每周可获取 10 次）」。★ 这是**跨副本共享**的池：5 人普通本每次 1 个、5 人困难本每次 2 个、动态困难每次 2 个，合计到 10 个为止，**打满后其余副本不再产出**。reset_weekday 官方未明说，故留空 —— 不硬编码星期。'   FROM games g WHERE g.code='zsx';
