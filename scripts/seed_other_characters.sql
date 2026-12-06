-- 其余四款游戏的起步账号与角色
--
-- ★ 数量依据（不是拍脑袋，全部来自公开规则或攻略共识）：
--
--   | 游戏      | 账号 | 角色 | 依据 |
--   |-----------|------|------|------|
--   | 梦幻西游PC| 5    | 5    | 公开规则：单IP≤5账号、单设备≤5开。5 是规则上限，不越线 |
--   | PoE2      | 2    | 2    | 攻略一致建议「单角色专注搬砖，别多角色分散资源」；且官方严打批量多开 |
--   | 火炬之光  | 2    | 2    | 攻略建议「正常单开/少量多开」，不碰大规模多开 |
--   | 永恒之塔2 | 2    | 4    | 多开小号采集是公开策略，但**国服规则未定**，故克制为 2 账号 |
--
-- ★ 这是「起步最小集」，不是最终规模。
--   跑通后要不要加，由你自己定——规模是画像因子，我不替你决定。
--
-- ★ 职业选型依据见 docs/17_各游戏起步攻略.md

-- ── 1) 区服 ────────────────────────────────────────────
INSERT OR IGNORE INTO servers (uuid, game_id, name, region, is_official, created_at) VALUES
 ('s-mhxy-hq',  (SELECT id FROM games WHERE code='mhxy'), '待选区（建议三年外大红区）', 'CN', 1, strftime('%s','now')*1000),
 ('s-poe2-sq',  (SELECT id FROM games WHERE code='poe2'), '赛季服',                     'CN', 1, strftime('%s','now')*1000),
 ('s-tli-sq',   (SELECT id FROM games WHERE code='tli'),  '赛季服',                     'CN', 1, strftime('%s','now')*1000),
 ('s-aion2-cn', (SELECT id FROM games WHERE code='aion2'),'国服待定',                   'CN', 1, strftime('%s','now')*1000);

-- ── 2) 账号 ────────────────────────────────────────────
-- 梦幻西游 PC：5 个（规则上限）
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-mhxy-1', g.id, s.id, '梦幻-1号', 'active', '五开阵容位1；单IP≤5、单设备≤5开为公开规则上限', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='mhxy' AND s.uuid='s-mhxy-hq';
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-mhxy-2', g.id, s.id, '梦幻-2号', 'active', '五开阵容位2', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='mhxy' AND s.uuid='s-mhxy-hq';
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-mhxy-3', g.id, s.id, '梦幻-3号', 'active', '五开阵容位3', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='mhxy' AND s.uuid='s-mhxy-hq';
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-mhxy-4', g.id, s.id, '梦幻-4号', 'active', '五开阵容位4', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='mhxy' AND s.uuid='s-mhxy-hq';
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-mhxy-5', g.id, s.id, '梦幻-5号', 'active', '五开阵容位5；已满规则上限，不要再加', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='mhxy' AND s.uuid='s-mhxy-hq';

-- PoE2：2 个
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-poe2-1', g.id, s.id, 'PoE2-主号', 'active', '赛季制；每赛季经济重置，赛季初物价最高', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='poe2' AND s.uuid='s-poe2-sq';
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-poe2-2', g.id, s.id, 'PoE2-备用', 'active', '可选；官方严打批量多开，不建议再加', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='poe2' AND s.uuid='s-poe2-sq';

-- 火炬之光：2 个
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-tli-1', g.id, s.id, '火炬-主号', 'active', '赛季制；SS赛季初火价最高', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='tli' AND s.uuid='s-tli-sq';
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-tli-2', g.id, s.id, '火炬-备用', 'active', '可选；建议单开/少量多开', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='tli' AND s.uuid='s-tli-sq';

-- 永恒之塔2：2 个（国服规则未定，克制）
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-aion2-1', g.id, s.id, 'AION2-主号', 'active', '国服规则尚未完全确定，投入需克制', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='aion2' AND s.uuid='s-aion2-cn';
INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
SELECT 'a-aion2-2', g.id, s.id, 'AION2-采集号', 'active', '生活技能采集小号（公开策略）；规则未定，暂不加更多', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g, servers s WHERE g.code='aion2' AND s.uuid='s-aion2-cn';

-- ── 3) 角色 ────────────────────────────────────────────
-- 梦幻西游 PC：五开阵容。攻略一致推荐固伤组合（成本低、通刷日常）
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-mhxy-1', a.id, '普陀-固伤1', NULL, NULL, '普陀山', 1, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-mhxy-1';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-mhxy-2', a.id, '普陀-固伤2', NULL, NULL, '普陀山', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-mhxy-2';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-mhxy-3', a.id, '普陀-固伤3', NULL, NULL, '普陀山', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-mhxy-3';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-mhxy-4', a.id, '女儿村-固伤', NULL, NULL, '女儿村', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-mhxy-4';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-mhxy-5', a.id, '地府-固伤', NULL, NULL, '阴曹地府', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-mhxy-5';

-- PoE2：女巫召唤流（新手最稳，装备要求低）
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-poe2-1', a.id, '女巫-召唤流', NULL, NULL, '女巫·召唤灵体', 1, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-poe2-1';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-poe2-2', a.id, '浴火-烈焰奔流', NULL, NULL, '浴火师·烈焰奔流', 1, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-poe2-2';

-- 火炬之光：狂人（雷恩）—— 多来源一致称「搬砖之王」
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-tli-1', a.id, '狂人-雷恩', NULL, NULL, '狂人·雷恩', 1, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-tli-1';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-tli-2', a.id, '召唤-莫托', NULL, NULL, '召唤·莫托', 1, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-tli-2';

-- 永恒之塔2：弓星（单刷）+ 生活号
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-aion2-1', a.id, '弓星-单刷', NULL, NULL, '弓星', 1, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-aion2-1';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-aion2-2', a.id, '守护-组队', NULL, NULL, '守护星', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-aion2-1';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-aion2-3', a.id, '采集号-采矿', NULL, NULL, '采集·采矿', 1, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-aion2-2';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-aion2-4', a.id, '采集号-采药', NULL, NULL, '采集·采药', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000 FROM accounts a WHERE a.uuid='a-aion2-2';
