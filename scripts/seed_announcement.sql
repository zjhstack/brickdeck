-- 官方公告源 seed
-- ⚠️ 只列【官方】域名。第三方交易平台一律不列（合规 + 数据不可靠）。
--    默认 enabled=0：用户需自行确认 URL 有效后在界面启用，避免抓到错误页面。

INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-dnf',  id, 'DNF 官网公告',
       'https://dnf.qq.com/', 'official_web', 'html_list', 0, 120,
       '官方站点。启用前请确认页面结构是否变化', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='dnf';

INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-zsx',  id, '诛仙世界官网公告',
       'https://zxsj.wanmei.com/', 'official_web', 'html_list', 0, 120,
       '官方站点。启用前请确认页面结构是否变化', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='zsx';

INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-ms',  id, '冒险岛怀旧服官网公告',
       'https://mxdc.web.sdo.com/', 'official_web', 'html_list', 0, 120,
       '盛趣官方站点。启用前请确认页面结构是否变化', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='ms';

INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-mhxy', id, '梦幻西游电脑版官网',
       'https://xyq.163.com/', 'official_web', 'html_list', 0, 120,
       '网易官方站点。启用前请确认页面结构是否变化', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='mhxy';

INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-poe2', id, 'PoE2 官方新闻',
       'https://www.pathofexile.com/forum/view-forum/technical-feedback', 'official_web', 'html_list', 0, 120,
       'GGG 官方。注意区分国际服与国服时间（时差）', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='poe2';

-- ✅ v4.74.1 起：wowf/ro3/lom/bdo/la 5 个新游公告源已移至
--    seed_announcement_v4741.sql（无条件执行 + 实测选择器）。
--    留在这里会被 is_empty 门控挡住 —— 老库已有 16 行时整段跳过，新源永远落不了地。

-- ✅ 说明：全部默认 disabled。原因：
--    页面结构会变，自动抓取可能抓到错误内容或过期页面。
--    必须由用户在界面确认 URL 与选择器有效后再启用。
