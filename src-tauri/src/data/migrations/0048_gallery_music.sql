-- ★ v4.92.0 阶段 A（P0）：画廊 + 音乐存储迁移到 SQLite（与 brickdeck.db 同库）
--
-- 背景（docs/16 · 阶段 A · C1/G1/M1）：
--   画廊原存 localStorage（5MB 天花板，几张原图/AI 生图就写爆）；音乐歌单也存 localStorage，
--   清浏览器数据即丢。本迁移把这两个模块的**元数据**落到业务库，图片/音频字节落到
--   <LOCALAPPDATA>/com.brickdeck.app/gallery/ 与 music/ 目录（与 brickdeck.db 同一个数据根，
--   见 db.rs::resolve_db_path 的口径说明），DB 只存相对路径 + MIME + 标签等元数据。
--
--   ⚠️ 备份口径（别写错成"字节也一起备份了"）：现有 backup 只复制 brickdeck.db 这一个文件，
--      所以**元数据**随备份走，而磁盘上的图片/音频字节**不在 .db 备份里**。
--      整机迁移要靠这两模块自带的「导出」功能。
--
-- 边界（与 docs/16 一致）：
--   · 本地图：压缩后字节落 gallery/<id>.<ext>，DB 只存 storage_path；
--   · 网络图：只存 source_url（不抓像素），显示直接 <img src=url>；
--   · 本地音频：字节落 music/<id>.<ext>；远程/电台只存 url；
--   · 与 brickdeck.db 同库 → 统一备份链路，不再依赖 localStorage。
--   · deleted_at 软删除位预留（P1 G4 用），当前未启用，建表即带列避免后续 ALTER。

CREATE TABLE IF NOT EXISTS gallery_images (
  id           TEXT    PRIMARY KEY,
  name         TEXT    NOT NULL,
  kind         TEXT    NOT NULL DEFAULT 'local',   -- 'local' | 'remote'
  storage_path TEXT,                              -- 本地图：相对 gallery/ 的文件名；远程图 NULL
  source_url   TEXT,                              -- 远程图：原始 URL；本地图 NULL
  mime         TEXT    NOT NULL DEFAULT 'image/jpeg',
  tags         TEXT    NOT NULL DEFAULT '[]',      -- JSON 数组字符串
  favorite     INTEGER NOT NULL DEFAULT 0,
  width        INTEGER,
  height       INTEGER,
  size_bytes   INTEGER,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  deleted_at   INTEGER
);

CREATE INDEX IF NOT EXISTS idx_gallery_created ON gallery_images(created_at);
CREATE INDEX IF NOT EXISTS idx_gallery_deleted ON gallery_images(deleted_at);

CREATE TABLE IF NOT EXISTS music_tracks (
  id           TEXT    PRIMARY KEY,
  title        TEXT    NOT NULL,
  kind         TEXT    NOT NULL DEFAULT 'remote',  -- 'remote' | 'local' | 'soma'
  url          TEXT,                              -- 远程/电台直链
  storage_path TEXT,                              -- 本地文件：相对 music/ 的文件名
  mime         TEXT    NOT NULL DEFAULT 'audio/mpeg',
  source       TEXT    NOT NULL DEFAULT 'user',    -- 'soma' | 'user' | 'local'
  channel      TEXT,                              -- 电台频道 id（如 groovesalad）
  favorite     INTEGER NOT NULL DEFAULT 0,
  order_index  INTEGER NOT NULL DEFAULT 0,        -- 手动排序位（move 上移/下移持久化用）
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL,
  deleted_at   INTEGER
);

CREATE INDEX IF NOT EXISTS idx_music_created ON music_tracks(created_at);
CREATE INDEX IF NOT EXISTS idx_music_deleted ON music_tracks(deleted_at);
