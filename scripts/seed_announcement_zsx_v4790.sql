-- ════════════════════════════════════════════════════════════════════════
-- v4.79.0：诛仙世界（zsx）官网公告源启用（P0-1：用户唯一在玩的游戏先接通）
-- 核实日期：2026-10-18（curl 只读实抓，UA=桌面浏览器，纯 GET，不登录不留言）
-- ════════════════════════════════════════════════════════════════════════
--
-- ★ 为什么是 UPDATE 而不是 INSERT OR IGNORE：
--   zsx 行（uuid='as-zsx'）在老库里**早已存在**——seed_announcement.sql 播种、
--   seed_announce_20261011.sql 修过 URL（zxsj.qq.com → zxsj.wanmei.com）。
--   INSERT OR IGNORE 对已存在行完全空转，选择器永远配不进去（v4.74.0 同款坑：
--   门控/幂等键让新数据静默缺失）。要改已存在的行只能显式 UPDATE。
--
-- ★ 幂等纪律（与 seed_announce_20261011.sql 同一套）：
--   WHERE 同时要求「旧 URL + 选择器为 NULL + 当前停用」四个条件全部命中才改。
--   跑完后 url 变成 /main.html → 守卫第二次必然不命中，重复执行结果一致。
--   用户若在界面停用过本源（enabled=0 且选择器仍是 NULL），守卫同样不命中——
--   **绝不把用户亲手停用的源重新打开**；用户若自己配过选择器，也不被覆盖。
--
-- ★ 实测结论（2026-10-18，zxsj.wanmei.com/main.html，41KB 服务端渲染）：
--   · 根路径 / 只是 8KB 壳页（JS 加载 main.html），新闻列表不在根路径
--     → URL 必须指向 /main.html，否则抓到的是空壳。
--   · 公告链接形态：<a href="/news/game(?:broad|news)/YYYYMMDD/ID.shtml"
--     target="_blank">标题</a>，共 10 条唯一链接（例行维护公告 + 版本新闻）。
--   · **发布日期只编在 href 的 8 位日期段**，页面无可见日期文本
--     → date_selector 从 href 捕获，靠 parse_dt 新增的紧凑型分支（④）解析。
--   · 同一链接在页面出现两次（隐藏轮播 + 可见列表各一份）→ 落库按
--     external_id（list:{url}）去重，抓取层 MAX_ITEMS_PER_FETCH=10 封顶。
--   · 链接为相对路径，落库原样保存（与 lom 源同 precedent）。
--
-- ★ 边界：启用只产生**候选**公告；game_events 仍必须用户点确认才写入。
-- ⚠️ 选择器是 2026-10-18 的快照。页面改版后抓取会如实报 empty/error（不伪装），
--    用户在界面看到即可停用并复核结构。

UPDATE announcement_sources
   SET url='https://zxsj.wanmei.com/main.html',
       list_selector='(?s)(<a href="/news/game(?:broad|news)/\d{8}/\d+\.shtml"[^>]*>.*?</a>)',
       title_selector='>([^<]+)</a>',
       link_selector='href="(/news/game(?:broad|news)/\d{8}/\d+\.shtml)"',
       date_selector='/(\d{8})/',
       enabled=1,
       note='2026-10-18 实测：main.html 服务端渲染，公告链接为 <a href="/news/game(?:broad|news)/YYYYMMDD/ID.shtml" target="_blank">标题</a>（当时 10 条唯一链接：例行维护公告 + 版本新闻）。发布日期只编在 href 的 8 位日期段，页面无可见日期文本，由 parse_dt 紧凑型分支解析。根路径 / 为 JS 壳页，故 URL 指向 /main.html。同一链接在页面出现两次（隐藏轮播+可见列表），落库按 external_id 去重。若抓取报 empty/error 请停用并复核结构',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='as-zsx'
   AND url='https://zxsj.wanmei.com/'
   AND list_selector IS NULL
   AND enabled=0;
