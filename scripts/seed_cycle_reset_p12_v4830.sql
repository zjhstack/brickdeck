-- ════════════════════════════════════════════════════════════════════════
-- v4.83.0 P1-2：12 款缺周期重置规则的游戏补「显式审计占位」
-- 编写日期：2026-10-18（P1-1 同批联网核实结论落地，本脚本只播种占位，不编任何时刻）
-- ════════════════════════════════════════════════════════════════════════
--
-- ★ 背景 / 目标
--   12 款游戏（aion2 / aion2g / d4 / lom / ms / mscw / nh / poe2 / ro3 / tli / tx3 / wowf）
--   在 cycle_reset_rules 里是「隐式 0 行」。P1-2 的目标不是硬造规则，而是把"隐式 0 行"
--   变成"显式审计痕迹"——每条都写明"联网核实过、官方没公布确切重置时刻、宁可空着也不给错的"。
--   这是项目纪律「官方公告才是真源 / 缺数据留白不编」的直接落地：界面此刻对这些游戏本就
--   显示"未设置、不产生倒计时"（模板 reset_at 全为 NULL，不触发 migrate.rs 的「界面在说谎」
--   守卫），本脚本只是把"为什么空着"写进库里，让后来者一眼看懂、不必再重复核实。
--
-- ★ 结论来源（均来自 P1-1 同批的联网核实，2026-10-18）
--   ① ms / nh / poe2 / tli / mscw / aion2g —— 已在 docs/19 台账给过"官方不公布→留空"正式结论，复用。
--   ② aion2 / aion2g / d4 / lom —— 本轮补充联网核实：社区有传说时刻，但官方从未公布确切值，故不采信。
--   ③ ro3 / wowf —— 国服官网无重置时刻 / 版本口径歧义，官方未就本版本公布确切重置点。
--   ④ poe2 / tli —— 联赛（赛季）制，无常驻每日/每周重置，重置只发生在联赛刷新时；
--       v4.50.0 已定"0 条正确，不硬填"，本行仅记录此结论（enabled=0）。
--   ⑤ tx3 —— 已有 cr-tx3-weekly 占位行（enabled=0、无 weekday），本脚本刻意不动它。
--
-- ★ 数据纪律（与全项目一致）
--   · uuid UNIQUE，INSERT OR IGNORE 对已存在行静默 0 行 → 天然幂等（重跑行数不变）。
--   · enabled=0 ⇒ core/cycle_reset.rs 的 countdowns() 返回 pending_hint 且 delta_ms=None，
--     界面显示"未设置"，不产生任何倒计时；绝不会倒退回自然日 00:00 冒充重置点。
--   · reset_time / reset_weekday / reset_day 全为 NULL ⇒ 没有任何"看起来像样"的假时刻。
--   · confidence='unconfirmed'、source_url=NULL ⇒ 不冒用 confirmed 等级（代码守卫会拦）。
--   · timezone='Asia/Shanghai' ⇒ 即便未来用户照此行补时间，也按北京时间解释，口径统一。
--   · 用户日后在「周期重置」页手动填了真实时刻 → 直接改这一行（或新增一行）即可，审计痕迹保留。
--
-- ★ 位置约束：种子阶段执行（games 已就绪），绝不搬回 migration。

-- ① aion2（永恒之塔2 国服）：社区传 05:00(台港澳)/07:00 UTC(全球)，但 NCSoft 官方从未公布确切时刻
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-aion2-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  '国服。社区普遍流传每日 05:00（台港澳）/ 07:00 UTC（全球版）重置，但 NCSoft 官方从未在任何公告或蓝贴中明确公布确切重置时刻；且官方自身口径存在矛盾（一度写 16:00 KST 又改 12:00 a.m.）。2026-10-18 联网核实：未检索到官方公告明确公布确切重置时刻。按项目纪律"宁可不给也不给错的"，本行仅作审计占位，enabled=0 不产生倒计时；界面显示"未设置"。待游戏内实测或官方公告后到周期重置页填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='aion2';

-- ② aion2g（永恒之塔2 Steam 全球版）：全球版重置时刻官方未统一公布，社区说法不一
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-aion2g-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  'Steam 全球版。重置时刻官方未统一公布，社区说法不一（07:00 UTC / 各地本地时间），且无权威单一来源。2026-10-18 联网核实：未检索到官方公告明确公布确切重置时刻。本行仅作审计占位，enabled=0 不产生倒计时；界面显示"未设置"。待游戏内实测或官方公告后填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='aion2g';

-- ③ d4（暗黑破坏神4）：赛季制，社区称每日约 02:00 / 周四 02:00，Blizzard 官方从未公布
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-d4-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  '赛季制。社区攻略站称"每日约 02:00 / 周四 02:00"赛季刷新，但 Blizzard 官方从未公布确切的每日/每周重置时刻（赛季重置随版本，无公开固定时刻表）。2026-10-18 联网核实：未检索到官方公告明确公布确切重置时刻。本行仅作审计占位，enabled=0 不产生倒计时；界面显示"未设置"。待游戏内实测或官方公告后填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='d4';

-- ④ lom（诡秘之主）：UE5 MMO，攻略站提"每日 8:00 / 0 点"均非官方原文
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-lom-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  'UE5 MMO。攻略站提"每日 8:00 / 0 点"等重置说法，均非官方原文公告，权威性低且相互矛盾。2026-10-18 联网核实：未检索到官方公告明确公布确切重置时刻。本行仅作审计占位，enabled=0 不产生倒计时；界面显示"未设置"。待游戏内实测或官方公告后填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='lom';

-- ⑤ ms（冒险岛怀旧服）：国服官网未公布确切重置时刻
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-ms-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  '国服怀旧服。官网未公布确切的每日/每周重置时刻（怀旧服沿用经典维护窗口但未写死重置点，且维护窗口≠任务重置点）。2026-10-18 联网核实：未检索到官方公告明确公布确切重置时刻。本行仅作审计占位，enabled=0 不产生倒计时；界面显示"未设置"。待游戏内实测或官方公告后填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='ms';

-- ⑥ mscw（冒险岛经典世界 CW）：无公开官方源明确重置时刻，属用户练号数据
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-mscw-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  '国际版（Classic World）。无公开官方源明确重置时刻，且本游戏数据属用户练号数据。2026-10-18 联网核实：未检索到官方公告明确公布确切重置时刻。本行仅作审计占位，enabled=0 不产生倒计时；界面显示"未设置"。待游戏内实测或官方公告后填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='mscw';

-- ⑦ nh（逆水寒）：官方未公布确切每日/每周重置时刻
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-nh-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  '国服。官方未公布确切的每日/每周重置时刻（手游/端游重置随版本活动走，无统一公开时刻表）。2026-10-18 联网核实：未检索到官方公告明确公布确切重置时刻。本行仅作审计占位，enabled=0 不产生倒计时；界面显示"未设置"。待游戏内实测或官方公告后填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='nh';

-- ⑧ poe2（流放之路2）：联赛（赛季）制，无常驻周期重置（v4.50.0 已定 0 条正确，不硬填）
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-poe2-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  '联赛（赛季）制，无常驻每日/每周重置——重置只发生在联赛刷新（新赛季开服）时，没有固定每日/每周重置点，故 cycle_reset_rules 应为 0 条才对。v4.50.0 已定"0 条正确，不硬填"。本行仅记录此结论，enabled=0 不产生倒计时；界面显示"未设置"。若未来改为常驻重置，再到周期重置页填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='poe2';

-- ⑨ ro3（仙境传说3）：国服官网未公布确切重置时刻
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-ro3-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  '国服。官网未公布确切的每日/每周重置时刻。2026-10-18 联网核实：未检索到官方公告明确公布确切重置时刻。本行仅作审计占位，enabled=0 不产生倒计时；界面显示"未设置"。待游戏内实测或官方公告后填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='ro3';

-- ⑩ tli（火炬之光：无限）：联赛（赛季）制，无常驻周期重置（同 poe2）
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-tli-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  '联赛（赛季）制，无常驻每日/每周重置——重置只发生在联赛刷新时，没有固定每日/每周重置点，故 cycle_reset_rules 应为 0 条才对。v4.50.0 已定"0 条正确，不硬填"。本行仅记录此结论，enabled=0 不产生倒计时；界面显示"未设置"。若未来改为常驻重置，再到周期重置页填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='tli';

-- ⑪ wowf（魔兽世界：无限）：版本/重置口径歧义，官方未就本版本公布确切重置时刻
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, reset_day, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-wowf-unset', id, 'daily', NULL, NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
  '国服。版本/重置口径存在歧义（与正式服不同，本版本的重置规则未对齐），官方未就本版本公布确切每日/每周重置时刻。2026-10-18 联网核实：未检索到官方公告明确公布确切重置时刻。本行仅作审计占位，enabled=0 不产生倒计时；界面显示"未设置"。待游戏内实测或官方公告后填写。',
  NULL, 0, strftime('%s','now')*1000, strftime('%s','now')*1000
FROM games WHERE code='wowf';

-- ⑫ tx3（天下3）：已有 cr-tx3-weekly 占位行（enabled=0、无 weekday），本脚本刻意不处理。
--   若需补充核实结论，请在周期重置页手动编辑该行 note，或由后续独立种子处理。
