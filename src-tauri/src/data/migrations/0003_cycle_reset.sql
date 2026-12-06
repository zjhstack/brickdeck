-- T-TASK-10 每日/每周/每月 周期重置倒计时
--
-- ★ 与 game_events（一次性事件）的区别：
--   game_events       一次性事件：赛季上线、停机维护、开服  → 公告驱动，不重复
--   cycle_reset_rules 循环周期：每日 06:00、每周X、每月1日  → 用户配置，每周循环
--
-- ⚠️ 设计原则：不硬编码。本表默认【为空】，由用户按游戏内实际情况填写。
--    已有据可查的（如 DNF 疲劳每日 06:00）预填并标 confirmed；
--    其余一律留空，未配置时界面显示「未设置」，【不显示倒计时】——避免编造。
--
-- 依据：冒险岛怀旧服 9/10(周三)、9/15(周二)、9/16(周三) 均有停机，
--      DNF 周本历史曾分周一/二/四/六重置 → 周期重置日同样不可假设。

CREATE TABLE IF NOT EXISTS cycle_reset_rules (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  cycle         TEXT NOT NULL,           -- daily|weekly|monthly
  -- 时间：
  reset_time    TEXT,                    -- 'HH:MM'，24 小时制，北京时间
  reset_weekday INTEGER,                 -- weekly 专用：1=周一 … 7=周日
  reset_day     INTEGER,                 -- monthly 专用：1-28（避开月末天数差异）
  timezone      TEXT NOT NULL DEFAULT 'Asia/Shanghai',
  confidence    TEXT NOT NULL DEFAULT 'unconfirmed',  -- confirmed|estimate|unconfirmed
  note          TEXT,
  source_url    TEXT,
  -- 是否已启用：未配置(reset_time 为空)的规则不得产生倒计时
  enabled       INTEGER NOT NULL DEFAULT 0,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL,
  UNIQUE(game_id, cycle)
);
CREATE INDEX IF NOT EXISTS idx_cycle_rule ON cycle_reset_rules(game_id, cycle);

-- ⚠️ v4.3.0 已把本文件里的种子 INSERT **移出**到 `scripts/seed_cycle_reset.sql`。
--
--   原因（实测踩到的坑）：这里的语句是
--     `INSERT OR IGNORE ... SELECT ... FROM games WHERE code='dnf'`
--   而 `games` 由 `seed_accounts.sql` 播种、seed 跑在**迁移之后** ——
--   迁移执行时 `games` 是空的，`SELECT` 返回 0 行，于是**一条也没插进去且不报错**
--   （迁移照样记为已应用）。本机真实库 `cycle_reset_rules` = 0 行即为铁证。
--
--   这与本文件反复出现的失败模式同源：**依赖条件与"这次要不要写"无关时，
--   结果就是"静默什么都没做"**。所以凡是引用 games 的种子，一律放进 seed 阶段执行。
--   留这一段注释是为了让读历史的人知道：不是忘了，是**故意搬走**的。
