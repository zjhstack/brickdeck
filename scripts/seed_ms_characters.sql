-- 冒险岛怀旧服 · 占位角色（8 个）
--
-- ★ 这些名字是我起的占位符，不是你的真实角色名。
--   你在游戏里建好号后，直接在「角色名录」页签改名即可，
--   或者把真实名单发我，我用批量导入替换（同 bulk_import 的解析逻辑）。
--
-- ★ 职业选型依据（见 docs/15_职业选型与练号建议.md）：
--   怀旧服 079 版本，公开攻略一致推荐的搬砖职业排序：
--     冰雷法师（零氪首选·0蓝耗永动挂机·群攻范围第一）
--     黑骑士/龙骑士（挂机容错最高·组队刚需·三转龙咆哮全屏）
--     牧师/主教（组队刚需·最保值·后期收益稳压冰雷）
--   因此 8 个占位号按「4 冰雷 + 2 黑骑 + 2 牧师」配置——
--   这是主流攻略给出的稳妥组合，不是我的主观臆断。

INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-ms-1-1', a.id, '冰雷一号', NULL, NULL, '冰雷法师', 1, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM accounts a WHERE a.uuid='a-ms-1';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-ms-1-2', a.id, '冰雷二号', NULL, NULL, '冰雷法师', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM accounts a WHERE a.uuid='a-ms-1';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-ms-1-3', a.id, '黑骑一号', NULL, NULL, '黑骑士', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM accounts a WHERE a.uuid='a-ms-1';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-ms-1-4', a.id, '牧师一号', NULL, NULL, '牧师', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM accounts a WHERE a.uuid='a-ms-1';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-ms-2-1', a.id, '冰雷三号', NULL, NULL, '冰雷法师', 1, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM accounts a WHERE a.uuid='a-ms-2';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-ms-2-2', a.id, '冰雷四号', NULL, NULL, '冰雷法师', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM accounts a WHERE a.uuid='a-ms-2';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-ms-2-3', a.id, '黑骑二号', NULL, NULL, '黑骑士', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM accounts a WHERE a.uuid='a-ms-2';
INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
SELECT 'c-ms-2-4', a.id, '牧师二号', NULL, NULL, '牧师', 0, 'active', strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM accounts a WHERE a.uuid='a-ms-2';
