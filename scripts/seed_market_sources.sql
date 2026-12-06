-- 行情源 seed（只预置官方源）
-- ⚠️ 只列【官方】域名：下面的 url 全部抄自 seed_announcement.sql 已写好的官方域名，
--    不自行编造任何新域名，更不出现任何第三方交易平台（dd373/7881/5173/taobao 等 RMT 站）。
--    预置 = 产品背书，所以第三方源一律交给用户自己在界面添加（kind='user_defined'）。
--
-- 默认 enabled=0（默认关闭，绝不自动轮询）。具体行情页路径与选择器未知，
-- 用户须在界面确认 URL 有效、并按页面结构配置选择器后方可启用。

INSERT OR IGNORE INTO market_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, requires_consent, consent_ack,
   interval_min, note, created_at, updated_at)
SELECT 'ms-dnf', id, 'DNF 官方行情',
       'https://dnf.qq.com/', 'official_web', 'html_list', 0, 0, 0, 120,
       '官方站点。行情页路径与选择器需用户自行确认后启用', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='dnf';

INSERT OR IGNORE INTO market_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, requires_consent, consent_ack,
   interval_min, note, created_at, updated_at)
SELECT 'ms-zsx', id, '诛仙世界官方行情',
       'https://zxsj.wanmei.com/', 'official_web', 'html_list', 0, 0, 0, 120,
       '官方站点。行情页路径与选择器需用户自行确认后启用', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='zsx';

INSERT OR IGNORE INTO market_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, requires_consent, consent_ack,
   interval_min, note, created_at, updated_at)
SELECT 'ms-ms', id, '冒险岛怀旧服官方行情',
       'https://mxdc.web.sdo.com/', 'official_web', 'html_list', 0, 0, 0, 120,
       '盛趣官方站点。行情页路径与选择器需用户自行确认后启用', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='ms';

INSERT OR IGNORE INTO market_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, requires_consent, consent_ack,
   interval_min, note, created_at, updated_at)
SELECT 'ms-mhxy', id, '梦幻西游官方行情',
       'https://xyq.163.com/', 'official_web', 'html_list', 0, 0, 0, 120,
       '网易官方站点。行情页路径与选择器需用户自行确认后启用', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='mhxy';

INSERT OR IGNORE INTO market_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, requires_consent, consent_ack,
   interval_min, note, created_at, updated_at)
SELECT 'ms-poe2', id, 'PoE2 官方行情',
       'https://www.pathofexile.com/forum/view-forum/technical-feedback', 'official_web', 'html_list', 0, 0, 0, 120,
       'GGG 官方。注意区分国际服与国服时间（时差）', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='poe2';

-- ✅ 说明：全部默认 disabled（enabled=0）。理由同公告源——页面结构会变，自动抓取可能
--    抓到错误内容或过期页面；必须由用户在界面确认 URL 与选择器有效后再启用。
--    第三方交易平台源不在此预置，避免产品背书；用户可自建 user_defined 源并勾选知情同意。
