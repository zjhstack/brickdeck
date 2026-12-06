-- ★ v4.145.0：有声书播放流水表 audiobook_plays
--
-- 背景：有声书模块此前只有 audiobook_chapters.position_ms（续播位置，反复 UPDATE 同一行），
--   没有任何「播过几次 / 最近在听什么」的事实流水 —— 界面无法回答「收听统计」。
--   与 music_plays（0051）同构：每播一笔插一行，时间序列不拍平成计数器。
--
-- 口径：
--   chapter_id —— 章节 id（NOT NULL，必须真实存在，record_play 里校验）；
--   book_id    —— 冗余存父书 id（便于按书聚合，少一次 JOIN）；
--   played_at  —— 播放发生时间（epoch 毫秒），前端「真的开始播了」时记一笔；
--   source     —— 'user' 用户显式点播（默认）/ 'auto' 连播自动下一章。
--
-- 保留策略（core/audiobook.rs::record_play 里执行，不在这条迁移里）：
--   表上限 5 万行，超出删最旧（与 music_plays 同规则）。
--
-- 🔴 铁律：本迁移只建表 + 建索引，零 INSERT / UPDATE / DELETE。
--   全新库跑完迁移后 audiobook_plays 必须为空（Rust 守卫断言 7 张表为空）。

CREATE TABLE IF NOT EXISTS audiobook_plays (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  book_id    TEXT    NOT NULL,
  chapter_id TEXT    NOT NULL,
  played_at  INTEGER NOT NULL,
  source     TEXT    NOT NULL DEFAULT 'user'
);

-- ① 按章节 / 按书聚合（收听统计）
CREATE INDEX IF NOT EXISTS idx_audiobook_plays_chapter_time ON audiobook_plays(chapter_id, played_at);
CREATE INDEX IF NOT EXISTS idx_audiobook_plays_book_time ON audiobook_plays(book_id, played_at);
-- ② 保留策略删最旧
CREATE INDEX IF NOT EXISTS idx_audiobook_plays_time ON audiobook_plays(played_at);
