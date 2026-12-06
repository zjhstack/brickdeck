-- ✅ v4.74.1：5 款新游（wowf/ro3/lom/bdo/la）官方公告源。
--    从 seed_announcement.sql 拆出独立文件，**必须无条件执行**（见 migrate.rs 的教训记录）：
--    老库里 announcement_sources 已有 16 行，is_empty 门控会整段跳过 seed_announcement.sql，
--    5 个新源的 INSERT OR IGNORE 永远不执行 —— 这正是 v4.74.0 漏掉它们的根因。
--
-- ✅ 2026-10-16 页面结构逐一实测结论（UA=BrickDeck/4.74.0 纯 GET，与抓取引擎同条件）：
--   wowf ✅ 服务端渲染，新闻区 <a class="news-item"> 带 data-href/data-title/data-time，
--           实测抽 4 条唯一公告 → 已配选择器，enabled=1
--   lom  ✅ 服务端渲染，「最新新闻」区 c7-home__announcement-item（标题/日期/链接齐全），
--           实测抽 2 条 → 已配选择器，enabled=1（链接为相对路径 /article/{id}）
--   ro3  ❌ B站游戏页 Nuxt 客户端渲染，静态 HTML 无新闻列表，/news 子页 404 → enabled=0
--   bdo  ❌ bd.qq.com 是 JS 重定向到活动 SPA；新闻经 fillNews 库走
--           apps.game.qq.com/cmc/cross JSON API，引擎明确不支持 json_api → enabled=0
--   la   ❌ lostark.qq.com 主页为活动页；新闻中心 news_list.html 列表同样由
--           apps.game.qq.com/cmc/cross JSON API 驱动 → enabled=0
--
-- ⚠️ 选择器是 2026-10-16 的快照。页面改版后抓取会如实报 empty/error（不伪装），
--    用户在界面看到即可停用并复核结构。

-- wowf：魔兽世界:无限（2026-11-05 全球同步上线）。选择器按实测结构配置。
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min,
   list_selector, title_selector, link_selector, date_selector, note, created_at, updated_at)
SELECT 'as-wowf', id, '魔兽世界:无限 官网新闻',
       'https://wow.blizzard.cn/forever/', 'official_web', 'html_list', 1, 120,
       '(?s)(<a\s[^>]*class="news-item[^"]*"[^>]*>.*?</a>)',
       'data-title="([^"]+)"',
       'href="(https://wow\.blizzard\.cn/news/[^"]+)"',
       'data-time="([^"]+)"',
       '2026-10-16 实测：页面服务端渲染，新闻区为 <a class="news-item"> 结构，data-title/data-time 属性齐全（当时 4 条无限专属公告）。选择器按实测结构配置；专题页可能在 2026-11-05 上线后改版，若抓取报 empty/error 请停用并复核结构',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='wowf';

-- lom：诡秘之主（2026-08-21 公测）。首页「最新新闻」区结构稳定，选择器按实测配置。
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min,
   list_selector, title_selector, link_selector, date_selector, note, created_at, updated_at)
SELECT 'as-lom', id, '诡秘之主 官网新闻',
       'https://lom.sparknexa.com/home', 'official_web', 'html_list', 1, 120,
       '(?s)(<a href="/article/\d+"[^>]*class="c7-home__announcement-item"[^>]*>.*?</a>)',
       'announcement-item-title[^>]*>([^<]+)<',
       'href="(/article/\d+)"',
       'announcement-item-time[^>]*>\s*([0-9]{4}/[0-9]{1,2}/[0-9]{1,2})\s*<',
       '2026-10-16 实测：首页服务端渲染，「最新新闻」区为 c7-home__announcement-item 结构（标题/日期/链接齐全，当时 2 条）。选择器按实测结构配置；条目链接为相对路径 /article/{id}，落库原样保存',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='lom';

-- ro3：仙境传说3。B站游戏页无 SSR 新闻列表 → 保持停用（不伪装成能抓）。
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-ro3', id, '仙境传说3 官网（B站）',
       'https://game.bilibili.com/ro3/', 'official_web', 'html_list', 0, 120,
       '2026-10-16 实测：B站游戏页为 Nuxt 客户端渲染，静态 HTML 无新闻列表（window.__NUXT__ 数据里也无新闻模块），/news 子页 404 → 当前引擎无法解析，保持停用。公测档期未官宣，以官方测试公告为准',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='ro3';

-- bdo：黑色沙漠。新闻走 JSON API，引擎不支持 → 保持停用（纪律：不猜、不伪装）。
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-bdo', id, '黑色沙漠 官网（腾讯）',
       'https://bd.qq.com/', 'official_web', 'html_list', 0, 120,
       '2026-10-16 实测：bd.qq.com 为 JS 重定向到活动 SPA（cp/a20241018hsppz）；新闻列表由 fillNews 库经 apps.game.qq.com/cmc/cross JSON API 驱动，引擎明确不支持 json_api 抓取 → 保持停用',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='bdo';

-- la：命运方舟。新闻中心同样是 JSON API → 保持停用。
INSERT OR IGNORE INTO announcement_sources
  (uuid, game_id, name, url, kind, fetch_mode, enabled, interval_min, note, created_at, updated_at)
SELECT 'as-la', id, '命运方舟 官网',
       'https://lostark.qq.com/', 'official_web', 'html_list', 0, 120,
       '2026-10-16 实测：主页为活动页（a20250925index）；新闻中心 web202304/news_list.html 的列表由 apps.game.qq.com/cmc/cross JSON API 驱动（template {{item.iDocID}} 客户端渲染），引擎不支持 json_api → 保持停用',
       strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='la';
