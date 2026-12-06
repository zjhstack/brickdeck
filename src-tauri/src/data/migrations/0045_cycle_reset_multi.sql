-- ★ v4.75.0：周期重置规则支持「同周期多条」（如 DNF 周本 周一/二/四/六 都重置）
--
-- 问题：0003 建的 cycle_reset_rules 带 UNIQUE(game_id, cycle) —— 一个游戏一个
--   周期只能有一条规则。但真实情况不是这样：周本分周一/二/四/六重置的游戏
--   （项目自己的硬约束注释里就记着这一条），每日两次重置的也存在。
--   只让填一条的后果：用户按周四填，周一/二/六的重置完全没被表达 ——
--   倒计时和周期键都会在那些天说谎（"显示没重置"或"显示已重置"）。
--
-- 方案：去掉 UNIQUE(game_id, cycle)，保留 uuid UNIQUE（upsert 的冲突目标）。
--   一条规则 = 一个重置点（reset_time + 该周期特有的 weekday/day）。
--   同一周期下多条规则时：
--     · 倒计时每条各自算（每条都是一个真实的重置点）；
--     · 周期键取「最近一个已发生的重置点」所在的周期，键格式退化为
--       周期起点时刻 YYYY-MM-DD@HH:MM（单条规则时保持 0003 的旧格式，
--       老数据零迁移，见 core/completion.rs::cycle_key_at）。
--
-- ╠═════════════ 实现方式（改这段前先读下面三条，别"顺手改回去"）══════════
-- ║ 1. SQLite 不能 DROP CONSTRAINT，只能建新表 → 拷贝 → 删旧 → 改名。
-- ║ 2. ★ 临时表【不许用建表语句直接造】—— migrate.rs 有两条守卫盯着：
-- ║      · `所有建表语句都是幂等的`：任何裸建表（缺 IF NOT EXISTS）都判红
-- ║        （第二次启动会崩）；
-- ║      · `任意历史版本的库跑一次run都能补齐所有表`：从全部迁移 SQL 里静态
-- ║        抽出所有建表语句的表名，跑完 run() 后必须都存在。若用建表语句造
-- ║        临时表（如 _v4750 后缀），改名后它就不存在了 → 直接判红。
-- ║    所以临时表只能由 `ALTER TABLE ... RENAME TO` 产生：那个名字不出现在
-- ║    任何建表语句里，两条守卫都扫描不到。
-- ║ 3. 整条迁移必须可重入（老库走"无条件全量执行"回退路径时会再跑一遍）：
-- ║    建表带 IF NOT EXISTS + 拷贝用 INSERT OR IGNORE（uuid 唯一即冲突目标）
-- ║    ⇒ 重跑时旧表被改名、新表已存在、拷贝按 uuid 去重、旧表删除，行数与
-- ║    首跑完全一致。id / uuid 全部保留（uuid 是 upsert 的冲突目标，
-- ║    丢了就等于规则换身份）。索引 idx_cycle_rule 随旧表删除后重建。
-- ╚═════════════════════════════════════════════════════════════════

ALTER TABLE cycle_reset_rules RENAME TO cycle_reset_rules_pre_v4750;

CREATE TABLE IF NOT EXISTS cycle_reset_rules (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid          TEXT UNIQUE NOT NULL,
  game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  cycle         TEXT NOT NULL,           -- daily|weekly|monthly
  reset_time    TEXT,                    -- 'HH:MM'，24 小时制，北京时间
  reset_weekday INTEGER,                 -- weekly 专用：1=周一 … 7=周日
  reset_day     INTEGER,                 -- monthly 专用：1-28（避开月末天数差异）
  timezone      TEXT NOT NULL DEFAULT 'Asia/Shanghai',
  confidence    TEXT NOT NULL DEFAULT 'unconfirmed',  -- confirmed|estimate|unconfirmed
  note          TEXT,
  source_url    TEXT,
  enabled       INTEGER NOT NULL DEFAULT 0,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
);

INSERT OR IGNORE INTO cycle_reset_rules
  (id, uuid, game_id, cycle, reset_time, reset_weekday, reset_day,
   timezone, confidence, note, source_url, enabled, created_at, updated_at)
  SELECT id, uuid, game_id, cycle, reset_time, reset_weekday, reset_day,
         timezone, confidence, note, source_url, enabled, created_at, updated_at
  FROM cycle_reset_rules_pre_v4750;

DROP TABLE cycle_reset_rules_pre_v4750;

CREATE INDEX IF NOT EXISTS idx_cycle_rule ON cycle_reset_rules(game_id, cycle);
