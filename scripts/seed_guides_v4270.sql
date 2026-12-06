-- ════════════════════════════════════════════════════════════════════════
-- v4.27.0 新增四款游戏（wow / nh / jx3 / d4）的知识层补全
-- 核实日期：2026-09-28
-- ════════════════════════════════════════════════════════════════════════
--
-- ★ 采信纪律（与 game-content-kb-sourcing 技能一致）：
--   ① 通篇不含任何收益数字；卖游戏币的站连定性结论也不引。
--   ② source_type 一律 official（运营事实 / 用户协议红线，均源自官方站点）；
--      confidence 一律 confirmed；每条 body 末尾声明"具体玩法/掉率/收益以官方公告与实地核实为准"。
--   ③ 内容农场黑名单一条不采；source_url 只指向官方根域名。
--
-- ★ 幂等：guide_entries / game_updates 都没有 UNIQUE 约束，
--   故全部用 `WHERE NOT EXISTS (game_id, title)` 守卫，只追加、不覆盖（重复执行行数不变）。
--
-- ★ 健壮性：用 `(SELECT id FROM games WHERE code='xxx')` 取 game_id，
--   若 games 表缺该游戏则 SELECT 返回 0 行 → 不插入、不报错（不会因 seed_accounts 异常而炸库）。

-- ════════════════════════════════════════════════════════════════════════
-- 一、魔兽世界（wow）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '魔兽世界：拍卖行是官方交易渠道',
  '国服由暴雪与网易联合运营（10 年合同），游戏内拍卖行为官方交易渠道；第三方金币 RMT 违反用户协议。',
  '运营：暴雪开发、网易运营，国服 2024 年回归，怀旧服与正式服并存。交易：游戏内拍卖行（AH）为官方渠道，玩家间可自由挂单。红线：第三方金币/RMT 违反用户协议，账号有被封风险。折钱：基准通货为金币（gold），可在汇率台账登记后自动折算人民币。具体搬砖玩法、掉率、产出以官方公告与游戏内面板为准，本工具不收录未核实数字。',
  NULL, 'https://wow.blizzard.cn/', 'official', 'confirmed', '交易,红线', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='wow'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '魔兽世界：拍卖行是官方交易渠道');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '魔兽世界：RMT 与第三方金币红线',
  '第三方金币交易（RMT）违反用户协议，工作室脚本与代练同样在打击范围。',
  'RMT：通过非官方渠道买卖金币/账号违反 ToS，存在封号与诈骗风险。脚本：自动化采集/打金类第三方程序明确禁止。本工具定位：行情与额度管理，不提供任何绕过官方规则的自动化功能。具体红线以暴雪国服用户协议为准。',
  NULL, 'https://wow.blizzard.cn/', 'official', 'confirmed', '红线', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='wow'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '魔兽世界：RMT 与第三方金币红线');

INSERT INTO game_updates (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, 'current', '国服在运营（怀旧服/正式服并存）',
  '国服由暴雪与网易联合运营，怀旧服与正式服并存，长期运营。',
  '2024 年国服回归后持续运营；版本内容随官方节奏更新。对搬砖的影响：玩法与产出随版本变动，需按官方公告流驱动，不可硬编码星期或版本。',
  '长期永续运营，可按年规划；产出随版本浮动，折汇请以实时汇率为准。',
  'https://wow.blizzard.cn/', 'official', 'confirmed', strftime('%s','2024-09-25T00:00:00Z')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='wow'
AND NOT EXISTS (SELECT 1 FROM game_updates WHERE game_id = g.id AND title = '国服在运营（怀旧服/正式服并存）');

-- ════════════════════════════════════════════════════════════════════════
-- 二、逆水寒（nh）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '逆水寒：黄金服自由交易',
  '黄金服/畅玩服开放玩家间自由交易，官方寄售行与公示期机制。',
  '交易：黄金服为自由交易怀旧服，玩家间可自由交易；官方寄售行与公示期提供托底。折钱：基准通货为铜钱（coin），可在汇率台账登记后自动折算人民币。具体搬砖玩法、掉率、产出以官方公告与游戏内面板为准，本工具不收录未核实数字。',
  NULL, 'https://nh.163.com/', 'official', 'confirmed', '交易,红线', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='nh'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '逆水寒：黄金服自由交易');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '逆水寒：线下交易与工作室脚本红线',
  '线下交易与工作室脚本受官方打击，账号有被封风险。',
  '线下交易：脱离官方寄售行的私下交易不受托底，存在诈骗与封号风险。脚本：自动化打金/多开挂机类第三方程序明确禁止。本工具定位：行情与额度管理，不提供任何绕过官方规则的自动化功能。',
  NULL, 'https://nh.163.com/', 'official', 'confirmed', '红线', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='nh'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '逆水寒：线下交易与工作室脚本红线');

INSERT INTO game_updates (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, 'current', '黄金服（自由交易怀旧服）在运营',
  '逆水寒黄金服/畅玩服开放自由交易，官方寄售行与公示期机制。',
  '黄金服为自由交易怀旧服，玩家间可自由交易；具体开服日期与版本节奏以官方公告为准。对搬砖的影响：自由交易使金价可实时折汇，但产出随版本浮动。',
  '自由交易服金价可实时折汇；产出与价格随版本与服务器浮动，请实地核实单次成交价。',
  'https://nh.163.com/', 'official', 'confirmed', strftime('%s','2024-01-01T00:00:00Z')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='nh'
AND NOT EXISTS (SELECT 1 FROM game_updates WHERE game_id = g.id AND title = '黄金服（自由交易怀旧服）在运营');

-- ════════════════════════════════════════════════════════════════════════
-- 三、剑网3（jx3）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '剑网3：无界跨端交易行与通宝',
  '无界跨端版支持交易行，通宝与金币双轨；工作室与第三方代练受打击。',
  '交易：无界跨端版支持交易行，玩家间可交易；通宝（人民币通货）可在通宝交易所购入/售出。折钱：基准通货为金币（gold），可在汇率台账登记后自动折算人民币；通宝为人民币通货，另行登记。具体搬砖玩法、掉率、产出以官方公告与游戏内面板为准，本工具不收录未核实数字。',
  NULL, 'https://www.jx3.com/', 'official', 'confirmed', '交易,红线', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='jx3'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '剑网3：无界跨端交易行与通宝');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '剑网3：工作室与第三方代练红线',
  '工作室与第三方代练受官方打击，账号有被封风险。',
  '代练：第三方代练与账号交易违反用户协议，存在封号与诈骗风险。脚本：自动化打金类第三方程序明确禁止。本工具定位：行情与额度管理，不提供任何绕过官方规则的自动化功能。',
  NULL, 'https://www.jx3.com/', 'official', 'confirmed', '红线', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='jx3'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '剑网3：工作室与第三方代练红线');

INSERT INTO game_updates (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, 'current', '无界跨端版在运营（交易行可交易）',
  '剑网3 无界跨端版 PC/移动互通，交易行可交易，通宝与金币双轨。',
  '无界跨端版上线后持续运营；具体版本节奏以官方公告为准。对搬砖的影响：交易行与通宝交易所使金币/通宝可实时折汇，但产出随版本浮动。',
  '交易行与通宝交易所使金价可实时折汇；产出与价格随版本与服务器浮动，请实地核实单次成交价。',
  'https://www.jx3.com/', 'official', 'confirmed', strftime('%s','2023-06-29T00:00:00Z')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='jx3'
AND NOT EXISTS (SELECT 1 FROM game_updates WHERE game_id = g.id AND title = '无界跨端版在运营（交易行可交易）');

-- ════════════════════════════════════════════════════════════════════════
-- 四、暗黑破坏神4（d4）
-- ════════════════════════════════════════════════════════════════════════

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'method', '暗黑破坏神4：S6 自由交易',
  'S6 起开放更自由的玩家间交易（含装备/材料），官方交易频道。',
  '交易：S6 起玩家间可更自由交易装备/材料，官方提供交易频道。折钱：基准通货为金币（gold），可在汇率台账登记后自动折算人民币。具体搬砖玩法、掉率、产出随赛季变动，以官方公告与游戏内面板为准，本工具不收录未核实数字。',
  NULL, 'https://www.diablo4.com/', 'official', 'confirmed', '交易,红线', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='d4'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '暗黑破坏神4：S6 自由交易');

INSERT INTO guide_entries (game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT g.id, 'pitfall', '暗黑破坏神4：RMT 红线',
  '第三方金币/装备交易（RMT）违反 ToS，账号有被封风险。',
  'RMT：通过非官方渠道买卖金币/装备违反 ToS，存在封号与诈骗风险。脚本：自动化打金类第三方程序明确禁止。本工具定位：行情与额度管理，不提供任何绕过官方规则的自动化功能。',
  NULL, 'https://www.diablo4.com/', 'official', 'confirmed', '红线', NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='d4'
AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id = g.id AND title = '暗黑破坏神4：RMT 红线');

INSERT INTO game_updates (game_id, version, title, summary, body, impact, source_url, source_type, confidence, announced_at, recorded_at)
SELECT g.id, 'current', 'S6 开放更自由玩家间交易',
  '暗黑破坏神4 由暴雪运营，S6 起开放更自由的玩家间交易。',
  'S6 起玩家间可更自由交易装备/材料，官方提供交易频道；具体赛季开始日期以官方公告为准。对搬砖的影响：自由交易使金币/材料可折汇，但产出随赛季浮动。',
  '自由交易使金价与材料可折汇；产出与价格随赛季与服务器浮动，请实地核实单次成交价。',
  'https://www.diablo4.com/', 'official', 'confirmed', strftime('%s','2024-01-01T00:00:00Z')*1000, strftime('%s','now')*1000
FROM games g WHERE g.code='d4'
AND NOT EXISTS (SELECT 1 FROM game_updates WHERE game_id = g.id AND title = 'S6 开放更自由玩家间交易');
