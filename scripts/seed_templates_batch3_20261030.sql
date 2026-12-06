-- ============================================================================
-- 增量内容脚本（批3）：cs2（反恐精英2 CS2）/ df（三角洲行动）/ yy16（燕云十六声）
-- 日期：2026-10-30
-- 背景：批1（msg/tlbb）、批2（wf/mscw/dnd）已补。真库探针仍有 cs2/df/eve/yy16 0 模板。
--   本批挑其中**日常循环机制经联网核实、有把握写准**的 3 款补上：
--     · cs2  反恐精英2：Prime 周常掉落箱（每周首次升级 4 选 2）+ 军械库星章兑换 + 市场变现
--     · df   三角洲行动：每日任务 / 委托 / 干员特训 / 免费军需 / 签到 / 首胜 + 周常
--     · yy16 燕云十六声：战令每日 / 江湖号令 / 悬赏 / 抓马 / 福地 / 五禽戏 / 红炉雅集 + 不肝商店
--   ⚠️ 剩下的 eve（EVE:晨曦）本批**不补** —— 其日常结构是临时登录活动 + 一次性职业特工，
--     没有稳定的「每日重置任务」循环，硬写等于编造，违反「内容必须可溯源」红线，留待官方资料。
--   ⚠️ aion2（永恒之塔2 国服）placeholder_only，模板数锁定 0，永远不补（走 aion2g）。
--   ⚠️ lom / ro3 / wowf 仍待逐款核实，本批不动。
-- 纪律（与批1/批2 一致）：
--   ① 幂等（WHERE NOT EXISTS 按 task_code / 标题去重）；只追加不覆盖。
--   ② 不写任何收益/金价数字；奖励只列产出结构（物品名），不录数量。
--   ③ reset_at 一律 NULL（官方未公开本地重置时刻或各源说法不一 → 禁止硬编码，以游戏内为准）。
--   ④ confidence 统一 unconfirmed；guide_entries 落 ai_unverified 档（用户核对后改）。
--   ⑤ sources_json 只引**官方站域名**，note 里写明「非具体出处、未经逐条核对」——
--      不编造任何一条具体页面 URL（编 URL 比不写来源更糟）。
--   ⑥ 枚举取值严格照真库现值：cycle ∈ daily/weekly/unlimited；
--      category ∈ daily_life/dungeon_weekly/field/pvp；
--      completion_scope ∈ account。
-- ============================================================================


-- ===================== cs2（反恐精英2 CS2，code='cs2'） =====================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'cs2-tpl-weeklydrop', (SELECT id FROM games WHERE code='cs2'), 'cs2_w_weeklydrop',
  '周常掉落箱（Prime 每周首次升级领取，4 选 2）', 'weekly', NULL, 'unconfirmed',
  '[{"note":"需 Prime 状态（约 15 美元/账号）；非 Prime 无任何掉落","confidence":"community"}]',
  '[{"scope":"account","period":"weekly","max":1,"note":"每周仅一次，错过不补；重置时刻以游戏内为准","confidence":"community"}]',
  '[]',
  '[{"item":"武器箱 / 皮肤（活跃掉落池随机）","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  'CS2 长期运营版本',
  '[{"url":"https://store.steampowered.com/app/730/","type":"official","note":"Steam 官方商店页（非具体出处，未经逐条核对；重置时刻以游戏内为准）"}]',
  'field', 'account', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'cs2_w_weeklydrop');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'cs2-tpl-armory', (SELECT id FROM games WHERE code='cs2'), 'cs2_w_armory',
  '军械库星章兑换（购买通行证，对局攒星章换箱子/皮肤）', 'unlimited', NULL, 'unconfirmed',
  '[{"note":"需购买军械库通行证（约 16 美元，Prime 必需）","confidence":"community"}]',
  '[{"scope":"account","period":"unlimited","note":"星章由对局 XP 累积，无每日上限；按星章价直接兑换","confidence":"community"}]',
  '[]',
  '[{"item":"当前轮换武器箱 / 限定皮肤（固定星章价）","note":"不录数量"}]',
  30, 'unconfirmed', 1, 1,
  'CS2 长期运营版本',
  '[{"url":"https://store.steampowered.com/app/730/","type":"official","note":"Steam 官方商店页（非具体出处，未经逐条核对）"}]',
  'field', 'account', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'cs2_w_armory');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'cs2-tpl-market', (SELECT id FROM games WHERE code='cs2'), 'cs2_w_market',
  '社区市场 / 第三方变现（挂售掉落与军械库产出）', 'unlimited', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"unlimited","note":"把周常掉落箱与军械库产出的箱子/皮肤挂市场出售换取余额","confidence":"community"}]',
  '[]',
  '[{"item":"市场余额（平台内）","note":"跨平台提现受平台规则与手续费约束，不录金额"}]',
  10, 'unconfirmed', 0, 1,
  'CS2 长期运营版本',
  '[{"url":"https://store.steampowered.com/app/730/","type":"official","note":"Steam 官方商店页（非具体出处，未经逐条核对）"}]',
  'field', 'account', 3, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'cs2_w_market');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='cs2'), 'method', '反恐精英2(CS2) 搬砖主线',
  'Prime 账号每周领周常掉落箱，军械库通行证攒星章换箱子，产出挂市场变现。',
  '① 搬砖核心：Prime 账号每周首次升级（约 5000 经验）领周常掉落箱，4 选 2，主要产出活跃武器箱与皮肤；② 买军械库通行证，对局攒星章直接换箱子/皮肤，无随机性；③ 掉落与军械库产出走社区市场或第三方平台挂售变现；④ 非 Prime 账号零掉落，规模化需大量 Prime 号，账号成本高、回本慢。',
  '匹配 / 军械库 / 社区市场',
  'https://store.steampowered.com/app/730/', 'ai_unverified', 'unconfirmed', '起步,变现,Prime', 'CS2', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='cs2') AND title='反恐精英2(CS2) 搬砖主线');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='cs2'), 'pitfall', '反恐精英2(CS2) 变现红线与坑',
  '非 Prime 零掉落；掉落随机不保底；平台提现受手续费与规则约束。',
  '① 非 Prime 账号没有任何掉落，搬砖前提是 Prime 状态；② 周常掉落箱与武器箱均为随机，不保底，单号周产仅十几元量级，需规模化；③ 社区市场余额提现受平台手续费与规则约束，跨平台交易注意冻资与风控；④ 严禁任何自动化 farming 脚本（Valve 反作弊会封号），本工具只做本地台账，不碰游戏。',
  NULL,
  'https://store.steampowered.com/app/730/', 'ai_unverified', 'unconfirmed', '避坑,风控,合规', 'CS2', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='cs2') AND title='反恐精英2(CS2) 变现红线与坑');


-- ===================== df（三角洲行动，code='df'） =====================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'df-tpl-daily', (SELECT id FROM games WHERE code='df'), 'df_d_daily',
  '每日任务（活跃度，清满领金币/配件箱/干员碎片）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"每日刷新，完成随手任务攒活跃度，满档领奖励","confidence":"community"}]',
  '[]',
  '[{"item":"金币 / 配件箱 / 干员碎片","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '三角洲行动 长期运营版本',
  '[{"url":"https://df.qq.com/","type":"official","note":"腾讯官方站（非具体出处，未经逐条核对；刷新时刻各源说法不一，以游戏内为准）"}]',
  'daily_life', 'account', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'df_d_daily');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'df-tpl-entrust', (SELECT id FROM games WHERE code='df'), 'df_d_entrust',
  '每日委托（每天刷新 3 个，对局顺带完成）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","max":3,"note":"每天刷新 3 个委托，打一两局即可顺带做完，是战区币主要来源","confidence":"community"}]',
  '[]',
  '[{"item":"战区币 / 配件箱","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '三角洲行动 长期运营版本',
  '[{"url":"https://df.qq.com/","type":"official","note":"腾讯官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'daily_life', 'account', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'df_d_entrust');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'df-tpl-train', (SELECT id FROM games WHERE code='df'), 'df_d_train',
  '干员每日特训（完成给大量熟练度/宝箱）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"每个干员每天一个特训任务，给大量熟练度与宝箱","confidence":"community"}]',
  '[]',
  '[{"item":"熟练度 / 皮肤碎片宝箱","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '三角洲行动 长期运营版本',
  '[{"url":"https://df.qq.com/","type":"official","note":"腾讯官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'daily_life', 'account', 3, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'df_d_train');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'df-tpl-supply', (SELECT id FROM games WHERE code='df'), 'df_d_supply',
  '每日免费军需（活动页点领，可能出皮肤）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"商城/活动页每日免费军需，点一下领取，可能出紫皮蓝皮","confidence":"community"}]',
  '[]',
  '[{"item":"军需皮肤 / 配件","note":"不录数量"}]',
  5, 'unconfirmed', 1, 1,
  '三角洲行动 长期运营版本',
  '[{"url":"https://df.qq.com/","type":"official","note":"腾讯官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'daily_life', 'account', 4, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'df_d_supply');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'df-tpl-signin', (SELECT id FROM games WHERE code='df'), 'df_d_signin',
  '每日签到（活动页签到，顺手点）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"活动页每日签到与每日战备物资箱，用不了一分钟","confidence":"community"}]',
  '[]',
  '[{"item":"弹药 / 医疗品 / 签到奖励","note":"不录数量"}]',
  5, 'unconfirmed', 1, 1,
  '三角洲行动 长期运营版本',
  '[{"url":"https://df.qq.com/","type":"official","note":"腾讯官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'daily_life', 'account', 5, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'df_d_signin');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'df-tpl-firstwin', (SELECT id FROM games WHERE code='df'), 'df_d_firstwin',
  '每日首胜（金币经验翻倍 + 额外道具）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","max":1,"note":"每天首场胜利奖励翻倍，打不过排位就打匹配或人机保底","confidence":"community"}]',
  '[]',
  '[{"item":"金币 / 经验 / 额外道具","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '三角洲行动 长期运营版本',
  '[{"url":"https://df.qq.com/","type":"official","note":"腾讯官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'pvp', 'account', 6, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'df_d_firstwin');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'df-tpl-weekly', (SELECT id FROM games WHERE code='df'), 'df_w_weekly',
  '周常任务（每周一刷新，经验块头大）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"weekly","note":"每周一刷新，占每周升级经验快 40%，记得清","confidence":"community"}]',
  '[]',
  '[{"item":"周经验 / 周奖励","note":"不录数量"}]',
  40, 'unconfirmed', 1, 1,
  '三角洲行动 长期运营版本',
  '[{"url":"https://df.qq.com/","type":"official","note":"腾讯官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'dungeon_weekly', 'account', 7, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'df_w_weekly');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='df'), 'method', '三角洲行动 搬砖主线',
  '烽火地带摸金跑刀 → 哈夫币 → 交易行出货；零成本起号。',
  '① 搬砖主线在烽火地带（原行动模式）：搜刮物资、摸金跑刀，安全撤离后物资进仓库；② 哈夫克币（哈夫币）是交易硬通货，通过交易行出售给其他玩家变现；③ 死亡会掉落携带的物资，高风险高回报，零成本起号；④ 每日任务/委托/特训/军需/签到/首胜顺手清，攒战区币与资源；⑤ 周常经验块头大，每周一清。',
  '烽火地带 / 交易行',
  'https://df.qq.com/', 'ai_unverified', 'unconfirmed', '起步,变现,摸金', '三角洲行动', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='df') AND title='三角洲行动 搬砖主线');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='df'), 'pitfall', '三角洲行动 日常清完红线',
  '每日类任务当天有效，过了点直接刷新不补领；刷新时刻以游戏内为准。',
  '① 每日任务/委托/特训/军需/签到/首胜均为当天有效，未清的奖励次日直接覆盖，无法补领，睡前扫一眼任务面板；② 周常每周一刷新；③ 各来源对每日重置时刻说法不一（凌晨 0 点/4 点/5 点均有），以游戏内倒计时为准，本表不硬编码；④ 交易行出货注意价格波动与平台风控，别低价被压；⑤ 本工具只做本地台账，绝不向游戏发输入或读内存。',
  NULL,
  'https://df.qq.com/', 'ai_unverified', 'unconfirmed', '避坑,风控,合规', '三角洲行动', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='df') AND title='三角洲行动 日常清完红线');


-- ===================== yy16（燕云十六声，code='yy16'） =====================

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'yy16-tpl-warband', (SELECT id FROM games WHERE code='yy16'), 'yy16_d_warband',
  '战令每日任务（固定 4 个，难度小）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","max":4,"note":"战令界面固定 4 个每日任务，难度小，顺手清","confidence":"community"}]',
  '[]',
  '[{"item":"战令经验 / 周经验","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '燕云十六声 长期运营版本',
  '[{"url":"https://yy16.163.com/","type":"official","note":"网易官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'daily_life', 'account', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'yy16_d_warband');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'yy16-tpl-jianghu', (SELECT id FROM games WHERE code='yy16'), 'yy16_d_jianghu',
  '江湖号令（每日至少做 2 个拿满声望上限）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"门派发布江湖号令，每日至少做 2 个拿满江湖声望上限，可无限刷新","confidence":"community"}]',
  '[]',
  '[{"item":"江湖声望 / 四海笺","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '燕云十六声 长期运营版本',
  '[{"url":"https://yy16.163.com/","type":"official","note":"网易官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'daily_life', 'account', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'yy16_d_jianghu');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'yy16-tpl-xuanshang', (SELECT id FROM games WHERE code='yy16'), 'yy16_d_xuanshang',
  '悬赏（23 级解锁，做完所有仇杀）', 'daily', NULL, 'unconfirmed',
  '[{"note":"需角色 23 级解锁悬赏","confidence":"community"}]',
  '[{"scope":"account","period":"daily","note":"悬赏仇杀类任务，做完所有仇杀给么玉与四方赏","confidence":"community"}]',
  '[]',
  '[{"item":"么玉 / 四方赏","note":"不录数量"}]',
  20, 'unconfirmed', 1, 1,
  '燕云十六声 长期运营版本',
  '[{"url":"https://yy16.163.com/","type":"official","note":"网易官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'field', 'account', 3, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'yy16_d_xuanshang');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'yy16-tpl-horse', (SELECT id FROM games WHERE code='yy16'), 'yy16_d_horse',
  '不伏马场抓马（每天可抓，每周限卖 5 个）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","max":1,"note":"每天可抓马，但每周只能卖 5 个，尽量卖最高价","confidence":"community"}]',
  '[]',
  '[{"item":"短陌钱 / 马","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '燕云十六声 长期运营版本',
  '[{"url":"https://yy16.163.com/","type":"official","note":"网易官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'field', 'account', 4, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'yy16_d_horse');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'yy16-tpl-fudi', (SELECT id FROM games WHERE code='yy16'), 'yy16_d_fudi',
  '福地修炼（么玉/四海笺/侠侣分/宋元）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"福地修炼日常，给么玉、四海笺、侠侣分、宋元","confidence":"community"}]',
  '[]',
  '[{"item":"么玉 / 四海笺 / 侠侣分 / 宋元","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '燕云十六声 长期运营版本',
  '[{"url":"https://yy16.163.com/","type":"official","note":"网易官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'daily_life', 'account', 5, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'yy16_d_fudi');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'yy16-tpl-wuqin', (SELECT id FROM games WHERE code='yy16'), 'yy16_d_wuqin',
  '五禽戏（么玉/四海笺/侠侣分/宋元）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"五禽戏日常，给么玉、四海笺、侠侣分、宋元","confidence":"community"}]',
  '[]',
  '[{"item":"么玉 / 四海笺 / 侠侣分 / 宋元","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '燕云十六声 长期运营版本',
  '[{"url":"https://yy16.163.com/","type":"official","note":"网易官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'daily_life', 'account', 6, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'yy16_d_wuqin');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'yy16-tpl-honglu', (SELECT id FROM games WHERE code='yy16'), 'yy16_d_honglu',
  '红炉雅集（么玉/四海笺/侠侣分/宋元）', 'daily', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"daily","note":"红炉雅集日常，给么玉、四海笺、侠侣分、宋元","confidence":"community"}]',
  '[]',
  '[{"item":"么玉 / 四海笺 / 侠侣分 / 宋元","note":"不录数量"}]',
  15, 'unconfirmed', 1, 1,
  '燕云十六声 长期运营版本',
  '[{"url":"https://yy16.163.com/","type":"official","note":"网易官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'daily_life', 'account', 7, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'yy16_d_honglu');

INSERT INTO task_templates (
  uuid, game_id, task_code, name, cycle, reset_at, reset_confidence,
  prerequisites_json, limits_json, costs_json, rewards_json,
  duration_estimate_min, confidence, is_official_task, version_locked,
  applicable_version, sources_json, category, completion_scope,
  sort_order, created_at, updated_at
)
SELECT
  'yy16-tpl-shop', (SELECT id FROM games WHERE code='yy16'), 'yy16_w_shop',
  '不肝商店（每周一 5 点补货，用体力/心力换宝钱）', 'weekly', NULL, 'unconfirmed',
  '[]',
  '[{"scope":"account","period":"weekly","note":"每周一 5 点补货，每周获取 2 万不肝商店货币，兑换叠音/心法/装备","confidence":"community"}]',
  '[]',
  '[{"item":"宝钱 / 叠音道具 / 心法心得 / 装备","note":"不录数量"}]',
  10, 'unconfirmed', 1, 1,
  '燕云十六声 长期运营版本',
  '[{"url":"https://yy16.163.com/","type":"official","note":"网易官方站（非具体出处，未经逐条核对；刷新时刻以游戏内为准）"}]',
  'dungeon_weekly', 'account', 8, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM task_templates WHERE task_code = 'yy16_w_shop');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='yy16'), 'method', '燕云十六声 搬砖主线',
  '销金窟官方交易 + 体力/心力做商品变现 + 加入指定门派。',
  '① 搬砖主渠道是销金窟（官方交易），把体力/心力做出的商品（弓具、射决、药品、宝钱）挂上去变现；② 每日恢复 450 体力、160 心力，在单人/多人世界采集与制作；③ 不肝商店用体力/心力换宝钱，每周一 5 点补货；④ 需加入指定门派才能做部分营生；⑤ 江湖号令、悬赏、福地、五禽戏、红炉雅集是稳定的每日么玉/四海笺来源。',
  '销金窟 / 不肝商城 / 各营生点',
  'https://yy16.163.com/', 'ai_unverified', 'unconfirmed', '起步,变现,销金窟', '燕云十六声', 1, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='yy16') AND title='燕云十六声 搬砖主线');

INSERT INTO guide_entries (
  game_id, category, title, summary, body, location, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at
)
SELECT
  (SELECT id FROM games WHERE code='yy16'), 'pitfall', '燕云十六声 日常循环与刷新',
  '日常 0 点刷新；不肝商店周一 5 点补货；七日签到别漏。',
  '① 日常任务通常凌晨 0 点刷新，睡前清完避免覆盖；② 不肝商店每周一 5 点补货，兑换叠音/心法/装备；③ 七日签到（江晏/朝夕共赏）连续领，断签不补；④ 体力/心力有存储上限，别溢出浪费；⑤ 本工具只做本地台账，绝不向游戏发输入或读内存。',
  NULL,
  'https://yy16.163.com/', 'ai_unverified', 'unconfirmed', '避坑,刷新,合规', '燕云十六声', 2, (strftime('%s','now')*1000), (strftime('%s','now')*1000)
WHERE NOT EXISTS (SELECT 1 FROM guide_entries WHERE game_id=(SELECT id FROM games WHERE code='yy16') AND title='燕云十六声 日常循环与刷新');
