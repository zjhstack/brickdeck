-- ════════════════════════════════════════════════════════════════════════
-- v4.69.x 联网核实入库：官方资料片 / 上线日历补齐（game_events）
-- 核实日期：2026-10-13
-- ════════════════════════════════════════════════════════════════════════
--
-- 来源：《BrickDeck_15款非实玩游戏调研报告_2026-10-12》落地建议 #4
--   「把官方资料片/赛事日历录入 game_events」。
--
-- 本轮新增 3 行（全部 🟢 官方公告，无一条推测值）：
--   ① tli   SS14「塔罗斯的困兽」赛季开启 2026-10-16 10:00（全球同步）
--   ② mscw  MapleStory Classic World Grand Launch 2026-10-22 02:00 北京
--           （= 官方公布的 2026-10-21 11:00 PDT）
--   ③ poe2  《流放之路：降临》（PoE2 国服）转免 + 1.0 完整版 2026-12-18
--
-- 不在本文件补的（避免重复登记，库里已有）：
--   · jx3《苍生铸世》公测 2026-10-29 12:00 —— game_events id=7 已存在
--   · PoE2 国际服 1.0（0.5.5 赛季结束）2026-12-11 —— id=1 已存在
--
-- ★ 幂等纪律：
--   · game_events 无 UNIQUE 约束 → 一律 WHERE NOT EXISTS(name=...) 守卫，只追加不覆盖。
--   · 本文件重复执行两次，行数必须不变。
--
-- ★ 采信纪律：
--   · 三条来源均为官方一手（官网 / Nexon 官方 FAQ / 腾讯官网官方号视频）。
--   · 官方仅公布日期的（PoE2 国服转免），start_at 落在当日 00:00 北京并在名称外以注释说明，
--     不编造具体时刻。
--   · 通篇无任何收益数字；卖游戏币的站连定性结论也不引。
--
-- 时间戳为北京时间毫秒 epoch（换算模型经库内 3 个既有锚点反向校验一致）：
--   2026-09-30 00:00 北京 = 1790697600000
--   2026-10-05 21:00 北京 = 1791205200000
--   2026-10-29 12:00 北京 = 1793246400000
-- ────────────────────────────────────────────────────────────────────────

-- 一、火炬之光：无限 SS14「塔罗斯的困兽」赛季开启（全球同步 10:00）
-- 来源：🟢 国服官网赛季页 torchlight.xd.cn/ss14pn/「全新赛季『塔罗斯的困兽』
--   将于 10 月 16 日 10:00 全球同步开启」；TapTap 官方动态同文确认。
--   （英文站/韩媒 Inven Global 转述为 11:00，以国服官网中文公告为准。）
INSERT INTO game_events
  (uuid, game_id, event_type, name, start_at, end_at, claim_end_at, client_version,
   confidence, source_url, remind_json, source_type, created_at)
SELECT 'ev-tli-ss14', (SELECT id FROM games WHERE code='tli'), 'season_start',
       '火炬之光：无限 SS14「塔罗斯的困兽」赛季开启（全球同步 10:00；新英雄时空见证者·尤加 / 新玩法异界抓捕 / 追随者系统）',
       1792116000000, NULL, NULL, 'SS14',
       'confirmed',
       'https://torchlight.xd.cn/ss14pn/',
       NULL, 'official', strftime('%s','now')*1000
WHERE NOT EXISTS (
  SELECT 1 FROM game_events WHERE game_id=(SELECT id FROM games WHERE code='tli')
    AND name='火炬之光：无限 SS14「塔罗斯的困兽」赛季开启（全球同步 10:00；新英雄时空见证者·尤加 / 新玩法异界抓捕 / 追随者系统）'
);

-- 二、MapleStory Classic World 全球正式上线（Grand Launch）
-- 来源：🟢 Nexon 官方 FAQ nexon.com/maplestory/news/general/45385
--   「Grand Launch will begin on Wednesday, October 21, 2026 at 11:00 AM PDT」
--   = 北京时间 2026-10-22 02:00（PDT=UTC-7，UTC 18:00，+8h）。
--   同页确认：创始人抢先资格（10-06）角色与进度保留至 Grand Launch；NX 与 MapleStory 互通，
--   IGN / MVP / Challenger World 不互通；封禁双游戏联动。
INSERT INTO game_events
  (uuid, game_id, event_type, name, start_at, end_at, claim_end_at, client_version,
   confidence, source_url, remind_json, source_type, created_at)
SELECT 'ev-mscw-grandlaunch', (SELECT id FROM games WHERE code='mscw'), 'launch',
       'MapleStory Classic World 全球正式上线（Grand Launch；Nexon Launcher / Steam；Founder''s Access 进度保留，IGN 与 MapleStory 不互通）',
       1792605600000, NULL, NULL, NULL,
       'confirmed',
       'https://www.nexon.com/maplestory/news/general/45385',
       NULL, 'official', strftime('%s','now')*1000
WHERE NOT EXISTS (
  SELECT 1 FROM game_events WHERE game_id=(SELECT id FROM games WHERE code='mscw')
    AND name='MapleStory Classic World 全球正式上线（Grand Launch；Nexon Launcher / Steam；Founder''s Access 进度保留，IGN 与 MapleStory 不互通）'
);

-- 三、《流放之路：降临》（PoE2 国服）转免 + 1.0 完整版上线
-- 来源：🟢 腾讯官网官方号视频（poe.qq.com 站内聚合页）
--   「《流放之路:降临》国服转免定档12月18日,全新职业揭秘抢先看!」2026-08-26 发布；
--   🔵 佐证：新浪财经转 IT之家 2026-08-27（科隆展开幕夜官宣，国服 12-18 转免并上线 1.0 完整版、
--   新职业决斗者；仅登陆 WeGame 不上 Steam）。
--   ★ 官方仅公布日期，未公布具体时刻 → start_at 取 2026-12-18 00:00 北京，不编造时刻。
INSERT INTO game_events
  (uuid, game_id, event_type, name, start_at, end_at, claim_end_at, client_version,
   confidence, source_url, remind_json, source_type, created_at)
SELECT 'ev-poe2-cn-f2p', (SELECT id FROM games WHERE code='poe2'), 'launch',
       '《流放之路：降临》（PoE2 国服）转免并上线 1.0 完整版（新职业：决斗者；仅 WeGame；官方仅公布日期）',
       1797523200000, NULL, NULL, '1.0',
       'confirmed',
       'https://poe.qq.com/webplat/info/news_version3/22557/22558/22604/m14525/202205/915509.shtml',
       NULL, 'official', strftime('%s','now')*1000
WHERE NOT EXISTS (
  SELECT 1 FROM game_events WHERE game_id=(SELECT id FROM games WHERE code='poe2')
    AND name='《流放之路：降临》（PoE2 国服）转免并上线 1.0 完整版（新职业：决斗者；仅 WeGame；官方仅公布日期）'
);
