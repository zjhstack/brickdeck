-- ★ v4.25.0 A1 · 统一 item_code 编号域
--
-- 为什么必须有这张表：
--   gen_task_seed.cjs 的注释写着「item 就是取值引擎的 item_code」——
--   **中文显示名被直接当编号用**。同一个东西写成「银两」和「silver」就是两个编号，
--   于是汇率台账按编号查汇率查不到（收益永远折不成钱），
--   取值引擎按编号取观测值也取不到（同一个东西的两条观测互不通用）。
--   本表把「名字 → 编号」的映射从 data/items.json 落进库里，让程序可查。
--
-- ★ 为什么用 game_code 而不是 game_id 外键：
--   与 0030_rate_reference 同一条理由 —— 迁移跑在 seed 之前，
--   那时 games 还是空表，`... FROM games WHERE code='dnf'` 会**插入 0 行且不报错**。
--   本项目在 cycle_reset_rules / game_events / task_templates 上已经踩过三次这个坑，
--   这里不再踩第四次。
--
-- ★ 为什么只有"编号域"、不动 items 表：
--   items 表是**通货/定价**用的清单（UNIQUE(game_id, code)，被汇率台账与价格面板引用）。
--   把 53 个非通货泛称塞进去，价格面板会多出一堆"看起来能定价其实不能"的选项 ——
--   那正是本项目最忌讳的"界面在说谎"。所以编号域单独一张表，各司其职。
--
-- ★ priceable 是**事实断言**，不是开关：
--   不确定一律 0（登记表的 note 里写"待核实"）。绝不为了"看起来完整"编一个 1 出来。

CREATE TABLE IF NOT EXISTS item_registry (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  game_code   TEXT NOT NULL,
  code        TEXT NOT NULL,
  name_cn     TEXT NOT NULL,
  category    TEXT,
  is_currency INTEGER NOT NULL DEFAULT 0,
  priceable   INTEGER NOT NULL DEFAULT 0,
  note        TEXT,
  updated_at  INTEGER NOT NULL,
  UNIQUE(game_code, code)
);

-- 别名表：显示名 / 历史写法 → 规范编号。
-- UNIQUE(game_code, alias) 保证一个名字只能指向一个编号 ——
-- 一个名字指向两个编号时，取值引擎取到哪个全看运气，所以让它直接插不进来。
CREATE TABLE IF NOT EXISTS item_alias (
  id        INTEGER PRIMARY KEY AUTOINCREMENT,
  game_code TEXT NOT NULL,
  alias     TEXT NOT NULL,
  code      TEXT NOT NULL,
  UNIQUE(game_code, alias)
);

CREATE INDEX IF NOT EXISTS idx_item_registry_game ON item_registry(game_code);
CREATE INDEX IF NOT EXISTS idx_item_alias_lookup ON item_alias(game_code, alias);
