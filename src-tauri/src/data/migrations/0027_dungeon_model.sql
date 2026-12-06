-- 0027 副本建模：把「副本 × 难度」变成一条可独立勾选的动作，并把「跨副本共享的周限配额」独立出来
--
-- ★ 问题（用户 2026-09-23 截图 + 文字反馈，与 0025/0026 同族，但这次错在**副本维度**）：
--   现有 weekly 里有一条「每周五人困难本」——**一列里塞了 5 个副本**。
--   这 5 个副本不可能一次做完，也不可能一起不做：
--     幻月归心劫 / 斩恨踏蜚境 / 护塔破冥幻 / 雪岭斩三执 / 梵境西游录
--   用户在矩阵里只有一格可点，于是要么"打了一个就整列打勾"（假完成），
--   要么"没打完就永远没法打勾"（虚欠）。两种都不是他要的。
--   同一族还有：「动态困难副本」「10/20人团队副本」「5人噩梦副本」——**名字是类别，不是动作**。
--
-- ★ 判据（沿用 0025/0026，本轮补第三个维度）：
--     一条模板 == 一个「可以独立完成、也可以独立不做」的动作
--     ≡ 副本 × 难度
--   同一个副本的【普通】和【困难】是两个动作：
--     官方（7/8 更新公告 aid=26320753）：「【普通】难度……奖励**无获取次数限制**；
--                                        【困难】难度……奖励为**周获取限次**」
--     ——次数限制都不一样，显然不可能是同一个动作。
--
-- ★ 第二个错：**银两袋上限被写成了「每个副本各自的 10 次」**。
--   官方微博（7/8，幻月归心劫掉落）原文：
--     「大型银两袋（开启后获取 10000 银两，**每周可获取 10 次**）」
--   这个"每周 10 次"是**所有产出 1 万银两袋的副本合计**的上限，不是单副本上限。
--   用户原话：「每周上限 10 个，打满后其余副本不再产出」——就是这个意思。
--   所以必须有一个**跨副本共享**的配额实体，否则软件无法表达"打满后不再产出"。
--
-- ★ 第三个错：「5 人噩梦副本」在 S4 已经**不存在**了。
--   官方 S4 公告（7/8）原文：「副本难度体系同步精简，**不再开放噩梦难度，仅设普通与困难两档**，
--   并新增**荣耀**难度独立页签，不投放数值奖励，仅提供荣誉性与外观性挑战。
--   往季副本保留于**溯影**页签。」
--   ——它不该继续出现在"本周要做的事"里，但也不该删（用户可能有往季记录要留痕），
--   所以**归档**：不再出现在打卡矩阵与本周计划里，历史记录仍在库里。
--
-- ★ 为什么必须用迁移，而不是只改 data/tasks/zsx.json：
--   seed 是 INSERT OR IGNORE + uuid 唯一（uuid = 'tt-' + game_code + '-' + task_id）。
--   改 JSON 只对**新库**生效；老库里旧行还在，会出现
--     「每周五人困难本」旧行 archived_at IS NULL（还显示）
--     ＋ 5 条新行（也显示）→ 界面变成 1 + 5 = 6 列，用户会更懵。
--   所以旧行归位是**必需步骤**，不是可选的清理。
--
-- ★ 本文件只管 **schema**（加列 + 建表）；旧行归位（归档 / 改名）在 0028_dungeon_remap.sql。
--   为什么拆开：ALTER TABLE ADD COLUMN 重复执行会报 duplicate column name，
--   不拆就没法写"老库现场 → 跑迁移 → 断言结果"这条测试。schema 与 data 各自可独立验证。
--
-- ★ 迁移执行顺序：MIGRATIONS 全部跑完 → 才 seed。所以数据迁移只能归档**老库已有行**；
--   新库里这些行压根不存在，UPDATE 影响 0 行，无害。

-- ============ 1. task_templates 加三列 ============
-- category        ：分栏用（普通本 / 5人困难本 / 动态困难 / 团队本 / …），NULL = 未分类
-- quota_pool_code ：这条动作每次完成会消耗哪个周限配额池（NULL = 不消耗）
-- quota_units_per_run：每次完成消耗几个单位
--   ★ 为什么放在 task_templates 上而不是单独建关联表：
--     「副本 × 难度」本身已经是 task_templates 的一行（这就是本轮的核心结论），
--     再建一张表等于把同一件事拆到两处，两边都可能不同步。
ALTER TABLE task_templates ADD COLUMN category TEXT;
ALTER TABLE task_templates ADD COLUMN quota_pool_code TEXT;
ALTER TABLE task_templates ADD COLUMN quota_units_per_run INTEGER;

CREATE INDEX IF NOT EXISTS idx_tpl_category ON task_templates(game_id, category);

-- ============ 2. 周限配额池（跨副本共享）============
--   ★ 关键语义：weekly_cap 是**池**的上限，不是每条动作的上限。
--     SUM(该池下所有动作本周消耗) ≤ weekly_cap；打满后其余副本**不再产出**。
CREATE TABLE IF NOT EXISTS quota_pools (
  code          TEXT PRIMARY KEY,             -- 'zsx_silver_bag_1w'
  game_id       INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  name          TEXT NOT NULL,                -- '大型银两袋（1 万银两）'
  unit          TEXT NOT NULL,                -- '个'
  weekly_cap    INTEGER NOT NULL,             -- 10
  reset_weekday INTEGER,                      -- 1=周一；NULL = 官方未确认，禁止硬编码
  source_url    TEXT,
  source_type   TEXT,                         -- official_weibo | official_news | user_report | ...
  verified_at   TEXT,                         -- '2026-09'
  confidence    TEXT NOT NULL DEFAULT 'unconfirmed',
  note          TEXT
);
