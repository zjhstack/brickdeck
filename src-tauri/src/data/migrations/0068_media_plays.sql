-- v4.150.0：统一播放流水（视频 / 直播 / 短视频 / MV / 音乐 / 有声书）
--
-- 为什么统一一张表：此前 music_plays / audiobook_plays 各一套，视频侧一条没有。
-- 「所有播放板块都要有列表式播放记录」要求同一套读模型；分表会让前端写六遍查询。
-- 本表只记「用户在本机点了播放」这一事实（谁、什么时候、哪条、看到哪），
-- 不复制封面字节、不存媒体内容。url 只作回放线索，可失效（失效后如实报错）。
--
-- 纪律：迁移只建表，零 INSERT（media_plays 不是 seed 门控表，但也别在这里灌数据）。
CREATE TABLE IF NOT EXISTS media_plays (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  kind          TEXT    NOT NULL,
  item_id       TEXT    NOT NULL DEFAULT '',
  title         TEXT    NOT NULL,
  subtitle      TEXT    NOT NULL DEFAULT '',
  source        TEXT    NOT NULL DEFAULT '',
  cover         TEXT    NOT NULL DEFAULT '',
  url           TEXT    NOT NULL DEFAULT '',
  position_secs INTEGER NOT NULL DEFAULT 0,
  duration_secs INTEGER NOT NULL DEFAULT 0,
  played_at     INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_media_plays_kind_time
  ON media_plays(kind, played_at DESC);

CREATE INDEX IF NOT EXISTS idx_media_plays_kind_item
  ON media_plays(kind, item_id);
