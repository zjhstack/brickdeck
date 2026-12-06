-- ══════════ 物价台账（0013）══════════
-- ★ 为什么需要：
--   搬砖的收益 = 产出 × 单价 - 成本。
--   此前 items 表只记"有哪些物品"，不记"现在值多少"。
--   同一个材料，赛季初和赛季末价格能差几倍 —— 什么时候出货、什么时候囤，
--   靠的是价格走势，不是单次记忆。
--
-- ★ 设计取舍：
--   - 只做**手工记录**，不做自动抓价。
--     自动抓价要么靠爬第三方站（法律风险），要么靠读游戏（红线 R1），
--     两条路都不走。你在游戏里看到什么价就记什么价。
--   - price 存整数（游戏币最小单位），不用浮点 —— 金币数额大，浮点会丢精度。
--   - server_name 可空：同物品跨服价格不同时用来区分。

CREATE TABLE IF NOT EXISTS price_records (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  game_id     INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  item_code   TEXT NOT NULL,
  item_name   TEXT NOT NULL,
  -- 单价，整数（游戏币）。不用浮点，避免大额丢精度
  price       INTEGER NOT NULL,
  -- 单位：个 / 组 / 万 / 金币 等
  unit        TEXT,
  -- 区服，可空
  server_name TEXT,
  note        TEXT,
  -- ★ 观察时间（你在游戏里看到这个价的时间），与 created_at 分开
  observed_at INTEGER NOT NULL,
  created_at  INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_price_game_item ON price_records(game_id, item_code);
CREATE INDEX IF NOT EXISTS idx_price_observed ON price_records(observed_at);
