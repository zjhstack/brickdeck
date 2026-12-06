-- ★ v4.34.0 · 金价本地快照（gold_snapshot / gold_refresh_cfg）
--
-- 为什么要建快照，而不是让面板每次只显示"当下这一刻"的行情：
--    Dyn 里"涨了还是跌了"这个问题，**没有两期数据就回答不了**。
--    DD373 的挂牌价随时在变，同一秒内刷新两次给的是同一个数 —— 那不叫涨跌，叫重复。
--    v4.31.0 的金价面板只有"当下值"，用户看不出趋势，也没法回溯"昨晚是多少"。
--   所以：每采集一次就往本地落一条快照，涨跌幅 = 本期 vs 上一期，差一期就如实说"还比不了"。
--
-- ★ 字段设计取舍：
--   · 只增不改（append-only）：快照是事实记录，不做 UPDATE。
--     一个卖家的报价 10 分钟内被改过，历史快照必须还是旧值 ——
--     改历史等于把证据也一起擦了。
--   · 抓不到的行情**照样记一行**（status='unavailable'）。
--     不记的话，面板上"这一格昨天有、今天没了"会让人误以为游戏关停了；
--     记下来 + 写原因，才知道是站点改版/断网/该游戏暂时没币商挂单。
--   · 数值列全部可空（REAL 而不是 NOT NULL DEFAULT 0）：
--     "没抓到"和"抓到 0"是两回事。DEFAULT 0 会把"取不到"伪装成"0 元"，
--     正是本项目明令禁止的编造。
--   · as_of_ms（站点数据的时刻）与 saved_ms（我们落盘的时刻）**分开存**：
--     抓不到 / 重试会让两者不一样；混成一个字段就分不清"数据几时的"和"我几时抓的"。
--   · 设一行配置表（gold_refresh_cfg）而不是塞进 settings：
--     自动刷新开关与间隔只有金价这一个用途，塞进通用 settings 会让
--     "这个 key 是谁写的、谁改的"变成考古题；keys 少而专反而好查。
--     但仍用 id=1 单行 + 应用层校验（见 core/gold_snapshot.rs），
--     不在迁移里写 CHECK —— 本项目吃过"CHECK 与代码枚举漂移"的亏。

CREATE TABLE IF NOT EXISTS gold_snapshot (
  id                 INTEGER PRIMARY KEY AUTOINCREMENT,
  game_code          TEXT    NOT NULL,
  game_name          TEXT    NOT NULL,
  source             TEXT    NOT NULL,
  source_url         TEXT    NOT NULL,
  listed_price_cny   REAL,
  currency_per_yuan  REAL,
  yuan_per_currency  REAL,
  currency_unit      TEXT,
  status             TEXT    NOT NULL,
  message            TEXT,
  as_of_ms           INTEGER NOT NULL,
  saved_ms           INTEGER NOT NULL
);

-- 面板是「每款游戏取最近两条」这条路径为主，索引按 game_code + 时间倒序建。
CREATE INDEX IF NOT EXISTS idx_gold_snapshot_lookup ON gold_snapshot(game_code, id DESC);

-- 自动刷新配置：全局一行。
--   enabled=0/1、interval_min 的正整数区间由**应用层**校验，迁移里不加 CHECK。
CREATE TABLE IF NOT EXISTS gold_refresh_cfg (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  enabled     INTEGER NOT NULL DEFAULT 0,
  interval_min INTEGER NOT NULL DEFAULT 30,
  updated_ms  INTEGER NOT NULL
);
