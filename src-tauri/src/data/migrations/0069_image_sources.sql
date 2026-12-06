-- v4.150.0：图片源配置（覆盖层，不播种）
--
-- 设计取舍：内置源（Met / Cleveland / NASA）的标签、许可、说明写在代码常量里，
-- 这张表只存**用户改过的部分**（启用与否、默认检索词、排序）。
-- 空表 = 全部用代码默认值 —— 所以迁移阶段零 INSERT，也不会出现
-- 「默认值写进库、以后改代码不生效」的双源漂移。
CREATE TABLE IF NOT EXISTS image_sources (
  key        TEXT PRIMARY KEY,
  enabled    INTEGER NOT NULL DEFAULT 1,
  query      TEXT NOT NULL DEFAULT '',
  sort_order INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL DEFAULT 0
);
