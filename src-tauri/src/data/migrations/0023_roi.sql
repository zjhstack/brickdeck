-- v3 Phase1 残余：ROI / 盈亏平衡 基线
-- 每个账号的初始投入（如游戏本体 / 点卡），用于计算 ROI% 与回本进度。
-- 收益与成本口径复用 overview_cmd（account_health_daily.revenue_cents + cost_items）。
CREATE TABLE IF NOT EXISTS roi_baseline (
  account_id  INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
  base_cents  INTEGER NOT NULL DEFAULT 0,
  updated_at  INTEGER NOT NULL
);
