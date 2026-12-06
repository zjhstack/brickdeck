-- ★ v4.95.0（B4 电台扩源）：music_tracks 加 live 列 —— 直播流不能当点播渲染
--
-- 背景（docs/24 · B4）：
--   Radio Browser 接入后，曲目里混进两类东西：
--     ① 直播流（Radio Browser 电台 / 内置 SomaFM 系）—— 无时长、无进度条、seek 无意义；
--     ② 点播直链（用户自己贴的 .mp3）—— 有时长、有进度条、可续播。
--   把直播当点播渲染 = 画一条假的进度条 = 界面在说谎（本项目一级缺陷族）。
--   所以需要一根**布尔**把两者分开，而不是靠 kind 猜（用户贴的直链也可能是直播）。
--
-- 取值口径：
--   live=1 → 直播流（SomaFM 系 / Radio Browser 电台）
--   live=0 → 点播（本地文件 / 用户直链），默认值，老库零变化
--
-- 数据迁移（为什么必须跑这条 UPDATE）：
--   内置源库 51 条（SomaFM 43 + RP 5 + KEXP + Jazz Radio + Vintage Radio）**全是** 24/7
--   互联网直播流。加列时 DEFAULT 0 会把它们全标成点播 → 一播放就出现假进度条。
--   按 kind='soma' 精确置 1（这一档就是"源库电台"的意思，与 live 同义）。
--
-- ⚠️ 幂等：ALTER TABLE ADD COLUMN 在 SQLite 里重复执行会报错，但本文件只跑一次
--   （schema_migrations 记账，见 migrate.rs 规则 2）；回滚测试里整库重建，不受影响。

ALTER TABLE music_tracks ADD COLUMN live INTEGER NOT NULL DEFAULT 0;

UPDATE music_tracks SET live = 1 WHERE kind = 'soma';
