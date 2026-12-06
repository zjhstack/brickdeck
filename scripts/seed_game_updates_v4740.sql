-- 游戏更新记录种子：v4.74.0 新增（2026-10-16 调研核实）
-- ══════════════════════════════════════════════════
-- ★ 与 seed_game_updates.sql 历史条目的区别：本文件每条的 source_url 都是
--   2026-10-16 实际抓取核实过的官方页面，故按真源分级标 official；
--   announced_at 只在官方页面自报日期时填写，未自报日期的一律 NULL（不编日期）。
-- ★ 幂等：game_updates **无 UNIQUE 约束**（idx 全是非唯一索引），INSERT OR IGNORE
--   无法按 title 去重 —— v4.74.0 初版就是裸 INSERT OR IGNORE，结果**每次启动都重插 8 行**
--   （v4.74.1 在真库发现：8 条标题各出现 3 份）。故每条都必须带
--   `AND NOT EXISTS (game_id + title)` 守卫（与 seed_guides_v4740.sql 同 pattern）。
--   这条铁律 DEVLOG 一百二十七 §4 早有记载，本文件初版漏执行 —— 教训：
--   **文档里的铁律不等于种子里的守卫，写完必须有一条「跑两次行数不变」的测试兜底。**
-- ★ 本文件内容只进 game_updates 展示层，不碰角色/打卡/账本。

-- ─────────────── 流放之路2（poe2）：国服定名 + 转免方向官宣 ───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '国服定名《流放之路:降临》，公测（转免）预约已官宣',
 '腾讯发行的国服定名为《流放之路:降临》（POE2 国服）。官方已开启公测预约：预约可免费体验 12 小时。',
 '官方事实（poe2.qq.com 新闻，2026-05-09）：
· 国服定名《流放之路:降临》，研发 GGG、发行腾讯，WeGame 平台；
· 已开启公测预约，预约可领免费 12 小时体验；
· 国服此前为 2025-09-10 预充值不删档测试（付费制）。
转免 = 从付费购买制转向免费游玩，是经济系统的结构性变化前兆。',
 '★ 影响：转免后玩家基数与工作室涌入通常会改变通货供需——赛季初物价、脚本治理强度都会变。
建议：转免落地后重新用「物价台账」记录关键通货价位，别用付费服时期的老价格做决策。
⚠️ 媒体（IT之家 2026-08-27，科隆展报道）称国服 2026-12-18 转免并上线 1.0 完整版本——该日期非官方页面直载，以官方后续公告为准。',
 'https://poe2.qq.com/webplat/info/news_version3/61550/61917/61918/m22869/202605/985652.shtml', 'official', 'confirmed', 1778256000000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2'
AND NOT EXISTS (SELECT 1 FROM game_updates e WHERE e.game_id = g.id
  AND e.title = '国服定名《流放之路:降临》，公测（转免）预约已官宣');

-- ─────────────── 流放之路2（poe2）：国服专属组队掉落下调 ───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '国服专属：组队稀有通货掉落再降 20%',
 '「远古回响」版本（2026-06-05）起，国服在队伍每多 1 人稀有通货掉落 +75% 的基础上，再额外降低 20% 物品掉落数量。',
 '官方公告（poe2.qq.com，2026-05-27）原文要点：
· 队伍每多 1 人，稀有通货掉落数量由 +100% 下调至 +75%（6 人队总量为单人 4.75 倍）；
· 国服专属改动：在此基础上，国服组队物品掉落数量再降低 20%。',
 '★ 影响：组队刷图的边际收益被官方主动压缩——这是明确的「压工作室产出」信号。
建议：把「单人效率 vs 组队效率」按新掉落在「物价台账」里重新记几遍再下结论；本软件只记录，不代刷。',
 'https://poe2.qq.com/webplat/info/news_version3/61550/61917/61918/m22869/202605/986382.shtml', 'official', 'confirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2'
AND NOT EXISTS (SELECT 1 FROM game_updates e WHERE e.game_id = g.id
  AND e.title = '国服专属：组队稀有通货掉落再降 20%');

-- ─────────────── 魔兽世界（wow）：四条产品线并行 ───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '魔兽现四条产品线并行：正式服 / 无限 / 经典怀旧服 / 泰坦重铸「时光」',
 '官方商城页面明示：部分游戏内物品可用于《魔兽世界》正式服、《魔兽世界:“无限”》和泰坦重铸服务器「时光」（经典怀旧服除外）。',
 '官方事实（shop.battlenet.com.cn）：
· 《魔兽世界》现有四条线：正式服、“无限”（WoW: Forever，2026-11-05 上线）、经典怀旧服、泰坦重铸服务器「时光」；
· 礼包物品跨正式服/无限/时光通用（有时效延迟，最迟 10-31 到账时光服），不可用于经典怀旧服；
· 「无限」与正式服是并行产品线，不是替换关系。',
 '★ 影响：账号资产与搬砖规划要按产品线分开算——在正式服攒的资产不必然等于「无限」里的购买力。
建议：新开「无限」角色前，用本工具给 wowf 单独建账号/角色行，与 wow 正式服数据隔离。',
 'https://shop.battlenet.com.cn/product/world-of-warcraft-forever', 'official', 'confirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='wow'
AND NOT EXISTS (SELECT 1 FROM game_updates e WHERE e.game_id = g.id
  AND e.title = '魔兽现四条产品线并行：正式服 / 无限 / 经典怀旧服 / 泰坦重铸「时光」');

-- ─────────────── 魔兽世界:无限（wowf）───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '2026-11-05 全球同步上线，游戏时间制、无需另购',
 '官方专题页明示：《魔兽世界:“无限”》于 2026-11-05 全球同步上线；拥有《魔兽世界》游戏时间即可畅玩，无需额外购买游戏。',
 '官方事实（wow.blizzard.cn/forever + 战网商城）：
· 2026-11-05 全球同步上线（国服同步）；
· 游戏时间制：有魔兽游戏时间即可玩，上线礼包含 30 天游戏时间；
· 国服 Beta：2026-10-06 ~ 10-27 凌晨，删档测试；
· 内容：60 级上限、新种族「天裔」、泽风岛、账号共享传承天赋点、无飞行坐骑、无传统独立服务器（规则集：普通/PvP/角色扮演）；
· 定位：2004 年时间点分叉的平行世界线，与正式服/怀旧/时光并行的第三条产品线。',
 '★ 影响：上线初期通常伴随练号潮与物资紧缺——但官方未公布任何独立经济/交易政策，搬砖路径只能沿用正式服经验（本工具标 ai_unverified，不建收益模板）。
建议：上线后先以只读方式观察拍卖行与专业体系，再决定是否投入；RMT 按暴雪用户协议与国服规则，违规风险自担。',
 'https://wow.blizzard.cn/forever/', 'official', 'confirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='wowf'
AND NOT EXISTS (SELECT 1 FROM game_updates e WHERE e.game_id = g.id
  AND e.title = '2026-11-05 全球同步上线，游戏时间制、无需另购');

-- ─────────────── 仙境传说3（ro3）───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '重逢测试 2026-08-27 开启（不计费删档限号，仅 PC），公测档期未官宣',
 '官方明示核心体验含「自由交易」「自由摆摊」；重逢测试为不计费删档限号测试，仅开放 PC 端。',
 '官方事实（game.bilibili.com/ro3）：
· Gravity 与欢乐互娱联合研发，bilibili 游戏独家代理发行；
· PC 原生开发为核心、支持多端互通；
· 重逢测试：招募 2026-07-21~08-21，测试 2026-08-27 起，不计费删档限号，仅 PC 端；
· 官方表述含「自由交易」「自由摆摊」「MVP 挑战」「公会攻城」。',
 '★ 影响：自由交易/摆摊是 RO 系列搬砖的机制基础，但官方未公布任何收益/税率/RMT 数据 → 本工具不为其建立收益模板，所有搬砖收益说法均为 ai_unverified。
建议：公测档期官宣前不要提前规划角色投入；以官方测试公告为唯一真源。',
 'https://game.bilibili.com/ro3/', 'official', 'confirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='ro3'
AND NOT EXISTS (SELECT 1 FROM game_updates e WHERE e.game_id = g.id
  AND e.title = '重逢测试 2026-08-27 开启（不计费删档限号，仅 PC），公测档期未官宣');

-- ─────────────── 诡秘之主（lom）───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '2026-08-21 公测开启；贸易战玩法 10-09 上线',
 '快手自研 UE5 三端 MMO，正版 IP 授权；公测后持续更新玩法（贸易战玩法 2026-10-09 上线）。',
 '官方事实（lom.sparknexa.com 官网新闻 + B站游戏页）：
· 2026-08-21 公测开启；
· 官网新闻（26/10.09）：贸易战玩法即将/已上线；
· 三端：PC / 安卓 / iOS；
· 2026-06-26 曾进行「灰雾测试」（计费删档）。',
 '⚠️ 交易/搬砖信息媒体口径互相矛盾（一说交易行限价、渠道单一、倒金困难、搬砖空间非常有限；一说 35 级开交易行、挂机生产可搬砖）→ 本工具全部按 ai_unverified 处理，不建立任何收益模板。
建议：想确认交易规则，只认官网公告与游戏内规则说明。',
 'https://lom.sparknexa.com/home', 'official', 'confirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='lom'
AND NOT EXISTS (SELECT 1 FROM game_updates e WHERE e.game_id = g.id
  AND e.title = '2026-08-21 公测开启；贸易战玩法 10-09 上线');

-- ─────────────── 黑色沙漠（bdo）───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '国服 2024-10-24 全面公测（20 职业 / 10 地区 / 生活玩法全开）',
 '官方制作组来信：2024-10-24 上午 7:00 全面公测，WeGame 平台；公测开放 20 职业、10 地区、世界BOSS、公会与生活玩法。',
 '官方事实（bd.qq.com 制作组来信）：
· 2024-10-24 07:00 全面公测（腾讯发行，Pearl Abyss 研发）；
· 20 个职业、10 个地区、世界BOSS/野外首领、红色战场等 PVP、公会玩法；
· 生活玩法：采集/钓鱼/料理/炼金/加工/训练/贸易/种植/航海/狩猎/生产据点/制作/佣工/运输。
⚠️ 信息纠偏：部分游戏站 2026 年发布的「9月19日先遣体验 + 10月24日 WeGame 全面公测」稿件与官方信内容逐字重合——官方信原文为 2024 年 10 月 24 日，媒体稿属旧闻重发。',
 '★ 影响：生活/贸易玩法为官方明示的体系，是这类游戏搬砖的机制基础；但国服 RMT 政策与收益无官方直源 → ai_unverified。
建议：以官方公告为准，不采信任何「日赚 X 元」类自媒体口径。',
 'https://bd.qq.com/cp/a20240715gwyqyy/newsdetail.shtml?newsid=18520192', 'official', 'confirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='bdo'
AND NOT EXISTS (SELECT 1 FROM game_updates e WHERE e.game_id = g.id
  AND e.title = '国服 2024-10-24 全面公测（20 职业 / 10 地区 / 生活玩法全开）');

-- ─────────────── 命运方舟（la）───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '国服 2023-07 上线，持续更新职业与国服限定内容',
 'SmileGate RPG 研发、腾讯代理；2023-07 国服正式上线运营，此后保持稳定更新节奏并推出国服限定内容。',
 '官方事实（game.qq.com SPARK 发布会 + 中国网科技频道）：
· 2023-07 国服正式上线；
· SPARK2024 发布会：新职业机械师首曝；国服有限定岛屿「祈年岛」等本地化内容；
· 后续职业更新：噬魂者（2024-07）、武神（Breaker 国服译名）等。',
 '★ 影响：职业与版本持续迭代意味着副本产出结构会变；搬砖路径（刷副本/装备交易）为玩家经验，无官方直源 → ai_unverified。
建议：把「当前版本主力副本」自行记录在攻略库，版本更新后复核。',
 'https://game.qq.com/web202305/start/pages_detail.shtml?newsid=18436088', 'official', 'confirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='la'
AND NOT EXISTS (SELECT 1 FROM game_updates e WHERE e.game_id = g.id
  AND e.title = '国服 2023-07 上线，持续更新职业与国服限定内容');
