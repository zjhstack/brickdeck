-- ★ v4.108.0（M5）：music_tracks 加 tags 列 —— 歌单按标签筛选
--
-- 背景（docs/16 音乐 §2.2 M5）：
--   歌单原先只能「搜名称/链接」，长歌单里想找某类（如 #lofi 归类的曲）只能肉眼翻。
--   gallery_images 早就有 tags 列（JSON 数组字符串），音乐曲目一直没有。
--   本列与 gallery 同语义：JSON 数组字符串，默认 '[]'。
--
-- 取值口径：
--   '[]'          → 无标签（默认，老库零变化）
--   '["lofi","工作"]' → 用户打的标签，前端 JSON.parse 后用于筛选
--
-- ⚠️ 幂等：ALTER TABLE ADD COLUMN 在 SQLite 里重复执行会报错，但本文件只跑一次
--   （schema_migrations 记账，见 migrate.rs 规则 2）；回滚测试里整库重建，不受影响。

ALTER TABLE music_tracks ADD COLUMN tags TEXT NOT NULL DEFAULT '[]';
