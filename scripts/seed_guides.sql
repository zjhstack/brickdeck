-- 攻略库种子数据
-- ══════════════════════════════════════════════════════════════
-- ★ 关于可信度标注（必读，别改）：
--   本次种子内容由 AI 依据公开常识与用户提供的背景整理，
--   **尚未逐条联网核实**，因此全部标为：
--       source_type = 'ai_unverified'   confidence = 'unconfirmed'
--   界面上会显著标黄提示"待核实"。
--   用户在「攻略库」页里核对后可以手工改成 official/wiki/community + 已核实，
--   改完就不会被覆盖（seed 只在表为空时执行一次）。
--
--   —— 这是本项目的核心铁律：宁可显示"待核实"，也绝不冒充权威。
--      编一条看似权威的假攻略，比留白有害得多。
--
-- ★ 红线：本文件只有文字知识，不含任何自动化、脚本、外挂、多开、代练内容。

-- ─────────────── 诛仙世界（zsx）用户主力游戏 ───────────────

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '诛仙世界日常产出结构总览',
 '日常产出主要来自：门派任务、帮派任务、悬赏、生活采集、副本与周常首领。银两是最通用的搬砖货币。',
 '先把"每天必做"和"每周必做"分开：\n· 每日：门派/帮派任务、悬赏、日常副本，产出稳定、耗时可控，是基本盘。\n· 每周：周常首领、限次副本，单次产出高但次数有限，优先保证不漏。\n· 生活采集：产出材料可自用也可挂交易行，但官方对"脚本式采集牟利"打击明确，务必手动。\n排期建议：把每日放在固定时段（不易漏），每周任务集中在重置后头两天完成。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '日常,产出,银两', '', 10, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '日常副本与悬赏：稳定产出装备与材料',
 '日常副本是装备与强化材料的主要来源，悬赏任务给银两与代币，两者可同时进行。',
 '思路：先做"有次数上限"的，再做"无限次但收益递减的"。\n· 有次数上限的日常副本优先清空 —— 漏一天就永久少一天产出。\n· 悬赏类任务给的是通用货币与代币，适合作为零碎时间的填充。\n· 副本内掉落的装备先看"是否可交易"：可交易的直接挂行，绑定装备看是否需要分解。\n注意：具体副本名与层数随版本调整，进游戏后在"副本日历"里核对当天开放项。',
 '日常副本 / 悬赏任务', '', 'ai_unverified', 'unconfirmed', '副本,装备,悬赏', '', 20, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '周常首领与限次副本：单次产出最高的部分',
 '周常首领与限次副本单次产出明显高于日常，但每周次数有限，是"必须不漏"的一档。',
 '要点：\n· 周常重置后尽快完成，避免临近重置因维护/掉线而错过。\n· 组队与单人收益不同，若追求产出效率优先组满队。\n· 掉落看脸的部分不要用"必出"心态规划收益，按期望值折算更稳。\n· 每周限次用完就没，不要留到最后一刻。',
 '周常首领 / 限次副本', '', 'ai_unverified', 'unconfirmed', '周常,首领,装备', '', 30, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '生活采集：材料产出但需注意官方规则',
 '采集产出可交易材料，是不依赖运气的稳定来源；但官方明确打击脚本式采集牟利，必须手动操作。',
 '采集类玩法的特点是"稳定、可预期、不靠脸"，适合作为日常产出的一部分。\n· 采集路线固定后效率会明显提升，建议记下自己习惯的几条路线。\n· 材料是自用升战力还是挂交易行，取决于当期材料价格 —— 用本软件的「物价台账」记几次就有感觉了。\n⚠️ 规则提醒：官方《公平运营公告》将"外挂、插件、加速器、脚本等第三方辅助软件工具"列为违规，采集若借助脚本即属违规，须手动操作。本工具只做记录，不提供任何自动化。',
 '采集地图（自选路线）', 'https://zxsj.wanmei.com/news/gamebroad/20241227/254369.shtml', 'official', 'confirmed', '采集,材料,规则', '', 40, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '交易行：把产出换成通用货币的最后一环',
 '装备与材料的最终变现靠交易行。挂行价格随服务器与时段波动，低价速出与高价挂单要按需求选。',
 '实操建议：\n· 挂行前先看同类当前最低价与成交量，别按自己的心理价挂。\n· 急着回笼货币就按最低价少一档挂；不急就挂中间价等。\n· 产出量大时不要一次全挂 —— 会把自己的价格砸下去，分批出。\n· 跨区服价格差别可能很大，先确认自己在哪个区服。',
 '交易行', '', 'ai_unverified', 'unconfirmed', '交易行,变现,物价', '', 50, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '银两的主要获取途径',
 '银两是最通用的搬砖货币，主要来自日常/帮派任务、悬赏、副本掉落与交易行出售。',
 '把银两来源分成三类更清楚：\n1) 任务型（门派/帮派/悬赏）：稳定、有次数限制，是基本盘。\n2) 掉落型（副本/首领）：看运气，波动大，按期望值估算。\n3) 交易型（挂行）：把前两类产出换成通用货币，价格随行就市。\n建议：不要只盯一类。任务型保底，掉落型提供上限，交易型负责变现。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '银两,货币,产出', '', 60, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '强化/精炼材料的获取途径',
 '强化材料主要来自日常副本、周常首领掉落与分解多余装备，是提升战力最直接的消耗品。',
 '获取优先级建议：\n· 日常副本的稳定产出先收满，这是基础量。\n· 周常首领的材料掉落单次量更大，别漏。\n· 淘汰下来的装备优先分解成材料，而不是低价甩卖（除非材料已严重溢出）。\n· 材料是否外购取决于当期价格，用「物价台账」跟踪几次再决定。',
 '副本 / 分解 / 交易行', '', 'ai_unverified', 'unconfirmed', '材料,强化,分解', '', 70, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '代币与兑换商店：容易漏掉的补充来源',
 '很多代币有每周/每月兑换上限，兑换商店里能换到材料与道具，是"顺手就能拿"的部分。',
 '容易被忽略的点：\n· 有兑换上限的代币，到上限前务必换掉 —— 不换等于白丢。\n· 兑换优先级：先换"只能靠兑换获得"的，再换"副本也能掉"的。\n· 每月限次的兑换项目设个提醒，别到月底才发现没用。',
 '各兑换商店', '', 'ai_unverified', 'unconfirmed', '代币,兑换,商店', '', 80, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'power', '战力提升的优先级顺序',
 '先补"确定性收益"（强化等级、可兑换材料），再追"随机收益"（装备词条、随机强化）。',
 '一条实用的排序：\n1) 强化/精炼等级：直接、确定、可预期，优先把主力角色拉到位。\n2) 技能/心法等级：多数是可预期的固定提升。\n3) 装备基础属性：优先补齐明显短板部位。\n4) 随机词条/随机强化：收益上限高但期望不确定，放在最后，别把资源全压进去。\n多角色时：集中资源把 1~2 个主力做起来，比平均撒给 18 个角色效率高得多。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '战力,优先级,强化', '', 90, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'power', '多角色资源分配：别平均撒',
 '18 个角色平均分配资源几乎必然全部平庸。建议按"主力 / 陪练 / 纯产出"分三档投入。',
 '分档建议：\n· 主力（1~2 个）：吃满强化与稀有材料，用于周常高难内容。\n· 陪练（3~5 个）：只吃日常稳定产出，保证能完成日常任务即可。\n· 纯产出（其余）：只做最低成本日常，产出银两与材料回输主力。\n这样安排的好处是：高难内容有人打，日常不漏，资源集中在刀刃上。\n用本软件「角色名录」给角色打标签，排期时一眼能看清谁该做什么。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '多角色,分配,规划', '', 100, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'power', '装备部位优先级：先补短板',
 '提升战力时优先补齐属性最差的部位，边际收益最高；把某一部位堆到极高往往不如平均提升。',
 '判断方法：\n· 把各部位当前属性列出来，最弱的那一档就是下一个投入目标。\n· 注意有些部位存在"套装/共鸣"，单独换一件可能反而掉效果，要成套换。\n· 更换装备时把旧件分解出的材料算进成本，别只看新件的价格。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '装备,短板,边际收益', '', 110, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '官方明确打击脚本等第三方辅助工具（重点）',
 '官方《公平运营公告》将"外挂、插件、加速器、脚本等任何破坏游戏公平性的第三方辅助软件工具"列为违规，一经发现可采取扣除违规收益、冻结账号、强制离线、永久封禁等措施。',
 '这是本游戏最需要注意的规则点：\n· 官方公告（2024-12-27《公平运营公告》）原文严禁"使用、制作、传播、引导他人使用外挂、插件、加速器、脚本等第三方辅助软件工具"，按严重程度采取扣除违规收益、冻结、永久封禁等措施。\n· 公告并未单独点名某具体玩法，但脚本类第三方工具一律在禁止之列 —— 生活采集、押镖等耗时玩法若借助脚本即属违规，务必手动。\n· 客户端内置的"长按普攻自动攻击"是官方自带功能，与第三方脚本性质不同 —— 但依然只应用于正常游戏，不要配合任何自动化工具扩大规模。\n· 本软件定位是"只读记录 + 提醒"，不提供也不推荐任何自动化，正是为了不把你放到这条红线上。',
 '官方公告规则', 'https://zxsj.wanmei.com/news/gamebroad/20241227/254369.shtml', 'official', 'confirmed', '规则,风险,合规', '', 120, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '交易行挂单的常见亏法',
 '挂行最常见的亏法有三种：不看最低价、一次全挂砸自己价、把绑定装备当可交易处理。',
 '避坑清单：\n1) 不看当前最低价就按心理价挂 —— 挂一周也卖不掉，还占位置。\n2) 产出量大时一次性全挂 —— 自己把自己的价格打下去，应该分批出。\n3) 绑定/限时装备当成可交易处理 —— 挂不上去，白折腾。\n4) 忘记手续费 —— 挂高价不一定到手更多，算完手续费再定价。\n本软件的「汇率到手」页就是算这个的，别凭感觉。',
 '交易行', '', 'ai_unverified', 'unconfirmed', '交易行,避坑,手续费', '', 130, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '多账号管理：4 个账号别互相踩',
 '同一台机器多账号要注意登录切换成本与角色绑定关系，别把 A 号的产出记到 B 号账上。',
 '实操提醒：\n· 每次切换角色都要重填授权码 —— 本软件顶栏的「诛仙授权码」区就是为此准备的，可一键复制。\n· 记账时先确认当前选中的是哪个账号（看顶栏账号下拉），本软件的打卡/排期都跟着它走。\n· 4 个账号的日常建议固定顺序执行，养成肌肉记忆后不容易漏。',
 '多账号', '', 'ai_unverified', 'unconfirmed', '多账号,授权码,记账', '', 140, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

-- ─────────────── DNF（dnf）───────────────

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', 'DNF 搬砖基础：名望决定收益上限',
 '名望越高可进入的副本越多、收益越高；同时名望还决定金币交易额度档位。',
 '三条主线：\n1) 名望是门槛也是收益放大器 —— 名望不够，高收益副本进不去。\n2) 名望达到一定档位后，非等价交易额度会显著放宽（最高档为 20 亿/月）。\n3) 6 个账号时，优先把每个账号都推到额度最高档，再谈产出效率。\n注意：额度是"按月重置"的账，本软件的「额度测算」页就是用来盯这个的。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '名望,额度,基础', '', 10, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '深渊派对：装备与打造材料的主要来源',
 '深渊派对是高价值装备与材料的核心产出地，消耗深渊票，属于"门票换产出"的典型。',
 '要点：\n· 深渊票是核心成本，票从哪来（自产 / 购买）直接决定净收益 —— 用「成本时薪」页把票的成本摊进去。\n· 产出波动大，按期望值而不是单次结果做决策。\n· 掉落里"可交易"的部分才是直接收益，绑定掉落要折算成战力价值。',
 '深渊派对', '', 'ai_unverified', 'unconfirmed', '深渊,装备,材料', '', 20, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '团本（周常）：单次产出最高但限次',
 '团本每周限次，单次产出远高于日常图，是"漏了就很亏"的一档。',
 '安排建议：\n· 每周重置后优先安排团本，别拖到周末（维护、掉线、组队困难都会导致漏掉）。\n· 6 个账号时团本次数×6，时间成本要提前估算 —— 用「日程排班」页按时间预算排。\n· 团本产出多为账号绑定，衡量的是战力而非直接金币。',
 '团本', '', 'ai_unverified', 'unconfirmed', '团本,周常,限次', '', 30, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '金币（游戏币）的主要来源',
 '金币主要来自副本掉落物出售、材料变现与交易行，受非等价交易额度限制。',
 '分三块看：\n1) 副本掉落：直接卖店或挂交易行。\n2) 材料加工：把掉落的材料加工成更值钱的成品再卖。\n3) 交易行倒手：低买高卖，需要盯价，风险也最高。\n★ 额度提醒：非等价交易按月限额（最高档 20 亿/月），超额会被限制。本软件「额度测算」页用于提前算账、避免月底才发现超额。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '金币,交易,额度', '', 40, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '深渊票与其他门票的获取',
 '门票是搬砖的隐性成本，自产票与买票的净收益差别很大，必须分开算。',
 '获取途径：日常任务、活动赠送、副本产出、交易行购买。\n关键判断：\n· 自产票的机会成本 = 票如果拿去卖能值多少。\n· 买票刷图的净收益 = 产出价值 - 票价，别只看产出总值。\n· 用「成本时薪」页把票成本摊进时薪，才看得出这件事到底赚不赚。',
 '日常 / 活动 / 交易行', '', 'ai_unverified', 'unconfirmed', '门票,成本,深渊票', '', 50, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '强化 / 增幅材料的获取',
 '强化材料来自副本掉落与分解，是提升战力与提升名望（进而提升额度档位）的关键消耗品。',
 '思路：\n· 先保证主力角色的强化需求，再考虑出售多余材料。\n· 分解淘汰装备是稳定的材料来源，比低价卖店划算。\n· 材料价格波动大，是否外购看当期行情（用「物价台账」记录）。',
 '副本 / 分解 / 交易行', '', 'ai_unverified', 'unconfirmed', '强化,增幅,材料', '', 60, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'power', '名望提升：一切的前提',
 '名望既是进图门槛，也是交易额度档位的决定因素。6 个账号应优先全部推到最高额度档。',
 '为什么名望排第一：\n· 进不了图就没有产出，名望不够时其他优化都是空谈。\n· 名望档位直接影响非等价交易额度上限（最高档 20 亿/月）。\n· 对 6 账号的用户来说，"每个号都到最高档"带来的额度空间，比单号产出效率更值钱。\n执行顺序：先装备（加名望最直接）→ 再强化附魔 → 最后追细节。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '名望,战力,额度', '', 70, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'power', '装备打造与附魔的投入顺序',
 '优先把"确定性提升"做满：附魔、徽章、锻造这类固定数值的提升，先于随机词条。',
 '建议顺序：\n1) 附魔 / 徽章：固定数值，性价比高，先做。\n2) 强化 / 增幅：等级越高成本越陡，做到收益拐点就停。\n3) 随机词条类：期望不确定，放最后。\n★ 6 个账号平均做不如集中做 —— 先把 1~2 个主力做起来打团本，再用团本产出反哺其他号。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '附魔,徽章,打造', '', 80, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '非等价交易额度是硬约束',
 '非等价交易按名望分档限额，最高档为 20 亿/月。超额会被限制，这是搬砖规划里最硬的一条约束。',
 '重点：\n· 额度是按名望分档的，名望越高额度越大。\n· 最高档为 20 亿/月（用户当前 6 个账号均在此档）。\n· 额度是"按月"的滚动账，不是每天刷新。\n· 集中在大额交易容易撞上限，建议分散到月中完成。\n本软件「额度测算」页就是为这条约束做的：提前算好本月还剩多少空间。',
 '官方交易规则', 'https://dnf.qq.com/webplat/info/news_version3/119/495/498/m22994/202501/964715.shtml', 'official', 'confirmed', '额度,交易,限制', '', 90, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '官方治理范围包含 AHK 与一键宏',
 '官方对自动化工具的治理范围包含 AHK 与一键宏；本软件只做记录，不提供任何自动化。',
 '规则要点：\n· 治理范围包含第三方自动按键类工具（AHK、一键宏等）。\n· 官方支持双开 —— 这是官方功能，与本软件无关但也无需担心。\n· 本产品定位是"额度管理与记录"，不是"自动化工具"，正是为了不触碰这条线。\n建议：把自动化相关的工具链彻底与游戏环境隔离，别在同一台机器上同时跑。',
 '官方规则', 'https://dnf.qq.com/cp/a20260625Purification/', 'official', 'confirmed', '规则,自动化,合规', '', 100, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

-- ─────────────── 梦幻西游 PC（mhxy）───────────────

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '梦幻西游搬砖结构：以"稳定产出"为主',
 '产出以跑环、副本、押镖、抓鬼等日常玩法为主，现金产出稳定但单次量小，靠积累。',
 '日常产出分层：\n· 必做基础：师门、跑环、抓鬼 —— 稳定现金与经验，是保底。\n· 副本与活动：产出装备、宝石、兽决类，看脸但上限高。\n· 生活技能：烹饪、炼药、打造 —— 加工链上有稳定差价。\n风险提示：网易对"牟利画像"和线下交易打击严格，请只做正常游戏内玩法。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '日常,跑环,现金', '', 10, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '副本产出：装备与材料的主要来源',
 '副本是装备、宝石、兽决等高价值物品的主要产地，多数副本有次数限制（按周或按天）。',
 '要点：\n· 有次数限制的副本优先清 —— 漏一次就永久少一次。\n· 副本难度越高产出越好，但失败会浪费时间，量力而行。\n· 产出物先判断"可交易 / 绑定"，可交易部分才是直接收益。\n· 组队效率通常高于单人，但要看队伍稳定性。',
 '副本（各等级段）', '', 'ai_unverified', 'unconfirmed', '副本,装备,宝石', '', 20, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '押镖与跑环：稳定现金来源',
 '押镖和跑环是现金产出最稳定的两类日常，几乎不看脸，靠次数累积。',
 '特点：\n· 押镖：现金产出直接、节奏固定，缺点是耗时较长、路线重复。\n· 跑环：经验与物品奖励兼顾，长期做收益可观。\n· 两者都属于"重复劳动型"，适合作为时间段固定下来的日常。\n用「日程排班」把这类耗时长的固定项排在精力好的时段。',
 '押镖路线 / 跑环', '', 'ai_unverified', 'unconfirmed', '押镖,跑环,现金', '', 30, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '梦幻币的获取途径',
 '梦幻币主要来自日常玩法现金奖励、物品出售与摆摊交易，受交易限制与三界功绩影响。',
 '三条途径：\n1) 玩法现金：师门、押镖、抓鬼等的直接奖励，稳定。\n2) 物品变现：副本/活动产出挂摊或卖给玩家。\n3) 生活技能加工：低买原料高卖成品，赚加工差价。\n★ 注意三界功绩与交易限制会约束交易量与收益，具体规则按当期官方口径为准。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '梦幻币,交易,摆摊', '', 40, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '宝石与兽决的获取',
 '宝石与兽决是价值较高的产出物，主要来自副本、活动与抓宠，价格随服务器行情波动。',
 '获取途径：副本掉落、节日活动、抓宠相关玩法、玩家交易。\n变现建议：\n· 同类物品不同等级价值差异极大，别整批低价处理。\n· 服务器行情波动明显，用「物价台账」记几次再决定卖点。\n· 如果自己也要用，先自用再出售，避免"卖了再买"的差价损耗。',
 '副本 / 活动 / 抓宠', '', 'ai_unverified', 'unconfirmed', '宝石,兽决,行情', '', 50, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'power', '等级与修炼：提升的基础盘',
 '等级决定能参与的玩法范围，修炼决定角色强度上限。等级先行，修炼跟进。',
 '顺序建议：\n1) 等级：很多玩法有等级门槛，等级不够直接被挡在外面。\n2) 修炼：提升属性上限，是长期投入。\n3) 装备与宝石：补充具体属性，随等级同步更新。\n4) 宠物/坐骑：对战力与效率都有帮助，但有独立投入节奏。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '等级,修炼,基础', '', 60, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'power', '装备与宝石的搭配优先级',
 '先保证装备基础属性达标，再用宝石补短；宝石合成等级越高边际收益越明显。',
 '思路：\n· 装备优先看基础属性与适用等级，再考虑附加属性。\n· 宝石按"缺什么补什么"，别只看单价。\n· 低等级宝石合成高等级宝石通常比直接买高级宝石便宜，但要有足够基数。\n· 换装时把旧装备的处理方式算进成本（卖掉 / 分解 / 留给小号）。',
 '全服通用', '', 'ai_unverified', 'unconfirmed', '装备,宝石,搭配', '', 70, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '牟利画像与线下交易风险',
 '网易对"牟利画像"与线下交易打击严格，且历史上外挂案已入刑。请只做正常游戏内玩法。',
 '风险点（务必了解）：\n· 判定看的是行为模式，不只是单笔交易金额。\n· 线下交易（现金换游戏币/物品）是明确打击对象。\n· 自动化工具的治理非常严格，同类案件已有刑事判决先例。\n· 本软件的定位正是"记录与规划"，不提供任何自动化或交易功能，请勿用任何第三方工具扩大规模。',
 '官方规则', 'https://xyq.163.com/client/20251224/12753_1278227.html', 'official', 'confirmed', '规则,风险,线下交易', '', 80, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '三界功绩与交易限制',
 '三界功绩会影响交易相关权限，交易量与频率受限，规划时要把它当成一条硬约束。',
 '要点：\n· 功绩不足会限制部分交易行为，具体门槛以当期官方规则为准。\n· 大额交易前先确认自己的功绩状态，避免做到一半被卡住。\n· 把这条约束纳入月度规划，而不是临时才发现。\n本软件的「额度测算」页可以先把约束记下来，避免凭印象操作。',
 '官方规则', '', 'ai_unverified', 'unconfirmed', '三界功绩,交易,限制', '', 90, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

-- ─────────────── 流放之路 2（poe2）───────────────

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', 'PoE2 搬砖结构：赛季制、物价剧烈波动',
 '产出以刷图掉通货与装备为主，赛季初物价极高、赛季末大幅回落，出货时机比产量更关键。',
 '三条主线：\n1) 刷图掉通货：基础产出，效率取决于清图速度与地图等级。\n2) 装备鉴定：高价值词条装备是暴利来源，但需要会看词条。\n3) 交易兑换：把通货换成主流货币，注意汇率随赛季阶段变化。\n★ 赛季制意味着：同一件东西在赛季第 1 周和第 10 周价格可能差几倍。用「物价台账」记录走势，别凭记忆判断。',
 '赛季服', '', 'ai_unverified', 'unconfirmed', '赛季,通货,波动', '', 10, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '地图刷图：通货与装备的主要产地',
 '地图（高难图）是通货与装备的核心产地，地图等级与词缀决定掉落质量。',
 '要点：\n· 地图等级越高掉落越好，但难度与死亡风险也上升。\n· 地图词缀会影响掉落数量与稀有度，也影响危险程度。\n· 清图速度是效率核心 —— 装配要围绕"快速清屏"而非单体爆发。\n· 高价值掉落往往来自稀有/首领图，可集中资源跑这类图。',
 '地图（Atlas 区域）', '', 'ai_unverified', 'unconfirmed', '刷图,通货,地图', '', 20, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'equip_spot', '首领与终局内容：高价值掉落集中地',
 '终局首领与高难内容掉落最稀有的物品，需要成型的装配与操作。',
 '说明：\n· 终局内容门槛高，建议先把装配做到能稳定通关再谈收益。\n· 掉落中的顶级物品是赛季主要收入来源，但期望值需要大量样本才稳定。\n· 门票/入场材料本身有价值，算收益时要把它算成成本。',
 '终局首领 / 高难内容', '', 'ai_unverified', 'unconfirmed', '首领,终局,稀有', '', 30, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '通货（货币）的获取与兑换',
 '通货来自刷图掉落、拆解装备与交易兑换；不同通货之间的汇率随赛季推进不断变化。',
 '获取途径：\n1) 刷图掉落：主要来源，量与地图数量词缀相关。\n2) 拆解装备：把不需要的装备换成通货材料。\n3) 交易兑换：把冷门通货换成主流货币。\n★ 汇率是动态的 —— 赛季初和赛季末差很多。别用"上次的价格"做决策，用「物价台账」跟踪。',
 '赛季服', '', 'ai_unverified', 'unconfirmed', '通货,兑换,汇率', '', 40, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'acquire', '装备获取与鉴定',
 '装备来自刷图掉落与交易，高价值装备靠"辨认词条"，这是 PoE 系最需要经验的部分。',
 '方法：\n· 先学清楚"哪些词条值钱"（稀有度、等级、影响词条组合）。\n· 掉落物分类处理：明显有价值的留着鉴定/上架，其余的拆解。\n· 上架定价看同类当前价格，不看历史价。\n· 用「物价台账」记下自己卖过的东西与价格，几次之后就有价格直觉了。',
 '赛季服', '', 'ai_unverified', 'unconfirmed', '装备,鉴定,词条', '', 50, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'power', '装配取舍：先能稳定刷图再谈强度',
 'PoE2 的战力提升应服务于"更快更稳地刷图"，纯堆面板数值意义有限。',
 '优先级建议：\n1) 生存能力：能不死才谈效率，死亡会浪费时间与资源。\n2) 清图速度：搬砖的核心指标，AOE/连锁优于单体爆发。\n3) 伤害上限：用来打高难内容与首领。\n4) 词条细节：最后优化，成本陡增。\n★ 别一味追高面板 —— 面板高但刷图慢的装配，搬砖效率反而差。',
 '赛季服', '', 'ai_unverified', 'unconfirmed', '装配,清图,生存', '', 60, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'power', '天赋与技能的投入顺序',
 '先搭好能跑的框架（核心技能 + 关键天赋），再补细节词条。',
 '建议：\n· 先确定一个核心输出技能，围绕它配天赋。\n· 关键节点（生命/防御/核心增伤）优先点满。\n· 装备先满足"技能所需属性"，再追数值。\n· 赛季新版本常有改动，构建方案要按当期版本重新确认（本软件「游戏更新」页可记录）。',
 '赛季服', '', 'ai_unverified', 'unconfirmed', '天赋,技能,构建', '', 70, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '赛季重置导致价格剧烈波动',
 '赛季重置后物价体系几乎重建：赛季初通货紧缺价格高，赛季末大幅贬值。',
 '避坑清单：\n· 不要拿上赛季价格做本赛季节省 —— 差几倍是常态。\n· 赛季末囤积未变现的资产，价值可能腰斩。\n· 赛季初是出货黄金期，但装备也最贵（进本成本高）。\n· 用「物价台账」记录本赛季节点，形成自己的价格曲线。',
 '赛季服', '', 'ai_unverified', 'unconfirmed', '赛季重置,物价,风险', '', 80, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';

INSERT OR IGNORE INTO guide_entries
 (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '第三方程序与宏的规则风险',
 '官方对第三方程序与宏有明确限制，违规可能导致封禁。本软件不提供任何自动化。',
 '要点：\n· 官方规则限制第三方程序与自动宏。\n· 本软件是"只读记录工具"，不注入、不模拟输入、不读写游戏内存。\n· 不要为了效率去用自动化工具，风险与收益不成比例。',
 '官方规则', '', 'ai_unverified', 'unconfirmed', '规则,风险,自动化', '', 90, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';
