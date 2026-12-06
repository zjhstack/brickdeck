-- ============================================================================
-- 增量内容脚本：aion2g（永恒之塔2 · Steam全球版/国际服，game_id=14）每日/周常循环模板
-- 日期：2026-10-28
-- 背景：用户确认玩的是 国际服/全球服（NC 直营 Steam + PURPLE，2026-10-05 开服），
--   该版本对应 BrickDeck 的 aion2g（id14）。aion2g 现有 9 条均为 seasonal/unlimited
--   （Daeva Pass、远征、团队本、竞技场、RvR、采集），缺每日/周常循环 → 本脚本补 11 条。
-- 纪律：幂等（WHERE NOT EXISTS 按 task_code 去重）；只追加不覆盖。
--   周期/次数结构取自多份社区指南交叉印证（games.gg / space4games / expcarry / questlog），
--   非 NC 官方页面 → confidence='unconfirmed'；reset_at 不断言（全球服每日 07:00 UTC、
--   周三 07:00 UTC 仅为社区计时，国服/各服可能不同，须游戏内核实 V5）。
--   不写任何收益金额；奖励只列产出结构（物品名），不录数量。
-- ============================================================================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_d_duty', 14, 'aion2g_d_duty', '每日使命（Duty Missions）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"server","period":"daily","max":5,"confidence":"unconfirmed","note":"全球服：日志-使命 每日 5 次（全服共享池）；社区指南交叉印证"}]',
  '[]',
  '[{"item":"流通货币（基纳）","confidence":"unconfirmed","note":"产出结构不录数量（纪律：不写收益数字）"},{"item":"奥德能量","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://games.gg/zh-Hant/aion-2/guides/aion-2-%E6%AF%8F%E6%97%A5%E8%88%87%E6%AF%8F%E9%80%B1%E6%AA%A2%E6%9F%A5%E6%B8%85%E5%96%AE%E7%99%BB%E5%85%A5%E5%BF%85%E5%81%9A%E4%BA%8B%E9%A0%85/","type":"community","note":"每日/每周清单（全球服）"}]',
  'daily_life', 'character', 200, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_d_duty');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_d_nightmare', 14, 'aion2g_d_nightmare', '噩梦副本（Nightmare）入场', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","recharge":"+2/日","cap":14,"confidence":"unconfirmed","note":"全球服：每日+2 次，上限 14，成功击杀才消耗"}]',
  '[]',
  '[{"item":"精炼石","note":"不录数量"},{"item":"达埃万相关资源","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://space4games.com/en/games-en/aion-2-weekly-reset/","type":"community","note":"每日/每周重置（全球服）"}]',
  'dungeon_normal', 'character', 210, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_d_nightmare');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_d_shugo', 14, 'aion2g_d_shugo', '舒戈节日（Shugo Festival）钥匙', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","recharge":"+3/日","member_cap":21,"confidence":"unconfirmed","note":"全球服：每日+3 钥匙，会员上限 21"}]',
  '[]',
  '[{"item":"灵魂水晶","note":"商店兑换，不录数量"}]',
  5, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://expcarry.com/aion-2-timers","type":"community","note":"每日/每周计时（全球服）"}]',
  'daily_life', 'character', 220, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_d_shugo');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_d_attendance', 14, 'aion2g_d_attendance', '每日签到（Attendance）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","max":1,"confidence":"unconfirmed","note":"全球服：每日登录奖励"}]',
  '[]',
  '[{"item":"登录奖励（生命水晶/强化石等）","note":"不录数量"}]',
  2, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://endgametools.com/zh-TW/aion-2","type":"community","note":"服务器状态/计时（全球服）"}]',
  'daily_life', 'character', 230, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_d_attendance');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_w_ascension', 14, 'aion2g_w_ascension', '飞升试炼（Ascension Trial）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":3,"confidence":"unconfirmed","note":"全球服：每角色每周 3 次入场"}]',
  '[]',
  '[{"item":"赛季进度资源","note":"不录数量"}]',
  30, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://games.gg/zh-Hant/aion-2/guides/aion-2-%E6%AF%8F%E6%97%A5%E8%88%87%E6%AF%8F%E9%80%B1%E6%AA%A2%E6%9F%A5%E6%B8%85%E5%96%AE%E7%99%BB%E5%85%A5%E5%BF%85%E5%81%9A%E4%BA%8B%E9%A0%85/","type":"community","note":"每周清单（全球服）"}]',
  'dungeon_weekly', 'character', 240, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_w_ascension');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_w_fissure', 14, 'aion2g_w_fissure', '未知裂隙（Unknown Fissure / 每日地下城）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"server","period":"weekly","max":14,"confidence":"unconfirmed","note":"全球服：名为 Daily Dungeon 实为每周 14 次全服池，未用次数周三清零"}]',
  '[]',
  '[{"item":"评分阶梯奖励","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://space4games.com/en/games-en/aion-2-weekly-reset/","type":"community","note":"每周重置（全球服）"}]',
  'dungeon_weekly', 'character', 250, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_w_fissure');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_w_battlefield', 14, 'aion2g_w_battlefield', '战场（Battlefield）胜利', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":3,"confidence":"unconfirmed","note":"全球服：每角色每周 3 胜奖励"}]',
  '[]',
  '[{"item":"战场奖励","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://games.gg/zh-Hant/aion-2/guides/aion-2-%E6%AF%8F%E6%97%A5%E8%88%87%E6%AF%8F%E9%80%B1%E6%AA%A2%E6%9F%A5%E6%B8%85%E5%96%AE%E7%99%BB%E5%85%A5%E5%BF%85%E5%81%9A%E4%BA%8B%E9%A0%85/","type":"community","note":"每周清单（全球服）"}]',
  'field', 'character', 260, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_w_battlefield');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_w_abyss', 14, 'aion2g_w_abyss', '深渊（Abyss）使用时间', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max_hours":7,"confidence":"unconfirmed","note":"全球服：每周 7 小时，周三清零不可结转"}]',
  '[]',
  '[{"item":"深渊点数(AP)","note":"不录数量"}]',
  60, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://space4games.com/en/games-en/aion-2-weekly-reset/","type":"community","note":"深渊时间（全球服）"}]',
  'field', 'character', 270, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_w_abyss');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_w_supply', 14, 'aion2g_w_supply', '补给委託（Supply Requests）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":1,"confidence":"unconfirmed","note":"全球服：每周提交"}]',
  '[]',
  '[{"item":"周常奖励","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://space4games.com/en/games-en/aion-2-weekly-reset/","type":"community","note":"每周清单（全球服）"}]',
  'daily_life', 'character', 280, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_w_supply');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_w_morph', 14, 'aion2g_w_morph', '物质蜕变（Substance Morph）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","cap":1,"confidence":"unconfirmed","note":"全球服：每周上限"}]',
  '[]',
  '[{"item":"蜕变产物","note":"不录数量"}]',
  5, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://space4games.com/en/games-en/aion-2-weekly-reset/","type":"community","note":"每周清单（全球服）"}]',
  'daily_life', 'character', 290, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_w_morph');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'aion2g-tpl-aion2g_s_daeva', 14, 'aion2g_s_daeva', '守护者通行证（Daeva Pass）周常XP', 'seasonal', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"season","weekly_xp_cap":1,"confidence":"unconfirmed","note":"全球服：每周 XP 上限；赛季结束 2026-12-16（全球服）"}]',
  '[]',
  '[{"item":"通行证等级奖励","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '全球版（NC 直营 Steam + PURPLE，2026-10-05 开服）',
  '[{"url":"https://space4games.com/en/games-en/aion-2-weekly-reset/","type":"community","note":"赛季结束时间（全球服）"}]',
  'season', 'character', 300, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'aion2g_s_daeva');
