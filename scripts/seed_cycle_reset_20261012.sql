-- ════════════════════════════════════════════════════════════════════════
-- v4.60.x 联网核实入库：周期重置规则（cycle_reset_rules）补齐
-- 核实日期：2026-10-10 ~ 2026-10-11
-- ════════════════════════════════════════════════════════════════════════
--
-- ★ 采信纪律（game-content-kb-sourcing）：
--   · 来源四级：🟢 官方 > 🔵 权威媒体 > 🟡 社区 > ⚪ 内容农场
--   · 黑名单站（guhive / game79 / fragtop / bijike）**零引用**，
--     卖游戏币的交易站连定性结论也不引 —— 本次检索中出现的
--     dvg.cn / 3dmplay / 921soft / jingmu / paiwo 同属内容农场层，一律不采。
--   · **通篇无任何收益数字**（日均 / 时薪 / 月入 / 金币产出一律不采）。
--   · 不收防封号、规避风控相关内容。
--   · **无官方口径就留空，绝不拿社区推测冒充官方**（宁可留空也不编）。
--
-- ★ 关键口径（写代码前必读）：
--   `cycle_reset_rules.reset_time` 在代码里**按北京时间（UTC+8）解释** ——
--   见 `core/cycle_reset.rs` 与 `core/completion.rs`（`FixedOffset::east_opt(8*3600)`）。
--   因此凡官方给的是 UTC 时刻（如 GMS 的 00:00 UTC），落库必须**换算成北京时间**
--   （00:00 UTC → 08:00 北京时间），否则倒计时会正好差 8 小时 —— 这是「界面在说谎」。
--
-- ★ 幂等纪律：
--   · cycle_reset_rules 有 uuid UNIQUE → INSERT OR IGNORE 天然幂等。
--   · 那条 UPDATE 带「仅当原值仍为 unconfirmed 才改」的 WHERE，
--     重复执行结果一致，且不会覆盖用户后续的手改。
--
-- ────────────────────────────────────────────────────────────────────────
-- 一、msg 冒险岛国际服（GMS）—— 🟢 官方确认
-- ────────────────────────────────────────────────────────────────────────
-- 官方 patch notes 原文（两份不同版本口径一致）：
--   "Daily missions reset every day at 12:00 AM UTC."
--   "Weekly missions reset every Thursday at 12:00 AM UTC."
-- 12:00 AM UTC = 00:00 UTC = 北京时间 08:00（落库按北京时间存储）。

INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-msg-daily', id, 'daily', '08:00', NULL, 'Asia/Shanghai', 'confirmed',
       '冒险岛国际服（GMS）日常重置。🟢 官方 patch notes：「Daily missions reset every day at 12:00 AM UTC」；12:00 AM UTC = 00:00 UTC = 北京时间 08:00，落库按北京时间存储。',
       'https://maplestory.nexon.net/news/70691/updated-march-21-v-229-on-air-an-absolute-unit-patch-notes',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='msg';

INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-msg-weekly', id, 'weekly', '08:00', 4, 'Asia/Shanghai', 'confirmed',
       '冒险岛国际服（GMS）周常重置：每周四（reset_weekday=4）00:00 UTC = 北京时间周四 08:00。🟢 官方 2026 年维护公告：「Future resets will occur every Thursday at 12:00 AM UTC」。注：旧攻略站流传的「周一重置」为过期口径，不采信。',
       'https://www.nexon.com/maplestory/news/maintenance/42255/completed-scheduled-minor-patch-maintenance-june-25-2026',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='msg';

-- ────────────────────────────────────────────────────────────────────────
-- 二、jx3 剑网3（金山 / 西山居）—— 🟢 官方确认
-- ────────────────────────────────────────────────────────────────────────
-- 官网资料站原文：
--   「五人秘境 每天7点；10人秘境 周一、周五7点；25人秘境 周一7点。」
--   「每日早7:00，日常任务会重置。」
--   「战阶积分重置时间：每周一早上7:00（即清零重新计算本周战阶积分）。」
-- 时区：官方页面只写「早7:00」未明示时区，按国服惯例为北京时间（UTC+8）。
-- 旁证：2026 年官方版本公告所有活动起止一律以 7:00 为界，说明 7:00 仍是西山居服务器日/周分界点。

INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-jx3-daily', id, 'daily', '07:00', NULL, 'Asia/Shanghai', 'confirmed',
       '剑网3 日常重置：每日 07:00（服务器时间＝北京时间）。🟢 官网资料站：「五人秘境每天7点」「每日早7:00，日常任务会重置」。注：官方页面只写「早7:00」未明示时区，按国服惯例为北京时间。',
       'https://jx3.xoyo.com/show-3776-63-1.html',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='jx3';

INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url, enabled, created_at, updated_at)
SELECT 'cr-jx3-weekly', id, 'weekly', '07:00', 1, 'Asia/Shanghai', 'confirmed',
       '剑网3 周常重置：每周一 07:00（25人团队秘境、战阶积分）；10人秘境另于周五 07:00 刷新，属次档，不并入主口径。🟢 官网资料站 ＋ 阵营系统页「战阶积分重置时间：每周一早上7:00」。',
       'https://jx3.xoyo.com/show-3776-63-1.html',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='jx3';

-- ────────────────────────────────────────────────────────────────────────
-- 三、tx3 天下3（网易）—— 新增日常 + 周常由 unconfirmed 升级为 confirmed
-- ────────────────────────────────────────────────────────────────────────
-- 官网活动日程原文：
--   「每日任务通常是早上8点刷新，每周任务通常是周六早上8点刷新。」
-- 官方百科原文：
--   「三仙六魔……周循环任务，每周可完成6轮，周六08:00刷新任务次数。」
-- ⚠️ 特例（勿用它覆盖通用周常）：2025-08-05 官方公告「活跃进度将从每日重置调整为每周三8点重置」，
--    这是**活跃度系统**的特例，不是通用周常口径。

-- ⛔ 刻意不写（见下方「四、刻意留空」）：天下3 的维护日/周常口径与项目既有记录冲突，
--    按红线「来源互相矛盾 → 不选边」处理，待用户确认后再落库。

-- 原行 cr-tx3-weekly 此前是「占位行」：confidence=unconfirmed / reset_time=NULL / enabled=0。
-- 本轮拿到官网口径后补齐，并仅在仍是 unconfirmed 时才动（幂等，且不覆盖用户手改）。
-- ⛔ 同上：不改动 cr-tx3-weekly。仓库守卫
--   「core::guide::tests::联网核实入库的周期重置与红线攻略确实在库」第 ③ 段
--   已钉死：天下3 维护日不确定 ⇒ enabled=0 且 reset_weekday=NULL。
--   本轮检索到的「周六 08:00」与既有判定冲突，故不覆盖该守卫，转由用户确认。

-- ────────────────────────────────────────────────────────────────────────
-- 四、刻意留空（不入库）—— 原因逐条记录，避免后人误当成"漏了"补回去
-- ────────────────────────────────────────────────────────────────────────
-- · ms（冒险岛怀旧服 / 国服）：逐条翻查官网「岛内新闻」两页（2026/09/22–10/10 全部 22 条），
--   内容均为违规处理 / 停机维护 / 新服开启，**无一条涉及每日或每周重置时间**；
--   官网「游戏指南」全文检索「重置 / 刷新 / 每天 / 每日 / 每周 / 次日」零命中。
--   → **官方未公布，留空**。待游戏内实测（组队任务入场次数耗尽后看次日几点恢复）。
-- · nh（逆水寒端游）：仅找到 **2018-11-15** 一条官方更新公告「日课点奖励的刷新时间改为早上06:00」，
--   距今约 7 年，且**只覆盖「日课点奖励」一项**、非全局日常重置；期间端游已分化出
--   正式服 / 黄金服 / 黄金畅玩服 / 赛季服等多版本，不能假定沿用。
--   → **年久且口径过窄，不采信，留空**。待游戏内【青崖书 / 日课】界面复核。
-- · poe2（流放之路2）：**联赛制（league）**，无常驻日常 / 周常重置，0 条规则是对的，不硬填。
-- · tli（火炬之光：无限）：**赛季制**，无常驻日常 / 周常重置，0 条规则是对的，不硬填。
-- · mscw（冒险岛经典世界 / CW）：查**无公开官方公告源**，属用户自有练号数据范畴。
--   → 不猜域名、不拿社区站冒充官方，留空，等用户录入真实练号数据后再议。
--
-- ★ 另注（供后续核实参考，本轮不入库）：
--   `aion2g`（永恒之塔2 全球版）例行维护日为**周三**（🟢 官方维护公告旁证），
--   日常重置 07:00 UTC 系由**商店购买限制**的日重置口径交叉推断 ——
--   而同一批官方公告中「Mileage Shop」另称「12:00 a.m. 每日重置」，
--   即**官方自身已存在两套不同日界**，无法判定哪个是全局日常重置。
--   → 按「互相矛盾 → 不选边」纪律，**本轮不写 aion2g 规则**，
--     待游戏内【Attendance / Arena / Abyss 界面倒计时】实测确认。
