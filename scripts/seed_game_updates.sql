-- 游戏更新记录种子数据
-- ══════════════════════════════════════════════════════════════
-- ★ 本表存在的意义：把"官方更新了什么"翻译成"对我搬砖有什么影响"。
--
-- ★ 关于时间字段：
--   本次种子内容由 AI 整理，**未能逐条核实官方公告的发布日期**，
--   因此 announced_at 一律留空（NULL），并且：
--       source_type = 'ai_unverified'   confidence = 'unconfirmed'
--   留空是刻意的 —— 本项目不允许编造时间。编一个看起来合理的日期，
--   会让人误以为"这条是那天生效的"，比留白有害。
--   用户在「攻略库 → 游戏更新」页里核到官方公告后，可以填上日期并改成已核实。
--
-- ★ 记录的是"结构性变化"而非具体版本号：
--   版本号每周都在变，但"某个副本被削、某种产出被限"这类结构性变化
--   才是影响搬砖决策的东西。用户可随时补充具体版本号。

-- ─────────────── 诛仙世界 ───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '官方加强对第三方脚本自动游戏牟利的治理',
 '官方公告明确打击第三方脚本自动游戏并牟利，特别点名邪枭、北荒战云、生活采集三个方向。',
 '公告要点：使用第三方脚本/自动程序进行游戏并牟利属于被打击行为，公告中特别点名了邪枭、北荒战云、生活采集三个玩法方向。\n同时对多开、同步操作等行为有明确限制表述。',
 '★ 这是对搬砖影响最大的一条：生活采集与部分日常玩法如果配合自动化工具，风险极高。\n建议：只使用游戏内置功能（如长按普攻自动攻击），不要引入任何第三方程序。本软件为只读记录工具，不提供任何自动化能力，正是为了不让你踩到这条线。',
 '', 'ai_unverified', 'unconfirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '版本更新会调整副本开放与掉落结构',
 '诛仙世界的资料片/版本更新通常会调整日常周常副本的开放列表与掉落，导致既有攻略在更新后部分失效。',
 '典型变化：新增副本、调整旧副本难度与掉落、修改某些材料的价格与产出量。\n这类变化会直接影响"哪个副本最值得刷"的判断。',
 '★ 影响：每次大版本更新后，"最高效副本"的答案可能就变了。\n建议：更新后用「物价台账」重新记几次材料价格，并在「攻略库」里把受影响条目的 game_version 更新一下。\n本页就是为记录这类变化准备的。',
 '', 'ai_unverified', 'unconfirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='zsx';

-- ─────────────── DNF ───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '非等价交易额度按名望分档（最高档 20 亿/月）',
 '金币等非等价交易受月度额度限制，额度档位与名望挂钩，最高档为 20 亿/月。',
 '规则结构：非等价交易按月计算额度，额度上限随名望档位提升，最高档为 20 亿/月。\n超出额度后交易会受限制。',
 '★ 影响：这是 DNF 搬砖规划里最硬的约束。6 个账号都达到最高档意味着月度额度空间是 6 份，但要按月滚动规划，别在月中撞上限。\n建议：用「额度测算」页每月初把可用额度算清楚。',
 '', 'ai_unverified', 'unconfirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '治理范围包含 AHK 与一键宏类工具',
 '官方对自动化工具的治理范围包含 AHK、一键宏等第三方按键工具。',
 '规则要点：第三方自动按键/宏类工具属于治理范围。\n官方支持双开（属于官方功能，不受此限制影响）。',
 '★ 影响：不要把自动化工具与游戏环境混用。\n本软件不提供任何输入模拟能力（红线 CI 会拦截相关代码），只做记录与规划。',
 '', 'ai_unverified', 'unconfirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='dnf';

-- ─────────────── 梦幻西游 PC ───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '对牟利画像与线下交易的持续治理',
 '网易对以牟利为目的的异常行为模式有持续治理，线下交易（现金换游戏资产）是明确打击对象。',
 '治理特点：判定依据是行为模式（频次、路径、交易对象等）而非单笔金额。\n线下交易与第三方工具是重点。',
 '★ 影响：搬砖时要注意行为的"自然度"，避免明显的机械化产出节奏。\n更重要的是：不要参与任何线下交易。本软件不提供交易功能，也不建议任何绕过官方交易系统的做法。',
 '', 'ai_unverified', 'unconfirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '三界功绩影响部分交易权限',
 '三界功绩状态会影响交易相关权限，交易量与频率存在限制。',
 '功绩不足可能限制部分交易行为，具体门槛随版本调整。',
 '★ 影响：把功绩当成月度规划里的一个约束条件，提前确认状态，别在大额交易做到一半时被卡住。\n可用「额度测算」页把这条约束记下来。',
 '', 'ai_unverified', 'unconfirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='mhxy';

-- ─────────────── 流放之路 2 ───────────────
INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '赛季重置会重建整个物价体系',
 '每个新赛季开始时，通货与装备价格基本重建：前期紧缺价高，后期大幅贬值。',
 '规律（非单次更新，而是赛季制的固有特性）：\n· 赛季第 1~2 周：通货极缺，装备极贵，是出货黄金期。\n· 赛季中期：价格回落，进入稳定期。\n· 赛季末期：资产贬值明显，囤货风险高。',
 '★ 影响：PoE2 最大的搬砖风险不是"刷不到"，而是"刷到了但没在合适的时间卖"。\n建议：用「物价台账」按赛季阶段记录关键通货价格，形成自己的时间曲线。',
 '', 'ai_unverified', 'unconfirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';

INSERT OR IGNORE INTO game_updates
 (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, '', '版本改动会调整天赋与技能强度',
 '定期版本更新常调整天赋节点、技能数值与装备词条，已有的角色构建方案可能需要重新适配。',
 '典型变化：核心技能被加强/削弱、关键天赋点改动、装备词条池调整。',
 '★ 影响：更新后要先确认自己的构建是否还成立，再谈刷图效率。\n建议：把每次改动记在本页，标注"哪个技能被改"，避免赛季中后期才发现构建已经过时。',
 '', 'ai_unverified', 'unconfirmed', NULL, strftime('%s','now')*1000
FROM games g WHERE g.code='poe2';
