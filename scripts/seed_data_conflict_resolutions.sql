-- M-A0 核对结论（2026-09-30 用户逐条确认后落库）
--
-- ★ 背景：知识库 05 调研发现两处「库内值 vs 外部公开值」相差约 4 倍的量级差异。
--   规划 A0 的依赖明确写着「**用户本人确认**（只有他知道自己的实测口径）」，
--   且纪律要求「发现差异时的正确做法是**提问**，不是改值」。
--   用户已逐条确认 → 结论均为 **keep（保留自己的实测值）**，外部值仅作对照。
--
-- ★ 为什么是 keep 而不是 adopt：
--   1. dnf_life_pilgrimage：库内 40~50 万是用户 2026-04 **实测**满疲劳收益；
--      外部 180~210 万跨了版本（4 月 vs 9 月），也可能是单房间 vs 满疲劳的口径差。
--      「实测」优先于「外部转述」——外部数据只作对照，不覆盖。
--   2. zsx_huoyue：库内 6 万是**周·2000 活跃度**口径，外部 1.5 万是
--      **每角色·每日 600 活跃度**口径 —— 两者根本不是一个计量单位，
--      不是"谁对谁错"，是"口径不同"。因此保留用户值并**在 note 里写明口径**。
--
-- ⚠️ 幂等：用 WHERE NOT EXISTS 按 conflict_id 判重。
--   界面 `resolve_data_conflict` 是 upsert（ON CONFLICT DO UPDATE），
--   所以即使这里先落了行，用户之后在界面改决策仍然能覆盖，不会被种子锁死。

INSERT INTO data_conflict_resolutions
  (conflict_id, resolution, chosen_min, chosen_max, note, decided_at)
SELECT 'dnf_life_pilgrimage','keep',400000,500000,
 '2026-09-30 用户确认：保留自己的实测值 40~50 万金币（2026-04 满疲劳实测）。外部 180~210 万（2026-09 攻略站）仅作对照——差异可能来自版本更替或单房间/满疲劳口径不同，不以外部值覆盖实测值。',
 strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM data_conflict_resolutions WHERE conflict_id='dnf_life_pilgrimage');

INSERT INTO data_conflict_resolutions
  (conflict_id, resolution, chosen_min, chosen_max, note, decided_at)
SELECT 'zsx_huoyue','keep',60000,60000,
 '2026-09-30 用户确认：保留 6 万银两。注意口径——本值是「每周 2000 活跃度」；外部攻略的 1.5 万是「每角色·每日 600 活跃度」，两者计量单位不同，不构成冲突，不改为外部值。',
 strftime('%s','now')*1000
WHERE NOT EXISTS (SELECT 1 FROM data_conflict_resolutions WHERE conflict_id='zsx_huoyue');
