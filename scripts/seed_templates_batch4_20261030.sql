-- ============================================================================
-- 增量内容脚本（批4）：lom（诡秘之主，code='lom'）
-- 日期：2026-10-30
-- 背景：批1（msg/tlbb）、批2（wf/mscw/dnd）、批3（cs2/df/yy16）已补。
--   真库探针仍有 lom / ro3 / wowf / eve 四款 0 模板。
--   本批只补 **日常循环机制经联网核实、有把握写准且已正式上线** 的 1 款：
--     · lom  诡秘之主：2026-08-21 全平台公测（PC/安卓/iOS/鸿蒙），官方站 lom.sparknexa.com；
--       日常三件套（扮演委托 / 非凡仪式 / 基础秘境）多源一致、每日 0 点重置；另有灰雾占卜（每日次数当日用尽）、
--       7 日签到（累计、过期不补）。且游戏内存在「地下市场」玩家间交易，是潜在的搬砖出口。
--   ⚠️ 其余三款本批**不补**，原因：
--     · ro3  仙境传说3：CN 仍在预约/未确认上线（B 站预约榜 + 台服事前预约），币种待确认 —— 未上线即写等于编造。
--     · wowf 魔兽世界:无限：2026-11-05 全球同步上线（国服同步），本批时间未到。
--     · eve  EVE:晨曦：日常结构是临时登录活动 + 一次性职业特工，无稳定每日重置循环。
--   ⚠️ aion2（永恒之塔2 国服）placeholder_only，模板数锁定 0，永远不补（走 aion2g）。
-- 纪律（与批1/批2/批3 一致）：
--   ① 幂等（WHERE NOT EXISTS 按 task_code / 标题去重）；只追加不覆盖。
--   ② 不写任何收益/金价数字；奖励只列产出结构（物品名），不录数量。
--   ③ reset_at 一律 NULL（各聚合站点说法一致为 0 点，但非官方逐条声明，按项目纪律以游戏内为准，不硬编码）。
--   ④ confidence 统一 unconfirmed；guide_entries 落 ai_unverified 档（用户核对后改）。
--   ⑤ sources_json 只引**官方站域名**，note 里写明「非具体出处、未经逐条核对」——不编造任何具体页面 URL。
--   ⑥ 枚举取值严格照真库现值：cycle ∈ daily/weekly/unlimited；category ∈ daily_life/...；completion_scope ∈ account。
-- ============================================================================


-- ===================== lom（诡秘之主，code='lom'） =====================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'lom-tpl-roleplay', (SELECT id FROM games WHERE code='lom'), 'lom_d_roleplay',
  '扮演委托（每日重置，提升扮演契合度）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"扮演委托 / 非凡仪式 / 基础秘境 三件套每日 0 点重置，错过不补；是提升扮演契合度的唯一常规途径","confidence":"community"}]',
  '[]',
  '[{"item":"扮演契合度 / 序列晋升资源","note":"不录数量"}]',
  20, 'unconfirmed', 0, 1,
  '诡秘之主 长期运营版本',
  '[{"url":"https://lom.sparknexa.com/","type":"official","note":"弹指宇宙官方站（非具体出处，未经逐条核对；重置时刻以游戏内为准）"}]',
  'daily_life', 'account', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'lom_d_roleplay');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'lom-tpl-ritual', (SELECT id FROM games WHERE code='lom'), 'lom_d_ritual',
  '非凡仪式（每日重置，序列晋升核心资源）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"每日 0 点重置，与扮演委托、基础秘境同属每日必清三件套","confidence":"community"}]',
  '[]',
  '[{"item":"晋升材料 / 魔药素材","note":"不录数量"}]',
  20, 'unconfirmed', 0, 1,
  '诡秘之主 长期运营版本',
  '[{"url":"https://lom.sparknexa.com/","type":"official","note":"弹指宇宙官方站（非具体出处，未经逐条核对；重置时刻以游戏内为准）"}]',
  'daily_life', 'account', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'lom_d_ritual');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'lom-tpl-secret', (SELECT id FROM games WHERE code='lom'), 'lom_d_secret',
  '基础秘境（每日重置，材料产出）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"每日 0 点重置，产出序列晋升与炼制所需基础材料","confidence":"community"}]',
  '[]',
  '[{"item":"基础材料 / 矿石（随机分布）","note":"不录数量"}]',
  20, 'unconfirmed', 0, 1,
  '诡秘之主 长期运营版本',
  '[{"url":"https://lom.sparknexa.com/","type":"official","note":"弹指宇宙官方站（非具体出处，未经逐条核对；重置时刻以游戏内为准）"}]',
  'daily_life', 'account', 3, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'lom_d_secret');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'lom-tpl-divine', (SELECT id FROM games WHERE code='lom'), 'lom_d_divine',
  '灰雾占卜（每日占卜次数，当日用尽）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"每日刷新的占卜次数须当日用尽，不可累积至次日","confidence":"community"}]',
  '[]',
  '[{"item":"占卜素材（序列之种 / 堕落因子 / 星辉粉末）","note":"不录数量"}]',
  10, 'unconfirmed', 0, 1,
  '诡秘之主 长期运营版本',
  '[{"url":"https://lom.sparknexa.com/","type":"official","note":"弹指宇宙官方站（非具体出处，未经逐条核对；重置时刻以游戏内为准）"}]',
  'daily_life', 'account', 4, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'lom_d_divine');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'lom-tpl-signin', (SELECT id FROM games WHERE code='lom'), 'lom_d_signin',
  '7 日签到（每日可领，累计断签不补）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"7 日累计签到，每日领当日奖励，过期永久失效不可补领","confidence":"community"}]',
  '[]',
  '[{"item":"签到材料（灰雾结晶 / 隐秘之尘 / 低语残页）","note":"不录数量"}]',
  5, 'unconfirmed', 0, 1,
  '诡秘之主 长期运营版本',
  '[{"url":"https://lom.sparknexa.com/","type":"official","note":"弹指宇宙官方站（非具体出处，未经逐条核对；重置时刻以游戏内为准）"}]',
  'daily_life', 'account', 5, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'lom_d_signin');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='lom'), 'method', '诡秘之主 搬砖主线',
  '日常三件套产晋升材料与灰雾兑换道具，灰雾兑换出稀有物，地下市场玩家间交易变现。',
  '① 搬砖主线在日常：扮演委托 / 非凡仪式 / 基础秘境 三件套每日 0 点重置，是稳定产出序列晋升材料与魔药素材的渠道；② 灰雾占卜每日次数当日用尽，产出占卜素材；③ 持续提升扮演契合度 → 灰雾兑换区解锁更高稀有度道具（序列锚点、源质碎片等），开荒期进阶物资超七成依赖灰雾兑换；④ 游戏内存在「地下市场」玩家间交易，可把多余材料/道具挂出变现；⑤ 7 日签到每日领，断签不补，顺手清。',
  '扮演委托 / 非凡仪式 / 基础秘境 / 灰雾空间',
  'https://lom.sparknexa.com/', 'ai_unverified', 'unconfirmed', '起步,变现,灰雾兑换', '诡秘之主', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='lom') AND title='诡秘之主 搬砖主线');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='lom'), 'pitfall', '诡秘之主 日常红线',
  '日常 0 点刷新、占卜当日用尽、7 日签到过期不补；地下市场有封禁风险。',
  '① 扮演委托 / 非凡仪式 / 基础秘境 每日 0 点重置，睡前清完避免覆盖；② 灰雾占卜次数当日用尽，不可囤到次日；③ 7 日签到有严格时效，过期永久失效、不可补领；④ 地下市场玩家间交易存在封禁与风控风险，本工具只做本地台账、绝不向游戏发输入或读内存，交易合规性自行判断；⑤ 各来源对每日重置时刻只给「0 点」且非官方逐条声明，以游戏内倒计时为准。',
  NULL,
  'https://lom.sparknexa.com/', 'ai_unverified', 'unconfirmed', '避坑,风控,合规', '诡秘之主', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='lom') AND title='诡秘之主 日常红线');
