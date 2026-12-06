-- ════════════════════════════════════════════════════════════════════
-- v4.82.0 P1-1 批次二：魔兽世界国服 + 梦幻西游 + 大话西游2 + 天下3 公告源启用
-- 核实日期：2026-10-18（curl 只读实抓，UA=桌面浏览器，纯 GET，不登录不留言）
-- ════════════════════════════════════════════════════════════════════
--
-- ★ 幂等与「尊重用户改动」纪律同批次一（as-dnf / as-poe2 头部注释）：
--   WHERE 同时钉住 ① 旧 URL ② 选择器为 NULL ③ 当前停用 ④ updated_at = created_at。
--   第 ④ 条保证用户手动停用过的源（界面切换会写 updated_at）绝不被重新打开。
--
-- ★ 字符集：mhxy / dhxy2 / tx3 三个网易站都是 GBK 且响应头不带 charset，
--   靠 v4.82.0 的 decode_body「HTTP 头 → <meta> 嗅探 → 默认 UTF-8」三级回退解码。
--   wow 是 UTF-8，不涉及。
--
-- ★ 边界：启用只产生**候选**公告；game_events 仍必须用户点确认才写入。
-- ⚠️ 选择器是 2026-10-18 的快照。页面改版后抓取会如实报 empty/error（不伪装），
--    用户在界面看到即可停用并复核结构。
-- ────────────────────────────────────────────────────────────────────────

-- 一、魔兽世界 国服（wow.blizzard.cn/news/，网易代理，UTF-8）
--
-- 实测结构（2026-10-18，Pane-list 区）：
--   <a href="https://wow.blizzard.cn/news/20261016/40565_1316835.html">
--     <div class="br-top"></div>
--     <div class="list-item">
--       <div class="list-img">…</div>
--       <div class="list-content">
--         <div class="list-title">10月16日"至暗之夜"第二赛季PvE处罚公告</div>
--         <div class="list-desc">…</div>
--         <div class="list-time" data-time="2026-10-16" data-timestamp="1792132320000"></div>
--       </div>
--     </div>
--     <div class="br-bottom"></div>
--   </a>
-- · 条目正则用 <div class="br-top"></div> 锚定：页面顶部 banner 区也有
--   wow.blizzard.cn/news/ 链接，但那是空锚点（无 br-top、无标题），不锚定会把
--   整页 <title> 当标题抓出一堆重复条目。
-- · 日期取 data-time 属性（ISO 全串，parse_dt 分支①）；链接为绝对路径。
UPDATE announcement_sources
   SET url='https://wow.blizzard.cn/news/',
       list_selector='(?s)(<a href="https://wow\.blizzard\.cn/news/[^"]+">\s*<div class="br-top"></div>.*?</a>)',
       title_selector='list-title[^>]*>([^<]+)<',
       link_selector='href="(https://wow\.blizzard\.cn/news/[^"]+)"',
       date_selector='data-time="([^"]+)"',
       enabled=1,
       note='2026-10-18 实测：国服官网新闻列表页（Pane-list 区）。条目正则以 br-top 锚定，避开顶部 banner 的空锚点。标题在 div.list-title，日期在 div.list-time 的 data-time 属性（ISO）。若抓取报 empty/error 请停用并复核页面结构',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-wow'
   AND url='https://wow.blizzard.cn/'
   AND list_selector IS NULL
   AND enabled=0
   AND updated_at = created_at;

-- 二、梦幻西游电脑版（xyq.163.com/news/update/ 维护公告页，GBK）
--
-- 实测结构（2026-10-18，维护公告页，非综合新闻页）：
--   <li class="list">
--     <a href="//xyq.163.com/wh/20261009/4907_1316127.html" target="_blank"
--        title="2026年10月13日定期维护公告：云游道人再临三界">
--       <div class="pic">…</div>
--       <div class="channnel-title">
--         <span class="sChannel">维护</span>
--         <span class="sTitle">2026年10月13日定期维护公告：云游道人再临三界</span>
--         <span class="time">10/12</span>
--       </div>
--       <div class="desc">亲爱的玩家朋友：…</div>
--     </a>
--   </li>
-- · URL 指 /news/update/（维护公告页）：综合新闻页 /news/ 是资讯流，维护公告
--   才对周期重置有价值，且两页结构不同（update 页有 sChannel=维护）。
-- · 日期取可见 span.time「10/12」（发布日，比标题里的维护日 10/13 早一天）。
--   页面无带年份的发布日 → 走 parse_dt 短日期分支（按当前年推断 + 跨年修正）。
--   ⚠️ 已知限制：1 月抓 12 月条目会被推成明年（引擎短日期分支的既定行为，
--     页面里确实没有年份可抓，不猜）。
-- · 链接为协议相对路径（//xyq.163.com/…），落库原样保存（zsx/lom 同 precedent）。
UPDATE announcement_sources
   SET url='https://xyq.163.com/news/update/',
       list_selector='(?s)(<a href="//xyq\.163\.com/wh/\d{8}/[^"]*"[^>]*>.*?</a>)',
       title_selector='sTitle[^>]*>([^<]+)<',
       link_selector='href="(//xyq\.163\.com/wh/\d{8}/[^"]+)"',
       date_selector='class="time"[^>]*>([^<]+)<',
       enabled=1,
       note='2026-10-18 实测：官网维护公告页 /news/update/（综合新闻页不采用，维护公告才对周期重置有价值）。标题在 span.sTitle，日期在 span.time（短日期发布日，比标题维护日早一天；1 月抓 12 月条目会被推成明年——页面无年份可抓，引擎短日期分支既定行为）。链接协议相对路径原样入库。页面 GBK，靠 v4.82.0 meta 嗅探解码。若抓取报 empty/error 请停用并复核页面结构',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-mhxy'
   AND url='https://xyq.163.com/'
   AND list_selector IS NULL
   AND enabled=0
   AND updated_at = created_at;

-- 三、大话西游2经典版（xy2.163.com/news/，GBK）
--
-- 实测结构（2026-10-18，40 条新闻 li + 4 个导航 li）：
--   <li>
--     <span class="time">
--       2026/10/18
--     </span>
--     <a href="//xy2.163.com/news/news/20261018/15205_1316915.html" target="_blank">
--       [新闻] 霜凝剑刃志高昂！158届比武大会十六强出炉
--     </a>
--   </li>
--   公告条目同构，链接走 notice 路径：
--   <a href="//xy2.163.com/news/notice/20261013/15207_1316484.html">[公告] 2026年10月15日停机维护公告</a>
-- · 条目块必须圈住整个 <li>：日期 span 在锚点**外面**（兄弟节点），只圈锚点
--   会丢日期。
-- · 条目正则要求 li 里必须带 time span：页面另有 4 个导航 li（口袋版/账号注册/
--   账号充值/头部 link 误匹配）没有 time，被自然排除 —— 不写这条约束它们会以
--   「无标题条目」混进来。
-- · news（新闻）与 notice（公告）两类链接都抓；日期取可见 time（ISO 带斜杠，
--   parse_dt 分支①）。个别公告 URL 8 位段比显示日期早 1 天（创建日 vs 发布日），
--   以显示日期为准。
UPDATE announcement_sources
   SET url='https://xy2.163.com/news/',
       list_selector='(?s)(<li>\s*<span class="time">\s*\d{4}/\d{1,2}/\d{1,2}\s*</span>\s*<a href="//xy2\.163\.com/news/(?:news|notice)/\d{8}/[^"]*"[^>]*>[^<]*</a>\s*</li>)',
       title_selector='>([^<]+)</a>',
       link_selector='href="(//xy2\.163\.com/news/(?:news|notice)/\d{8}/[^"]+)"',
       date_selector='class="time"[^>]*>([^<]+)<',
       enabled=1,
       note='2026-10-18 实测：官网新闻列表页。条目块圈整个 li（日期 span 在锚点外面，只圈锚点会丢日期）；条目正则要求 li 带 time span，页面 4 个无 time 的导航 li 因此被自然排除。news/notice 两类链接都抓。日期取可见 time（ISO 带斜杠）；URL 8 位段有时比显示日期早 1 天（创建日），以显示为准。链接协议相对路径原样入库。页面 GBK，靠 v4.82.0 meta 嗅探解码。若抓取报 empty/error 请停用并复核页面结构',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-dhxy2'
   AND url='https://xy2.163.com/'
   AND list_selector IS NULL
   AND enabled=0
   AND updated_at = created_at;

-- 四、天下3（tx3.163.com/news/update/ 维护公告页，GBK）
--
-- 实测结构（2026-10-18，维护公告页；official/index.html 是综合新闻，不采用）：
--   <div class="cont1_boxZLi">
--     <a href="//tx3.163.com/news/20261013/9399_1316502.html"
--        title="《天下3》10月14日更新公告（版本2.0.1560）" target="_blank">
--       <!-- <h2>公告</h2> -->
--       <span class="date"><span class="year">2026</span>/10/13</span>
--       <h4>《天下3》10月14日更新公告（版本2.0.1560）</h4>
--       <!-- <p>…</p> -->
--       <p>　　前往查看更新内容详解</p>
--       <div class="getKind" style="display: none;">公告</div>
--     </a>
--   </div>
--   页底另有 6 条同域裸文本链接（展会新闻，无 h4）：
--   <a href="//tx3.163.com/news/20260922/9383_1314496.html">【国庆六城展会】昆明WACGW…</a>
-- · 标题选择器双形态（h4 / 裸锚文本）：页底那批没有 h4，单形态会漏。
-- · 日期从 URL 8 位段取：可见日期被 <span class="year"> 拆成两段
--   （2026 与 /10/13 分离），单组捕获拼不回来（cap 只取组 1 且 strip_tags 会把
--   标签换成空格）；实测 URL 8 位段与可见日期一致，故走 URL 派生（zsx 先例）。
UPDATE announcement_sources
   SET url='https://tx3.163.com/news/update/index.html',
       list_selector='(?s)(<a href="//tx3\.163\.com/news/\d{8}/[^"]*"[^>]*>.*?</a>)',
       title_selector='(?:<h4[^>]*>|>)([^<]+)</(?:h4[^>]*|a)>',
       link_selector='href="(//tx3\.163\.com/news/\d{8}/[^"]+)"',
       date_selector='/(\d{8})/',
       enabled=1,
       note='2026-10-18 实测：官网维护公告页 /news/update/（official/index.html 综合新闻不采用）。标题选择器双形态：正文条目在 h4 里，页底 6 条展会新闻是裸文本链接（无 h4），单形态会漏。日期从 URL 8 位段派生（可见日期被 span.year 拆两段、单组捕获拼不回来；实测 URL 日期与可见一致）。链接协议相对路径原样入库。页面 GBK，靠 v4.82.0 meta 嗅探解码。若抓取报 empty/error 请停用并复核页面结构',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-tx3'
   AND url='https://tx3.163.com/'
   AND list_selector IS NULL
   AND enabled=0
   AND updated_at = created_at;
