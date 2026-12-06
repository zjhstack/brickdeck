-- M-A0 数据冲突复核（下一步开发规划里程碑 A0）
--
-- ★ 用途：记录用户对「库内值 vs 外部参考值」的核对结论。
-- ★ 铁律：只记录决策，**绝不自动覆盖** task_templates 里的用户值
--   （与 staleness 同原则：扫描只做标记，不改你的数据）。
--   用户选「改为外部值」时，仅把决策与所选值记进本表；
--   真正的改值由用户据此重新生成种子（规划 deliverable ②），
--   避免「系统替用户改数」导致的不可溯源。
--
-- 冲突项来源：知识库 05_外部数据_通货行情.md 的调研结论
--   - dnf_life_pilgrimage：库内 40~50 万金币 vs 外部 180~210 万（约 4 倍）
--   - zsx_huoyue：库内 6 万银两（周·2000 活跃度）vs 外部 1.5 万（日·600 活跃度，口径不同）

CREATE TABLE IF NOT EXISTS data_conflict_resolutions (
  id            INTEGER PRIMARY KEY AUTOINCREMENT,
  conflict_id   TEXT NOT NULL UNIQUE,        -- 与 core/data_conflict.rs 的 SPECS.id 对应
  resolution    TEXT NOT NULL,               -- keep（保留实测值）| adopt（改为外部值）| pending（暂标待定）
  chosen_min    INTEGER,                      -- 用户最终选定值下限（keep=库内值；adopt=外部值或手填）
  chosen_max    INTEGER,                      -- 用户最终选定值上限
  note          TEXT,                         -- 核对依据的备注（必须写明依据）
  decided_at    INTEGER NOT NULL               -- 决策时间戳（毫秒）
);
