-- ════════════════════════════════════════════════════════════════════════
-- v4.60.x 联网核实入库：官方公告源补齐（第二批，8 款）
-- 核实日期：2026-10-12
-- ════════════════════════════════════════════════════════════════════════
--
-- 范围：2026-10-11 那轮已补 tli / aion2；本轮把其余「有公开官方公告页」的
--       8 款游戏公告源补齐，使 announcement_sources 从 7/16 升到 15/16。
--
-- 已核实官方域名（全部 🟢 官方，黑名单 guhive/game79/fragtop/bijike 零引用，
-- 卖游戏币站连定性结论也不引）：
--   dhxy2  → https://xy2.163.com/            （网易·大话西游2经典版官网，2026-10-10 核实）
--   tx3    → https://tx3.163.com/            （网易·天下3官网，2026-10-10 核实）
--   nh     → https://n.163.com/             （网易·逆水寒端游官网，2026-10-10 核实）
--   jx3    → https://jx3.xoyo.com/          （金山/西山居·剑网3官网，2026-10-10 核实）
--   msg    → https://www.nexon.com/maplestory/news （Nexon·冒险岛国际服 GMS 官方新闻，2026-10-10 核实）
--   aion2g → https://nc.com/                （NCSoft·AION 2 全球版官方新闻，2026-10-10 核实）
--   d4     → https://news.blizzard.com/     （Blizzard·暗黑破坏神4 官方新闻，2026-10-10 核实）
--   wow    → https://wow.blizzard.cn/       （网易·魔兽世界国服官网，2026-10-10 核实）
--
-- 未补：mscw（冒险岛经典世界/CW）——无公开官方公告源，属用户自有练号数据，
--       不编造官方站点。待用户录入真实练号数据后再议。
--
-- ★ 幂等纪律：announcement_sources 有 uuid UNIQUE → INSERT OR IGNORE 天然幂等。
--   本文件重复执行，行数必须不变。
-- ★ 采信纪律：通篇无任何收益数字（日均/时薪/月入）；不收防封方案/私服。

-- ────────────────────────────────────────────────────────────────────────
-- 一、公告源补齐（第二批 8 款）—— uuid UNIQUE，INSERT OR IGNORE 幂等
-- ────────────────────────────────────────────────────────────────────────

-- 大话西游2经典版（网易官方站点）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-dhxy2', id, '大话西游2经典版官网公告',
       'https://xy2.163.com/', 'official_web', 'html_list', 0, 120,
       '网易官方站点（国风回合制 MMORPG）。启用前请确认页面结构是否变化',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='dhxy2';

-- 天下3（网易官方站点）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-tx3', id, '天下3官网公告',
       'https://tx3.163.com/', 'official_web', 'html_list', 0, 120,
       '网易官方站点（山海经玄幻国风旗舰 MMORPG）。启用前请确认页面结构是否变化',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='tx3';

-- 逆水寒 端游（网易官方站点 n.163.com）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-nh', id, '逆水寒端游官网公告',
       'https://n.163.com/', 'official_web', 'html_list', 0, 120,
       '网易官方站点（武侠开放世界 MMO，端游 n.163.com）。启用前请确认页面结构是否变化',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='nh';

-- 剑网3（金山/西山居官方站点 jx3.xoyo.com）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-jx3', id, '剑网3官网公告',
       'https://jx3.xoyo.com/', 'official_web', 'html_list', 0, 120,
       '金山/西山居官方站点（武侠 MMO）。启用前请确认页面结构是否变化',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='jx3';

-- 冒险岛国际服 GMS（Nexon 官方新闻）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-msg', id, '冒险岛国际服(GMS)官方新闻',
       'https://www.nexon.com/maplestory/news', 'official_web', 'html_list', 0, 120,
       'Nexon 官方新闻（Global MapleStory）。启用前请确认页面结构是否变化',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='msg';

-- 永恒之塔2 Steam 全球版（NCSoft 官方新闻）—— 与国服 aion2 区分
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-aion2g', id, '永恒之塔2 全球版官方新闻',
       'https://aion2.plaync.com/', 'official_web', 'html_list', 0, 120,
       'NCSoft 官方站（AION 2 全球版，页面 title=AION 2-NC）。与国服 aion2 区分。启用前请确认页面结构',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='aion2g';

-- 暗黑破坏神4（Blizzard 官方新闻）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-d4', id, '暗黑破坏神4官方新闻',
       'https://news.blizzard.com/', 'official_web', 'html_list', 0, 120,
       'Blizzard 官方新闻（Diablo IV）。启用前请确认页面结构是否变化',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='d4';

-- 魔兽世界 国服（网易官方站点）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-wow', id, '魔兽世界国服官网公告',
       'https://wow.blizzard.cn/', 'official_web', 'html_list', 0, 120,
       '网易官方站点（魔兽世界国服）。启用前请确认页面结构是否变化',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='wow';
