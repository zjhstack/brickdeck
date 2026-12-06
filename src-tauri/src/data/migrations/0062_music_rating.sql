-- ★ v4.128.0（音乐板块 · 热门榜指标）：music_tracks 加 rating 列 —— 让用户给曲目打 0~5 分，
--   热门榜可按「评分」维度生成（与「播放量 / 收藏」并列）。
--
-- 背景（用户需求：热门榜支持按播放量、收藏量或评分生成）：
--   本机三榜原先只有 播放量（music_plays 聚合）一个排序维度。收藏是布尔开关，
--   无法作为"量"排序；评分此前压根没有列。补 rating 列后，热门榜才有第三个
--   可排序维度，且评分本身也是个人曲库的常见标注。
--
-- 取值口径：
--   rating = 0    → 未评分（默认，老库零变化）
--   rating ∈ 1..5 → 用户打的星标；前端 0 表示"未评"，不渲染成数字冒充数据。
--
-- ⚠️ 幂等：ALTER TABLE ADD COLUMN 在 SQLite 里重复执行会报错，但本文件只跑一次
--   （schema_migrations 记账，见 migrate.rs 规则 2）；回滚测试里整库重建，不受影响。

ALTER TABLE music_tracks ADD COLUMN rating INTEGER NOT NULL DEFAULT 0;

-- 评分维度查询要用到：按 rating 取本机曲目时，rating 列上没索引也无妨
-- （本机曲目不过万，全表扫一次榜单统计的成本可忽略）；保持与 favorite 同口径不加索引。
