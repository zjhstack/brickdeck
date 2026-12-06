-- ★ 打卡栏位（任务模板）手动排序（sort_order）
--
-- 问题（用户原话：「可自定义排序：打卡栏位和各游戏分类都支持拖拽或上下移动来调整显示顺序」）：
--   打卡矩阵的列顺序此前**只有一套写死的口径** —— `core/checklist.rs` 里
--   `SELECT id, name ... ORDER BY id`，也就是"按入库先后"。
--   用户想把「周常副本」排到「日常养成」前面、或者把最常用的三列挪到最左边，
--   除了改代码没有第二条路。新版本 / 新赛季换了任务清单时尤其难受：
--   官方补了几条新任务，它们按 id 插在末尾，和原有任务的业务顺序毫无关系。
--
-- 方案：加一列 sort_order，顺序由用户在「任务模板」页拖拽 / 上移下移决定，落库持久化。
--   ★ 与 0041（角色排序）**同一套排序键**，改一处必须同步另一处：
--       ORDER BY CASE WHEN sort_order = 0 THEN 1 ELSE 0 END,   -- 0 = 还没排过 → 排最后
--                sort_order,
--                id                                             -- 同值兜底
--
-- ★ 为什么回填**从 1 开始**（与 0041 一致，但这里格外要紧）：
--   0 在排序键里是「没排过」的哨兵值。若重排时把第一条写成 0（即按下标 i 直接落库），
--   第一条会当场被判成"没排过"从而**排到整列最后** —— 用户拖完一看顺序是乱的，
--   且不报错。所以 `reorder_templates` 一律写 `i + 1`。
--
-- ★ 为什么回填口径取 `id`（而不是按名称 / 按周期分组）：
--   打卡矩阵当前就是 `ORDER BY id`，按 id 回填可以做到**升级后列顺序零变化** ——
--   用户打开软件看到的还是原来那一排，不会莫名其妙地重排一遍。
--   （0041 选了 `is_main DESC, name`，因为那里两处口径本来就不一致，必须选一个；
--     本处两处口径中的主口径就是 id，直接沿用即可。）
--   ★ 由此带来的一个副作用要明说：任务模板管理页原来是「按周期分组、组内按名称」，
--     以后组内按 id；那页本来就要支持拖拽排序，顺序由用户说了算，不算回归。
--
-- ★ 新模板（含以后 seed 新入库的）不需要任何 INSERT 改动就天然排在末尾：
--   它们不写 sort_order → DEFAULT 0 → 命中哨兵分支 → 排最后、内部按 id。
--   于是"新增栏位排末尾"这条不需要触发器，也不可能被哪条插入路径漏掉。
--   （0041 的注释里记过：触发器体会踩中 migrate.rs 的分号守卫，别再试。）

ALTER TABLE task_templates ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;

-- 回填：按「同一游戏内 → id 先后」算 1..N 的名次。
-- 用相关子查询而不是 `WITH ranked AS (...) UPDATE ...`：
--   后者会让 UPDATE 与 WITH 分成两行开头，踩中 migrate.rs 的分号守卫
--   （守卫是行级状态机，认 INSERT/UPDATE/DELETE/CREATE/DROP/ALTER/WITH/REPLACE 八个开头）。
-- 行内没有任何一行以这 8 个关键字起始，故守卫零误报。
UPDATE task_templates
   SET sort_order = (
         SELECT COUNT(*) + 1
           FROM task_templates t2
          WHERE t2.game_id = task_templates.game_id
            AND t2.id < task_templates.id
       )
 WHERE sort_order = 0;
