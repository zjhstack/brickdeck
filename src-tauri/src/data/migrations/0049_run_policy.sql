-- 0049 副本运行策略：长期策略挂在模板上，本周手动覆盖单独落周期态表
--
-- ★ 为什么策略【不另建表】，而是给 task_templates 加列：
--   沿用 0027 已确立的判据 —— 「副本 × 难度」本身已经是 task_templates 的一行，
--   再建一张"副本策略表"等于把同一件事拆到两处，两边都可能不同步
--   （模板归档了、策略表还留着；或反过来）。策略就是这条副本自己的属性。
--   已有 category（0027 分栏）与 sort_order（0043 排序），本轮只补"做不做/为什么"。
--
-- ★ run_mode 三档（NULL = 未设置 = 老库零变化，按 always 处理）：
--   always        ：池满不满都做（但池满时它也不再产银两袋，界面如实说）
--   quota_driven  ：**只有池没满才做** —— 这才是"打满后其余副本不再产出"的机器表达
--   yieldless     ：已确认不再产出银两袋 → 默认不出现在搬砖清单，但保留手动入口
--
-- ★ 为什么 NULL 默认等价于 always（而不是报错或默认 yieldless）：
--   老库 800+ 条模板没有这一列。默认成 yieldless 会让用户的矩阵一夜之间少一大半列，
--   默认成 quota_driven 又会让没挂池的模板永远被判"池满"（池不存在 ≠ 池满）。
--   只有 always 是"行为与今天完全一致"的选择。
--
-- ★ 为什么【不用 archived_at】表达"默认不执行"：
--   归档的语义是"这个副本在当前赛季不存在了"（S4 噩梦难度就是这么处理的），
--   历史记录靠它保留。而"确认不产银两袋"是**收益判断** —— 副本可能还在、
--   用户还可能为了装备/成就去打。混用会让"归档"这个词失去意义，
--   也会让历史口径说不清（到底是不存在了还是只是不产钱？）。

ALTER TABLE task_templates ADD COLUMN run_mode TEXT;
ALTER TABLE task_templates ADD COLUMN run_priority INTEGER;
ALTER TABLE task_templates ADD COLUMN run_reason TEXT;

CREATE INDEX IF NOT EXISTS idx_tpl_run_mode ON task_templates(game_id, run_mode);

-- ============ 手动覆盖（本周我就是要打）============
--
-- ★ 只存【手动覆盖】，自动跳过不落库：
--   自动跳过是**派生状态**（池满 + quota_driven，或 yieldless），每次渲染现算 --
--   它天然随周重置失效、不需要清理任务、也不会因为"上周池满、这周池空"留下脏行。
--   真正需要持久化的只有用户的手动决定（"这个号本周照打"），所以表里只有 actor='manual'。
--
-- ★ 唯一索引与 task_completions 同口径（template_id, account_id, character_id, cycle_key）：
--   一个角色一个周期一条覆盖，重复点"本周仍要打"是幂等的，不会写两行。
--
-- 🔴 跳过态【绝不写进 task_completions】：
--   quota_status() 的已用量 = SUM(quota_units_per_run × runs) FROM task_completions。
--   若把"跳过"写成一条 runs 默认为 1 的完成记录，它会被当成**真打过一次**计入池消耗
--   → 池当场超额、"谁吃掉的"明细多出假行。这是本项目最忌的"声称完成其实没做"。
CREATE TABLE IF NOT EXISTS task_overrides (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid         TEXT UNIQUE NOT NULL,
  template_id  INTEGER NOT NULL REFERENCES task_templates(id) ON DELETE CASCADE,
  account_id   INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  character_id INTEGER NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
  cycle_key    TEXT NOT NULL,
  reason       TEXT NOT NULL,               -- manual_override：本周仍要打（取消自动跳过）
  note         TEXT,
  created_at   INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_override_unique
  ON task_overrides(template_id, account_id, character_id, cycle_key);
CREATE INDEX IF NOT EXISTS idx_override_cycle ON task_overrides(cycle_key);
