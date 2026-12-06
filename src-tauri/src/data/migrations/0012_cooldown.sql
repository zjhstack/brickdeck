-- ══════════ 角色冷却 / 次数追踪（0012）══════════
-- ★ 为什么需要：
--   排程引擎（core/schedule.rs）此前完全不考虑角色状态。
--   对 106 个角色的规模来说，"这个号今天的疲劳用完没""周本次数还剩几次"
--   才是每天真正要盯的事。光有排班表不够，得知道每个角色现在能不能刷。
--
-- ★ 设计取舍：
--   - 只做**台账**，不做自动探测。绝不去读游戏进程或内存（红线 R1/R3）。
--   - kind 用字符串而非枚举：不同游戏叫法完全不同
--     （DNF 疲劳值 / 冒险岛每日上限 / 梦幻双倍 / PoE2 地图次数），
--     硬编码枚举会逼着用户迁就我们的分类。
--   - reset_at 存毫秒时间戳，由用户按实际重置时间填；
--     不填也能用（界面显示"未设重置"），不强行套用不确定的规则。

CREATE TABLE IF NOT EXISTS character_cooldowns (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
  -- 冷却类型：fatigue(疲劳) | daily(每日次数) | weekly(每周次数)
  -- | monthly(每月次数) | custom(自定义)
  kind         TEXT NOT NULL DEFAULT 'daily',
  -- 显示名，如"疲劳值""周本次数""每日委托"
  label        TEXT NOT NULL,
  -- 总量上限，可为空（只记用掉多少、不设上限）
  limit_total  INTEGER,
  -- 已用数量
  used         INTEGER NOT NULL DEFAULT 0,
  -- 下次重置时间（毫秒时间戳），可为空 = 未设重置
  reset_at     INTEGER,
  -- 备注，如"周三 6:00 重置（待核实）"
  note         TEXT,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cd_char ON character_cooldowns(character_id);
CREATE INDEX IF NOT EXISTS idx_cd_reset ON character_cooldowns(reset_at);

-- 同一角色同一 label 只保留一条（label 是业务主键）
CREATE UNIQUE INDEX IF NOT EXISTS idx_cd_unique
  ON character_cooldowns(character_id, label);
