-- ★ v4.72.0：「按数量 × 单价」通道的**单物品明细表**
--
-- 背景（v4.67.0 留下的缺口）：
--   `add_qty_revenue` 当时只把折成的钱累加进 `account_health_daily.qty_revenue_cents`，
--   **没有留存 item_code + 数量**。后果：
--     · 用户问「我这一共挖到几个天级挖宝材料？」—— 系统答不上来（原始「几个」已经丢了）；
--     · 当日收益里那笔钱「说不清是哪些物品凑的」，与 0038 注释里
--       「避免当日收益变成说不清怎么来的数字」的初衷相悖。
--   QtyEarningCard 的头注释也写明设计动机是「回头想改价也无从改起（原始的几个已经丢了）」
--   —— 落库却仍然丢。本表补上这一环。
--
-- ★ 与 account_health_daily.qty_revenue_cents 的关系（不许出现第二真源）：
--   金额真源仍然只有 `qty_revenue_cents`（四路求和进 revenue_cents 的那一路）。
--   本表是**明细台账**：数量与单价的原始记录，用于「按物品统计」与审计追溯，
--   不参与 reconcile_daily_revenue 的求和（那边只认已经折好的分）。
--
-- ★ 幂等与回滚：
--   `add_qty_revenue` 与明细 INSERT 在**同一个事务**里（要么都写要么都不写）；
--   `clear_qty_revenue` 对称删除该账号当日的明细行，再清零金额。
--   → 清零不会留下「钱没了、明细还在」的幽灵行。
--
-- ★ 老库升级说明（诚实口径）：
--   v4.72.0 之前录入的数量收益只有金额、没有明细 —— 那些历史数据补不回来
--   （数量在被丢弃的那一刻就无法重建）。界面统计栏会明说「统计自 v4.72.0 起」，
--   不把「查不到的历史」显示成 0 冒充完整。

CREATE TABLE IF NOT EXISTS qty_earning_lines (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  account_id INTEGER NOT NULL,
  -- YYYY-MM-DD（本地日期，与 account_health_daily.date 同口径）
  date       TEXT NOT NULL,
  -- 规范编号（resolve_code 消解后的 item_code，与 item_registry.code 对齐）
  item_code  TEXT NOT NULL,
  qty        INTEGER NOT NULL,
  -- 成交单价（游戏币/个）：界面当场填 > 物价台账 > 编号表默认值；折不出钱时整批不写，故非空
  unit_price INTEGER NOT NULL,
  -- 折成人民币后的净到手金额（分）
  net_cents  INTEGER NOT NULL,
  created_at INTEGER NOT NULL
);

-- 「某账号某日录过什么」：当日明细列表 / 清零定位
CREATE INDEX IF NOT EXISTS idx_qel_acct_date ON qty_earning_lines(account_id, date);
-- 「某物品累计多少」：按物品统计（跨账号，按 date 过滤时间范围）
CREATE INDEX IF NOT EXISTS idx_qel_item_date ON qty_earning_lines(item_code, date);
