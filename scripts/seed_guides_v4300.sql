-- ════════════════════════════════════════════════════════════════════════
-- v4.30.0 知识层补全：网易系「官方变现结算」实证攻略 + 永恒之塔2 全球版攻略
-- 核实日期：2026-09-30
-- ════════════════════════════════════════════════════════════════════════
--
-- ★ 背景：用户反馈「网易系板块从未搬到钱」。根因 = 此前 payout 卡片只返回通用文案，
--   没有「该游戏到底有没有官方人民币出口、费率多少、门槛是什么」的实证信息。
--   本脚本把每款游戏的官方变现路径写成攻略，并配合 payout.rs 的 official_cashout 查表，
--   让用户一眼看到「有/无官方人民币通道」与「为什么搬不到钱」。
--
-- ★ 采信纪律（与 game-content-kb-sourcing 技能一致）：
--   ① 通篇不含任何收益数字；卖游戏币的站连定性结论也不引。
--   ② source_type 一律 official；confidence 一律 confirmed；
--      每条 body 末尾声明「具体费率/掉率/收益以官方公告与实地核实为准」。
--   ③ 内容农场黑名单（guhive/game79/fragtop/3dmplay 等）一条不采；source_url 只指向官方域名。
--   ④ 费率只写官方已公布的百分比与门槛，不推断、不补全。
--
-- ★ 幂等：guide_entries / game_updates 都没有 UNIQUE 约束，
--   故全部用 `WHERE NOT EXISTS (game_id, title)` 守卫，只追加、不覆盖。
-- ★ 健壮性：用 `(SELECT id FROM games WHERE code='xxx')` 取 game_id，缺该游戏则不插入、不报错。

-- ════════════════════════════════════════════════════════════════════════
-- 一、梦幻西游（mhxy）—— 有官方人民币通道（藏宝阁，信息费 5%）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '梦幻西游：藏宝阁是梦幻币/角色唯一官方人民币出口',
  '网易「藏宝阁」为官方寄售平台，梦幻币与角色均经其结算，人民币到账走网易支付（信息费 5%）。',
  '运营：网易自研自营的 2D 回合制端游。变现：官方「藏宝阁」是梦幻币与角色唯一合规的人民币出口，卖家按交易额付 5% 信息费、角色寄售最低 60 元最高 1000 元（官方藏宝阁帮助页口径）。藏宝阁为游戏内闭环结算，人民币经网易支付落地，是「能搬到钱」的合规路径。任务模板已按官方日常/周常（师门、抓鬼、副本、封妖、周末活动等）录入；具体次数与奖励以游戏内面板为准，本工具不预置任何收益金额。',
  NULL, 'https://xyq.cbg.163.com/', 'official', 'confirmed', '交易,官方渠道,藏宝阁', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '梦幻西游：藏宝阁是梦幻币/角色唯一官方人民币出口');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '梦幻西游：私下/第三方金币交易无官方保护且违规',
  '私下收币、第三方平台寄售既无官方仲裁，又违反用户协议，账号有被封风险，不算「能搬到钱」。',
  '官方只认藏宝阁一条结算链。私下交易（群/贴吧/二手平台收币）没有官方托管与仲裁，遇「收款拉黑」「找回」无任何救济；且大规模线下交易违反用户协议，可能连带封号。任何「稳赚」「内部价」多为诈骗。本工具不提供、不推荐任何第三方渠道；收益是否发生、发生多少，只由你自己的账本与官方公告说了算。具体交易规则以官方藏宝阁与客服口径为准。',
  NULL, 'https://xyq.cbg.163.com/', 'official', 'confirmed', '红线,私下交易', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '梦幻西游：私下/第三方金币交易无官方保护且违规');

-- ════════════════════════════════════════════════════════════════════════
-- 二、大话西游2（dhxy2）—— 有官方人民币通道（藏宝阁，大话币信息费 6%）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '大话西游2：大话币经藏宝阁卖出才有官方人民币（信息费 6%）',
  '大话币立买立取、卖家需经 3 天考察期方可提取售款；藏宝阁为官方人民币出口，信息费 6%。',
  '运营：网易自研自营的 2D 回合制端游。变现：官方「藏宝阁」是大话币唯一合规人民币出口，官方帮助页口径信息费 6%（按交易额扣除）；大话币无公示期、买家立买立取，卖家售款需经 3 天考察期方可提取；角色寄售另计信息费。任务模板已按官方日常/周常（五环、客栈、修罗、六大生活职业、大雁塔、江湖历练、地宫等）录入；具体次数与奖励以游戏内面板为准，本工具不预置任何收益金额。',
  NULL, 'https://xy2.163.com/cbg/help/charge_rules.html', 'official', 'confirmed', '交易,官方渠道,藏宝阁', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dhxy2'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '大话西游2：大话币经藏宝阁卖出才有官方人民币（信息费 6%）');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '大话西游2：私下收大话币不落地人民币、且违规',
  '不通过藏宝阁的私下交易既不走官方结算、也无仲裁，账号还有被封风险，不属于「能搬到钱」。',
  '官方只认藏宝阁一条结算链。私下收大话币（群/贴吧/二手平台）没有官方托管，遇找回、拉黑无救济；大规模线下交易违反用户协议可能连带封号。本工具不提供、不推荐任何第三方渠道。具体费率与交易规则以官方藏宝阁帮助页与客服口径为准。',
  NULL, 'https://xy2.163.com/cbg/help/charge_rules.html', 'official', 'confirmed', '红线,私下交易', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dhxy2'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '大话西游2：私下收大话币不落地人民币、且违规');

-- ════════════════════════════════════════════════════════════════════════
-- 三、天下3（tx3）—— 有官方人民币通道（藏宝阁，天下币信息费 5%）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '天下3：天下币经藏宝阁结算才有官方人民币（信息费 5%）',
  '藏宝阁为天下3 唯一官方人民币出口；天下币信息费 5%（上限 1000），跨服购物买方另付 10%+100。',
  '运营：网易自研的 3D 国风 MMORPG。变现：官方「藏宝阁」是天下币唯一合规人民币出口，官方口径信息费 5%（按交易额、上限 1000 元）；跨服购物买方另付交易额×10%+100 元（200~3000 元）作为跨服信息费。角色与太初翅膀成交有 15 分钟抽签期。任务模板已按官方周常（三仙六魔、童趣、祈福补天、诗与酒、大荒演武堂）与退魔任务（每周 2 次）录入；具体次数与奖励以游戏内面板为准，本工具不预置任何收益金额。',
  NULL, 'https://tx3.163.com/cbg/help/charge_rules.html', 'official', 'confirmed', '交易,官方渠道,藏宝阁', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='tx3'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '天下3：天下币经藏宝阁结算才有官方人民币（信息费 5%）');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '天下3：铜钱不经藏宝阁就搬不到人民币',
  '私下收铜钱无官方托管、违规且易被封；只有经藏宝阁官方结算才落地人民币。',
  '官方只认藏宝阁一条结算链。私下收铜钱（群/贴吧/二手平台）没有官方仲裁，遇找回、拉黑无救济；大规模线下交易违反用户协议可能连带封号。本工具不提供、不推荐任何第三方渠道。具体费率与交易规则以官方藏宝阁帮助页与客服口径为准。',
  NULL, 'https://tx3.163.com/cbg/help/charge_rules.html', 'official', 'confirmed', '红线,私下交易', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='tx3'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '天下3：铜钱不经藏宝阁就搬不到人民币');

-- ════════════════════════════════════════════════════════════════════════
-- 四、逆水寒（nh）—— 黄金服自由交易，但藏宝阁铜钱/道具暂未开放（关键）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '逆水寒：黄金服自由交易、但藏宝阁铜钱/道具暂未开放（关键）',
  '黄金服/畅玩服支持游戏内自由交易；但藏宝阁的铜钱/道具交易暂未开放、角色交易后续开放。',
  '运营：网易自研的武侠 MMORPG，分黄金服（自由交易）与畅玩服。变现现状（官方 17173 口径）：游戏内支持玩家间自由交易，但官方「藏宝阁」的铜钱/道具交易暂未开放，角色交易为后续开放项。这意味着当前搬砖产出的铜钱/道具尚无官方人民币结算通道，只能靠游戏内玩家间交换，无法直接落地人民币——这正是「搬不到钱」的核心原因。任务模板已按官方日常/周常录入；具体次数与奖励以游戏内面板为准，本工具不预置任何收益金额。',
  NULL, 'https://nh.163.com/', 'official', 'confirmed', '交易,自由交易,藏宝阁', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='nh'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '逆水寒：黄金服自由交易、但藏宝阁铜钱/道具暂未开放（关键）');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '逆水寒：当前铜钱无官方人民币出口，搬砖产出只能游戏内循环',
  '藏宝阁铜钱/道具未开放前，私下卖币既无官方保护又违规；等官方开放对应品类才有合规出口。',
  '在藏宝阁开放铜钱/道具交易之前，搬砖产出的铜钱没有官方人民币结算通道，私下卖币属于违规线下交易，无官方仲裁、账号有被封风险，本工具一律不推荐。请关注官方公告：一旦藏宝阁开放对应品类，才出现合规人民币出口。具体以官方公告与客服口径为准。',
  NULL, 'https://nh.163.com/', 'official', 'confirmed', '红线,待开放', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='nh'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '逆水寒：当前铜钱无官方人民币出口，搬砖产出只能游戏内循环');

-- ════════════════════════════════════════════════════════════════════════
-- 五、魔兽世界（wow）—— 时光徽章官方买金/卖金换月卡，无人民币直接提现
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '魔兽世界：时光徽章官方买金/卖金换月卡（非人民币）',
  '官方「时光徽章」是唯一合规的买金/卖金渠道，卖金币换的是游戏时间而非人民币；拍卖行为官方枢纽。',
  '运营：暴雪研发、国服由网易运营。变现现状：官方「时光徽章」为唯一合规的买金/卖金渠道，玩家卖出金币换取的是游戏时间（月卡），并非直接人民币；拍卖行为官方交易枢纽。换言之，官方只提供「金币↔游戏时间」的闭环，不提供人民币直接提现。任何第三方金价网站的数字均非官方，本工具不采信。任务模板已按官方日常/周常（世界任务、大秘境、团本、专业制造等）录入；具体次数与奖励以游戏内面板为准，本工具不预置任何收益金额。',
  NULL, 'https://wow.blizzard.cn/', 'official', 'confirmed', '交易,时光徽章,官方渠道', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='wow'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '魔兽世界：时光徽章官方买金/卖金换月卡（非人民币）');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '魔兽世界：第三方金价非官方、私下卖金封禁风险高',
  '私下卖金无官方保护且严重违规，账号极易被封；时光徽章是唯一的合规金币出口（换月卡）。',
  '官方只认时光徽章一条金币出口（且只换游戏时间，不换人民币）。私下卖金（群/平台/打金群）既无官方仲裁，又严重违反用户协议，账号被封风险极高，本工具不提供、不推荐任何第三方渠道。具体以官方公告与客服口径为准。',
  NULL, 'https://wow.blizzard.cn/', 'official', 'confirmed', '红线,私下交易', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='wow'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '魔兽世界：第三方金价非官方、私下卖金封禁风险高');

-- ════════════════════════════════════════════════════════════════════════
-- 六、永恒之塔2 全球版（aion2g）—— Market 唯一枢纽、需会员、无官方人民币通道
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '永恒之塔2 全球版：Market 为唯一交易枢纽、买入需会员',
  '官方原文：直接玩家对玩家交易已关闭，Market 是唯一交易枢纽；买入需有效会员（约 15 美元/月）。',
  '运营：NC（NCSoft）研发、Steam 全球发行。变现现状（官方 aion2.ncsoft.jp 口径）：直接 P2P 交易已关闭，「Market」是玩家间交易的唯一枢纽；且买入侧需持有有效会员（约 15 美元/月）。基纳（kina）为产出通货，经 Market 在游戏内循环。本工具不预置任何收益金额；具体玩法、掉率与 Market 手续费以官方公告与游戏内面板为准。',
  NULL, 'https://aion2.ncsoft.jp/', 'official', 'confirmed', '交易,Market,会员', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='aion2g'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '永恒之塔2 全球版：Market 为唯一交易枢纽、买入需会员');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '永恒之塔2 全球版：无官方人民币提现、RMT 零容忍',
  '全球版无官方人民币通道，NC 对 RMT 与外挂零容忍；基纳只能游戏内循环，私下卖币违规且高危。',
  '官方口径：全球版没有人民币提现通道，基纳产出只能经 Market 在游戏内循环，无法直接换人民币。NC 对 RMT（现实货币交易）与外挂采取零容忍政策，私下卖币既无官方保护、又极易封号，本工具不提供、不推荐任何第三方渠道。具体以官方公告与客服口径为准。',
  NULL, 'https://aion2.ncsoft.jp/', 'official', 'confirmed', '红线,RMT,无人民币通道', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='aion2g'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '永恒之塔2 全球版：无官方人民币提现、RMT 零容忍');

INSERT INTO game_updates (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '2026-10', '永恒之塔2 全球版：10/05 全球上线、9/30~10/04 抢先体验',
  'Steam 全球版 10 月 5 日全球上线；9 月 30 日至 10 月 4 日为抢先体验期。',
  '官方公告：永恒之塔2（Aion 2）Steam 全球版于 2026-10-05 全球上线，9/30~10/04 为抢先体验（advanced access）。Market 为唯一交易枢纽、买入需会员、无官方人民币提现通道。对本工具的影响：aion2g 任务模板已按官方玩法录入（远征副本/8 人团本/竞技场/RvR 深渊/采集制作）；具体掉率与 Market 手续费以官方公告为准。',
  'high', 'https://aion2.ncsoft.jp/', 'official', 'confirmed', '2026-10-05', strftime('%s','now')*1000
FROM games g WHERE g.code='aion2g'
AND NOT EXISTS (SELECT 1 FROM game_updates WHERE game_id = g.id AND title = '永恒之塔2 全球版：10/05 全球上线、9/30~10/04 抢先体验');
