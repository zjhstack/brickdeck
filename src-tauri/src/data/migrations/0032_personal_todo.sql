-- ★ v4.33.0 M-E4 · 个人待办（personal_todo）
--
-- 为什么要单独建一张表，而不是塞进 task_templates / schedule 那套排班引擎：
--   现有排班引擎管的是「**游戏里的日常/周常/周期任务**」——那些任务的节奏由游戏官方
--   周期重置规则决定（每周几刷、冷却几小时），改不了、也不该改。
--   而「**人自己的待办**」是另一件事：今天要交电费、副号换绑、账号到期续费、
--   把某个角色的装备卖掉、下周要请的假。它们没有游戏周期、不随版本重置、
--   也不该出现在「今日该打哪些本」的清单里。
--   两者互补，不合并（合并只会让排班引擎里混进一堆没有 game_id 的孤儿行）。
--
-- ★ 字段设计的取舍：
--   · game_id 可空：待办可以完全跟游戏无关（生活类）。不强制关联，
--     否则用户每记一条都要先想"这是哪款游戏的"，记都记不住 —— 那就不叫待办了。
--   · due_date 存 'YYYY-MM-DD' 定长字符串而不是时间戳：
--     待办的截止是「一整天」，不是某一刻。存时间戳会逼出"几点几分到期"的假精度，
--     还会因为时区/夏令时多出一堆 explain 都说不清的差异。
--     排序用字符串字典序即可（YYYY-MM-DD 的字典序 == 时间序），不需要转换。
--   · priority 用 TEXT 枚举而不是数字：界面上要显示中文标签（高/中/低），
--     存 1/2/3 就得在前端再写一张映射表，两边改一处忘一处就是界面在说谎。
--   · status 只用 open / done 两态，**不做** archived：
--     待办是有限的短清单（不是日志），已完成的一定会清掉；
--     现在多加一个状态只会让"哪些该显示"的判断变复杂。
--
-- ★ 不做的事（别顺手加）：
--   · 不自动带入游戏任务：那属于排班引擎的职责，混进来两条清单会互相污染。
--   · 不写 default 优先级/状态：写死 default 会让"没填的"和"填了默认值的"无法区分。
--   · 不给 done_at 以外的时间戳字段：待办不需要审计轨迹。

CREATE TABLE IF NOT EXISTS personal_todo (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  title      TEXT    NOT NULL,
  note       TEXT,
  game_id    INTEGER,
  due_date   TEXT,
  priority   TEXT    NOT NULL DEFAULT 'normal',
  status     TEXT    NOT NULL DEFAULT 'open',
  created_at INTEGER NOT NULL,
  done_at    INTEGER
);

-- 列表页按 status + due_date 过滤，是最常用的查询路径。
CREATE INDEX IF NOT EXISTS idx_personal_todo_list ON personal_todo(status, due_date, id);

-- ★ status / priority 的可取值在**应用层**（core/todo.rs）校验，
--   这里故意不加 CHECK：本项目吃过"CHECK 与代码枚举漂移"的亏，
--   迁移是不可改的历史，改不动；校验统一放代码里，一处生效。
