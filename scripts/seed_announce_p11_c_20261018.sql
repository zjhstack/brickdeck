-- ════════════════════════════════════════════════════════════════════
-- v4.82.0 P1-1 批次三：三款「暂时不可配」公告源的实测结论落账
-- 核实日期：2026-10-18（curl 只读实抓，UA=桌面浏览器，纯 GET，不登录不留言）
-- ════════════════════════════════════════════════════════════════════
--
-- ★ 为什么只改 note、不配选择器、不启用：
--   这三款的官网都**不在服务端渲染的 HTML 里给列表数据**，而公告引擎的
--   html_list 模式就是在响应体上跑正则（announcement.rs extract_html），
--   json_api 模式引擎明确不支持（fetch_source 里明说「不猜」，见该文件约 908 行）。
--   配一个抓不到东西的选择器比不配更糟：用户会看到「启用了但永远无数据」，
--   而真实原因是官方站走 JS/JSON —— 那是界面说谎。故维持 enabled=0，
--   把实测结论写进 note，等引擎真支持 json_api 那天再回来启用。
--
-- ★ 幂等与「尊重用户改动」：WHERE 钉住「note 仍是种子原文」。
--   跑完后 note 已变，重复执行不命中；用户自己改过 note 的不被覆盖。
--   本批**不碰 enabled / 选择器 / url** —— 用户若已手动启用过，保持他的选择。
-- ────────────────────────────────────────────────────────────────────────

-- 一、冒险岛怀旧服（ms，mxdc.web.sdo.com）—— 走 JSON API
--
-- 实测（2026-10-18）：
--   · 根域名 152 字节 JS 跳转到 /web2/index.html；web2 壳页只有
--     home / register / download / gameGuide 四个入口，没有新闻列表页。
--   · 新闻中心在 /web2/newsList.html?CategoryID=8469（最新公告；8468=热门活动，
--     8470=商品促销，无 CategoryID=综合）。但列表页是 JS 空壳：
--     <ul class="news-list"></ul> 由 js/news.js 填充。
--   · 数据源是 JSON API：/web2/Handler/NewsList.ashx?CategoryCode=8469&pageSize=22
--     &pageIndex=0 → 返回 application/json（{"Result":0,"data":{"TotalCount":146,
--     "dataList":[["ID",...],["394354","1","842","8469",...,"10月16日分频道维护公告",
--     ...,"2026-10-16 19:01:15",...],...]}}）—— 公告数据齐全，但引擎不支持 json_api。
UPDATE announcement_sources
   SET note='盛趣官方站点（冒险岛怀旧服）。2026-10-18 实测：新闻列表页 newsList.html?CategoryID=8469 是 JS 空壳（js/news.js 填充），数据走 JSON API Handler/NewsList.ashx（application/json，公告 146 条、标题日期齐全）。公告引擎 html_list 只解析服务端渲染 HTML、json_api 明确不支持（announcement.rs fetch_source 明说不猜）→ 暂时不可配，维持停用。等引擎支持 json_api 后再启用',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-ms'
   AND note='盛趣官方站点。启用前请确认页面结构是否变化';

-- 二、火炬之光：无限（tli，torchlight.xd.cn）—— 走 JSON API
--
-- 实测（2026-10-18）：
--   · 官网新闻不在服务端渲染的 HTML 里，走 JSON API：
--     https://website.xdcdn.net/form/website/torchlight/news_cn.json
--     （zh-cn 分 log / activity 两类；条目链接是 SPA 路由，不是可直接 GET 的文章页）。
--   · 引擎 html_list 模式抓回来的是空壳 → 配了也抓不到；json_api 不支持。
--   · 附注（与公告源无关的已知事实）：赛季制 ARPG，无常驻日常/周常重置。
UPDATE announcement_sources
   SET note='心动网络官方站点（CN）。赛季制 ARPG，无常驻日常/周常重置。2026-10-18 实测：新闻数据走 JSON API website.xdcdn.net/form/website/torchlight/news_cn.json（zh-cn 分 log/activity，条目链接是 SPA 路由），服务端渲染 HTML 里没有列表 → 公告引擎 html_list 抓不到、json_api 明确不支持（announcement.rs fetch_source 明说不猜）→ 暂时不可配，维持停用',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-tli'
   AND note='心动网络官方站点（CN）。赛季制 ARPG，无常驻日常/周常重置；启用前请确认页面结构是否变化';

-- 三、永恒之塔2 国服（aion2，aion2.sdo.com）—— JS 动态渲染
--
-- 实测（2026-10-18）：
--   · news.html 是 JS 空壳，列表由 js/getList.js 动态渲染（接口返回 JSON）。
--   · 引擎 html_list 模式只认服务端渲染的响应体 → 抓回来是空壳，配了也抓不到。
--   · 附注（与公告源无关的已知事实）：全球版 2026-10-05 已上线（Steam/PURPLE），
--     国服未定档 —— 这条不影响公告源定性。
UPDATE announcement_sources
   SET note='盛趣游戏官方站点（国服）。全球版 2026-10-05 已上线（Steam/PURPLE），国服未定档。2026-10-18 实测：news.html 是 JS 空壳（js/getList.js 动态渲染，底层走 JSON 接口），服务端渲染 HTML 里没有列表 → 公告引擎 html_list 抓不到、json_api 明确不支持（announcement.rs fetch_source 明说不猜）→ 暂时不可配，维持停用',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-aion2'
   AND note='盛趣游戏官方站点（国服）。全球版 2026-10-05 已上线（Steam/PURPLE），国服未定档；启用前请确认页面结构';
