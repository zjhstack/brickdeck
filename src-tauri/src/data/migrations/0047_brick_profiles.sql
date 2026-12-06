-- ★ v4.90.0 搬砖图鉴（game_brick_profiles）
--
-- 为什么需要这张表：
--  此前「某款游戏怎么搬砖、产出什么、走哪个平台、大概什么价、风险在哪」
--  只散落在 docs/14（游戏经济机制与搬砖路径）与 docs/23（行情源缺口）两份 Markdown 里，
--  界面上没有任何结构化入口，用户只能翻文档。本迁移把这部分落成**可查询、可筛选、可排序**的表。
--
-- ★ 数据纪律（写死在表结构与注释里，后面的人照着填就不会编造）：
--   ① price_low / price_high 是**参考区间**，不是实时报价。
--      price_is_example=1 表示「无实时来源，按同类量级给出的示例值」，界面必须显著标注。
--   ② 量纲一律落在 price_unit（如 '元/万金'、'元/件'、'元/万基纳'），
--      绝不跨币种、跨量纲比较或排序 —— 排序只在**同一 price_unit**内才有意义。
--   ③ sources_json 每条都带 type（official|platform|media|community）与 checked_at，
--      媒体口径与官方口径分开记，不混为一谈（docs/13 反复强调的纪律）。
--   ④ 不收录需要「换 U / 提现加密货币」的项目（合规红线，docs/08）。
--   ⑤ 收益预估 monthly_low/high 一律是**区间 + 口径说明**，不承诺、不保证，
--      风险提示 risk_note 必填（空即视为「未评估」，界面如实显示）。
--
-- 与既有表的关系：
--   games 是主数据（21+ 款），本表是它的**可选扩展档案**，按 game_id 一对一；
--   没填档案的游戏界面显示「暂无档案」，绝不用空字符串冒充"已评估"。

CREATE TABLE IF NOT EXISTS game_brick_profiles (
  id               INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid             TEXT    NOT NULL UNIQUE,
  game_id          INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,

  -- 基础画像
  genre            TEXT NOT NULL DEFAULT '',   -- 游戏类型：MMORPG / FPS / MOBA / ARPG / 生存 ...
  platform_os      TEXT NOT NULL DEFAULT '',   -- PC端游 / 手游 / 双端互通 / Steam

  -- 搬砖方式（JSON 数组，元素形如 {"k":"打金","d":"多号刷副本产出金币"}）
  methods_json     TEXT NOT NULL DEFAULT '[]',
  -- 主要产出（JSON 数组，形如 {"k":"金币","d":"副本/日常产出"}）
  outputs_json     TEXT NOT NULL DEFAULT '[]',
  -- 流通货币（游戏内主流通货名 + 代码，用于界面展示与提示）
  currency_name    TEXT NOT NULL DEFAULT '',
  currency_code    TEXT NOT NULL DEFAULT '',

  -- 常见交易平台（JSON 数组，形如 {"name":"DD373","kind":"third_party","url":"","note":""}）
  --   kind: official（官方交易/藏宝阁）| steam（Steam 社区市场）| third_party（第三方）| community（社区）
  platforms_json   TEXT NOT NULL DEFAULT '[]',

  -- 参考价格区间（★ 非实时报价，量纲见 price_unit）
  price_low        REAL,
  price_high       REAL,
  price_unit       TEXT NOT NULL DEFAULT '',   -- 如 '元/万金'、'元/件'、'元/万基纳'
  price_basis      TEXT NOT NULL DEFAULT '',   -- 区间口径说明（含采集时间与来源类型）
  price_is_example INTEGER NOT NULL DEFAULT 1, -- 1=示例值（无实时来源），0=有可核查来源

  -- 收益预估（人民币/月，区间；仅作量级参考）
  monthly_low      REAL,
  monthly_high     REAL,
  monthly_basis    TEXT NOT NULL DEFAULT '',   -- 口径说明（兼职/全职/多开档位）

  -- 风险与来源
  risk_note        TEXT NOT NULL DEFAULT '',   -- 风险提示（必填语义；空 = 未评估）
  sources_json     TEXT NOT NULL DEFAULT '[]', -- [{"name":"","url":"","type":"official|platform|media|community","checked_at":"YYYY-MM-DD"}]
  data_updated_at  TEXT,                       -- 本条档案最后一次人工核实日期 YYYY-MM-DD

  note             TEXT,
  created_at       INTEGER NOT NULL,
  updated_at       INTEGER NOT NULL,
  UNIQUE(game_id)
);
CREATE INDEX IF NOT EXISTS idx_brick_profiles_game ON game_brick_profiles(game_id);
CREATE INDEX IF NOT EXISTS idx_brick_profiles_updated ON game_brick_profiles(data_updated_at DESC);
