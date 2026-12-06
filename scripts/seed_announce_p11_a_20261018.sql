-- ════════════════════════════════════════════════════════════════════
-- v4.82.0 P1-1 批次一：DNF + 流放之路2（PoE2）官网公告源启用
-- 核实日期：2026-10-18（curl 只读实抓，UA=桌面浏览器，纯 GET，不登录不留言）
-- ════════════════════════════════════════════════════════════════════
--
-- ★ 为什么是 UPDATE 而不是 INSERT OR IGNORE：
--   两款的行（uuid='as-dnf' / 'as-poe2'）在老库里早已存在（seed_announcement.sql
--   播种），INSERT OR IGNORE 对已存在行完全空转，选择器永远配不进去
--   （v4.79.0 zsx 公告源同款坑）。要改已存在的行只能显式 UPDATE。
--
-- ★ 幂等与「尊重用户改动」纪律（比 zsx 先例多一道守卫）：
--   WHERE 同时要求 ① 旧 URL ② 选择器仍为 NULL ③ 当前停用 ④ updated_at = created_at。
--   第 ④ 条是关键增量：界面切换启用会写 updated_at（ipc/announcement.rs:116），
--   所以「用户手动停用过的源」ua≠ca，守卫必然不命中 —— 绝不把用户亲手停用的源
--   重新打开，也不覆盖用户自己配过的选择器。跑完后 url/选择器已变，重复执行不命中。
--
-- ★ 字符集（v4.82.0 同批修的引擎能力，本种子是第一个受益者）：
--   两款页面都是 GBK，且 HTTP 响应头只有 text/html 不带 charset（页面内才有
--   <meta charset="gbk">）。reqwest 的 .text() 只认响应头 → 旧行为会把中文标题
--   解成 U+FFFD 乱码。v4.82.0 在 market::do_fetch 加了「HTTP 头 → meta 嗅探 →
--   默认 UTF-8」三级回退（decode_body，6 条回归单测），这两款才能正确启用。
--
-- ★ 边界：启用只产生**候选**公告；game_events 仍必须用户点确认才写入。
-- ⚠️ 选择器是 2026-10-18 的快照。页面改版后抓取会如实报 empty/error（不伪装），
--    用户在界面看到即可停用并复核结构。
-- ────────────────────────────────────────────────────────────────────────

-- 一、DNF（dnf.qq.com，腾讯 webplat 新闻系统，498=公告频道 / 496=新闻频道）
--
-- 实测结构（2026-10-18，30 条/页，UTF-8）：
--   <a href="/webplat/info/news_version3/119/495/498/m21449/202610/992231.shtml"
--      target="_blank" class="newslist-link">
--     <span class="newslist-image">…</span>
--     <p class="newslist-info">
--       <span class="newslist-text">
--         <span class="newslist-time">2026-10-17</span>
--         <span class="newslist-tag">公告</span>
--       </span>
--       <span class="newslist-tit">米歇尔攻坚战审判模式排名竞逐活动提示</span>
--     </p>
--   </a>
-- · URL 必须指到 498 频道（公告）；496 是新闻，混进来会稀释维护公告。
-- · 日期取可见的 newslist-time（ISO 全串，parse_dt 分支①），不从 URL 猜。
-- · 链接为相对路径，落库原样保存（与 zsx/lom 源同 precedent）。
UPDATE announcement_sources
   SET url='https://dnf.qq.com/webplat/info/news_version3/119/495/498/m23006/list_1.shtml',
       list_selector='(?s)(<a href="/webplat/info/news_version3/119/495/498/m21449/[^"]*"[^>]*class="newslist-link">.*?</a>)',
       title_selector='newslist-tit[^>]*>([^<]+)<',
       link_selector='href="(/webplat/info/news_version3/119/495/498/m21449/[^"]+)"',
       date_selector='newslist-time[^>]*>([^<]+)<',
       enabled=1,
       note='2026-10-18 实测：腾讯 webplat 新闻系统，URL 指向 498 公告频道（496 是新闻频道，不采用）。条目为 <a class="newslist-link"> 整块，标题在 span.newslist-tit，日期在 span.newslist-time（ISO 全串）。链接相对路径原样入库。若抓取报 empty/error 请停用并复核页面结构',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-dnf'
   AND url='https://dnf.qq.com/'
   AND list_selector IS NULL
   AND enabled=0
   AND updated_at = created_at;

-- 二、流放之路2 国服（poe2.qq.com，腾讯 webplat 新闻系统，61920=公告频道）
--
-- 实测结构（2026-10-18，GBK，13KB 服务端渲染）：
--   <a href="/webplat/info/news_version3/61550/61917/61920/m22868/list_1.shtml">【公告】</a>
--   <a class="data" href="/webplat/info/news_version3/61550/61917/61920/m22869/202610/991972.shtml"
--      target="_blank">【周年庆巅峰挑战】10月12日停服更新公告</a>
--   <span>2026-10-10</span>
-- · URL 必须指到 61920 公告频道；旧 URL（pathofexile.com 论坛 technical-feedback）
--   根本不存在（404），本种子一并修正。
-- · 日期在锚点后的 <span> 里（发布日；标题里的「10月12日」是停服日，不是发布日，
--   两者差 2 天，published_at 必须取发布日）。
-- · 条目块 = 锚点 + 紧随的 span（日期不在锚点内部，块必须一起圈住）。
UPDATE announcement_sources
   SET url='https://poe2.qq.com/webplat/info/news_version3/61550/61917/61920/m22868/list_1.shtml',
       list_selector='(?s)(<a class="data" href="/webplat/info/news_version3/61550/61917/61920/m22869/[^"]*"[^>]*>[^<]*</a>\s*<span>[^<]*</span>)',
       title_selector='class="data"[^>]*>([^<]+)<',
       link_selector='href="(/webplat/info/news_version3/61550/61917/61920/m22869/[^"]+)"',
       date_selector='<span>([^<]+)</span>',
       enabled=1,
       note='2026-10-18 实测：腾讯 webplat 新闻系统（61920=公告频道）。旧 URL 指向不存在的国际服论坛页（404），本种子修正为国服官网公告频道。条目为 a.data 锚点 + 紧随的 span（发布日在 span 里；标题中的停服日不是发布日）。页面 GBK、响应头不带 charset，靠 v4.82.0 的 meta 嗅探解码。若抓取报 empty/error 请停用并复核页面结构',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-poe2'
   AND url='https://www.pathofexile.com/forum/view-forum/technical-feedback'
   AND list_selector IS NULL
   AND enabled=0
   AND updated_at = created_at;
