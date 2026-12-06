-- ★ #56 B1：单角色完成率数据源（加表方案 · 共享清单假设）
--
-- 背景：产品的「打卡完成率」(tasks_done/tasks_total) 只存在于 account_health_daily
-- 的 **账号×日期** 粒度，**没有角色维度**（DEVLOG 9867：「别凭空造」）。要严格给出
-- 「单角色完成率」，必须有一个 per-character 的分母。B1 的取舍是**共享清单假设**：
--   分母 = 当天账号级任务清单数（account_health_daily.tasks_total），
--   即假定账号清单对所有角色共享、每个角色当天都被期待完成同样的清单。
--   分子 = 该角色当天在 task_completions 里完成的【不同任务模板】数。
--
-- ★ 绝不编造 per-character 分母：分母直接借账号级 tasks_total，口径对得齐、可解释。
--   本表只是把「账号清单假设」下摊到角色级的每日快照落库，便于周报按角色聚合。
--
-- 写入点：health::reconcile_character_health（在 upsert_health 保存账号行后并行写，
-- 并在打卡增删命令后重算）。删除角色时级联清掉其行（ON DELETE CASCADE）。
CREATE TABLE IF NOT EXISTS character_health_daily (
  character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
  date         TEXT NOT NULL,
  tasks_done   INTEGER NOT NULL DEFAULT 0,
  tasks_total  INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (character_id, date)
);
