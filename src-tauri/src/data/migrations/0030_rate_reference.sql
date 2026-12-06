-- A3 汇率录入体验（v4.24.0）· 外部参考区间表
--
-- ★ 用途：给「量级比对」提供对照基准（知识库 05_外部数据_通货行情.md §3）。
-- ★ 铁律：本表**只作提醒，绝不覆盖用户录入的值**。
--   用户录的值与参考区间相差 >3 倍时，界面提示"请确认是否录错"，
--   由用户自己决定；系统不代改、不代判。
--
-- ⚠️ 为什么用 game_code 而不是 game_id 外键（seed 顺序坑）：
--   games 是 **seed 阶段**才播种的（migrate 的顺序是 migrations → seed）。
--   若在迁移里写 `SELECT id FROM games WHERE code='zsx'`，跑迁移时 games 还是空的
--   → 静默插入 0 行，不报错。参考区间是**外部静态数据**，按 code 关联即可绕开该坑。
--   （同类坑见 v4.3.0 / v4.13.0 的「静默 0 行」缺陷族。）
--
-- ⚠️ 全部参考值均为 unconfirmed（外部公开数据、未经官方确认），
--   只用于「量级是否离谱」的粗判，不作为事实入库，更不参与任何金额计算。

CREATE TABLE IF NOT EXISTS rate_reference_ranges (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  game_code      TEXT NOT NULL,        -- zsx|dnf|mhxy|poe2|ms|tli|aion2
  currency_code  TEXT NOT NULL,        -- silver|gold|mhbar|chaos|meso|ember|kinah
  ref_min        REAL NOT NULL,        -- 参考下限（1 单位 = ? 分人民币，同 exchange_rates.cents_per_unit）
  ref_max        REAL NOT NULL,        -- 参考上限
  as_of          TEXT,                 -- 参考来源日期，如 '2026-08/09'
  is_conflicting INTEGER NOT NULL DEFAULT 0,  -- 1 = 参考值本身存疑 → 只提醒不判定
  source_note    TEXT,
  created_at     INTEGER NOT NULL,
  UNIQUE(game_code, currency_code)
);
