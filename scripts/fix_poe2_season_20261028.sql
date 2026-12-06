-- ============================================================================
-- 档 B 时效复核修复：poe2 联赛绑定模板 expires_at 对齐官方联赛结束日
-- 日期：2026-10-28
-- 复核结论：poe2 当前联赛 Forbidden Rites（禁祀）0.5.5e，2026-09-04 起，
--   至 1.0 全量发布 2026-12-11 结束（seasonpulse / poe2path / gamerstogether / docs/17 多源印证；
--   sovisgames 的 2026-11-09 为孤证且与官方 Dec 11 矛盾，舍去）。
-- 动作：仅更新 poe2_s_challenges 的 expires_at + applicable_version（不改用户手工内容）。
-- 幂等：同值重复执行结果一致。
-- ============================================================================

UPDATE task_templates
SET expires_at = strftime('%s','2026-12-11') * 1000,
    applicable_version = 'Forbidden Rites 禁祀联赛（GGG，0.5.5e，2026-09-04 起，至 1.0 全量 2026-12-11）',
    updated_at = strftime('%s','now') * 1000
WHERE task_code = 'poe2_s_challenges'
  AND game_id = 5;
