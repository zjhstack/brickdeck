-- ════════════════════════════════════════════════════════════════════════
-- v4.70.0 联网核实入库：补 mscw（MapleStory Classic World / 冒险岛经典世界）官方公告源
-- 核实日期：2026-10-13
-- ════════════════════════════════════════════════════════════════════════
--
-- 背景：2026-10-12 那轮「公告源第二批」曾判定 mscw「查无公开官方公告源」、刻意不补。
--   2026-10-13 经 Nexon 官方 FAQ（nexon.com/maplestory/news/general/45385，
--   Grand Launch 公告）核实：nexon.com/maplestory/news 就是 MapleStory 的公开官方
--   新闻源 —— 旧判断已被推翻，本轮补登。
--
-- 注意：mscw 与 msg（冒险岛国际服 GMS）共用同一 Nexon 官方域名 nexon.com，
--   但 game_id 不同（msg = 冒险岛国际服，mscw = 冒险岛经典世界），故各有一条独立源。
--   url host = www.nexon.com，已在 OFFICIAL_DOMAINS 白名单（与 msg 同源，无需新增域名）。
--
-- ★ 幂等纪律：announcement_sources 有 uuid UNIQUE → INSERT OR IGNORE 天然幂等。
--   本文件重复执行，行数必须不变。
-- ★ 采信纪律：通篇无任何收益数字；不收防封方案/私服。
-- ★ 默认 enabled=0：仅注册为已核实的官方源，不自动抓取（与全库其它公告源一致）；
--   用户确认要启用时再在界面打开。

-- ────────────────────────────────────────────────────────────────────────
-- 一、mscw 官方公告源补齐 —— uuid UNIQUE，INSERT OR IGNORE 幂等
-- ────────────────────────────────────────────────────────────────────────

-- 冒险岛经典世界（Nexon 官方新闻）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-mscw', id, '冒险岛经典世界(CW)官方新闻',
       'https://www.nexon.com/maplestory/news', 'official_web', 'html_list', 0, 120,
       'Nexon 官方新闻（MapleStory Classic World / 冒险岛经典世界）。2026-10-12 那轮曾判「查无公开官方源」—— 2026-10-13 经 Nexon 官方 FAQ（nexon.com/maplestory/news/general/45385）核实，nexon.com/maplestory/news 即公开官方新闻源，旧判断已推翻。与 msg（冒险岛国际服 GMS）共用同一官方域名但 game_id 不同。启用前请确认页面结构是否变化',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='mscw';
