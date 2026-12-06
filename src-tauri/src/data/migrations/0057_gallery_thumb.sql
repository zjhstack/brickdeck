-- ★ v4.109.0（G3）：gallery_images 加 thumb_path 列 —— 网格用缩略图，预览才取原图
--
-- 背景（docs/16 画廊 §1.2 G3）：
--   画廊网格此前每格都取 1600px 原图（v4.102 已改懒加载，滚到才取），但每张仍是
--   ~200-400KB。200 张一路滚下来就是几十 MB 的 data URL 常驻内存，滚动会发沉。
--   缩略图（最大边 400px JPEG，~20-40KB）把网格显示开销压到约 1/10。
--
-- 取值口径：
--   NULL            → 老图/网络图，没有缩略图（前端回退取原图，行为与之前一致）
--   '<id>_thumb.jpg' → 本地图缩略图文件名（相对 gallery/ 目录），与 storage_path 同规则
--
-- 为什么放单独列而不是塞进 storage_path：
--   原图要留给「预览 / 设为背景 / 下载」，缩略图只服务网格显示，两者必须能分别取。
--   网络图（kind=remote）没有本地字节，thumb_path 恒为 NULL。
--
-- ⚠️ 幂等：ALTER TABLE ADD COLUMN 只跑一次（schema_migrations 记账）。

ALTER TABLE gallery_images ADD COLUMN thumb_path TEXT;
