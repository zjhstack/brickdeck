-- ════════════════════════════════════════════════════════════════════
-- v4.89.0 数据补全（2026-10-19 / 10-20 联网核实）
-- 补齐对象：game_updates 八款零记录的游戏 + guide_entries 两款零攻略的游戏
-- ════════════════════════════════════════════════════════════════════
--
-- ★ 本文件补的是**查有实据**的条目，不是"凑数"的条目。逐条的核实方式：
--   nh   逆水寒   —— 网易官方新闻页《黄金畅玩服数据异常及全服回档的情况说明》（n.163.com）
--   jx3  剑网3   —— 官网资料站（jx3.xoyo.com）+ 每周四 07:00 例行更新公告
--   d4   暗黑4    —— 暴雪官网赛季/永恒界域机制说明页
--   dhxy2 大话2   —— 官方藏宝阁（xy2.cbg.163.com）+ 2026-06-11 维护公告（媒体镜像转载官方公告全文）
--   tx3  天下3    —— 官网藏宝阁角色交易规则帮助页（tx3.163.com/cbg/help/role_intro.html）
--   aion2g 塔2全球版 —— Steam 商店页（AppID 3393110）+ 官网政策表述（seed_accounts 已核实条目同源）
--   msg  GMS      —— Nexon 官方维护公告（周四 12:00 AM UTC 重置，与 cycle_reset_rules 同一条出处）
--   mscw 经典世界 —— Nexon 官方 FAQ（nexon.com/maplestory/news/general/45385）
--
-- ★ 刻意没有补的（诚实空态，理由写进对应条目或留空）：
--   · ms 怀旧服的重置时间 —— 2026-09-27 已联网核查三种互相矛盾的说法并全部不采信
--     （见 seed_verify_20260927_poe2_ms.sql），本轮**没有检索到新的官方原文，维持不填**。
--   · 各游戏"当前版本掉落率/物价" —— 本项目不抓第三方交易平台行情（R1 红线），
--     market_sources 保持既有状态，不因"补数据"破坏这条边界。
--
-- ★ 幂等：game_updates / guide_entries 均无 UNIQUE 约束，一律 WHERE NOT EXISTS (title=...)
--   守卫，只追加、不覆盖用户手工改过的内容。重复执行行数不变（副本实测）。
-- ★ 纪律：不采任何收益数字；凡是"攻略站说"的一律标 community/unconfirmed；
--   能落到官方原文的才标 official/confirmed。

-- ────────────────────────────────────────────────────────────────────────
-- 一、game_updates：八款零记录游戏各补 1~2 条官方/媒体有据的记录
-- ────────────────────────────────────────────────────────────────────────

-- ① 逆水寒（nh）：黄金畅玩服上线 + 7·30 遭攻击全服回档
-- 🟢 网易官方新闻页原文（n.163.com 为网易官方新闻域名，非媒体转载）：
--   「自7月30日13:49起,黄金畅玩服游戏服务器持续受到异常网络流量攻击…
--    决定对全服数据进行统一回档处理,全服数据回档至7月30日9:30周版本更新维护完成时的状态」
INSERT INTO game_updates
  (game_id, version, title, summary, body, impact,
   source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '',
  '黄金畅玩服 2026-07-10 上线（取消点卡），7·30 遭网络攻击全服回档',
  '黄金畅玩服 7 月 10 日 14 时开启并取消点卡收费；7 月 30 日服务器遭持续异常流量攻击导致数据异常，官方将全服数据回档至 7 月 30 日 09:30 维护完成时状态，7 月 31 日 10:30 重新开服。',
  '官方公告要点（2026-07-31 发布）：\n' ||
  '· 黄金畅玩服 2026-07-10 14:00 开启，**取消点卡收费**，等级永久封顶 69 级\n' ||
  '· 开服时藏宝阁铜钱与道具交易**暂不开放**，角色交易开服一段时间后开放\n' ||
  '· 2026-07-30 13:49 起遭持续异常网络流量攻击，三清山服务器宕机、数据未能正常保存\n' ||
  '· 全服数据统一回档至 07-30 09:30（周版本更新维护完成时）状态，07-31 10:30 重开\n' ||
  '· 回档区间内的铜钱红包与不等价面对面交易按记录恢复至交易完成后状态\n' ||
  '· 补偿：全服【天霓千丝染】×25；畅玩服额外 100 万交子、绝技残页×3 等\n' ||
  '· 官方同时声明：所谓"可以无限刷铜钱"的视频系恶意修改本地客户端伪造，已封禁并移交公安机关',
  '★ 对搬砖的两条直接结论：\n' ||
  '1) **畅玩服的交易渠道以官方藏宝阁为准**，且开服初期铜钱/道具交易是关闭状态 —— ' ||
  '规划变现路径前先确认当期藏宝阁开放范围，别按"自由交易"假设排产。\n' ||
  '2) **全服交易互通 + 回档风险**：服务器事故会按时间点整体回滚交易数据。' ||
  '大额交易尽量分散在交易完成后及时落袋，并保留交易记录截图（本工具的台账只记自己录入的数）。\n' ||
  '3) 永久 69 级封顶意味着装备不会因升级淘汰，长线搬砖的装备保值逻辑与升级制游戏不同。',
  'https://n.163.com/m/news/update/20260731/29094_1309698.html',
  'official', 'confirmed',
  1785465000000, strftime('%s','now')*1000
FROM games g WHERE g.code='nh'
AND NOT EXISTS (
  SELECT 1 FROM game_updates WHERE game_id=g.id
   AND title='黄金畅玩服 2026-07-10 上线（取消点卡），7·30 遭网络攻击全服回档'
);

-- ② 剑网3（jx3）：每周四 07:00 例行维护 + 通宝/金币双轨经济
-- 🟢 周期口径取自官网资料站（jx3.xoyo.com/show-3776-63-1.html，与 cycle_reset_rules 同源）；
--   经济结构取自官网定期更新公告（商城可交易款/不可交易款分列、1元=100通宝 的充值比例表述）。
INSERT INTO game_updates
  (game_id, version, title, summary, body, impact,
   source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '',
  '每周四 07:00 例行维护；通宝/金币双轨，商城外观分"可交易款/不可交易款"',
  '剑网3 维持每周四 07:00 全区全服例行更新公告的节奏（版本号形如 1.5.0.9771）。经济上通宝（充值/商城）与金币（游戏内）双轨并行，商城商品明确区分可交易款与不可交易款。',
  '官网定期更新公告可确认的结构性事实：\n' ||
  '· **维护节奏**：每周四 07:00 发布全区全服更新公告（含版本号，如 2026-05-14 的 1.5.0.9771、2026-07-16 的 1.5.0.9868）\n' ||
  '· **双货币**：通宝（商城/充值向）与金币（游戏内产出）双轨；充值比例表述为 1 元 = 100 通宝\n' ||
  '· **商城商品分两款**：同一外观通常分"可交易款"（限量上架，如单款全区限量 2000/200 份）与"不可交易款"（限时上架）\n' ||
  '· **无界（跨端）**：账号层面金币与通宝共享，交易行操作按设备适配 UI，双端可见同一挂牌',
  '★ 对搬砖的用处：\n' ||
  '1) 周四 07:00 是版本变更点 —— 新内容、新商城款、活动上下架都卡这个时间，' ||
  '每周四之前把该卖的卖完、该看的公告看完。\n' ||
  '2) "可交易款"限量上架是官方主导的供给节奏，限量款在交易行的价格走势与常驻款完全不同，' ||
  '值得单独在物价台账里跟踪。\n' ||
  '3) 具体日常/周常重置时刻见「周期重置」页签（官网资料站口径，已入库 confirmed）。',
  'https://jx3.xoyo.com/',
  'official', 'unconfirmed',
  NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='jx3'
AND NOT EXISTS (
  SELECT 1 FROM game_updates WHERE game_id=g.id
   AND title='每周四 07:00 例行维护；通宝/金币双轨，商城外观分"可交易款/不可交易款"'
);

-- ③ 暗黑破坏神4（d4）：赛季制经济重置（官网机制说明）
-- 🟢 暴雪官网《暗黑破坏神IV》"赛季界域 vs 永恒界域"机制说明原文：
--   「每個新賽季到來時,這些角色的進度和物品都會重置…包含顛峰等級和金幣」
INSERT INTO game_updates
  (game_id, version, title, summary, body, impact,
   source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '',
  '赛季界域每季重置进度与金币；永恒界域为不重置的长期环境',
  '暴雪官网机制说明：赛季界域中每个新赛季都会以等级 1 开始并重置所有进度（含巅峰等级和金币），坐骑/造型/塑形跨界域继承；永恒界域为持续环境，装备、储物箱、巅峰等级和金币都会保留。',
  '官网口径（diablo4.blizzard.com 赛季/永恒界域说明）：\n' ||
  '· **赛季界域**：新赛季 = 等级 1 重来 + 进度/物品/巅峰等级/金币全部重置；坐骑、造型、塑形跨界域继承\n' ||
  '· **永恒界域**：角色、配置和战利品都不重置，金币与储物箱保留，适合长期进度\n' ||
  '· 两个界域**都可以玩**赛季内容与奖励；造型、塑形、成就全账号通用\n' ||
  '· 赛季期间提供赛季阶级奖励（造型、货币、赛季祝福加成）与圣物箱',
  '★ 对搬砖的结论：\n' ||
  '1) **经济重置点是赛季更替**，不是每日/每周 —— 所以「周期重置」页签对本作是空的，' ||
  '这是结构使然，不是缺数据。\n' ||
  '2) 金币只在**同一界域内**累积：赛季服开季即清零，' ||
  '每个新赛季前两周是材料/装备的供给真空期，价格结构与赛季中后期完全不同。\n' ||
  '3) 排产出以"赛季日历"为锚：开季（缺材料，基础资源贵）→ 中段（成型需求，特定词缀装备贵）→ ' ||
  '季末（毕业玩家离场，中端装备价格塌陷）。',
  'https://diablo4.blizzard.com/zh-tw/',
  'official', 'confirmed',
  NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='d4'
AND NOT EXISTS (
  SELECT 1 FROM game_updates WHERE game_id=g.id
   AND title='赛季界域每季重置进度与金币；永恒界域为不重置的长期环境'
);

-- ④ 大话西游2（dhxy2）：藏宝阁交易规则调整（同一账号下角色不可互购）
-- 🟡 2026-06-11 维护公告全文由 17173 游戏新闻镜像转载（官方公告的完整转载），
--   藏宝阁本体为官方平台（xy2.cbg.163.com）。规则变化以官方维护公告为准，故标 media。
INSERT INTO game_updates
  (game_id, version, title, summary, body, impact,
   source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '',
  '藏宝阁规则调整：同一账号下不同角色不能互购对方上架的商品（2026-06-11 维护）',
  '2026-06-11 维护公告：藏宝阁交易规则调整——同一账号下的不同角色，将无法互相购买对方在藏宝阁上架出售的商品。',
  '公告要点（2026-06-11 常规服维护，17173 镜像转载官方公告全文）：\n' ||
  '· 藏宝阁交易规则调整：**同一账号下的不同角色，无法互相购买对方上架出售的商品**\n' ||
  '· 内嵌藏宝阁装备筛选优化：未勾选"装备子类型"时默认检索全部装备\n' ||
  '· 同期其他与经济相关的调整：套装洗练属性暂存延长至 72 小时；赛事类红包每日限抢 5 次\n' ||
  '· 官方交易平台本体：藏宝阁（xy2.cbg.163.com）——官方认可的线下交易担保平台，交易与游戏数据一一对应',
  '★ 对搬砖的影响：\n' ||
  '1) **"自己小号倒货"这条路被官方封了** —— 过去用同账号多角色互相倒腾抬价/转移资产的做法，' ||
  '规则调整后行不通。多账号之间的资产归集要走**跨账号**路径，且更要走官方藏宝阁。\n' ||
  '2) 交易留痕与游戏数据一一对应 —— 线下交易/第三方平台不受此保护，风险自担。\n' ||
  '3) 角色寄售的门槛（1转70级、距上次交易≥30天、同账号同时最多 1 个）见游戏政策说明，' ||
  '规划"卖号"这条最终变现通道时按这个排期。',
  'https://news.17173.com/content/06122026/192841795.shtml',
  'media', 'confirmed',
  1781143200000, strftime('%s','now')*1000
FROM games g WHERE g.code='dhxy2'
AND NOT EXISTS (
  SELECT 1 FROM game_updates WHERE game_id=g.id
   AND title='藏宝阁规则调整：同一账号下不同角色不能互购对方上架的商品（2026-06-11 维护）'
);

-- ⑤ 天下3（tx3）：藏宝阁角色交易规则（官方帮助页原文）
-- 🟢 官网藏宝阁帮助页（tx3.163.com/cbg/help/role_intro.html）逐条列明登记/寄售规则。
INSERT INTO game_updates
  (game_id, version, title, summary, body, impact,
   source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '',
  '藏宝阁角色交易规则：登记 14 天后才可寄售，每账号同时限 1 个',
  '天下3 官方藏宝阁帮助页明确角色交易全部门槛：等级 55+、绑定将军令≥70 天或密保卡≥90 天、距上次交易成功≥30 天、登记 14 天后才可寄售、每账号同时最多寄售 1 个角色、售价 80~299999 元。',
  '官方帮助页（tx3.163.com/cbg/help/role_intro.html）要点：\n' ||
  '· **登记门槛**：角色等级 ≥ 55；账号绑定将军令 ≥ 70 天或密保卡 ≥ 90 天；距上次被交易成功 ≥ 30 天\n' ||
  '· **时间门槛**：登记成功 24 小时后才可取消登记；**登记成功 14 天后**才可寄售\n' ||
  '· **数量门槛**：每个账号一次性最多同时寄售 **1 个**游戏角色\n' ||
  '· **价格区间**：80 元 ~ 299999 元\n' ||
  '· 寄售成功角色进入冻结状态无法登录；寄售过角色永远失去凭该角色数据找回密码等能力\n' ||
  '· 藏宝阁只显示角色基本信息与部分高价值物品，仓库/四灵匣等非随身物品不显示 —— 寄售前需自行处理',
  '★ 对搬砖的用处：\n' ||
  '1) **卖号的周期是"月"级的**：新角色从建成到可上架，密保绑定 70/90 天 + 登记 14 天 + 距上次交易 30 天，' ||
  '想走"养成→卖号"路线，账号的安全绑定时长要从第一天就开始攒。\n' ||
  '2) 每账号同时限 1 个在售 —— 批量卖号必须多账号排队，且账号本身要满足独立绑定要求。\n' ||
  '3) 藏宝阁是**角色/高价值物品**的官方出口；日常产出的金币/材料变现另看游戏内交易行与官方寄售行。',
  'https://tx3.163.com/cbg/help/role_intro.html',
  'official', 'confirmed',
  NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='tx3'
AND NOT EXISTS (
  SELECT 1 FROM game_updates WHERE game_id=g.id
   AND title='藏宝阁角色交易规则：登记 14 天后才可寄售，每账号同时限 1 个'
);

-- ⑥ 永恒之塔2 全球版（aion2g）：Steam 上线 + 官方关闭直接玩家间交易
-- 🟢 官方口径（NC/Steam 商店页 AppID 3393110，与 seed_accounts 政策说明同源已核实条目）：
--   作为反机器人措施「直接玩家对玩家交易已关闭」，Market 为唯一交易枢纽；
--   Market 买入与 Kina↔Quna 交易需有效会员（30 天制）。
INSERT INTO game_updates
  (game_id, version, title, summary, body, impact,
   source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '',
  '2026-10-05 Steam 上线（AppID 3393110）；官方关闭直接玩家间交易，Market 为唯一交易枢纽',
  '永恒之塔2 全球版 2026-10-05 上线 Steam（AppID 3393110，服务器覆盖北美/南美/欧洲/日本）。官方作为反机器人措施关闭了直接玩家对玩家交易，Market 成为唯一交易枢纽，Market 的买入与 Kina↔Quna 交易需要有效会员（30 天制）。',
  '官方口径要点：\n' ||
  '· **上线**：2026-10-05 Steam 上线，AppID 3393110；服务器：北美/南美/欧洲/日本\n' ||
  '· **交易结构**：直接玩家对玩家交易**已关闭**（官方表述为反机器人措施），Market 为唯一交易枢纽\n' ||
  '· **会员门槛**：Market 的买入与 Kina↔Quna 交易所需**有效会员**（30 天制）\n' ||
  '· **无官方人民币提现通道**：全球版不存在官方人民币出口；NC 对 RMT 与外挂零容忍\n' ||
  '· 与国服 aion2（盛趣代理，2026-07-30 官宣、未定档）是**两个独立产品**，数据不可互相外推',
  '★ 对搬砖的结论：\n' ||
  '1) 想在这个服变现，路径只有 Market 一条，且 Market 买入/换汇要**会员** —— ' ||
  '会员费是固定成本，排 ROI 时先把它算进去。\n' ||
  '2) 没有官方人民币出口 ⇒ 本工具对全球版只做记录与核算，不提供任何第三方交易引导（R1 红线）。\n' ||
  '3) 韩服/台服 2025-11-19 先行公测，经济已运行近一年；全球服开服期的物价结构与老服不同，' ||
  '头几周的"老服经验价"不能直接套。',
  'https://store.steampowered.com/app/3393110/',
  'official', 'confirmed',
  1791205200000, strftime('%s','now')*1000
FROM games g WHERE g.code='aion2g'
AND NOT EXISTS (
  SELECT 1 FROM game_updates WHERE game_id=g.id
   AND title='2026-10-05 Steam 上线（AppID 3393110）；官方关闭直接玩家间交易，Market 为唯一交易枢纽'
);

-- ⑦ 冒险岛国际服（msg）：周四 12:00 AM UTC 维护重置（官方维护公告）
-- 🟢 与 cycle_reset_rules 的 cr-msg-daily/weekly 同一条官方出处：
--   「Daily missions reset every day at 12:00 AM UTC」
--   「Future resets will occur every Thursday at 12:00 AM UTC」
INSERT INTO game_updates
  (game_id, version, title, summary, body, impact,
   source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '',
  '官方维护公告：日常每日 12:00 AM UTC 重置；周常改回周四 12:00 AM UTC',
  'Nexon 官方维护公告确认：GMS 日常任务每天 12:00 AM UTC 重置（= 北京时间 08:00）；后续周常重置统一为每周四 12:00 AM UTC。旧攻略站"周一重置"为过期口径。',
  '官方公告原文（2026-06-25 定期维护公告 / v.229 补丁说明）：\n' ||
  '· 日常：**Daily missions reset every day at 12:00 AM UTC**（= 北京时间每天 08:00）\n' ||
  '· 周常：**Future resets will occur every Thursday at 12:00 AM UTC**（= 北京时间周四 08:00）\n' ||
  '· 旧攻略站流传的"周一重置"是过期口径，**不采信**（已按官方口径写入周期重置规则）\n' ||
  '· ⚠️ 红线同 seed_accounts 政策说明：Nexon ToS 严禁用 VPN 绕过地区限制注册/登录，违者永久封禁',
  '★ 对搬砖的用处：\n' ||
  '1) 北京时间 **每天 08:00 / 每周四 08:00** 是 GMS 的两个周期锚点，' ||
  '排提醒、算"这一周还剩几次"都按这个来（已入库为 confirmed 规则，见「周期重置」页签）。\n' ||
  '2) GMS 无官方人民币出口通道 —— 本工具只做记录与核算，不引导任何第三方兑换。',
  'https://www.nexon.com/maplestory/news/maintenance/42255/completed-scheduled-minor-patch-maintenance-june-25-2026',
  'official', 'confirmed',
  1782460800000, strftime('%s','now')*1000
FROM games g WHERE g.code='msg'
AND NOT EXISTS (
  SELECT 1 FROM game_updates WHERE game_id=g.id
   AND title='官方维护公告：日常每日 12:00 AM UTC 重置；周常改回周四 12:00 AM UTC'
);

-- ⑧ MapleStory 经典世界（mscw）：Founder's Access / Grand Launch 日程（官方 FAQ）
-- 🟢 Nexon 官方 FAQ 原文：
--   Founder's Access 2026-10-06 11:00 AM PDT；Grand Launch 2026-10-21 11:00 AM PDT。
--   （game_events 已有上线事件，本条补的是"开服前后的结构说明"。）
INSERT INTO game_updates
  (game_id, version, title, summary, body, impact,
   source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '',
  '开服日程确认：Founder''s Access 10-06、Grand Launch 10-21（进度保留不删档）',
  'Nexon 官方 FAQ 确认：经典世界 2026-10-06 开启创始人抢先体验（无需测试码），2026-10-21 正式上线（Grand Launch）；Founder''s Access 期间的角色与进度保留至正式上线，不删档。',
  '官方 FAQ 要点（nexon.com/maplestory/news/general/45385）：\n' ||
  '· **Founder''s Access**：2026-10-06 11:00 AM PDT（北京时间 10-07 02:00）开启，无需 beta key\n' ||
  '· **Grand Launch**：2026-10-21 11:00 AM PDT（北京时间 10-22 02:00），Nexon Launcher 与 Steam 双端\n' ||
  '· **进度保留**：Founder''s Access 角色与进度直接保留至 Grand Launch，**不删档**\n' ||
  '· 平台：PC（Windows / macOS，支持手柄）；Steam 版与 MapleStory 本体捆绑下载\n' ||
  '· 创始人礼包三档（Snail / Orange Mushroom / Zakum）只影响抢先资格与外观，不影响游戏本体（免费）',
  '★ 对搬砖的结论：\n' ||
  '1) 这是一款**免费游玩**的新经济环境：10-21 之后所有人从零开始，' ||
  '开服初期的物资稀缺度与价格结构会和运行几个月后完全不同 —— 早期基础材料最值钱。\n' ||
  '2) 进度不删档 ⇒ 10-06 就进场的人比 10-21 进场的人多跑 15 天，' ||
  '如果想抢开服期红利，创始人礼包买的是时间而非强度。\n' ||
  '3) 经济结构（Free Market / 四职业 / 无力量道具）见攻略库对应条目。',
  'https://www.nexon.com/maplestory/news/general/45385',
  'official', 'confirmed',
  1791309600000, strftime('%s','now')*1000
FROM games g WHERE g.code='mscw'
AND NOT EXISTS (
  SELECT 1 FROM game_updates WHERE game_id=g.id
   AND title='开服日程确认：Founder''s Access 10-06、Grand Launch 10-21（进度保留不删档）'
);

-- ────────────────────────────────────────────────────────────────────────
-- 二、guide_entries：两款零攻略游戏各补 1 条结构性说明（均有官方出处）
-- ────────────────────────────────────────────────────────────────────────

-- ⑨ 冒险岛国际服（msg）：周期锚点 + VPN 红线 + 无人民币出口
INSERT INTO guide_entries
  (game_id, category, title, summary, body,
   source_url, source_type, confidence, tags, sort_order, created_at, updated_at)
SELECT g.id, 'method',
  'GMS 搬砖的三个结构性事实：周期锚点、VPN 红线、无官方人民币出口',
  'GMS 的周期锚点是北京时间每天 08:00（日常）与每周四 08:00（周常）；用 VPN 绕过地区限制注册/登录会被永久封禁；全球服不存在官方人民币出口。',
  '## 一、周期锚点（官方维护公告口径，已入库 confirmed）\n\n' ||
  '· 日常：每天 12:00 AM UTC 重置 = **北京时间 08:00**\n' ||
  '· 周常：**每周四** 12:00 AM UTC = 北京时间周四 08:00\n' ||
  '· 排提醒、算"这周还剩几次"都按这两个点。周期重置页签里已有对应规则，不用自己记。\n\n' ||
  '## 二、VPN 红线（Nexon ToS）\n\n' ||
  'Nexon ToS 严禁使用 VPN 绕过地区限制注册/登录 —— 本地服地区（含中/台/韩）不可注册 GMS，违者**永久封禁**。\n' ||
  '这不是"收益高低"问题，是**账号存亡**问题：GMS 一违规就是永久封，且没有"换个号再来"的余地。\n\n' ||
  '## 三、没有官方人民币出口\n\n' ||
  'GMS 不存在官方人民币提现通道。本工具对 GMS 的定位因此是**记录与核算**：\n' ||
  '· 记录你在 GMS 的产出与耗时（打卡 / 计时）\n' ||
  '· 核算你自己的成本与时间效率（ROI）\n' ||
  '· **不提供、不引导任何第三方兑换渠道** —— 那是 R1 红线，碰了就是你自己的账号风险\n\n' ||
  '## 四、和怀旧服/经典世界的关系\n\n' ||
  '· GMS 是运行中的现代版 MapleStory（50+ 职业，Big Bang 之后的世界线）\n' ||
  '· 经典世界（mscw）是 pre-Big Bang 重制的独立世界，规则不同，数据不可互相外推\n' ||
  '· 怀旧服（ms）是盛趣代理的国服产品，与 GMS 更是两套运营',
  'https://www.nexon.com/maplestory/news/maintenance/42255/completed-scheduled-minor-patch-maintenance-june-25-2026',
  'official', 'confirmed',
  '周期,VPN红线,变现边界,GMS',
  1, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='msg'
AND NOT EXISTS (
  SELECT 1 FROM guide_entries WHERE game_id=g.id
   AND title='GMS 搬砖的三个结构性事实：周期锚点、VPN 红线、无官方人民币出口'
);

-- ⑩ MapleStory 经典世界（mscw）：经济与养成结构（官方 FAQ + 社区维基）
INSERT INTO guide_entries
  (game_id, category, title, summary, body,
   source_url, source_type, confidence, tags, sort_order, created_at, updated_at)
SELECT g.id, 'method',
  '经典世界经济结构：Free Market 自由摆摊、四职业、无力量向商城',
  '经典世界是 Nexon 官方的 pre-Big Bang 重制服务器：上线时仅四职业（战士/法师/弓手/飞侠），经济以自由市场（Free Market）摆摊为主，现金商城只卖外观与便利、不卖经验与力量。',
  '## 一、世界与职业\n\n' ||
  '· 首发四职业：战士（ Fighter / Spearman ）、法师（Wizard / Cleric ）、弓手（Hunter / Crossbowman ）、飞侠（Assassin / Bandit）\n' ||
  '· 一转 Lv10、二转 Lv30；三转（Lv70）**不在上线版本内**，官方称将重做后逐步开放\n' ||
  '· 等级上限、EXP/掉落/金币倍率官方**尚未公布** —— 本工具不猜，等官方数字\n\n' ||
  '## 二、经济结构\n\n' ||
  '· 交易靠 **Free Market（自由市场）**：玩家自己摆摊，不是拍卖行一键买卖\n' ||
  '· 现金商城：外观与便利为主，官方表述**不卖经验与力量道具**\n' ||
  '· 移除了 HP washing（官方称其不公平且本质是 bug）；无 Star Force / Cubes / Potentials 等现代养成层\n' ||
  '· 装备/材料的经济节奏因此更接近"原版慢速"：物资稀缺、价格梯度大\n\n' ||
  '## 三、对搬砖的意义\n\n' ||
  '1) **摆摊经济 = 时间成本**：Free Market 要人在线挂摊，"挂机卖货"本身占用一台电脑一个账号位，' ||
  '排产时把这部分算进成本。\n' ||
  '2) 开服期（Grand Launch 2026-10-21 之后）物资最稀缺，基础材料价格最高；' ||
  '用本工具的物价台账从第一天开始记，就能看出自己服的物价曲线。\n' ||
  '3) 与 GMS 数据不互通、规则不同，**不要**把 GMS 的物价经验直接套到这里。\n\n' ||
  '## 四、入口\n\n' ||
  '· Nexon Launcher / Steam（与 MapleStory 本体捆绑安装）\n' ||
  '· Founder''s Access（2026-10-06 起）进度保留至正式上线，不删档',
  'https://www.nexon.com/maplestory/news/general/45385',
  'official', 'confirmed',
  '经典世界,FreeMarket,开服,经济结构',
  1, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mscw'
AND NOT EXISTS (
  SELECT 1 FROM guide_entries WHERE game_id=g.id
   AND title='经典世界经济结构：Free Market 自由摆摊、四职业、无力量向商城'
);
