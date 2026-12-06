-- ★ v4.97.0（B3 本地 MV）：videos 本地视频表
--
-- 背景（docs/24 · B3 第一切）：
--   MV 能力的第一个数据源是**本地视频文件**（零网络依赖、零合规风险）。
--   与 gallery_images / music_tracks 同一套存储纪律：
--     · 元数据进 brickdeck.db（与业务库同库，随备份走）；
--     · 字节落 %LOCALAPPDATA%\com.brickdeck.app\video\<id>.<ext>，
--       DB 只存相对文件名（storage_path）；
--     · 播放走 Tauri asset 协议（convertFileSrc），**不经 base64**——
--       视频动辄几十上百 MB，data URL 会让内存膨胀 33% 且失去 range seek
--       （进度条拖不动）。这是与音乐（本地音频走 data URL）的关键区别。
--
-- 进度字段为什么进库而不进 localStorage：
--   续播位置是「看了一半的电影」，属于用户资产；清一次浏览器数据不该丢。
--   position_secs 由前端在 pause/unload/定时回写（节流），duration_secs
--   首次播放拿到元数据后回写一次（NULL = 还没播过，界面显示"未知时长"，
--   绝不显示 0 秒冒充已知）。
--
-- ⚠️ 备份口径（与画廊/音乐同一族，UI 必须写明）：
--   备份复制的是 brickdeck.db 这一个文件，**视频字节不在 .db 备份里**，
--   换机/重装要带走视频请直接复制 video/ 目录。

CREATE TABLE IF NOT EXISTS videos (
  id            TEXT    PRIMARY KEY,
  title         TEXT    NOT NULL,
  storage_path  TEXT    NOT NULL,                 -- 相对 video/ 的文件名
  mime          TEXT    NOT NULL DEFAULT 'video/mp4',
  size_bytes    INTEGER NOT NULL DEFAULT 0,
  duration_secs REAL,                             -- 总时长（秒）；NULL=还没拿到元数据
  position_secs REAL    NOT NULL DEFAULT 0,       -- 续播位置（秒）
  favorite      INTEGER NOT NULL DEFAULT 0,
  source        TEXT    NOT NULL DEFAULT 'local', -- 'local'（本方案只做本地源）
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL,
  deleted_at    INTEGER
);

CREATE INDEX IF NOT EXISTS idx_videos_created ON videos(created_at);
CREATE INDEX IF NOT EXISTS idx_videos_deleted ON videos(deleted_at);
