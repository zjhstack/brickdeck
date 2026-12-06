-- ★ v4.76.0 星元趋势（P1-1）
--
-- 为什么需要这张表：
--   收益台账 account_health_daily 只记「人民币收益」，没有任何星元维度。
--   用户要一张「星元随日期的趋势折线图」，但仓库里星元零痕迹、收益台账也无字段，
--   图表根本没有数据源。本迁移补上星元的每日登记真源。
--
-- 建模决策（与用户敲定）：
--   ① 粒度 = 按账号每日（镜像 account_health_daily 的 账号×日期 一行），
--      最简单且能和「收益趋势」并排对比。
--   ② 星元是游戏内整数通货，直接存 INTEGER（不拆 subunit，不像 revenue_cents 用分）。
--   ③ 单一 amount 列（不是 manual+派生 拆分）：星元的录入路径只有两条 ——
--      手动每日录入 与 一次性 CSV/JSON 导入，二者都是「写这一天的星元值」，
--      后者只是批量版，不存在「两条来源相加」的需求，故用覆盖语义（后写覆盖先写）。
--   ④ source 标记来源（manual|import），便于审计与「导入是否覆盖了手动录入」判定；
--      mode=skip 的导入不会覆盖已存在行，因此不会悄悄吞掉手动录入的值。

CREATE TABLE IF NOT EXISTS account_xingyuan_daily (
  id               INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id       INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  date             TEXT NOT NULL,            -- YYYY-MM-DD
  xingyuan_amount  INTEGER NOT NULL DEFAULT 0,
  source           TEXT NOT NULL DEFAULT 'manual',  -- manual|import
  note             TEXT,
  created_at       INTEGER NOT NULL,
  updated_at       INTEGER NOT NULL,
  UNIQUE(account_id, date)
);
CREATE INDEX IF NOT EXISTS idx_xingyuan_date ON account_xingyuan_daily(date DESC);
CREATE INDEX IF NOT EXISTS idx_xingyuan_account ON account_xingyuan_daily(account_id, date DESC);
