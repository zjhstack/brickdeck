-- v4.124.0 补丁：统一打卡栏「全局默认任务类型」扩围（依据多源调研补两类被漏掉的通用日常）
--
-- 背景：v4.124.0 初版默认任务类型列了 11 类（师门/悬赏/日常本/困难本/周常本/世界BOSS/
-- 生活采集/生活制造/跑商押镖/帮派/限时活动签到）。调研（官网、官方社区、论坛、资讯平台、
-- 短视频任务清单，见 0059 头部）发现还有两类在所有搬砖游戏里都反复出现、却没列进去：
--   ① 成就 / 图鉴日常（成就任务、探索/收藏/NPC 好感等，多款游戏把它列为日常或周常可清项）；
--   ② 竞技场 / PVP 日常（竞技场挑战、战场、比武等，常作为活跃度或日常必做项）。
-- 两者都是「每日/每周可勾选完成」的通用打卡类型，与现有 11 类同构，补进全局默认即可。
--
-- ★ 纪律（与 0059 一致）：只写「任务类型模板」，不写任何收益/金价数字、不绑定具体角色；
--   全局默认用 game_id = NULL；INSERT 一律 WHERE NOT EXISTS 幂等。

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'achievement', '成就/图鉴日常', '成就、图鉴、探索、收藏、NPC好感等可清项', 12, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'achievement');

INSERT INTO checkin_task_defs (game_id, task_code, name, description, sort_order, builtin, disabled, created_at, updated_at)
SELECT NULL, 'pvp', '竞技场/PVP日常', '竞技场挑战、战场、比武等对抗类日常', 13, 1, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM checkin_task_defs WHERE game_id IS NULL AND task_code = 'pvp');
