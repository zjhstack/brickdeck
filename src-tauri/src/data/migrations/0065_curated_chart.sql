-- ★ v4.142.0：带出处的人工精选清单（抖音歌曲榜 / 古风歌曲榜）
--
-- 为什么需要：抖音开放平台音乐榜 `data.external.billboard_music` 权限
--   2024-11-05 起停发、11-29 起回收已开通权限；国内其它平台也没有面向个人
--   开发者的开放授权 API。古风/抖音榜要「有内容」只有一条合法路径：
--   **用户自己导入人工摘录的清单，且每条必须带出处 + 摘录日期**。
--   本表只存这些清单，绝不预置任何编造条目（全新库跑完必须是 0 行）。
--
-- 🔴 v4.140.0 铁律：迁移阶段只建表 / 改列，**绝不往 seed 的 is_empty 门控表
--    灌业务数据**。本文件零 INSERT、零 UPDATE，守卫会断言全新库仍为空。
--
-- 数据纪律：
--   - chart_code 白名单只有 'douyin' / 'guofeng'（CHECK 约束 + Rust 侧双重校验）。
--   - source_name / source_url / captured_at 三条 NOT NULL：没出处的条目一律拒收。
--   - 只存**元数据**，不存音频、不存封面文件；条目在榜单里是 kind='meta'，
--     前端不显示播放 / 加入歌单按钮。
--   - 唯一索引按 (chart_code, title, artist, source_url) 去重，重复导入幂等。

CREATE TABLE IF NOT EXISTS curated_chart_entries (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  chart_code   TEXT    NOT NULL CHECK (chart_code IN ('douyin','guofeng')),
  title        TEXT    NOT NULL,
  artist       TEXT    NOT NULL DEFAULT '',
  source_name  TEXT    NOT NULL,              -- 出处名（如「抖音音乐榜 · 人工摘录」）
  source_url   TEXT    NOT NULL,              -- 出处链接，必须是公网 http(s)
  captured_at  TEXT    NOT NULL,              -- 摘录日期 YYYY-MM-DD
  note         TEXT    NOT NULL DEFAULT '',
  created_at   INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_curated_unique
  ON curated_chart_entries(chart_code, title, artist, source_url);

CREATE INDEX IF NOT EXISTS idx_curated_code
  ON curated_chart_entries(chart_code, created_at);
