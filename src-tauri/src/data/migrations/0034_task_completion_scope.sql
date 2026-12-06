-- v4.49.3 —— 任务「完成粒度」（completion_scope）
--
-- ══ 为什么需要这一列 ══
-- 打卡页一直有一个区块叫「账号级日常（不绑角色）」，而它在真实数据上**永远是空的**。
-- 原因不是少写了一个渲染分支，是"哪些模板属于账号级"这件事**从来没有被声明过**：
-- 代码只能靠"这条模板有没有一条 character_id IS NULL 的完成记录"去反推。
-- 那是循环定义 ——
--   没打过卡 → 区块里看不到它 → 打不了卡 → 永远没打过卡 → 区块永远空。
--
-- 现在把"完成粒度"变成模板自己的一个字段：
--   character = 每个角色各完成一次（默认）
--   account   = 每个账号完成一次
-- 于是打卡页不再需要"猜"：读声明即可。
--
-- ══ 为什么默认 'character' 不是权宜之计 ══
-- 此前的存量模板**全部**是按角色维度参与打卡矩阵的（矩阵的行就是角色）。
-- 把它们默认成 account 等于篡改历史含义；默认 character 才是对存量数据唯一正确的读法。
--
-- ══ 为什么列名不叫 scope ══
-- 本表的 limits_json 里已经有一个 `"scope":"character"` —— 那是**限额的作用域**
-- （这个上限是算在角色头上还是账号头上），与"完成粒度"是两件不同的事。
-- 沿用同名会让下一个读代码的人以为两者是一回事，于是把它们当成一个东西去改。
--
-- ══ 与打卡矩阵的关系 ══
-- completion_scope='account' 的模板**不进打卡矩阵的列头**（矩阵的行是角色，
-- 账号级任务挂在角色行上会变成一行 39 个格子的幽灵任务）。
-- 它们只出现在「账号级日常」区块里，一行一个账号。

ALTER TABLE task_templates ADD COLUMN completion_scope TEXT NOT NULL DEFAULT 'character'
  CHECK (completion_scope IN ('character', 'account'));

-- 打卡页按 (game_id, cycle, archived_at, completion_scope) 取列头与账号级清单，
-- 已有 idx_tpl_game_cycle(game_id, cycle) 覆盖前缀，这里不再另建索引
-- —— 模板表的量级是百级（当前 4.49.2 真实库 99 条），加索引只有维护成本。
