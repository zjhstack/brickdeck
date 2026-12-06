-- ★ v4.96.0（B1 榜单引擎）：music_plays 播放事实表
--
-- 背景（docs/24 · B1）：
--   榜单（热播 / 新入 / 飙升）要回答"这台机器上什么被放得最多、什么刚加入、
--   什么最近在涨"，靠的是**播放流水**，不是曲目表里的 updated_at（那是改动时间）。
--   没有这张表，"本机热播"只能靠 favorite 猜 —— 界面在说谎。
--
-- 口径：
--   played_at —— 播放发生时间（epoch 毫秒），由前端"真的开始播了"时记一笔；
--   source    —— 'user' 用户显式点播（默认）/ 'auto' 自动接歌（预留，便于以后
--                把自动接歌从榜单里剔出去，现在两种都记，前端只传 user）。
--
-- 为什么每播一笔就插一行（不做 music_tracks.play_count 计数器）：
--   计数器只能回答"总共多少次"，回答不了"近 7 日多少次" —— 而飙升榜的
--   定义就是近 7 日 − 前 7 日。时间序列一旦拍平成一个数就永久丢失，补不回来。
--
-- 保留策略（record_play 里执行，不在这条迁移里）：
--   表上限 5 万行，超出删最旧。本地个人曲库的量级远低于此，
--   90 天前的播放对"近 7 日/前 7 日"口径也没有贡献，删之不冤。

CREATE TABLE IF NOT EXISTS music_plays (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  track_id   TEXT    NOT NULL,
  played_at  INTEGER NOT NULL,
  source     TEXT    NOT NULL DEFAULT 'user'
);

-- 榜单两条读路径各一条索引：
--   ① 按曲目聚合（热播/飙升）：track_id + played_at
--   ② 保留策略删最旧：played_at
CREATE INDEX IF NOT EXISTS idx_music_plays_track_time ON music_plays(track_id, played_at);
CREATE INDEX IF NOT EXISTS idx_music_plays_time ON music_plays(played_at);
