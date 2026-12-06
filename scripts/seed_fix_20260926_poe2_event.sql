-- ════════════════════════════════════════════════════════════════════════
-- 幂等修正脚本：PoE2 赛季结束事件（src-tauri 侧注册为 SEED_FIX_POE2_EVENT）
-- ════════════════════════════════════════════════════════════════════════
--
-- 为什么必须单独写这个文件：
--   `game_events` 的基线种子（scripts/seed_cycle_reset.sql）用的是按 uuid 去重的
--   忽略式插入。已有库里该 uuid 已经存在 → 仅改基线种子对**已有库静默无效**
--   （"静默 0 行"家族：不报错、界面照旧显示旧值）。所以已有库路径必须单独写一条
--   直接命中该行的幂等语句；本文件重复执行结果一致。
--
-- 修正内容（依据 GGG 官方论坛《Path of Exile 2: Forbidden Rites FAQ》，
-- Natalia_GGG 2026-08-31，https://www.pathofexile.com/forum/view-thread/4000430）：
--   ① 名称不含当前在跑的 0.5.5 活动联赛 → 补全为「0.5.5 / Runes of Aldur」；
--   ② source_url 原指粉丝站 seasontimer.live，却把 confidence 标成 confirmed，
--      与本项目对 confidence 的定义（只给官方或本人实测）不符 → 换成官方 FAQ 原文链接。
--
-- 注意：start_at 保持原值 1797019200000（2026-12-11 20:00 UTC = 北京时间 12-12 04:00），
--   落在官方公布的 12-11 PST 当日之内，继续作为倒计时锚点；
--   官方未公布精确到分的开服时刻，**待官方公布后再改**。

UPDATE game_events
   SET name       = 'PoE2 0.5.5 / Runes of Aldur 赛季结束 · 1.0 正式版上线',
       source_url = 'https://www.pathofexile.com/forum/view-thread/4000430',
       confidence = 'confirmed'
 WHERE uuid = 'ev-poe2-season-end-050';
