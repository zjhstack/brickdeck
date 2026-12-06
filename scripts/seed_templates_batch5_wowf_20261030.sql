-- ============================================================================
-- 增量内容脚本（批5）：wowf（魔兽世界:无限，code='wowf'）
-- 日期：2026-10-30
-- 背景：批1（msg/tlbb）、批2（wf/mscw/dnd）、批3（cs2/df/yy16）、批4（lom）已补。
--   此前 wowf 因「2026-11-05 才全球同步上线、官方未公布日常/周常清单」而占位留白。
--   本轮在用户明确指示下，基于**已确认的官方产品事实 + 通用魔兽世界循环框架**做预填：
--     · 确认事实（confidence=confirmed，来源 wow.blizzard.cn）：60 级上限、新种族天裔
--       （泽风岛 1-12 级、部落塑风者/联盟高阶会各自可选职业）、9 座全新地下城、
--       1000+ 全新任务、传承系统（专业/冒险/充裕，账号共享）、无飞行、规则集
--       （普通/PvP/角色扮演）、2026-11-05 上线。
--     · 通用循环框架（confidence=unconfirmed）：日常/周常/无限 三类搬砖回路，沿用
--       经典魔兽范式（日常任务、专业每日冷却、战场、双采、普通本、声望、周常、
--       团本 CD、世界BOSS、练级、刷怪、制作倒卖、露营）。重置时刻各服不一致，
--       「无限」官方未逐条公布 —— 一律 reset_at=NULL，以游戏内为准，不硬编码。
--   ⚠️ 诚实红线（与批1~批4 完全一致，且更严）：
--     ① 幂等（WHERE NOT EXISTS 按 task_code 去重）；只追加不覆盖。
--     ② 不写任何收益/金价数字；奖励只列产出结构（物品名），不录数量。
--     ③ reset_at 一律 NULL（「无限」重置时刻官方未公布，各服 3 点/7 点也不统一）。
--     ④ confidence 统一 unconfirmed（确认事实放在攻略 body 里标注，模板口径仍按
--       未核实处理，避免冒充已上线验证）；guide_entries 落 ai_unverified。
--     ⑤ sources_json 只引官方站域名（wow.blizzard.cn），不编造具体页面 URL。
--     ⑥ 枚举取值严格照真库现值：cycle ∈ daily/weekly/unlimited；
--       category ∈ daily_life/field/dungeon_normal/dungeon_raid/dungeon_weekly/pvp；
--       completion_scope = account。
--     ⑦ 上线后（2026-11-05 起）应以官方玩法说明 / 更新公告为准，逐条复核本批并
--       把确认项 confidence 升 confirmed、把 reset_at 落真实时刻。
-- ============================================================================


-- ===================== wowf（魔兽世界:无限，code='wowf'） =====================
-- 取 game_id 的子查询必须排在 seed_brick_profiles 之后（与批1~批4 同因）。

-- ---------- 日常（cycle=daily） ----------

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-d-dailyquest', (SELECT id FROM games WHERE code='wowf'), 'wowf_d_daily_quest',
  '日常任务（每日重置，经典范式：主城/区域/声望日常）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"经典魔兽日常任务每日刷新、当日有效；「无限」具体重置时刻官方未公布，以游戏内为准","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"金币 / 材料 / 声望（以游戏内实际为准）","note":"不录数量"}]',
  30, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（非具体出处，未经逐条核对；重置时刻以游戏内为准）"}]',
  'daily_life', 'account', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_d_daily_quest');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-d-profcd', (SELECT id FROM games WHERE code='wowf'), 'wowf_d_prof_cd',
  '专业每日冷却（炼金转化 / 铭文暗月卡牌等，专业翻新后产出制作材料）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"专业每日冷却（如炼金转化、铭文材料等）每日可进行一次，以游戏内为准","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"制作材料 / 转化产物（以游戏内实际为准）","note":"不录数量"}]',
  10, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（专业技能全面翻新，具体每日冷却以游戏内为准）"}]',
  'daily_life', 'account', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_d_prof_cd');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-d-battleground', (SELECT id FROM games WHERE code='wowf'), 'wowf_d_battleground',
  '战场日常（每日首胜 / 战场日常，荣誉点数）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","note":"战场日常与每日首胜每日刷新，荣誉点数用于装备/补给","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"荣誉点数 / 战场奖励（以游戏内实际为准）","note":"不录数量"}]',
  15, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（荣誉系统全面翻新，具体日常以游戏内为准）"}]',
  'pvp', 'account', 3, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_d_battleground');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-d-gather', (SELECT id FROM games WHERE code='wowf'), 'wowf_d_gather',
  '双采路线（采矿 / 草药 开放世界采集，材料进拍卖行）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[]',
  '[]',
  '[{"item":"矿石 / 草药 / 副产物（以游戏内实际为准）","note":"不录数量"}]',
  25, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（无飞行坐骑，跑图采集节奏不同于正式服，以游戏内为准）"}]',
  'field', 'account', 4, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_d_gather');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-d-dungeon', (SELECT id FROM games WHERE code='wowf'), 'wowf_d_dungeon',
  '普通地下城（每日可刷，拾取装备 / 材料 / 声望）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","max":1,"note":"普通地下城每日可入场/拾取次数以游戏内为准","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"装备 / 材料 / 声望（以游戏内实际为准）","note":"不录数量"}]',
  20, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（九座全新地下城：领主大厅/洛丹伦废墟/维尔加挖掘场/达拉然城/黑喉要塞/沉没之城/克罗多克要塞/奥卡兹监狱/塑造者之台）"}]',
  'dungeon_normal', 'account', 5, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_d_dungeon');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-d-rep', (SELECT id FROM games WHERE code='wowf'), 'wowf_d_rep',
  '声望日常（阵营 / 辛德拉等声望阵营每日）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"声望阵营日常每日刷新，用于解锁购买/图纸","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"声望点数 / 阵营奖励（以游戏内实际为准）","note":"不录数量"}]',
  20, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（辛德拉为全新区域/声望阵营，具体日常以游戏内为准）"}]',
  'daily_life', 'account', 6, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_d_rep');

-- ---------- 周常（cycle=weekly） ----------

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-w-weeklyquest', (SELECT id FROM games WHERE code='wowf'), 'wowf_w_weekly_quest',
  '周常任务（每周重置，含世界BOSS召集等）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"weekly","note":"周常任务每周刷新（通用魔兽范式多为周四，但「无限」以游戏内日历为准）","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"金币 / 材料 / 周常货币（以游戏内实际为准）","note":"不录数量"}]',
  30, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（周常重置时刻以游戏内日历为准，不硬编码）"}]',
  'daily_life', 'account', 7, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_w_weekly_quest');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-w-raid', (SELECT id FROM games WHERE code='wowf'), 'wowf_w_raid',
  '团队副本拾取（每周 CD，满级团本）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":1,"note":"团队副本每周拾取 CD，以游戏内团队界面为准","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"团本装备 / 材料（以游戏内实际为准）","note":"不录数量"}]',
  120, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（满级团队副本，具体 CD 与难度以游戏内为准）"}]',
  'dungeon_raid', 'account', 8, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_w_raid');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-w-dungeonweekly', (SELECT id FROM games WHERE code='wowf'), 'wowf_w_dungeon_weekly',
  '周常地下城 / 英雄本（每周 CD）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":1,"note":"周常/英雄地下城每周 CD，以游戏内为准","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"英雄本装备 / 材料（以游戏内实际为准）","note":"不录数量"}]',
  60, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（地下城系统以游戏内为准）"}]',
  'dungeon_weekly', 'account', 9, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_w_dungeon_weekly');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-w-pvp', (SELECT id FROM games WHERE code='wowf'), 'wowf_w_pvp',
  'PvP 周常（征服点数周上限 / 评级战场）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","note":"PvP 周常与征服点数周上限每周刷新，以游戏内为准","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"征服点数 / PvP 装备（以游戏内实际为准）","note":"不录数量"}]',
  30, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（荣誉/PvP 系统全面翻新，具体周常以游戏内为准）"}]',
  'pvp', 'account', 10, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_w_pvp');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-w-worldboss', (SELECT id FROM games WHERE code='wowf'), 'wowf_w_worldboss',
  '世界BOSS（每周拾取机会）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":1,"note":"世界BOSS每周拾取机会，以游戏内为准","confidence":"unconfirmed"}]',
  '[]',
  '[{"item":"世界BOSS 装备 / 材料（以游戏内实际为准）","note":"不录数量"}]',
  15, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（开放世界BOSS，具体每周拾取以游戏内为准）"}]',
  'field', 'account', 11, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_w_worldboss');

-- ---------- 无限（cycle=unlimited，每号可重复 / 看行情） ----------

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-u-leveling', (SELECT id FROM games WHERE code='wowf'), 'wowf_u_leveling',
  '练级任务线（1-60，每号重复，无等级缩放）', 'unlimited', NULL, 'unconfirmed',
  '[]',
  '[]',
  '[]',
  '[{"item":"经验 / 任务奖励（以游戏内实际为准）","note":"不录数量"}]',
  300, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（无等级缩放，重视旅程；1000+ 全新任务，1-60 练级线每号重复）"}]',
  'daily_life', 'account', 12, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_u_leveling');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-u-farm', (SELECT id FROM games WHERE code='wowf'), 'wowf_u_farm',
  '开放世界刷怪 / 材料（无限刷，看行情）', 'unlimited', NULL, 'unconfirmed',
  '[]',
  '[]',
  '[{"item":"游戏时间","note":"需《魔兽世界》游戏时间，天裔史诗礼包含 30 天"}]',
  '[{"item":"怪物掉落 / 布料 / 皮革 / 矿石（以游戏内实际为准）","note":"不录数量"}]',
  30, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（开放世界刷怪产材料，具体掉落以游戏内为准）"}]',
  'field', 'account', 13, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_u_farm');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-u-craftah', (SELECT id FROM games WHERE code='wowf'), 'wowf_u_craft_ah',
  '专业制作 + 拍卖行倒卖（无限，看行情低买高卖）', 'unlimited', NULL, 'unconfirmed',
  '[]',
  '[]',
  '[]',
  '[{"item":"可交易成品 / 材料（以游戏内实际为准）","note":"不录数量；拍卖行价格波动，本工具只记台账不预测"}]',
  20, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（专业技能全面翻新；拍卖行变现价格以游戏内实际为准，本工具不编价格）"}]',
  'field', 'account', 14, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_u_craft_ah');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'wowf-tpl-u-camp', (SELECT id FROM games WHERE code='wowf'), 'wowf_u_camp',
  '露营系统（全新玩法，营地产出）', 'unlimited', NULL, 'unconfirmed',
  '[]',
  '[]',
  '[]',
  '[{"item":"营地产出（以游戏内实际为准）","note":"不录数量；露营为「无限」全新系统，具体产出以游戏内为准"}]',
  10, 'unconfirmed', 0, 1,
  '魔兽世界:无限（2026-11-05 上线，60 级上限）',
  '[{"url":"https://wow.blizzard.cn/forever/","type":"official","note":"官方站（全新露营系统，具体玩法/产出以游戏内为准）"}]',
  'field', 'account', 15, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'wowf_u_camp');


-- ===================== 攻略库（wowf） =====================

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='wowf'), 'method', '魔兽世界:无限 职业与种族速查（确认 + 通用框架）',
  '确认：新种族天裔（泽风岛 1-12，部落塑风者/联盟高阶会可选职业不同）；通用 13 职业与核心种族框架。',
  '【已确认·官方】新种族「天裔」：起始地点泽风岛，等级范围 1-12，创建角色时选部落或联盟。\n· 部落（塑风者天裔）可选职业：德鲁伊、猎人、潜行者、萨满祭司、战士。\n· 联盟（高阶会天裔）可选职业：德鲁伊、猎人、法师、潜行者、战士。\n· 种族特长（部落）：踏空而行（空中向下滑行 10 秒）、天穹视界（+10% 移动速度）、风灵护佑（急速+1%）、元素洞察（对元素生物伤害+5%）。\n【通用框架·未核实「无限」是否全收录】经典魔兽 13 职业：战士/圣骑士/猎人/潜行者/牧师/萨满祭司/法师/术士/武僧/德鲁伊/恶魔猎手/死亡骑士/唤魔师；核心种族（联盟：人类/矮人/夜精灵/侏儒/德莱尼/狼人；部落：兽人/亡灵/牛头人/巨魔/血精灵/地精；中立：潘达利亚人/龙希尔）。「无限」为 2004 时间线分叉的平行世界，60 级上限、无飞行坐骑、无等级缩放，具体职业/种族开放以游戏内选择界面为准。新种族职业组合（如矮人萨满、亡灵圣骑士）已官方确认开放。',
  '角色创建 / 泽风岛',
  'https://wow.blizzard.cn/forever/', 'ai_unverified', 'unconfirmed', '职业,种族,速查,确认事实', '魔兽世界:无限', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='wowf') AND title='魔兽世界:无限 职业与种族速查（确认 + 通用框架）');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='wowf'), 'method', '魔兽世界:无限 副本与团队副本速查（确认 9 本）',
  '确认 9 座全新地下城；满级团队副本为全新内容（具体名称官方未逐条公布）。',
  '【已确认·官方】九座全新地下城（原初世界地点化为现实）：领主大厅、洛丹伦废墟、维尔加挖掘场、达拉然城、黑喉要塞、沉没之城、克罗多克要塞、奥卡兹监狱、塑造者之台。\n【已确认·官方】满级团队副本：官方确认有「全新团队副本」，且「勇闯全新地下城和满级团队副本」并列表述，但具体团本名称/难度/CD 官方未逐条公布。\n【未核实】地下城难度分层、普通/英雄/史诗拾取规则、团本 CD 重置日，均以来游戏内冒险指南 / 团队界面为准；本工具不编造具体副本名与掉落。',
  '地下城 / 团队副本',
  'https://wow.blizzard.cn/forever/', 'ai_unverified', 'unconfirmed', '副本,团本,速查,确认事实', '魔兽世界:无限', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='wowf') AND title='魔兽世界:无限 副本与团队副本速查（确认 9 本）');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='wowf'), 'method', '魔兽世界:无限 地图与区域速查（泽风岛/海加尔山/辛德拉/河林 + 东/卡）',
  '确认：泽风岛、海加尔山、辛德拉、河林 四大新/重塑区域，横跨东部王国与卡利姆多。',
  '【已确认·官方】1-60 旅程横跨东部王国与卡利姆多，探索全新或经过重塑的区域：\n· 泽风岛：全新 1-12 级起始区域，天裔家园，融合经典美学与元素建筑。\n· 海加尔山：阿克蒙德败亡后的复苏之地。\n· 辛德拉：莫高雷与凄凉之地之间的谜团区域，涉及多族故事。\n· 河林：河流/草原/贸易路线的荒野边疆，艰难求存的聚落与延续的恩怨。\n【未核实】各区域的具体任务流、稀有点、采集点分布，以游戏内地图与社区路线图为准；本工具不编造坐标与刷新点。',
  '艾泽拉斯（东部王国/卡利姆多 + 新区域）',
  'https://wow.blizzard.cn/forever/', 'ai_unverified', 'unconfirmed', '地图,区域,速查,确认事实', '魔兽世界:无限', 3, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='wowf') AND title='魔兽世界:无限 地图与区域速查（泽风岛/海加尔山/辛德拉/河林 + 东/卡）');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='wowf'), 'method', '魔兽世界:无限 任务与循环机制（日常/周常/无限 框架）',
  '通用魔兽循环框架：日常/周常/无限 三类搬砖回路；「无限」重置时刻官方未公布，一律以游戏内为准。',
  '【框架·未核实「无限」是否全收录，以游戏内为准】经典魔兽搬砖回路（适用于多数版本，含无飞行/无等级缩放的经典范式）：\n· 日常（每日）：日常任务、专业每日冷却、战场日常、双采、普通地下城、声望日常 —— 当日有效，逾期刷新。\n· 周常（每周）：周常任务、团队副本拾取 CD、周常/英雄地下城、PvP 周常（征服点数上限）、世界BOSS 拾取。\n· 无限（每号可重复/看行情）：练级任务线（1-60）、开放世界刷怪、专业制作 + 拍卖行倒卖、露营系统。\n【诚实红线】「无限」官方未逐条公布重置时刻（各服 3 点/7 点也不统一），本批模板 reset_at 一律留空，不硬编码；上线后应以官方玩法说明逐条复核并落真实时刻。收益/金价数字一律不录入系统，价格以游戏内实际为准。',
  NULL,
  'https://wow.blizzard.cn/forever/', 'ai_unverified', 'unconfirmed', '循环,日常,周常,框架', '魔兽世界:无限', 4, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='wowf') AND title='魔兽世界:无限 任务与循环机制（日常/周常/无限 框架）');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='wowf'), 'method', '魔兽世界:无限 搬砖主线（基于确认事实 + 通用框架）',
  '确认事实：60 级上限、无飞行、专业翻新、露营系统、传承点数账号共享；变现靠拍卖行，价格以游戏内为准。',
  '① 起号：天裔（泽风岛 1-12）或任意核心种族，1-60 练级线每号重复（无等级缩放，重视旅程）；② 日常三件套思路：日常任务 + 专业每日冷却 + 双采/声望，稳定产出材料与声望；③ 地下城/团本：普通本每日、周常本与团本周 CD，产装备/材料；④ 专业翻新后制作成品挂拍卖行变现，露营系统提供额外营地产出；⑤ 传承系统（专业/冒险/充裕三类，账号共享点数）让多号养成更高效；⑥ 拍卖行倒卖看行情低买高卖，本工具只记台账、不预测价格、不编收益。\n【红线】本工具只做本地台账，绝不向游戏发输入、不读内存、不注入；RMT（金币现金交易）合规性自行判断，官方对第三方金币交易禁止态度明确。',
  '艾泽拉斯',
  'https://wow.blizzard.cn/forever/', 'ai_unverified', 'unconfirmed', '搬砖,主线,变现,确认事实', '魔兽世界:无限', 5, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='wowf') AND title='魔兽世界:无限 搬砖主线（基于确认事实 + 通用框架）');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='wowf'), 'method', '魔兽世界:无限 新手起号与练级路线（天裔 泽风岛 1-12 → 1-60）',
  '确认：天裔泽风岛 1-12 起始；升级、挑战地下城、探索世界均有回报，无等级缩放。',
  '① 创建角色选天裔（需天裔英雄礼包或更高版本），泽风岛 1-12 起始剧情，决定部落（塑风者）或联盟（高阶会）影响可选职业；② 1-12 后进入东部王国/卡利姆多主线，1000+ 全新任务覆盖 1-60；③ 练级途中顺手清日常（日常任务/专业冷却/双采）积累材料；④ 满级后转周常回路（团本 CD/周常本/PvP 周常/世界BOSS）；⑤ 无飞行坐骑，跑图以地面为主，路线规划优先飞行点/道路；⑥ 传承点数账号共享，多号养成分摊成本。\n【未核实】具体任务线顺序、最优练级路线以游戏内与社区路线图为准；本工具只提供框架，不编造坐标。',
  '泽风岛 → 东部王国/卡利姆多',
  'https://wow.blizzard.cn/forever/', 'ai_unverified', 'unconfirmed', '新手,练级,起号,天裔', '魔兽世界:无限', 6, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='wowf') AND title='魔兽世界:无限 新手起号与练级路线（天裔 泽风岛 1-12 → 1-60）');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='wowf'), 'pitfall', '魔兽世界:无限 日常红线（重置时间未公开 / RMT 风险 / 无飞行）',
  '重置时刻官方未公布不硬编码；RMT 违规；无飞行影响跑图；第三方工具违规。',
  '① 重置时刻：「无限」官方未逐条公布日常/周常/团本 CD 具体时间，各服（国服 3 点/7 点、怀旧服 6 点等）不统一 —— 模板 reset_at 一律留空，以游戏内日历/团队界面为准，不要套用其他服时间表；② RMT 风险：金币现金交易违反官方用户协议，且封禁风控严格，本工具只做本地台账、绝不向游戏发输入或读内存；③ 无飞行坐骑：跑图以地面为主，采集/任务路线规划优先飞行点与道路，效率不同于正式服；④ 第三方工具：官方明确打击脚本/自动辅助/按键宏，切勿用于「无限」；⑤ 无等级缩放：每个区域的怪物等级即实际等级，跨级练级收益低、风险高。',
  NULL,
  'https://wow.blizzard.cn/forever/', 'ai_unverified', 'unconfirmed', '避坑,红线,RMT,合规', '魔兽世界:无限', 7, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='wowf') AND title='魔兽世界:无限 日常红线（重置时间未公开 / RMT 风险 / 无飞行）');
