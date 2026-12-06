-- v4.128.0：本地有声书库（本地文件夹导入 + LibriVox 目录增强；archive.org 音频不可达时只存 url 降级）
--
-- 设计纪律（与 video / music / gallery 同族，docs/16 口径）：
--   · 元数据进 brickdeck.db（与业务库同库，随备份走）；
--   · 本地音频字节落 %LOCALAPPDATA%\com.brickdeck.app\audiobook\<book_id>\<n>.<ext>，DB 只存相对文件名；
--   · 删除 = 软删行 + 删文件（与 video 同口径）。
--   · LibriVox 远程书：只存 url 与元数据，不抓取、不破解、不绕过任何限制。
--     archive.org 在本机被封，在线音频不可达 —— 界面按网络可达性优雅降级，
--     不可达时只显示 url、不强行播放（绝不编造"已下载"）。
--   · 章节续播位置 position_ms 进库（与 video 同口径：听了一半是有声书资产，
--     清浏览器数据不该丢）。

CREATE TABLE IF NOT EXISTS audiobooks (
  id           TEXT PRIMARY KEY,
  title        TEXT NOT NULL,
  author       TEXT,
  source       TEXT NOT NULL DEFAULT 'local',   -- 'local' | 'librivox'
  url          TEXT,                             -- 远程书（librivox）的目录/封面页地址
  cover_url    TEXT,
  description  TEXT,
  language     TEXT,
  librivox_id  TEXT,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  deleted_at   INTEGER
);

CREATE INDEX IF NOT EXISTS idx_audiobooks_deleted ON audiobooks(deleted_at);

CREATE TABLE IF NOT EXISTS audiobook_chapters (
  id           TEXT PRIMARY KEY,
  book_id      TEXT NOT NULL REFERENCES audiobooks(id),
  title        TEXT NOT NULL,
  index_no     INTEGER NOT NULL,                  -- 章节顺序（自然排序后的 0-based）
  local_path   TEXT,                             -- 本地文件相对文件名（source='local'）；远程为 NULL
  url          TEXT,                             -- 远程章节直链（source='librivox'）；本地为 NULL
  position_ms  INTEGER NOT NULL DEFAULT 0,        -- 续播位置（毫秒）
  duration_ms  INTEGER,                           -- 总时长（毫秒）。NULL = 还没播过（显示"未知时长"）
  mime         TEXT NOT NULL DEFAULT 'audio/mpeg',
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  deleted_at   INTEGER
);

CREATE INDEX IF NOT EXISTS idx_ab_chapters_book ON audiobook_chapters(book_id, deleted_at);
