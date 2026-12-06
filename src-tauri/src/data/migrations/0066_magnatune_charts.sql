-- ★ v4.143.0：Magnatune 可播榜快照（keyless / CC BY-NC-SA 1.0 / 有真实音频直链）
--   🔴 只建表，零 INSERT / 零 UPDATE / 零 DELETE。遵守 v4.140.0 铁律：
--      迁移阶段绝不往 seed 的门控表灌业务数据。榜单数据一律由用户打开榜单时
--      在 IPC 层拉取后写入，全新库跑完迁移链后此表必须仍为空。
--   授权：https://magnatune.com/info/api 「Magnatune's whole catalog is open:
--   use it in your app, site, player or AI agent」「Free, no key needed,
--   120 requests a minute」；免费音频为 CC BY-NC-SA 1.0（非商用 + 署名 + 相同方式共享），
--   整曲每 30 秒叠一段 Magnatune 口播水印。条目一律显示 credit 与官方专辑页。
CREATE TABLE IF NOT EXISTS magnatune_snapshots (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_at     INTEGER NOT NULL,
    list_code    TEXT    NOT NULL,
    rank         INTEGER NOT NULL,
    track_key    TEXT    NOT NULL,
    title        TEXT    NOT NULL,
    artist       TEXT    NOT NULL DEFAULT '',
    album        TEXT    NOT NULL DEFAULT '',
    genres       TEXT    NOT NULL DEFAULT '',
    audio_url    TEXT    NOT NULL,
    cover_url    TEXT    NOT NULL DEFAULT '',
    web_url      TEXT    NOT NULL DEFAULT '',
    credit       TEXT    NOT NULL DEFAULT '',
    duration_sec INTEGER,
    UNIQUE (batch_at, list_code, track_key)
);
CREATE INDEX IF NOT EXISTS idx_magnatune_lookup
    ON magnatune_snapshots (list_code, batch_at DESC, rank ASC);
