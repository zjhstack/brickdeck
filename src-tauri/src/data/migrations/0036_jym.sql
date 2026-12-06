-- v4.60.0 交易猫只读市场参考：游戏 → appId 映射表
--
-- ★ 用途：让用户把「本工具里的游戏 code」映射到「交易猫开放平台的 appId」，
--   从而调只读行情 API 做第三方参考价。当前 16 款国服游戏在开放平台无对应 appId
--   （覆盖清单与原因见 core/jym.rs 的 JYM_GAME_MAP，全部如实标「未覆盖」），
--   所以这张表默认是空的，由用户自行判断可用性后补。
--
-- ★ 安全边界（与 exchange.rs / finance.rs 的硬约束一致）：
--   1. 本表只存 app_id / method / 备注，绝不存任何行情价格；
--   2. 绝不作为 exchange_rates / rate_reference_ranges 的数据源；
--   3. 绝不参与 net_proceeds 到账计算；
--   4. 绝不用于写成交、改价、代买代卖（RMT 撮合属红线 R4）。
--
-- ⚠️ 按 code 关联 games 表（绕开「migrations 早于 seed 执行 → 静默 0 行」的坑，
--   详见 0030_rate_reference.sql 说明）。

CREATE TABLE IF NOT EXISTS jym_game_map (
  game_code TEXT PRIMARY KEY,           -- zsx|dnf|ms|... 与 games 表 code 对应
  app_id    TEXT NOT NULL,              -- 交易猫开放平台 appId
  method    TEXT NOT NULL DEFAULT '',   -- 该 appId 对应的只读 API method；空则用默认占位
  enabled   INTEGER NOT NULL DEFAULT 1, -- 1 = 启用映射
  note      TEXT NOT NULL DEFAULT '',   -- 用户备注（如「Steam 饰品占位，仅验证调用路径」）
  updated_at TEXT NOT NULL              -- 毫秒时间戳（字符串）
);
