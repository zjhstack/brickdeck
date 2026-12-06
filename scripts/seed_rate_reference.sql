-- A3 参考区间种子（来源：知识库 05_外部数据_通货行情.md §3，2026-09 调研）
--
-- ⚠️ 全部为 unconfirmed（外部公开数据，未经官方确认），仅作「量级对照」，
--   绝不作事实入库，更不参与任何金额计算。用户录入的值永远优先。
-- ⚠️ 单位：1 单位通货 = ? **分**人民币（与 exchange_rates.cents_per_unit 同口径）。
--   例：诛仙 1 万银两 = 0.745 元 → 1 银两 = 0.0000745 元 = 0.00745 分。
--
-- 幂等：表上有 UNIQUE(game_code, currency_code)，用 INSERT OR IGNORE 即可重复执行。
-- ★ aion2（基纳）无参考值 → **刻意不插行**（诚实留白，不编造一个区间出来）。

INSERT OR IGNORE INTO rate_reference_ranges
  (game_code, currency_code, ref_min, ref_max, as_of, is_conflicting, source_note, created_at)
VALUES
 ('zsx',  'silver', 0.0074,   0.0078,   '2026-08/09',   0, '外部多来源（unconfirmed），仅量级对照', strftime('%s','now')*1000),
 ('dnf',  'gold',   0.000132, 0.000132, '2026-08/09',   0, '外部多来源（unconfirmed），仅量级对照', strftime('%s','now')*1000),
 ('mhxy', 'mhbar',  0.0077,   0.0077,   '2026-04',      0, '外部（unconfirmed），仅量级对照',       strftime('%s','now')*1000),
 ('poe2', 'chaos',  3.99,     3.99,     '2026 上半年',  0, '外部（unconfirmed），仅量级对照',       strftime('%s','now')*1000),
 ('ms',   'meso',   0.0115,   0.0229,   '2026-08',      1, '两来源冲突（0.11~0.13 与 0.23 元/万金口径不一），仅提醒不判定', strftime('%s','now')*1000),
 ('tli',  'ember',  0.28,     0.28,     '2026（国际服）',0, '外部（unconfirmed），仅量级对照',       strftime('%s','now')*1000);
