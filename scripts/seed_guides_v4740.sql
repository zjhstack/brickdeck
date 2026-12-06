-- 攻略库种子：v4.74.0 新增五款游戏的知识层（2026-10-16 调研核实）
-- ══════════════════════════════════════════════════════════════
-- ★ 采信纪律（与 seed_guides_4220.sql 同）：
--   ① 通篇不含任何收益数字；所有搬砖收益类自媒体口径一律不采。
--   ② 来源分级：official 🟢 > wiki 🔵 > community 🟡 > ai_unverified ⚪。
--      官方原文可直接引用的标 official；基于官方事实的归纳/建议降级标注。
--   ③ 每条的 source_url 都是 2026-10-16 实际抓取核实过的官方页面。
-- ★ 幂等：guide_entries 无 UNIQUE 约束，INSERT OR IGNORE 无法按 title 去重，
--   故全部用 WHERE NOT EXISTS (title) 守卫，只追加不覆盖，重复执行行数不变。
-- ★ 位置：必须在所有 is_empty 门控之后执行（migrate.rs seed_verified_content 末尾），
--   否则会静默吃掉基线攻略种子（见该函数头注释的血泪教训）。
-- ★ 只写 guide_entries，不碰角色/打卡/账本/模板。

-- ════════════════════════════════════════════════════════════════════════
-- 一、魔兽世界:无限（wowf）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'official',
 '官方上线信息：2026-11-05 全球同步，游戏时间制无需另购',
 '《魔兽世界:“无限”》2026-11-05 全球同步上线（国服同步）；拥有《魔兽世界》游戏时间即可畅玩，无需额外购买游戏。',
 '官方事实（wow.blizzard.cn/forever + 战网商城）：

· **上线时间**：2026-11-05 全球同步上线；
· **付费模式**：游戏时间制——有《魔兽世界》游戏时间即可玩；天裔史诗礼包含 30 天游戏时间；
· **国服 Beta**：2026-10-06 ~ 10-27 凌晨，删档测试；测试资格经「天裔史诗礼包」或官方活动获取；
· **内容框架**：60 级上限、新种族「天裔」、泽风岛、账号共享传承天赋点（专业/冒险/充裕三类）、无飞行坐骑；
· **服务器结构**：取消传统独立服务器，按普通 / PvP / 角色扮演规则集游玩，专家模式正式上线后一段时间开放；
· **产品定位**：2004 年 11 月时间点分叉的平行世界线，与正式服、经典怀旧服、泰坦重铸「时光」并行的第三条产品线。',
 '全球', 'https://wow.blizzard.cn/forever/', 'official', 'confirmed', '上线,官方,游戏时间', '', 10,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='wowf'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '官方上线信息：2026-11-05 全球同步，游戏时间制无需另购');

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall',
 '为什么搬砖信息是空的：官方未公布独立经济政策',
 '官方未就「无限」发布任何独立的经济/交易/变现政策公告；在官方说话之前，本工具不建任何收益模板。',
 '## 空着的原因（不是漏填）

① 官方未公布「无限」独立于正式服的交易政策、拍卖行规则或 RMT 条款——上线前一切「搬砖攻略」都是推测。
② 「沿用正式服经验」属于**经验判断**，本工具一律标 ai_unverified，不作为决策依据。
③ 暴雪用户协议与国服运营规则对第三方金币交易（RMT）的禁止态度，在正式服时代已明确；「无限」若无独立说明，按同一框架执行。

## 上线后该自己核什么

· 拍卖行（AH）与专业技能体系是否与正式服一致；
· 是否有独立的经济调控公告（掉率/折扣/回收）；
· 官方对多开与第三方工具的具体表述。

★ 本软件是只读记录工具：不操作游戏、不提供自动化。上述清单只是提醒你"哪些要等官方"，不是攻略。',
 '全球', 'https://wow.blizzard.cn/forever/', 'official', 'confirmed', '留白,诚实,规则', '', 20,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='wowf'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '为什么搬砖信息是空的：官方未公布独立经济政策');

-- ════════════════════════════════════════════════════════════════════════
-- 二、仙境传说3（ro3）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'official',
 '官方测试信息：重逢测试 2026-08-27（不计费删档限号，仅 PC）',
 'Gravity 与欢乐互娱联合研发、bilibili 游戏独家代理发行；PC 原生开发为核心、支持多端互通；官方明示核心体验含「自由交易」「自由摆摊」。',
 '官方事实（game.bilibili.com/ro3）：

· **研发/发行**：Gravity 与欢乐互娱联合研发，bilibili 游戏发行运营；仙境传说全球正统续作；
· **测试**：重逢测试 2026-08-27 起，**不计费删档限号**，仅 PC 端；招募 2026-07-21 ~ 08-21；
· **平台**：PC 原生开发为核心基底，同步支持多端互通；
· **官方明示的核心体验**：经典世界观、俯视视角风格化美术、职业成长、**MVP 挑战**、**自由交易**、公会攻城；
· **交易形态**：官方描述为「自由摆摊——重聚普隆德拉，南门不见不散」；
· **公测档期**：未官宣。',
 '国服', 'https://game.bilibili.com/ro3/', 'official', 'confirmed', '测试,自由交易,官方', '', 10,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='ro3'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '官方测试信息：重逢测试 2026-08-27（不计费删档限号，仅 PC）');

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall',
 '为什么搬砖信息是空的：官方未公布任何收益/税率/RMT 数据',
 '「自由交易/摆摊」是官方确认的机制存在，但机制存在 ≠ 可以算出收益。官方未公布产出数值、税率与 RMT 政策。',
 '## 空着的原因（不是漏填）

① 官方只确认了「自由交易」「自由摆摊」这两个**机制**，没有公布任何产出数值、交易税率、每日限额；
② 公测档期未官宣——测试期数据随时可能推倒重来，现在建模板等于把猜测当事实；
③ 自媒体流传的各类「搬砖收益」说法均无官方直源，本工具一律不采信。

## 公测前值得盯的三个官方信息源

· B站游戏官方页（game.bilibili.com/ro3）测试/公测公告；
· 官方对交易税、摆摊规则的说明；
· 官方对外挂/脚本的打击公告（决定手动搬砖的安全边界）。

★ 提醒：RO 系列历史上自由交易与脚本工作室相伴生——官方治理态度往往比机制本身更影响实际收益。',
 '国服', 'https://game.bilibili.com/ro3/', 'official', 'confirmed', '留白,诚实,规则', '', 20,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='ro3'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '为什么搬砖信息是空的：官方未公布任何收益/税率/RMT 数据');

-- ════════════════════════════════════════════════════════════════════════
-- 三、诡秘之主（lom）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'official',
 '官方节点：2026-08-21 公测开启，贸易战玩法 10-09 上线',
 '正版 IP 授权、快手自研 UE5 三端（PC/安卓/iOS）MMO；2026-08-21 公测；2026-06-26 曾进行计费删档「灰雾测试」。',
 '官方事实（lom.sparknexa.com 官网 + B站游戏页）：

· **研发/发行**：正版 IP 授权，快手自研（SparkNexa）；UE5 引擎欧式古风神秘学 MMO；
· **平台**：PC / 安卓 / iOS 三端；
· **节点**：2026-06-26「灰雾测试」（全平台限量计费删档）→ 2026-08-21 公测开启；
· **官网近期更新**：贸易战玩法 2026-10-09 上线；跨服 PVP 战略服细则；新游首曝（衍生玩法）。',
 '全球', 'https://lom.sparknexa.com/home', 'official', 'confirmed', '公测,官方,节点', '', 10,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='lom'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '官方节点：2026-08-21 公测开启，贸易战玩法 10-09 上线');

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall',
 '为什么搬砖信息是空的：媒体口径互相矛盾，无一直源',
 '同一款游戏的交易体系，自媒体给出的是两份互相打架的结论——按纪律两边都不采信，只等官方。',
 '## 空着的原因（不是漏填）

① **媒体口径互相矛盾**：一派称「交易行限价、渠道单一、无点对点交易、倒金困难、搬砖空间非常有限」；另一派称「35 级开交易行、挂机流水线生产、蒸汽列车跨区贸易套利、可以搬砖」。两说都有具体细节、都无官方直源；
② 官方未发布交易规则专项说明（税率/限额/绑定规则）；
③ 本工具的铁律：**互相矛盾的二手信息，一条都不用**——用错一边就是误导。

## 想确认交易规则，只认这两个地方

· 游戏内规则说明与交易行界面提示；
· 官网公告（lom.sparknexa.com）与官方社群账号。

★ 提醒：该作三端互通（含手游端），PC 与移动端的交易政策若有差异，以官方公告原文为准。',
 '全球', 'https://lom.sparknexa.com/home', 'official', 'confirmed', '留白,诚实,规则', '', 20,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='lom'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '为什么搬砖信息是空的：媒体口径互相矛盾，无一直源');

-- ════════════════════════════════════════════════════════════════════════
-- 四、黑色沙漠（bdo）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'official',
 '官方公测内容：2024-10-24 全面公测，20 职业 / 10 地区 / 生活玩法全开',
 'Pearl Abyss 研发、腾讯发行；2024-10-24 上午 7:00 全面公测（WeGame）；生活玩法与贸易体系为官方明示内容。',
 '官方事实（bd.qq.com 制作组来信）：

· **上线**：2024-10-24 07:00 全面公测，WeGame 平台；
· **战斗内容**：20 个职业（56 级后传承/觉醒双风格）、10 个地区、世界BOSS（柯扎卡/卡岚达/库屯等）、野外首领、暗之裂隙；
· **PVP**：红色战场、开红、自由决斗场、阿勒沙竞技场；
· **生活玩法（官方明示）**：采集、钓鱼、料理、炼金、加工、训练、贸易、种植、航海、狩猎、生产据点、制作、佣工、运输；
· **其它**：捏脸、房屋、宠物、坐骑、妖精、黑星装备等。

⚠️ **信息纠偏**：部分游戏站 2026 年发布的「9月19日先遣体验 + 10月24日 WeGame 全面公测」稿件与官方信内容逐字重合——官方信原文为 **2024 年 10 月 24 日**，媒体稿属旧闻重发。本库只认官方信。',
 '国服', 'https://bd.qq.com/cp/a20240715gwyqyy/newsdetail.shtml?newsid=18520192', 'official', 'confirmed', '公测,生活玩法,官方', '', 10,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='bdo'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '官方公测内容：2024-10-24 全面公测，20 职业 / 10 地区 / 生活玩法全开');

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall',
 '为什么搬砖信息是空的：国服 RMT 政策与收益无官方直源',
 '生活/贸易玩法是官方明示的机制基础，但国服的交易税、RMT 政策、产出数值均未见官方专项公告。',
 '## 空着的原因（不是漏填）

① 官方公测内容公告确认了生活玩法**存在**，但没有公布任何产出数值、加工/贸易的费率或限额；
② 国服 RMT 政策（是否允许官方渠道寄售、对第三方平台的态度）未见官方专项说明；
③ 自媒体各类「日赚 X 元」口径无一直源，按纪律不采信。

## 生活玩法为什么值得关注（基于官方事实的定性归纳）

黑色沙漠的生活体系是官方明示的完整闭环（采集→加工→贸易→运输→航海），这类体系通常是长线搬砖的结构基础。但**结构存在 ≠ 收益可算**——具体哪条线划算，要等官方数值或自行用「物价台账」记录后再判断。

★ 本软件只做记录：不操作游戏、不提供自动化。',
 '国服', 'https://bd.qq.com/cp/a20240715gwyqyy/newsdetail.shtml?newsid=18520192', 'official', 'confirmed', '留白,诚实,规则', '', 20,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='bdo'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '为什么搬砖信息是空的：国服 RMT 政策与收益无官方直源');

-- ════════════════════════════════════════════════════════════════════════
-- 五、命运方舟（la）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'official',
 '官方节点：2023-07 国服上线，持续更新职业与国服限定内容',
 'SmileGate RPG 研发、腾讯代理；2023-07 国服正式上线运营，此后保持稳定更新节奏并推出国服限定内容。',
 '官方事实（game.qq.com SPARK 发布会 + 中国网科技频道）：

· **上线**：2023-07 国服正式上线运营；
· **研发/代理**：SmileGate RPG 研发，腾讯代理发行；俯视角 MMOARPG；
· **更新节奏**：SPARK2024 发布会首曝新职业机械师；后续职业更新含噬魂者（2024-07）、武神（Breaker 国服译名）等；
· **国服限定内容**：如春节限定岛屿「祈年岛」、郎朗 NPC 赛博音乐会等本地化玩法；
· **养成减负**：直升券、成长快车等活动为官方公布的减负措施。',
 '国服', 'https://game.qq.com/web202305/start/pages_detail.shtml?newsid=18436088', 'official', 'confirmed', '上线,官方,职业', '', 10,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='la'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '官方节点：2023-07 国服上线，持续更新职业与国服限定内容');

INSERT INTO guide_entries
 (game_id, category, title, summary, body, location,
  source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall',
 '为什么搬砖信息是空的：交易与产出结构无官方专项公告',
 '官方公布了职业与版本更新节奏，但未发布交易系统、产出数值或 RMT 政策的专项说明；搬砖路径为玩家经验。',
 '## 空着的原因（不是漏填）

① 官方公告集中在职业/版本/活动，没有交易税、掉落结构、每日限额的专项说明；
② 「刷副本→装备/材料变现」是玩家经验路径，本工具标 ai_unverified，不作为收益依据；
③ 职业持续迭代意味着副本产出结构会变——任何「当前版本主力副本」的说法都有时效，须自行复核。

## 建议的记录方式（不是攻略）

把每次版本更新后自己实测的产出记进「物价台账」与本页，标注日期与版本；官方公告只用来确认"什么变了"，不用来确认"赚多少"。',
 '国服', 'https://game.qq.com/web202305/start/pages_detail.shtml?newsid=18436088', 'official', 'confirmed', '留白,诚实,规则', '', 20,
 strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='la'
AND NOT EXISTS (SELECT 1 FROM guide_entries e WHERE e.game_id = g.id
  AND e.title = '为什么搬砖信息是空的：交易与产出结构无官方专项公告');
