-- ============================================================================
-- 增量内容脚本（批1）：msg（冒险岛国际服 GMS）/ tlbb（天龙八部）
-- 日期：2026-10-29
-- 背景：13 款游戏 task_templates 为空（见 docs/25）。本批补 2 款结构清晰、来源可溯源的游戏。
--   草稿见 docs/_草稿_20261029_内容扩围批1.md（用户审查过）。
--   ⚠️ aion2（永恒之塔2 国服）按项目纪律为 placeholder_only（未上线、用户不玩国服），
--     模板数被 auto_fill 测试锁定为 0，故本批不含 aion2 国服任何内容；如需国服资料请走 aion2g（全球版，已有 11 条）。
-- 纪律：
--   ① 幂等（WHERE NOT EXISTS 按 task_code 去重）；只追加不覆盖。
--   ② 不写任何收益/金价数字；奖励只列产出结构（物品名），不录数量。
--   ③ reset_at 一律 NULL（官方未公开本地重置时刻 → 禁止硬编码，以游戏内为准）。
--   ④ confidence 统一 unconfirmed（社区来源≠官方）；guide_entries 落 ai_unverified 档（用户联网核对后改）。
--   ⑤ 来源：官方站优先，社区攻略站交叉印证；每条 sources_json 标 URL + type。
--   ⑥ 不含 aion2 国服（placeholder_only，模板锁定 0 条）；延后未做：mscw / yy16（来源多为商业站/自媒体，待用户核官方重置时间）；
--      wowf（11-05 上线）/ ro3（币种待确认）/ lom（官方未公开任务结构）。
-- 列清单沿用 seed_aion2g_templates_20261028.sql 的 22 列（category / completion_scope 由后续迁移补出）。
-- ============================================================================

-- ===================== msg（冒险岛国际服 GMS，code='msg'） =====================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'msg-tpl-dailyboss', (SELECT id FROM games WHERE code='msg'), 'msg_d_dailyboss', '每日 Boss（Zakum/Horntail/Magnus…）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"官方论坛：F4 Boss 菜单，掉结晶卖城镇 Collector NPC 换 meso","confidence":"community"}]',
  '[]',
  '[{"item":"结晶（卖 NPC 换 meso）","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '冒险岛国际服（Nexon Global）长期运营',
  '[{"url":"https://forums.maplestory.nexon.net/discussion/35023/how-do-you-farm-a-lot-of-mesos","type":"community","note":"GMS Boss 结晶（官方论坛）"}]',
  'dungeon_normal', 'character', 200, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'msg_d_dailyboss');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'msg-tpl-weeklyboss', (SELECT id FROM games WHERE code='msg'), 'msg_w_weeklyboss', '每周 Boss（CRA/Lotus/Damien…）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"weekly","max":180,"note":"社区：周四 00:00 UTC 重置；每世界账号周上限 180 次（高价结晶）","confidence":"estimate"}]',
  '[]',
  '[{"item":"高价结晶（卖 NPC）","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '冒险岛国际服（Nexon Global）长期运营',
  '[{"url":"https://forums.maplestory.nexon.net/discussion/35023/how-do-you-farm-a-lot-of-mesos","type":"community","note":"GMS 周本重置与上限（官方论坛）"}]',
  'dungeon_weekly', 'character', 210, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'msg_w_weeklyboss');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'msg-tpl-monsterpark', (SELECT id FROM games WHERE code='msg'), 'msg_d_monsterpark', '怪物公园（Monster Park）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":7,"note":"社区：105+ 级；7 次/周（2 免费+5 票），周日双倍箱","confidence":"community"}]',
  '[]',
  '[{"item":"成长币/经验","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '冒险岛国际服（Nexon Global）长期运营',
  '[{"url":"https://games-best.net/maplestory-training-guide-leveling-maps","type":"community","note":"GMS Monster Park（社区指南）"}]',
  'dungeon_normal', 'character', 220, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'msg_d_monsterpark');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'msg-tpl-mapletour', (SELECT id FROM games WHERE code='msg'), 'msg_d_mapletour', 'Maple Tour', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":7,"note":"社区：105+ 级；7 次/周","confidence":"community"}]',
  '[]',
  '[{"item":"meso / 材料","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '冒险岛国际服（Nexon Global）长期运营',
  '[{"url":"https://games-best.net/maplestory-training-guide-leveling-maps","type":"community","note":"GMS Maple Tour（社区指南）"}]',
  'dungeon_normal', 'character', 230, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'msg_d_mapletour');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'msg-tpl-ursus', (SELECT id FROM games WHERE code='msg'), 'msg_d_ursus', 'Ursus', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"社区：18 人按窗口，双倍 meso 时段收益更高","confidence":"community"}]',
  '[]',
  '[{"item":"meso（按贡献排名）","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '冒险岛国际服（Nexon Global）长期运营',
  '[{"url":"https://games-best.net/maplestory-training-guide-leveling-maps","type":"community","note":"GMS Ursus（社区指南）"}]',
  'daily_life', 'character', 240, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'msg_d_ursus');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'msg-tpl-symbol', (SELECT id FROM games WHERE code='msg'), 'msg_d_symbol', '神秘河/格兰迪斯 每日任务（六区符号）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"社区：200+ / 260+ 级解锁","confidence":"community"}]',
  '[]',
  '[{"item":"符号/EXP","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '冒险岛国际服（Nexon Global）长期运营',
  '[{"url":"https://games-best.net/maplestory-training-guide-leveling-maps","type":"community","note":"GMS 符号任务（社区指南）"}]',
  'daily_life', 'character', 250, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'msg_d_symbol');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'msg-tpl-ardentmill', (SELECT id FROM games WHERE code='msg'), 'msg_d_ardentmill', '采集制造（Ardentmill）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","max":500,"note":"社区：疲劳 500/日，草药→药水材料稳定需求","confidence":"community"}]',
  '[]',
  '[{"item":"药水材料（可交易）","note":"不录数量"}]',
  20, 'unconfirmed', 0, 1,
  '冒险岛国际服（Nexon Global）长期运营',
  '[{"url":"https://vortexgaming.io/en/postdetail/1297322","type":"community","note":"GMS 生活技能（社区指南）"}]',
  'daily_life', 'character', 260, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'msg_d_ardentmill');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'msg-tpl-grind', (SELECT id FROM games WHERE code='msg'), 'msg_d_grind', '地图刷怪（meso/掉落）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"社区：后期高效，需 meso 获取率/掉率装备 + 磁铁宠物","confidence":"community"}]',
  '[]',
  '[{"item":"meso / 掉落装备","note":"不录数量"}]',
  30, 'unconfirmed', 0, 1,
  '冒险岛国际服（Nexon Global）长期运营',
  '[{"url":"https://gamemarket.gg/maplestory-meso-farming-guide-2026","type":"community","note":"GMS 刷怪（社区指南）"}]',
  'field', 'character', 270, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'msg_d_grind');

-- ===================== tlbb（天龙八部，code='tlbb'） =====================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tlbb-tpl-sect', (SELECT id FROM games WHERE code='tlbb'), 'tlbb_d_sect', '门派任务（十环）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"社区：高星级目标金币/经验加成更高","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"金币/经验","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '天龙八部（藏宝阁/摆摊交易）',
  '[{"url":"https://www.621zxw.cn/gn/18339.html","type":"community","note":"天龙八部门派任务（社区指南）"}]',
  'daily_life', 'character', 200, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tlbb_d_sect');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tlbb-tpl-escort', (SELECT id FROM games WHERE code='tlbb'), 'tlbb_d_escort', '帮会运镖', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","max":5,"note":"社区：初级洛阳→苏州 金币/次；高级大理→灵鹫宫需轻功3级","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"金币","note":"不录数量"}]',
  40, 'unconfirmed', 1, 1,
  '天龙八部（藏宝阁/摆摊交易）',
  '[{"url":"https://www.kangehao.com/news/292840.html","type":"community","note":"天龙八部运镖（社区指南）"}]',
  'daily_life', 'character', 210, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tlbb_d_escort');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tlbb-tpl-yanziwu', (SELECT id FROM games WHERE code='tlbb'), 'tlbb_d_yanziwu', '燕子坞副本（慕容复）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","max":3,"note":"社区：掉低级宝石袋等可交易材料","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"宝石袋/材料（可交易）","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '天龙八部（藏宝阁/摆摊交易）',
  '[{"url":"https://m.3456wg.com/game/319198.html","type":"community","note":"天龙八部燕子坞（社区指南）"}]',
  'dungeon_normal', 'character', 220, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tlbb_d_yanziwu');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tlbb-tpl-qilin', (SELECT id FROM games WHERE code='tlbb'), 'tlbb_d_qilin', '珍珑棋局', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"社区：新服材料溢价高","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"宝石强化石/材料（可交易）","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '天龙八部（藏宝阁/摆摊交易）',
  '[{"url":"https://www.kangehao.com/news/292840.html","type":"community","note":"天龙八部珍珑棋局（社区指南）"}]',
  'dungeon_normal', 'character', 230, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tlbb_d_qilin');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tlbb-tpl-sanhuang', (SELECT id FROM games WHERE code='tlbb'), 'tlbb_d_sanhuang', '老三环副本（玄昊玉）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"社区：多号同刷收益叠","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"玄昊玉/金币（可交易）","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '天龙八部（藏宝阁/摆摊交易）',
  '[{"url":"https://www.kangehao.com/news/292840.html","type":"community","note":"天龙八部老三环（社区指南）"}]',
  'dungeon_normal', 'character', 240, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tlbb_d_sanhuang');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tlbb-tpl-piaomiao', (SELECT id FROM games WHERE code='tlbb'), 'tlbb_w_piaomiao', '缥缈峰副本', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":2,"note":"社区：掉高级精魄可交易","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"高级精魄（可交易）","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '天龙八部（藏宝阁/摆摊交易）',
  '[{"url":"https://m.3456wg.com/game/319198.html","type":"community","note":"天龙八部缥缈峰（社区指南）"}]',
  'dungeon_weekly', 'character', 250, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tlbb_w_piaomiao');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tlbb-tpl_chart', (SELECT id FROM games WHERE code='tlbb'), 'tlbb_d_chart', '惩凶打图（藏宝图）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"官方机制：藏宝图玩法；珍兽技能书高价","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"珍兽技能书/材料（可交易）","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '天龙八部（藏宝阁/摆摊交易）',
  '[{"url":"https://tlbb.qq.com/webplat/info/news_version3/603784.shtml","type":"community","note":"天龙八部藏宝图（官方站机制页）"}]',
  'daily_life', 'character', 260, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tlbb_d_chart');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tlbb-tpl_life', (SELECT id FROM games WHERE code='tlbb'), 'tlbb_d_life', '生活技能（制药/锻造/采集）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"社区：采集点 4h 回满；金疮药等商会摆摊抢手","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"药品/装备（摆摊可交易）","note":"不录数量"}]',
  20, 'unconfirmed', 0, 1,
  '天龙八部（藏宝阁/摆摊交易）',
  '[{"url":"https://www.kangehao.com/news/292840.html","type":"community","note":"天龙八部生活技能（社区指南）"}]',
  'daily_life', 'character', 270, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tlbb_d_life');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tlbb-tpl_tower', (SELECT id FROM games WHERE code='tlbb'), 'tlbb_d_tower', '英雄试炼（爬塔）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"社区：每 3 层宝箱给银两","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"银两","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '天龙八部（藏宝阁/摆摊交易）',
  '[{"url":"https://m.3456wg.com/game/319198.html","type":"community","note":"天龙八部英雄试炼（社区指南）"}]',
  'daily_life', 'character', 280, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tlbb_d_tower');

-- ===================== guide_entries（起步攻略，ai_unverified 档，待用户核对） =====================

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='msg'), 'method', '冒险岛国际服（GMS）起步与稳定收入',
  'Boss 结晶卖 NPC 最稳；进阶靠 boss 小号（mule）倍增边际收入。',
  '① 主线到 105 级解锁 Monster Park/Maple Tour；200+ 进神秘河，260+ 进格兰迪斯；② 每日/周 Boss 结晶卖给城镇 Collector NPC 是最稳收入（无市场波动）；③ 进阶靠「boss 小号」——每多一个能清周本的角色，同账号时间边际收入倍增；④ 拍卖行倒卖低估装备、活动限定品。',
  '城镇 Collector NPC / F4 Boss 菜单',
  'https://forums.maplestory.nexon.net/discussion/35023/how-do-you-farm-a-lot-of-mesos', 'ai_unverified', 'unconfirmed', '起步,变现,Boss', 'Nexon Global', 200, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='msg') AND title='冒险岛国际服（GMS）起步与稳定收入');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='msg'), 'pitfall', '冒险岛国际服 防骗与 RMT 红线',
  '绝不向私聊卖 meso 的骗子买币；稳定收入成型前别砸 meso 赌博。',
  '① Nexon ToS 严禁 VPN 绕过地区限制注册/登录（本地服地区含中/台/韩不可注 GMS，违者永久封禁）；② 绝不向私聊卖 meso 的骗子买币（盗卡 meso 致账号处罚）；③ 稳定收入成型前别砸 meso 赌博潜力。',
  NULL,
  'https://forums.maplestory.nexon.net/discussion/35023/how-do-you-farm-a-lot-of-mesos', 'ai_unverified', 'unconfirmed', '避坑,风控,合规', 'Nexon Global', 210, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='msg') AND title='冒险岛国际服 防骗与 RMT 红线');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='tlbb'), 'method', '天龙八部 搬砖主线',
  '副本材料 + 生活制药摆摊 + 跑商差价；多号协同收益叠。',
  '① 职业选天山（单刷快）/ 逍遥（群攻效率）/ 峨眉（组队刚需）；② 核心变现=副本材料（宝石袋/精魄/玄昊玉）+ 生活制药摆摊 + 跑商差价；③ 交易以商会/摆摊为主，凌晨低价扫货白天高价抛；④ 多号同刷副本收益叠。',
  '商会 / 摆摊位 / 副本入口',
  'https://www.kangehao.com/news/292840.html', 'ai_unverified', 'unconfirmed', '起步,变现,摆摊', '藏宝阁/摆摊', 200, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='tlbb') AND title='天龙八部 搬砖主线');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='tlbb'), 'pitfall', '天龙八部 货币规则与风控',
  '绑定元宝不可兑银两、银两不可兑元宝；多号行为高度重复注意风控。',
  '① 官方货币规则：绑定元宝不可兑银两、银两不可兑元宝；② 线下交易防骗；③ 多号行为高度重复注意账号风控；④ 别囤版本淘汰图纸。',
  NULL,
  'https://tlbb.qq.com/webplat/info/news_version3/603784.shtml', 'ai_unverified', 'unconfirmed', '避坑,风控,货币', '藏宝阁/摆摊', 210, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='tlbb') AND title='天龙八部 货币规则与风控');
