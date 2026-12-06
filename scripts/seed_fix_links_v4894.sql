-- ════════════════════════════════════════════════════════════════════
-- v4.89.4 全仓体检：源 URL 纠错（两处已入库的错链）
-- 核实日期：2026-10-19（curl 只读 GET，桌面 UA，不登录不留言）
-- ════════════════════════════════════════════════════════════════════
--
-- ★ 发现经过：全仓扫描 SSRF 防护面时顺手核对了源表里的 URL，发现两处错链。
--
--   ① market_sources 的 zsx 行仍是 https://zxsj.qq.com/（错链）。
--      同一个错链在 announcement_sources 早在 v4.79.0（seed_announce_20261011.sql）
--      就修成了 zxsj.wanmei.com，但**行情源这张表当时漏修**——
--      同一份错链在两张表里各活了 8 天，属于「修一半」的典型。
--      实证：curl https://zxsj.qq.com/ 取不到 <title>，页面不存在；
--            curl https://zxsj.wanmei.com/ → 《诛仙世界》官方网站--纯血MMO赛季制新端游 ✅
--
--   ② announcement_sources 的 aion2g 行指向 https://nc.com/（NCSoft 集团根站，
--      全是集团企业新闻，没有《永恒之塔2》内容）。
--      正确是 https://aion2.plaync.com/ —— 实证 <title>AION 2-NC</title> ✅
--
-- ★ 纪律：
--   - 只做**守卫式 UPDATE**（WHERE 同时限定 uuid + 旧值），跑第二遍必然 0 行；
--   - 绝不覆盖用户自己改过的 URL（旧值不匹配就不动）；
--   - 源头种子（seed_announcement.sql / seed_market_sources.sql / seed_announce_20261012.sql）
--     已在同版同步改成正确值，新装用户不会再遇到。
-- ────────────────────────────────────────────────────────────────────────

-- 一、诛仙世界行情源：错链 → 完美世界官方站
UPDATE market_sources
   SET url='https://zxsj.wanmei.com/',
       note='完美世界官方站点。行情页路径与选择器需用户自行确认后启用（v4.89.4 纠错：原 zxsj.qq.com 查无官方页）',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='ms-zsx' AND url='https://zxsj.qq.com/';

-- 二、永恒之塔2 全球版公告源：集团根站 → AION 2 官方站
UPDATE announcement_sources
   SET url='https://aion2.plaync.com/',
       note='NCSoft 官方站（AION 2 全球版，title=AION 2-NC）。与国服 aion2 区分。启用前请确认页面结构（v4.89.4 纠错：原 nc.com 为集团根站，无本作内容）',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-aion2g' AND url='https://nc.com/';

-- 三、诛仙世界公告源：兜底（v4.79.0 已修，这里只补没被那轮覆盖到的库）
UPDATE announcement_sources
   SET url='https://zxsj.wanmei.com/',
       note='完美世界官方站点。启用前请确认页面结构是否变化（v4.89.4 纠错：原 zxsj.qq.com 查无官方页）',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-zsx' AND url='https://zxsj.qq.com/';
