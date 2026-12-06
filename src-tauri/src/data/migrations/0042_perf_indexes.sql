-- ★ v4.73.4 流畅度优化：补齐热点查询缺的索引。
--
-- 设计依据（每条都对应一个实测热路径，不是"有总比没有好"）：
--
-- ① player_observations(game_id, item_code, created_at DESC)
--    check_outlier（次数型任务对话框里**每输完一个数字 blur 一次**就会调）的过滤是
--    `WHERE game_id=? AND item_code=? AND NOT EXISTS(SELECT 1 FROM outliers ...)`，
--    旧的唯一相关索引是 (template_id, item_code, observed_at)，按 game_id 过滤用不上
--    → 每次 blur 都做全表/大范围扫。新索引让"输数字"的实时偏离校验从扫表变点查。
--    同时 created_at DESC 顺序与 LIMIT 200 的排序一致，免额外排序。
--
-- ② outliers(observation_id, status)
--    check_outlier 的 NOT EXISTS 子查询按 (observation_id, status) 反查"这条观测是否已被驳回"，
--    旧索引是 (status, created_at) —— status 选择性低（rejected 极少），且 observation_id 没进索引
--    → 子查询扫 status 桶。新索引让反查直接命中单条。
--
-- ③ user_calibrations(template_id, item_code, scope, scope_ref)
--    resolve_all_rewards 解析每个产出项时，逐条调 lookup_calibration（character→account→global 三级），
--    每条都是 `WHERE template_id=? AND item_code=? AND scope=? AND scope_ref=?`。
--    一键打卡 1060 格 ≈ 成千上万次这种点查，旧表无专用索引 → 走全表。
--    新索引让"解析填入值"这一步从全表扫描变成点查。
--
-- ④ task_completions(account_id, completed_at)
--    earnings_summary 在时间区间上过滤 `completed_at>=? AND < ?`，并常叠加 `account_id=?`；
--    account_day_lines（打卡后重算日收益、按账号+本地日期取产出）也按 account_id 取。
--    旧索引只有 completed_at 单列与 (template_id, account_id, cycle_key)，按 account_id 收窄时
--    用不上 → 新索引覆盖"按账号收窄 + 时间区间"的复合过滤。
--
-- ⚠️ 全部 IF NOT EXISTS：幂等，重跑安全；纯读路径加速，不改任何写入语义。

CREATE INDEX IF NOT EXISTS idx_obs_game_item_created
  ON player_observations(game_id, item_code, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_outlier_obs
  ON outliers(observation_id, status);

CREATE INDEX IF NOT EXISTS idx_user_calib
  ON user_calibrations(template_id, item_code, scope, scope_ref);

CREATE INDEX IF NOT EXISTS idx_completions_acct_time
  ON task_completions(account_id, completed_at);
