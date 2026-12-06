-- ============================================================================
-- 增量内容脚本：ms（冒险岛怀旧服 id3）+ tli（火炬之光：无限 id6）任务模板补充
-- 日期：2026-10-28
-- 纪律：幂等（WHERE NOT EXISTS 按 task_code 去重）；只追加不覆盖。
-- 来源说明：
--   ms 两条来自项目自有已核实文档 docs/17（2026-10-25 核实），非联网内容农场
--   （冒险岛 079 语料几乎全是私服/收益数字，踩红线不采用）→ ms 两条标 confirmed。
--   tli 三条来自联网（Steam 官方 Afterlight 赛季公告 + 多份社区指南交叉印证结构），
--   非官方页 → 标 unconfirmed；reset_at 不断言（社区称每日凌晨4-5点/每周一，须游戏内核实）。
--   不写任何收益金额；奖励只列产出结构（物品名），不录数量。
-- ============================================================================

-- ---------- ms（id3） ----------

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'ms-tpl-ms_w_zakum', 3, 'ms_w_zakum', '扎昆（周常 BOSS）', 'weekly', NULL, 'confirmed',
  '[]',
  '[{"scope":"account","period":"weekly","max":3,"confidence":"confirmed","note":"docs/17 §1.5：普通扎昆 一周 3 次"}]',
  '[]',
  '[{"item":"装备 + 卷轴","note":"不录数量（纪律：不写收益数字）"}]',
  30, 'confirmed', 1, 1,
  '冒险岛怀旧服（079 经典，docs/17 核实 2026-10-25）',
  '[{"url":"docs/17_各游戏起步攻略.md","type":"project_doc","note":"§1.5 BOSS：普通扎昆 一周 3 次"}]',
  'dungeon_weekly', 'account', 300, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'ms_w_zakum');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'ms-tpl-ms_d_papulatus', 3, 'ms_d_papulatus', '闹钟（帕普拉图斯，每日领 D 片）', 'daily', NULL, 'confirmed',
  '[]',
  '[{"scope":"account","period":"daily","max":1,"confidence":"confirmed","note":"docs/17 §1.5：闹钟需 D 片（时空隧道 NPC 任务，每 24h 免费领 1 个）作为前置"}]',
  '[]',
  '[{"item":"BOSS 掉落（不录数量）","note":"不录数量（纪律：不写收益数字）"}]',
  20, 'confirmed', 1, 1,
  '冒险岛怀旧服（079 经典，docs/17 核实 2026-10-25）',
  '[{"url":"docs/17_各游戏起步攻略.md","type":"project_doc","note":"§1.5 BOSS：闹钟 D 片每 24h 免费领 1 个"}]',
  'dungeon_normal', 'account', 310, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'ms_d_papulatus');

-- ---------- tli（id6） ----------

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tli-tpl-tli_d_daily_commission', 6, 'tli_d_daily_commission', '日常委托（每日 3 目标）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","max":3,"confidence":"unconfirmed","note":"联网：每日刷新 3 个低难度目标（击杀/通关/技能击杀）；奖励绑定初火源质/经验药水/基础装备底子"}]',
  '[]',
  '[{"item":"绑定初火源质","note":"不录数量"},{"item":"经验药水","note":"不录数量"},{"item":"基础装备底子","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '当前赛季 Afterlight（SS14，2026-07-16 起；以游戏内为准）',
  '[{"url":"https://www.3dmplay.com.cn/trends/hjzgrwlxynxczxdyzrwnlsszxlzg","type":"community","note":"日常/周常任务结构（全球服）"}]',
  'daily_life', 'character', 300, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tli_d_daily_commission');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tli-tpl-tli_w_weekly', 6, 'tli_w_weekly', '周常任务（每周一刷新）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"weekly","max":1,"confidence":"unconfirmed","note":"联网：周常每周一刷新，难度略高；奖励天赋点/高阶装备底子/少量非绑定通货"}]',
  '[]',
  '[{"item":"天赋点","note":"不录数量"},{"item":"高阶装备底子","note":"不录数量"},{"item":"非绑定通货","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '当前赛季 Afterlight（SS14，2026-07-16 起；以游戏内为准）',
  '[{"url":"https://www.3dmplay.com.cn/trends/hjzgrwlxynxczxdyzrwnlsszxlzg","type":"community","note":"日常/周常任务结构（全球服）"}]',
  'dungeon_weekly', 'character', 310, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tli_w_weekly');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'tli-tpl-tli_d_tower', 6, 'tli_d_tower', '厄运之塔（每日三层）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"character","period":"daily","max":3,"confidence":"unconfirmed","note":"联网：每日刷完三层，固定给 1 个火炬宝箱（高阶技能宝石/稀有通货）"}]',
  '[]',
  '[{"item":"火炬宝箱","note":"开出高阶技能宝石/稀有通货，不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '当前赛季 Afterlight（SS14，2026-07-16 起；以游戏内为准）',
  '[{"url":"https://www.53hun.com/guides/2026zxhjzgrwglzxzxyzrwzmscnsylm/","type":"community","note":"厄运之塔每日三层"}]',
  'daily_life', 'character', 320, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'tli_d_tower');
