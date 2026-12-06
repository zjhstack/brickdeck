-- ════════════════════════════════════════════════════════════════════════
-- v4.29.0 新增两款游戏（大话西游2 / 天下3）的知识层补全
-- 核实日期：2026-09-30
-- ════════════════════════════════════════════════════════════════════════
--
-- ★ 采信纪律（与 game-content-kb-sourcing 技能一致）：
--   ① 通篇不含任何收益数字；卖游戏币的站连定性结论也不引。
--   ② source_type 一律 official（运营事实 / 官方交易规则 / 官方任务目录，均源自官方站点）；
--      confidence 一律 confirmed；每条 body 末尾声明"具体玩法/掉率/收益以官方公告与实地核实为准"。
--   ③ 内容农场黑名单（guhive/game79/fragtop/3dmplay 等）一条不采；source_url 只指向官方域名。
--
-- ★ 幂等：guide_entries / game_updates 都没有 UNIQUE 约束，
--   故全部用 `WHERE NOT EXISTS (game_id, title)` 守卫，只追加、不覆盖（重复执行行数不变）。
--
-- ★ 健壮性：用 `(SELECT id FROM games WHERE code='xxx')` 取 game_id，
--   若 games 表缺该游戏则 SELECT 返回 0 行 → 不插入、不报错。

-- ════════════════════════════════════════════════════════════════════════
-- 一、大话西游2（dhxy2）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '大话西游2：藏宝阁是官方线下交易平台',
  '「藏宝阁」为官方线下交易平台，大话币可自由寄售（无公示期）；召唤兽/装备/道具公示期 48 小时。',
  '运营：网易自研自营的 2D 回合制端游（2002 年至今）。交易：官方「藏宝阁」为线下交易平台，玩家可寄售大话币、装备、召唤兽、道具与角色。规则要点（官方藏宝阁帮助页口径）：① 召唤兽/装备/道具公示期 48 小时；② 大话币无公示期、买家立买立取，卖家需经 3 天考察期方可提取售款；③ 一次性购买上限 5 件物品 / 2 只召唤兽 / 4 亿大话币；④ 角色寄售需 1 转 70 级以上、距上次交易成功 ≥30 天、单账号同时最多寄售 1 个角色。折钱：基准通货为大话币（dhb），在汇率台账登记后即可自动折算。具体玩法、掉率、产出以官方公告与游戏内面板为准，本工具不收录未核实数字。',
  NULL, 'https://xy2.163.com/cbg/help/gsq.html', 'official', 'confirmed', '交易,官方渠道', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dhxy2'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '大话西游2：藏宝阁是官方线下交易平台');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '大话西游2：官方确认的日常 / 周常产出玩法',
  '官方活动表确认：五环、客栈、修罗、六大生活职业、大雁塔为日常；江湖历练、地宫、定心、孤竹城等为周期玩法。',
  '官方「活动时间全攻略」页列出主要产出玩法：五环任务（≥30 级）、客栈任务、修罗任务（≥110 级）、六大生活职业（≥50 级，官方称最主要的产钱玩法）、大雁塔降妖除魔（≥80 级）；周期玩法含江湖历练（300 环，1 次/周）、地宫挑战（2 次/周）、大闹天宫、龙战戈壁等。2026 年官方减负公告进一步调整：日常小鬼/天庭/鬼王/修罗每日共享次数、前 30 次为正常奖励；定心玩法每周 2 次；孤竹城由每日必做改为每周 5 次。任务条目已按官方口径录入「任务模板」，具体次数与奖励以游戏内任务面板为准，本工具不预置任何收益金额。',
  NULL, 'https://xy2.163.com/hdrl2013/index.html', 'official', 'confirmed', '日常,周常,产出', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dhxy2'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '大话西游2：官方确认的日常 / 周常产出玩法');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '大话西游2：多开与脚本红线（只登记官方口径）',
  '官方打击脚本与工作室；社区流传的「允许 5 开」等上限说法未经官方证实，本工具不采信。',
  '官方持续打击第三方脚本、外挂与工作室批量操作；官方公告与帮助页从未给出「允许 N 开」的统一数字。网络流传的「手动 5 开不被封」等说法来自内容农场/自媒体，**未经官方证实，本工具一律不采信**（按采信纪律：内容农场只能登记"存在该说法"，不能作为事实）。规避检测类手法（动态 IP、按键精灵、模拟器多开器）本身违规且常带木马，本工具不作任何介绍。具体多开/交易额度规则请以游戏内公告与官方客服口径为准。',
  NULL, 'https://xy2.163.com/', 'official', 'confirmed', '红线,多开', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dhxy2'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '大话西游2：多开与脚本红线（只登记官方口径）');

INSERT INTO game_updates (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '2026-02', '2026 减负更新：日常次数合并、产出向周常转移',
  '修罗等日常共享每日次数（前 30 次正常奖励）、定心每周 2 次、孤竹城改为每周 5 次。',
  '官方公告（2026-02-26）对日常与周期玩法做「减负增效」调整：合并日常任务次数、把部分产出转移到节奏更缓的周常玩法。对本工具的影响：任务模板中修罗的上限已按官方口径设为每日 30 次、定心 2 次/周、孤竹城 5 次/周；若后续官方再调，请以最新公告为准重新校准。',
  'medium', 'https://xy2.163.com/news/news/20260226/15205_1288394.html', 'official', 'confirmed', '2026-02-26', strftime('%s','now')*1000
FROM games g WHERE g.code='dhxy2'
AND NOT EXISTS (SELECT 1 FROM game_updates WHERE game_id = g.id AND title = '2026 减负更新：日常次数合并、产出向周常转移');

-- ════════════════════════════════════════════════════════════════════════
-- 二、天下3（tx3）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '天下3：官方周常任务目录',
  '官方玩家手册列出的周常任务：三仙六魔、童趣任务、祈福补天、诗与酒、大荒演武堂。',
  '运营：网易自研的 3D 国风 MMORPG（2007 年至今）。官方玩家手册「周常任务」目录明确列出五项周常：三仙六魔、童趣任务、祈福补天、诗与酒、大荒演武堂。官方 2019 年更新公告确认「三仙六魔周常任务每周自动重置」，未完成的进度在下次重置后统一从起点开始。任务条目已按官方口径录入「任务模板」的 weekly 段；具体次数与奖励以游戏内任务面板为准，本工具不预置任何收益金额。',
  NULL, 'https://tx3.163.com/guide/', 'official', 'confirmed', '周常,官方目录', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='tx3'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '天下3：官方周常任务目录');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '天下3：藏宝阁支持跨服购物（含费用规则）',
  '官方藏宝阁支持跨服交易；买方另付（交易额×10% + 100 元，200~3000 元），卖方按 5%（上限 1000）扣信息费。',
  '官方 2019-10-16 公告确认「藏宝阁跨服购物功能已全服开放」。费用规则（官方原文）：买方需在商品价格基础上额外交付（交易额×10% + 100 元），最低 200 元、最高 3000 元作为跨服信息费；系统再按交易金额×5%（最高 1000 元）扣除后为卖家实收。2025-10-14 官方公告新增「15 分钟抽签期」：商品交易保护期结束或重新上架后进入抽签期，从所有成功支付玩家中随机抽取一名获得，未抽中全额退款；生效商品含角色与太初翅膀。折钱：基准通货为金币（gold），在汇率台账登记后即可自动折算。',
  NULL, 'https://tx3.163.com/news/2019/10/16/9383_840981.html', 'official', 'confirmed', '交易,跨服,官方渠道', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='tx3'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '天下3：藏宝阁支持跨服购物（含费用规则）');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '天下3：官方确认的日常 / 退魔玩法',
  '官方指南确认：种树与日常活跃宝箱、师门材料本、退魔任务（每周刷新 2 次）为常驻产出路径。',
  '官方「自给自足·主题服平民玩家搬砖指南」确认：日常以种树与日常活跃（100 活跃度宝箱产出饷银与神祝材料）为主；副本可刷师门任务材料本、东海三本等；「退魔任务」为必备周期产出玩法，官方原文注明「每周刷新 2 次」，产出退魔之证声望，可在军备/势力商店兑换材料。任务条目已按官方口径录入「任务模板」（退魔任务每周上限设为 2 次）。具体产出与次数以游戏内面板为准，本工具不预置任何收益金额。',
  NULL, 'https://tx3.163.com/20230112/15441_1062935.html', 'official', 'confirmed', '日常,退魔,产出', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='tx3'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '天下3：官方确认的日常 / 退魔玩法');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '天下3：多开 / 脚本红线（只登记官方口径）',
  '官方严查大规模脚本工作室；社区流传的「允许 3 开」等说法未经官方证实，本工具不采信。',
  '官方持续打击脚本与大规模工作室操作。网络流传的「官方允许 3 开」「单日金币交易超 100 万触发风控」等说法来自内容农场/自媒体，**未经官方证实，本工具一律不采信**（按采信纪律：内容农场只能登记"存在该说法"）。规避检测类手法本身违规，本工具不作任何介绍。具体多开/交易额度规则请以游戏内公告与官方客服口径为准。',
  NULL, 'https://tx3.163.com/', 'official', 'confirmed', '红线,多开', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='tx3'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '天下3：多开 / 脚本红线（只登记官方口径）');

INSERT INTO game_updates (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '2025-10', '藏宝阁新增 15 分钟抽签期',
  '角色与太初翅膀交易在保护期结束后进入 15 分钟抽签期，随机抽取一名成功支付玩家获得。',
  '官方公告（2025-10-14）：商品交易保护期结束后或重新上架后进入 15 分钟抽签期，结束时从所有成功支付玩家中随机抽取一名获得该商品，未抽中玩家全额退款。生效商品类型含天下3 的角色与太初翅膀。对本工具的影响：涉及角色/太初翅膀的成交时点判断需考虑抽签期，成交金额仍以实际成交为准。',
  'low', 'https://tx3.163.com/m/20251014/31385_1264728.html', 'official', 'confirmed', '2025-10-14', strftime('%s','now')*1000
FROM games g WHERE g.code='tx3'
AND NOT EXISTS (SELECT 1 FROM game_updates WHERE game_id = g.id AND title = '藏宝阁新增 15 分钟抽签期');
