-- ★ v4.141.0（内容源与榜单扩展）：外部公开榜快照表
--
-- 用途：Apple Marketing Tools RSS v2 的**仅元数据**榜单（热门歌曲 / MV）落本地快照，
--       用「上一批 vs 当前批」的差分自算「新歌入榜」「飙升」，避免去抓各平台的
--       飙升榜 / 新歌榜（那些没有面向个人开发者的开放授权 API）。
--
-- 🔴 v4.140.0 铁律：迁移阶段只建表 / 改列，**绝不往 seed 的 is_empty 门控表灌业务数据**。
--    本文件零 INSERT、零 UPDATE，全新库跑完后此表必须仍为空（守卫会断言）。
--
-- 数据纪律：
--   - 只存名次、条目 id、标题、艺人、时间等**元数据**；不存音频、不存封面原图、
--     不存 artworkUrl100 以外的图片内容（封面仅运行时透传 URL 给 <img>）。
--   - Apple RSS 的 feed 带 copyright 声明，属 accommodation 类无 SLA 服务；
--     本项目只做「本地个人展示 + 90 天滚动」，不做再分发、不做离线缓存对外提供。
--   - 每次成功拉取写**一个新批次**（同一 fetched_at），差分拿上一批比。
--     首次只有一批 → 新歌 / 飙升如实为空，不拿两份相同数据造出差分为 0 的假榜。
--   - 90 天以前的批次由 ensure_fresh 清理，不让表无限长。

CREATE TABLE IF NOT EXISTS chart_snapshots (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  source      TEXT    NOT NULL,              -- 'apple_rss'
  storefront  TEXT    NOT NULL,              -- 'cn' / 'us'
  kind        TEXT    NOT NULL,              -- 'songs' / 'music-videos'
  fetched_at  INTEGER NOT NULL,              -- epoch ms，同一批次共用
  rank        INTEGER NOT NULL,              -- 榜上名次，从 1 开始
  entry_id    TEXT    NOT NULL,              -- Apple 的条目 id
  title       TEXT    NOT NULL,
  artist      TEXT    NOT NULL DEFAULT '',
  detail_url  TEXT    NOT NULL DEFAULT '',
  image_url   TEXT    NOT NULL DEFAULT '',
  release_date TEXT   NOT NULL DEFAULT ''
);

-- 按「源 + 区 + 类型 + 批次」取最新一批 / 上一批，差分必走这个索引。
CREATE INDEX IF NOT EXISTS idx_chart_snapshots_batch
  ON chart_snapshots(source, storefront, kind, fetched_at);

-- 同一批次内按 entry_id 查上一批是否存在。
CREATE INDEX IF NOT EXISTS idx_chart_snapshots_entry
  ON chart_snapshots(source, storefront, kind, entry_id, fetched_at);
