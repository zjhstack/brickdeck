-- ★ 角色手动排序（sort_order）
--
-- 问题（用户原话：「名称排序混乱」）：
--   characters 的显示顺序在两处**各写一套**，而且都是按名称排：
--     · 打卡矩阵（core/checklist.rs）  ORDER BY a.label, ch.name
--     · 角色名录（ipc/character.rs）  ORDER BY a.label, ch.is_main DESC, ch.name
--   同一个角色在两个页面顺序不同；而 `ch.name` 走的是 SQLite 的 BINARY 排序
--   —— 对中文就是按 UTF-8 码点排，「云澈 / 凌澈 / 青澜」这种名字排出来的
--   顺序既不按拼音也不按任何业务含义，看起来就是乱的。
--
-- 方案：加一列 sort_order，顺序由用户拖拽/上移下移决定，落库持久化。
--   ① 不建唯一索引：同值时用 id 兜底，排序仍确定，不会"顺序随机跳"；
--   ② DEFAULT 0 且回填成 1..N（**从 1 开始，不产生 0**）：
--      0 在本设计里是「还没排过的哨兵值」，见下面的排序键说明；
--   ③ 新角色不需要任何 INSERT 改动就天然排在末尾 —— 靠排序键，不靠触发器。
--
-- ★ 为什么不用触发器给新角色赋「末尾序号」（第一版就是这么写的，已回退）：
--   仓库的 SQL 分号守卫（migrate.rs::每条SQL语句都必须以分号收尾）是行级状态机，
--   它认 INSERT/UPDATE/DELETE/CREATE/DROP/ALTER/WITH/REPLACE 这 8 个语句开头。
--   而触发器的 `BEGIN ... UPDATE ... END` 体里那条 UPDATE 会另起一行开头，
--   守卫必然判成「上一条语句没收尾」——为了让自己的 SQL 过检而去改守卫，
--   等于把验收标准削低来适配实现，这是本项目明令禁止的方向。
--
-- ★ 排序键（两处查询同一套，改一处必须同步另一处）：
--     ORDER BY a.label,
--              CASE WHEN ch.sort_order = 0 THEN 1 ELSE 0 END,   -- 0 = 没排过 → 排到最后
--              ch.sort_order,
--              ch.id                                            -- 同值兜底
--   · 已排过的行（>0）保持用户给的相对顺序；
--   · 从没排过的行（=0）整体排在最后，内部按 id = 插入先后；
--   · 于是「新增角色排末尾」不需要动 8 处 INSERT INTO characters，
--     也不需要触发器 —— 一个排序键就够，且新增插入路径不可能忘。
--
-- 为什么回填口径取 `is_main DESC, name`（而不是矩阵原来的 `name`）：
--   两处口径统一成一条，"主号在前"是有意的产品规则（主号是默认选中项、
--   成本分摊基准），矩阵沿用它对用户是改进而不是回退。

ALTER TABLE characters ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;

-- 回填：按「账号标签 → 主号在前 → 名称 → id」算 1..N 的名次。
-- 用相关子查询而不是 `WITH ranked AS (...) UPDATE ...`：
--   后者会让 UPDATE 与 WITH 分成两行开头，踩中同一条分号守卫。
-- 行内没有任何一行以 8 个语句开头关键字起始，故守卫零误报。
UPDATE characters
   SET sort_order = (
         SELECT COUNT(*) + 1
           FROM characters c2
           JOIN accounts a2 ON a2.id = c2.account_id
          WHERE a2.label < (SELECT a.label FROM accounts a WHERE a.id = characters.account_id)
             OR (a2.label = (SELECT a.label FROM accounts a WHERE a.id = characters.account_id)
                 AND (c2.is_main > characters.is_main
                      OR (c2.is_main = characters.is_main
                          AND (c2.name < characters.name
                               OR (c2.name = characters.name AND c2.id <= characters.id)))))
       )
 WHERE sort_order = 0;
