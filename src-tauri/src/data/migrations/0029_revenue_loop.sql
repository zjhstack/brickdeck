-- v4.20.0 收益录入闭环
--
-- 目标：让「手工录入收益」（MiniBar / QuickAdd / HealthBoard / 新增的收益补录面板）
--   与「场次收益」（SessionPanel 计时后补录）两条录入路径，在
--   account_health_daily.revenue_cents 这一个唯一真源上汇合，且互不覆盖。
--
-- 做法：把"手工录入"从 revenue_cents 中拆出来，单独存 manual_revenue_cents；
--   revenue_cents 改为派生值 = manual_revenue_cents + 该账号当天所有场次收益之和。
--   派生由 core::health::reconcile_daily_revenue 在每次录入（update_health / update_session）
--   后重算，幂等、增量、不丢数据。
--
-- 旧数据搬迁：revenue_cents 此前就是手工录入来的（直接写它），整列搬进 manual_revenue_cents。

ALTER TABLE account_health_daily ADD COLUMN manual_revenue_cents INTEGER NOT NULL DEFAULT 0;
UPDATE account_health_daily SET manual_revenue_cents = revenue_cents;
