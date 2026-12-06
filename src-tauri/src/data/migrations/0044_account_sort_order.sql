-- ★ 账号（分组）手动排序（sort_order）
--
-- 问题（DEVLOG 遗留项，用户原话「账号分组之间的先后改不了」）：
--   打卡矩阵 / 角色名录的账号分组顺序写死在 `ORDER BY a.label`（SQLite
--   BINARY 排序，对中文就是 UTF-8 码点序），顶部账号切换器是 `game_id, id`。
--   同一个游戏下三处口径、用户一处都改不了。
--
-- 方案：与 0041（角色）/ 0043（模板）**同一套排序键**，改一处必须同步另一处：
--     ORDER BY CASE WHEN a.sort_order = 0 THEN 1 ELSE 0 END,   -- 0 = 没排过 → 排最后
--              a.sort_order,
--              id                                              -- 同值兜底
--   · 已排过的行（>0）保持用户给的相对顺序；
--   · 从没排过的行（=0）整体排在最后，内部按 id = 插入先后；
--   · 新账号天然落末尾，不需要动任何 INSERT INTO accounts，也不需要触发器。
--
-- ★ 为什么不用触发器（与 0041 同一条理由）：
--   仓库的 SQL 分号守卫是行级状态机，触发器 `BEGIN ... UPDATE ... END` 体里
--   另起一行的 UPDATE 必被判成「上一条语句没收尾」。为自己的 SQL 过检去改
--   守卫 = 削低验收标准，明令禁止。
--
-- ★ 回填口径 = 每个游戏内按「label → id」的 1..N：
--   与改动前的显示顺序完全一致（label 字典序），老用户零感知。

ALTER TABLE accounts ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;

-- 回填：按「同游戏内 label 字典序 → id」算 1..N 名次。
-- 相关子查询的 SELECT 独立成行不踩分号守卫（SELECT 不在 8 个语句开头关键字里）。
UPDATE accounts
   SET sort_order = (
         SELECT COUNT(*) + 1
           FROM accounts a2
          WHERE a2.game_id = accounts.game_id
            AND (a2.label < accounts.label
                 OR (a2.label = accounts.label AND a2.id <= accounts.id))
       )
 WHERE sort_order = 0;
