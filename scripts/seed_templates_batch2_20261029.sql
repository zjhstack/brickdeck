-- ============================================================================
-- 增量内容脚本（批2）：wf（星际战甲 Warframe）/ mscw（冒险岛经典世界 CW）/ dnd（Dark and Darker）
-- 日期：2026-10-29
-- 背景：批1（2026-10-29）已补 msg 8 条 + tlbb 9 条。真库探针显示仍有 11 款 0 模板，
--   本批挑其中**日常循环机制明确、我有把握写准**的 3 款补上：
--     · wf   星际战甲（DE）：每日突击 / 集团 / 警报 / 裂隙 / 入侵 + 午夜电波周常
--     · mscw 冒险岛经典世界：每日 Boss / 怪物公园 / 乌鲁斯 + 周本 + 农币（与 ms、msg 同族但版本不同）
--     · dnd  Dark and Darker：地城摸金 / 商人任务 / 制造 + 高赌注 + 市场
--   ⚠️ 剩下的 lom（诡秘之主）/ ro3（仙境传说3）/ wowf（魔兽世界:无限）/ yy16（燕云十六声）/
--      df（三角洲行动）/ eve（EVE:晨曦）/ cs2 本批**不补** —— 其日常结构或重置时刻我无法
--      确认到能负责的程度，硬写等于编造内容，违反「内容必须可溯源」红线。留待逐款核实。
--   ⚠️ aion2（永恒之塔2 国服）placeholder_only，模板数锁定 0，永远不补（走 aion2g）。
-- 纪律（与批1 一致）：
--   ① 幂等（WHERE NOT EXISTS 按 task_code / 标题去重）；只追加不覆盖。
--   ② 不写任何收益/金价数字；奖励只列产出结构（物品名），不录数量。
--   ③ reset_at 一律 NULL（官方未公开本地重置时刻 → 禁止硬编码，以游戏内为准）。
--   ④ confidence 统一 unconfirmed；guide_entries 落 ai_unverified 档（用户核对后改）。
--   ⑤ sources_json 只引**官方站域名**，note 里写明「非具体出处、未经逐条核对」——
--      不编造任何一条具体页面 URL（编 URL 比不写来源更糟）。
--   ⑥ 枚举取值严格照真库现值：cycle ∈ daily/weekly/seasonal/unlimited；
--      category ∈ daily_life/dungeon_dynamic/dungeon_hard5/dungeon_legacy/dungeon_normal/
--      dungeon_raid/dungeon_weekly/field/guild/party_quest/pvp/season；
--      completion_scope ∈ account/character。
-- ============================================================================

-- ===================== wf（星际战甲 Warframe，code='wf'） =====================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wf-tpl-sortie', (SELECT id FROM games WHERE code='wf'), 'wf_d_sortie', '每日突击（Sortie，3 段连续）', 'daily', NULL, 'unconfirmed',
  '[{"note":"需完成主线「第二场梦」并解锁突击","confidence":"community"}]',
  '[{"scope":"account","period":"daily","max":1,"note":"每天一组 3 段，奖励含突击专属强化MOD与遗物","confidence":"community"}]',
  '[]',
  '[{"item":"突击奖励（遗物 / 强化MOD部件）","note":"不录数量"}]',
  25, 'unconfirmed', 1, 1,
  'Warframe 长期运营版本',
  '[{"url":"https://www.warframe.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对；重置时刻以游戏内倒计时为准）"}]',
  'dungeon_normal', 'account', 220, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wf_d_sortie');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wf-tpl-syndicate', (SELECT id FROM games WHERE code='wf'), 'wf_d_syndicate', '集团任务（Syndicate 每日声望）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"每日声望有上限，随段位提升；同时接多集团会互相拉扯声望","confidence":"community"}]',
  '[]',
  '[{"item":"集团声望 / 集团专属武器与MOD","note":"不录数量"}]',
  30, 'unconfirmed', 1, 1,
  'Warframe 长期运营版本',
  '[{"url":"https://www.warframe.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'daily_life', 'character', 221, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wf_d_syndicate');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wf-tpl-alert', (SELECT id FROM games WHERE code='wf'), 'wf_d_alert', '警报任务（Alerts，限时不固定）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"随机刷新、有时限，错过不补","confidence":"community"}]',
  '[]',
  '[{"item":"现金 / 特殊材料（视警报而定）","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  'Warframe 长期运营版本',
  '[{"url":"https://www.warframe.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'field', 'account', 222, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wf_d_alert');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wf-tpl-fissure', (SELECT id FROM games WHERE code='wf'), 'wf_u_fissure', '虚空遗物裂隙（Void Fissure 开荒）', 'unlimited', NULL, 'unconfirmed',
  '[{"note":"需持有对应纪元遗物","confidence":"community"}]',
  '[{"scope":"character","period":"unlimited","note":"裂隙轮换刷新，每次消耗一个遗物；组队可共享选择","confidence":"community"}]',
  '[{"item":"遗物（每次消耗 1 个）","note":"不录数量"}]',
  '[{"item":"遗物内的 Prime 部件 / 虚空光体","note":"不录数量"}]',
  12, 'unconfirmed', 1, 1,
  'Warframe 长期运营版本',
  '[{"url":"https://www.warframe.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'dungeon_dynamic', 'character', 223, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wf_u_fissure');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wf-tpl-invasion', (SELECT id FROM games WHERE code='wf'), 'wf_u_invasion', '入侵（Invasion，阵营选择）', 'unlimited', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"unlimited","note":"每轮有时限；选阵营影响声望走向","confidence":"community"}]',
  '[]',
  '[{"item":"材料 / 武器部件（视入侵奖励）","note":"不录数量"}]',
  8, 'unconfirmed', 1, 1,
  'Warframe 长期运营版本',
  '[{"url":"https://www.warframe.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'field', 'account', 224, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wf_u_invasion');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wf-tpl-nightwave', (SELECT id FROM games WHERE code='wf'), 'wf_w_nightwave', '午夜电波（Nightwave 周常与赛季）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"weekly","note":"每周刷新一组行动；赛季期内累积声望换奖励","confidence":"community"}]',
  '[]',
  '[{"item":"电波声望 / 赛季奖励（外观、资源、武器）","note":"不录数量"}]',
  40, 'unconfirmed', 1, 1,
  'Warframe 长期运营版本',
  '[{"url":"https://www.warframe.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'season', 'account', 225, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wf_w_nightwave');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wf-tpl-maroo', (SELECT id FROM games WHERE code='wf'), 'wf_w_maroo', '玛鲁宝库周常（Ayatan 雕像）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"weekly","max":1,"note":"每周一座 Ayatan 雕像任务","confidence":"community"}]',
  '[]',
  '[{"item":"Ayatan 雕像（可换内融核心）","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  'Warframe 长期运营版本',
  '[{"url":"https://www.warframe.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'daily_life', 'character', 226, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wf_w_maroo');

-- ===================== mscw（冒险岛经典世界 CW，code='mscw'） =====================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'mscw-tpl-dailyboss', (SELECT id FROM games WHERE code='mscw'), 'mscw_d_dailyboss', '每日 Boss（扎昆 / 希拉 / 麦格纳斯…）', 'daily', NULL, 'unconfirmed',
  '[{"note":"需达到各 Boss 的等级与前置要求","confidence":"community"}]',
  '[{"scope":"character","period":"daily","note":"经典版本 Boss 每日可打，掉结晶卖 NPC 换 meso","confidence":"community"}]',
  '[]',
  '[{"item":"Boss 结晶（卖 NPC 换 meso）","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '冒险岛经典世界（Classic World）',
  '[{"url":"https://maplestory.nexon.com/","type":"official","note":"冒险岛官网首页（非具体出处；本条按经典版本通用机制整理，重置时刻以游戏内为准）"}]',
  'dungeon_normal', 'character', 230, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'mscw_d_dailyboss');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'mscw-tpl-monsterpark', (SELECT id FROM games WHERE code='mscw'), 'mscw_d_monsterpark', '怪物公园（Monster Park）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"每日次数有限，多余次数需门票","confidence":"community"}]',
  '[]',
  '[{"item":"怪物公园币 / 经验","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '冒险岛经典世界（Classic World）',
  '[{"url":"https://maplestory.nexon.com/","type":"official","note":"冒险岛官网首页（非具体出处，未经逐条核对）"}]',
  'dungeon_dynamic', 'character', 231, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'mscw_d_monsterpark');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'mscw-tpl-ursus', (SELECT id FROM games WHERE code='mscw'), 'mscw_d_ursus', '乌鲁斯（Ursus 限时狩猎）', 'daily', NULL, 'unconfirmed',
  '[{"note":"需组队，限时开放时段","confidence":"community"}]',
  '[{"scope":"account","period":"daily","note":"限时时段内按伤害结算，是经典版本主要 meso 来源之一","confidence":"community"}]',
  '[]',
  '[{"item":"meso（按伤害结算）","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '冒险岛经典世界（Classic World）',
  '[{"url":"https://maplestory.nexon.com/","type":"official","note":"冒险岛官网首页（非具体出处；开放时段以游戏内公告为准）"}]',
  'field', 'account', 232, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'mscw_d_ursus');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'mscw-tpl-themedungeon', (SELECT id FROM games WHERE code='mscw'), 'mscw_d_themedungeon', '主题副本日常', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"经典版本主题副本每日可刷","confidence":"community"}]',
  '[]',
  '[{"item":"主题副本币 / 装备材料","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '冒险岛经典世界（Classic World）',
  '[{"url":"https://maplestory.nexon.com/","type":"official","note":"冒险岛官网首页（非具体出处，未经逐条核对）"}]',
  'dungeon_legacy', 'character', 233, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'mscw_d_themedungeon');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'mscw-tpl-weeklyboss', (SELECT id FROM games WHERE code='mscw'), 'mscw_w_weeklyboss', '每周 Boss（品克缤 / 暗黑龙王…）', 'weekly', NULL, 'unconfirmed',
  '[{"note":"需完成前置并达到等级要求","confidence":"community"}]',
  '[{"scope":"character","period":"weekly","note":"周重置后才可再打；结晶价值高于日 Boss","confidence":"community"}]',
  '[]',
  '[{"item":"高价 Boss 结晶","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '冒险岛经典世界（Classic World）',
  '[{"url":"https://maplestory.nexon.com/","type":"official","note":"冒险岛官网首页（非具体出处；周重置时刻以游戏内为准）"}]',
  'dungeon_raid', 'character', 234, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'mscw_w_weeklyboss');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'mscw-tpl-mesofarm', (SELECT id FROM games WHERE code='mscw'), 'mscw_u_mesofarm', '打钱图农币（野外刷怪）', 'unlimited', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"unlimited","note":"经典版本野外 meso 掉落为主要来源；注意疲劳与频道竞争","confidence":"community"}]',
  '[]',
  '[{"item":"meso 与掉落物","note":"不录数量"}]',
  60, 'unconfirmed', 1, 1,
  '冒险岛经典世界（Classic World）',
  '[{"url":"https://maplestory.nexon.com/","type":"official","note":"冒险岛官网首页（非具体出处，未经逐条核对）"}]',
  'field', 'character', 235, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'mscw_u_mesofarm');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'mscw-tpl-event', (SELECT id FROM games WHERE code='mscw'), 'mscw_s_event', '版本活动副本（限时开放）', 'seasonal', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"seasonal","note":"随版本活动开放，结束后关闭","confidence":"community"}]',
  '[]',
  '[{"item":"活动币 / 活动奖励","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '冒险岛经典世界（Classic World）',
  '[{"url":"https://maplestory.nexon.com/","type":"official","note":"冒险岛官网首页（非具体出处；开放期以官方公告为准）"}]',
  'season', 'account', 236, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'mscw_s_event');

-- ===================== dnd（Dark and Darker，code='dnd'） =====================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'dnd-tpl-gather', (SELECT id FROM games WHERE code='dnd'), 'dnd_u_gather', '地城摸金（哥布林洞穴 / 遗迹）', 'unlimited', NULL, 'unconfirmed',
  '[{"note":"需携带装备进入；死亡掉落全部携带物","confidence":"community"}]',
  '[{"scope":"character","period":"unlimited","note":"高风险高回报：活着撤离才保住收获","confidence":"community"}]',
  '[{"item":"带入的装备（死亡全掉）","note":"不录数量"}]',
  '[{"item":"地城内战利品（装备 / 材料 / 金币）","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  'Dark and Darker（赛季制）',
  '[{"url":"https://darkanddarker.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'dungeon_dynamic', 'character', 240, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'dnd_u_gather');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'dnd-tpl-quest', (SELECT id FROM games WHERE code='dnd'), 'dnd_d_quest', '商人任务（Quests）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"各商人每日可接任务，交材料换声望与奖励","confidence":"community"}]',
  '[{"item":"任务所需材料","note":"不录数量"}]',
  '[{"item":"商人声望 / 装备与材料","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  'Dark and Darker（赛季制）',
  '[{"url":"https://darkanddarker.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'daily_life', 'character', 241, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'dnd_d_quest');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'dnd-tpl-craft', (SELECT id FROM games WHERE code='dnd'), 'dnd_d_craft', '制造与提炼（Crafting）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"提炼/制造有冷却或材料门槛","confidence":"community"}]',
  '[{"item":"原材料","note":"不录数量"}]',
  '[{"item":"成品装备 / 消耗品","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  'Dark and Darker（赛季制）',
  '[{"url":"https://darkanddarker.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'daily_life', 'account', 242, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'dnd_d_craft');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'dnd-tpl-highroller', (SELECT id FROM games WHERE code='dnd'), 'dnd_u_highroller', '高赌注模式（High Roller）', 'unlimited', NULL, 'unconfirmed',
  '[{"note":"需消耗门票进入；敌人与掉落等级更高","confidence":"community"}]',
  '[{"scope":"character","period":"unlimited","note":"高门槛高回报，适合装备成型后","confidence":"community"}]',
  '[{"item":"高赌注门票","note":"不录数量"}]',
  '[{"item":"高等级战利品","note":"不录数量"}]',
  25, 'unconfirmed', 1, 1,
  'Dark and Darker（赛季制）',
  '[{"url":"https://darkanddarker.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'dungeon_hard5', 'character', 243, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'dnd_u_highroller');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'dnd-tpl-market', (SELECT id FROM games WHERE code='dnd'), 'dnd_u_market', '市场挂单与倒卖', 'unlimited', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"unlimited","note":"不进地城也能变现：低买高卖，注意手续费与价格波动","confidence":"community"}]',
  '[{"item":"本金（挂单占用）","note":"不录数量"}]',
  '[{"item":"金币（差价）","note":"不录数量"}]',
  10, 'unconfirmed', 0, 1,
  'Dark and Darker（赛季制）',
  '[{"url":"https://darkanddarker.com/","type":"official","note":"官方站首页（非具体出处，未经逐条核对）"}]',
  'daily_life', 'account', 244, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'dnd_u_market');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'dnd-tpl-season', (SELECT id FROM games WHERE code='dnd'), 'dnd_s_season', '赛季排行与赛季奖励', 'seasonal', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"seasonal","note":"赛季结束结算并清档，奖励按段位发放","confidence":"community"}]',
  '[]',
  '[{"item":"赛季奖励（外观 / 赛季积分）","note":"不录数量"}]',
  0, 'unconfirmed', 1, 1,
  'Dark and Darker（赛季制）',
  '[{"url":"https://darkanddarker.com/","type":"official","note":"官方站首页（非具体出处；赛季清档时间与奖励以官方公告为准）"}]',
  'season', 'account', 245, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'dnd_s_season');

-- ===================== 攻略（每款 2 条：method + pitfall） =====================

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='wf'), 'method', '星际战甲 搬砖主线',
  'Prime 部件是主要变现物；靠开遗物与周常累积，走官方交易而非私下换钱。',
  '① 主要变现物是 Prime 部件与稀有 MOD：刷裂隙开遗物 → 集齐部件 → 在游戏内交易频道卖白金；② 每日突击与集团任务给稳定遗物和声望；③ 午夜电波按周做，赛季奖励别漏；④ 官方允许玩家间白金交易，但**白金换真钱属于违规变现**，风险自担。',
  '中继站 / 交易频道 / 裂隙',
  'https://www.warframe.com/', 'ai_unverified', 'unconfirmed', '起步,变现,裂隙', 'Warframe', 220, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='wf') AND title='星际战甲 搬砖主线');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='wf'), 'pitfall', '星际战甲 变现红线与坑',
  '白金换真钱违规；别信私下转账，别外挂自动刷。',
  '① 官方 ToS 禁止将白金兑换为真实货币，私下交易极易被骗且可能封号；② 禁用脚本/自动刷图（反作弊会封）；③ 交易前先查市场行情再定价，别被压价；④ 高赌注类高风险玩法量力而行。',
  NULL,
  'https://www.warframe.com/', 'ai_unverified', 'unconfirmed', '避坑,风控,合规', 'Warframe', 221, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='wf') AND title='星际战甲 变现红线与坑');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='mscw'), 'method', '冒险岛经典世界 搬砖主线',
  '经典版本 meso 主要来自野外刷怪与 Boss 结晶；多号同刷收益叠。',
  '① 经典版本（Classic World）与怀旧服 / GMS 是三套独立经济，物价与单价不可互相套用；② 主要来源：野外打钱图刷 meso + 每日 Boss 结晶卖 NPC + 乌鲁斯按伤害结算；③ 周本（品克缤 / 暗黑龙王）结晶单价更高，别漏；④ 多号同刷收益叠加，但行为高度重复注意风控。',
  '打钱图 / Boss 入口 / 自由市场',
  'https://maplestory.nexon.com/', 'ai_unverified', 'unconfirmed', '起步,变现,经典版本', 'Classic World', 230, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='mscw') AND title='冒险岛经典世界 搬砖主线');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='mscw'), 'pitfall', '冒险岛经典世界 三服经济不可混',
  '经典世界 / 怀旧服 / GMS 三套经济，单价差可达百倍；别拿别的服的数字套这里。',
  '① 三套经济互相独立：GMS 与国服怀旧、经典新服单价差异极大，**跨服套数字必然出错**；② 开服越新单价越高，随时间回落；③ 绝不向私聊卖 meso 的骗子买币（盗卡 meso 会连坐处罚）；④ 版本活动结束后相关产出会跌价，别囤过期货。',
  NULL,
  'https://maplestory.nexon.com/', 'ai_unverified', 'unconfirmed', '避坑,风控,货币', 'Classic World', 231, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='mscw') AND title='冒险岛经典世界 三服经济不可混');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='dnd'), 'method', 'Dark and Darker 搬砖主线',
  '摸金撤离是核心：活着出去才算赚；不进地城也能靠市场倒卖变现。',
  '① 核心循环是「进地城搜集 → 活着撤离 → 卖装备材料换金币」：死亡会掉落全部携带物，**保命优先于贪心**；② 商人任务每天接，交材料换声望与装备；③ 装备成型后再进高赌注，别裸装送；④ 不想打就去市场低买高卖，注意手续费。',
  '地城入口 / 商人处 / 市场',
  'https://darkanddarker.com/', 'ai_unverified', 'unconfirmed', '起步,变现,摸金', '赛季制', 240, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='dnd') AND title='Dark and Darker 搬砖主线');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='dnd'), 'pitfall', 'Dark and Darker 赛季清档与风控',
  '赛季结束会清档，囤货要赶在结算前；外挂与代打是封号重灾区。',
  '① 赛季制游戏：赛季结束会**清档**，囤积的金币与装备要做取舍，别囤到最后一刻砸手里；② 严禁脚本 / 自动摸金 / 代打（反作弊封号）；③ 本作以 PVPVE 为主，高价值局被截胡是常态，别把预期收益当已到账；④ 平台交易注意账号安全，别共用账号。',
  NULL,
  'https://darkanddarker.com/', 'ai_unverified', 'unconfirmed', '避坑,风控,赛季', '赛季制', 241, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='dnd') AND title='Dark and Darker 赛季清档与风控');
