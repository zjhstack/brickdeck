-- ════════════════════════════════════════════════════════════════════════
-- v4.60.x 联网核实入库：官方公告源补齐 + 永恒之塔2 全球上线事件确认
-- 核实日期：2026-10-11
-- ════════════════════════════════════════════════════════════════════════
--
-- 本轮要补的「真缺口」（对照 2026-09-27 那轮：当时 2 款游戏公告源还没补、aion2 还没开服）：
--   ① announcement_sources 缺 tli / aion2 两条（其余 5 款已在 seed_announcement.sql）。
--   ② aion2 全球版 2026-10-05 已上线（核实日 2026-09-27 预测「还有 8 天」→ 现已发生）。
--   ③ 顺手修一个已入库的错误：zsx 公告源 URL 写成了 zxsj.qq.com，
--      真实端游官网是 zxsj.wanmei.com（完美世界）；qq.com 那条查无官方页。
--   ④ 把 2026-09-27 那轮「aion2 全球版」game_updates 行的 confidence 由 unconfirmed 升到
--      confirmed，并补上 🟢 官方来源 URL（原来只有 🔵 mmos.com 转述 NCSoft）。
--
-- ★ 幂等纪律：
--   · announcement_sources 有 uuid UNIQUE → INSERT OR IGNORE 天然幂等。
--   · game_events / game_updates 无 UNIQUE → 一律 WHERE NOT EXISTS(title=...) 守卫，只追加不覆盖。
--   · 两条 UPDATE 都带「只在原值匹配时才改」的 WHERE，重复执行结果一致。
--   · 本文件重复执行两次，行数必须不变。
--
-- ★ 采信纪律：通篇无任何收益数字；卖游戏币的站连定性结论也不引。

-- ────────────────────────────────────────────────────────────────────────
-- 一、公告源补齐（tli / aion2）—— uuid UNIQUE，INSERT OR IGNORE 幂等
-- ────────────────────────────────────────────────────────────────────────

-- 火炬之光：无限（心动网络官方 CN 站）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-tli', id, '火炬之光：无限官网公告',
       'https://torchlight.xd.cn/', 'official_web', 'html_list', 0, 120,
       '心动网络官方站点（CN）。赛季制 ARPG，无常驻日常/周常重置；启用前请确认页面结构是否变化',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='tli';

-- 永恒之塔2 国服（盛趣游戏官方站）
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-aion2', id, '永恒之塔2 国服官网公告',
       'https://aion2.sdo.com/', 'official_web', 'html_list', 0, 120,
       '盛趣游戏官方站点（国服）。全球版 2026-10-05 已上线（Steam/PURPLE），国服未定档；启用前请确认页面结构',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='aion2';

-- ────────────────────────────────────────────────────────────────────────
-- 二、永恒之塔2 全球版上线事件（已发生，🟢 官方确认）
-- ────────────────────────────────────────────────────────────────────────

-- 抢先体验（创始人礼包）2026-09-30
INSERT INTO game_events
  (uuid, game_id, event_type, name, start_at, end_at, claim_end_at, client_version,
   confidence, source_url, remind_json, created_at)
SELECT 'ev-aion2-ea', (SELECT id FROM games WHERE code='aion2'), 'milestone',
       'AION 2 全球版抢先体验开启（创始人礼包）',
       1790697600000, NULL, NULL, NULL,
       'confirmed',
       'https://www.nc.com/newsroom/news/articles/?articleId=6ac39f50fa34c1011d627aa7&boardLanguage=en',
       NULL, strftime('%s','now')*1000
WHERE NOT EXISTS (
  SELECT 1 FROM game_events WHERE game_id=(SELECT id FROM games WHERE code='aion2')
    AND name='AION 2 全球版抢先体验开启（创始人礼包）'
);

-- 全球免费上线 2026-10-05（精确时刻为第三方报道约北京时间 21:00，官方仅公布日期）
INSERT INTO game_events
  (uuid, game_id, event_type, name, start_at, end_at, claim_end_at, client_version,
   confidence, source_url, remind_json, created_at)
SELECT 'ev-aion2-launch', (SELECT id FROM games WHERE code='aion2'), 'launch',
       'AION 2 全球版上线（Steam / PURPLE，免费）',
       1791205200000, NULL, NULL, NULL,
       'confirmed',
       'https://www.nc.com/newsroom/news/articles/?articleId=6ac39f50fa34c1011d627aa7&boardLanguage=en',
       NULL, strftime('%s','now')*1000
WHERE NOT EXISTS (
  SELECT 1 FROM game_events WHERE game_id=(SELECT id FROM games WHERE code='aion2')
    AND name='AION 2 全球版上线（Steam / PURPLE，免费）'
);

-- ────────────────────────────────────────────────────────────────────────
-- 三、修一个已入库的错误：zsx 公告源 URL（zxsj.qq.com → zxsj.wanmei.com）
-- ────────────────────────────────────────────────────────────────────────
-- 核实（2026-10-11，官方站 zxsj.wanmei.com 为《诛仙世界》端游官网，由完美世界运营；
-- zxsj.qq.com 查无官方页）。仅在原值匹配时才改，幂等。
UPDATE announcement_sources
   SET url='https://zxsj.wanmei.com/',
       note='完美世界官方站点（端游）。启用前请确认页面结构是否变化',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-zsx' AND url='https://zxsj.qq.com/';

-- ────────────────────────────────────────────────────────────────────────
-- 四、把 2026-09-27 那轮「aion2 全球版」行的置信度 unconfirmed → confirmed，补官方来源
-- ────────────────────────────────────────────────────────────────────────
-- 仅当仍是 unconfirmed 时才升级（用户若已改过则不动）。来源换成 🟢 NCSoft 官方新闻室。
UPDATE game_updates
   SET confidence='confirmed',
       source_type='official',
       source_url='https://www.nc.com/newsroom/news/articles/?articleId=6ac39f50fa34c1011d627aa7&boardLanguage=en',
       body=body || '\n\n【2026-10-11 复核升级】全球版已于 2026-10-05 正式上线（🟢 NCSoft 官方新闻室确认），本条置信度由 unconfirmed 升为 confirmed。'
 WHERE game_id=(SELECT id FROM games WHERE code='aion2')
   AND title='永恒之塔2 全球版 2026-10-05 免费上线（Steam / PURPLE）'
   AND confidence='unconfirmed';
