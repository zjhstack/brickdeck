-- 周期重置规则 + 任务 reset_at 回填 + 赛季事件（**唯一真源**）
--
-- ★ 为什么这个文件必须存在（v4.3.0 修的一个真实缺陷）：
--   这些种子原先写在迁移 `0003_cycle_reset.sql` / `0014_reset_times.sql` 里，
--   语句形如 `INSERT OR IGNORE ... SELECT ... FROM games WHERE code='dnf'`。
--   但 **`games` 表是由 `seed_accounts.sql` 播种的，而 seed 跑在迁移之后** ——
--   迁移执行时 `games` 是空的，`SELECT` 返回 0 行，`INSERT OR IGNORE` 于是
--   **一条也没插进去，而且不报错**（迁移照样记为已应用）。
--   实测本机真实库：`cycle_reset_rules` = 0 行、`game_events` = 0 行、
--   `task_templates.reset_at` 对诛仙 18+9 条全为 NULL —— 三项全部静默丢失。
--
--   同一个失败模式在本仓库里反复出现（见 migrate.rs 的 SEED_TASK_META_BACKFILL 注释）：
--   **门控/依赖条件与"这次要不要写"无关时，结果就是"静默什么都没做"。**
--
--   ⚠️ 因此本文件里的**每一条语句都必须在 `games` 已存在之后执行** —— 见
--      `data/migrate.rs::seed()` 中 SEED_CYCLE_RESET 的位置（紧跟 SEED_ACCOUNTS）。
--      不要把它挪回迁移里。
--
-- ⚠️ 幂等性：INSERT OR IGNORE（按 uuid 唯一）+ 条件 UPDATE（仅当为空时回填），
--    所以用户改过的规则 / reset_at 不会被每次启动覆盖。

-- ══════════ 周期重置规则 ══════════

-- DNF：疲劳值与每日任务每日 06:00 重置（官方口径）
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, timezone, confidence, note, enabled, created_at, updated_at)
SELECT 'cr-dnf-daily', id, 'daily', '06:00', 'Asia/Shanghai', 'confirmed',
       'DNF 疲劳值与每日任务每日 06:00 重置（官方口径）。周常重置日不固定，未配置。',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='dnf';

-- 诛仙世界：每日任务 / 普通副本 每天 07:30
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url,
   enabled, created_at, updated_at)
SELECT 'cr-zsx-daily', id, 'daily', '07:30', NULL, 'Asia/Shanghai', 'confirmed',
       '用户实测：每日任务与普通副本每天 07:30 重置（S4 赛季）。'
       || ' ⚠️ 网络另有「凌晨 4:00」「早上 5:00」两种说法（来源权威性低~中），'
       || ' 与用户一手经验冲突。按用户实测填写，如发现不符请在设置中改。'
       || ' ★ 2026-10-18 复核（S4 期间官方公告）：9/23 维护公告原文「每次奖励找回活动开放期间，'
       || '每日8时（日常）或周三维护后（周常）系统自动检测错过的所有可找回奖励」'
       || '（https://zxsj.wanmei.com/news/gamebroad/20260922/264266.shtml）——'
       || ' 这是官方唯一与日常重置时点相关的表述，但语境是奖励找回系统的检测时间，'
       || ' 未检索到官方直接写「日常任务每天几点重置」的公告。与用户实测 07:30 存在 30 分钟口径差，'
       || ' 按项目纪律不静默改用户实测值；若游戏内实际是 8:00，在设置里改一次即可。',
       NULL,
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='zsx';

-- 诛仙世界：每周三 07:30 停机维护并重置周常
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url,
   enabled, created_at, updated_at)
SELECT 'cr-zsx-weekly', id, 'weekly', '07:30', 3, 'Asia/Shanghai', 'confirmed',
       '每周三 07:30 停机维护并重置周常（每周任务/困难副本/动态困难副本/博观洞天/'
       || '风云事件/邪枭）。官方公告佐证：9月9日、9月16日均为周三 7:30 例行维护。'
       || ' ⚠️ 7:30 是停机起点，维护约 1 小时（有时 4.5 小时），实际可玩约 8:00，'
       || ' 攻略因此普遍称「周三 8:00 刷新」。'
       || ' ★ 2026-10-17 复核：7/8【碧落凡心】更新公告原文「每周任务于每周三维护后进行刷新」'
       || '（https://zxsj.wanmei.com/news/gamebroad/20260707/263038.shtml）；'
       || ' 9/23 公告原文「每日8时(日常)或周三维护后(周常)」自动检测错过奖励'
       || '（https://zxsj.wanmei.com/zxworld/zxqsj-publish/article-detail.html?aid=33236667）——'
       || ' 周常跟随周三维护这一口径有两份独立公告直接佐证。'
       || ' ★ 2026-10-18 复核：9/30、10/7、10/14 维护公告延续「周三 7:30 例行停机维护」'
       || '（S4 连续 6 周无一例外），未检索到重置点变更公告；'
       || ' 日常侧官方唯一相关表述为 9/23「每日8时(日常)」（奖励找回检测语境），'
       || ' 与用户实测 07:30 的 30 分钟口径差已写入 cr-zsx-daily 的 note，不静默改实测值。',
       'https://zxsj.wanmei.com/news/gamebroad/20260908/263954.shtml',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='zsx';

-- DNF：周常副本每周四 06:00 更新
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note,
   enabled, created_at, updated_at)
SELECT 'cr-dnf-weekly', id, 'weekly', '06:00', 4, 'Asia/Shanghai', 'estimate',
       '周常副本（洞察之眼等）每周四 06:00 更新。来源为攻略站（中等权威），'
       || '官方未公开固定口径，标 estimate 不标 confirmed。',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='dnf';

-- 梦幻西游 PC：每日 00:00 重置
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note,
   enabled, created_at, updated_at)
SELECT 'cr-mhxy-daily', id, 'daily', '00:00', NULL, 'Asia/Shanghai', 'estimate',
       '每日 00:00 重置日常与副本次数（来源为攻略站，中等权威）。',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='mhxy';

-- 梦幻西游 PC：周常副本一般周一 00:00
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note,
   enabled, created_at, updated_at)
SELECT 'cr-mhxy-weekly', id, 'weekly', '00:00', 1, 'Asia/Shanghai', 'unconfirmed',
       '周常副本一般周一 00:00 刷新（来源原文措辞为"一般来说"，且提示部分特殊副本'
       || '时间不同）。置信度低，请在游戏中核对后自行确认。',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='mhxy';

-- ══════════ v4.74.3：命运方舟 / 黑色沙漠（腾讯官方站原文）══════════
--
-- ★ 为什么必须补这三条：migrate.rs 有一道守卫「seed 之后周期重置规则必须有行」——
--   模板里写了 reset_at（界面因此显示"每日 06:00 重置"），库里却没有启用中的规则，
--   代码会退回自然日 00:00，**界面就会说谎**。这三条是把"声称"变成"真生效"。
--   三者全部取自腾讯官方站原文（la：fz.qq.com / lostark.qq.com；bdo：bd.qq.com），
--   不是攻略站口径，故 confidence 一律 confirmed。

-- 命运方舟：每日内容每日 06:00 重置（混沌地牢共鸣气息 / 讨伐星辰护卫意志 / 艾芙娜每日委托）
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, timezone, confidence, note, source_url,
   enabled, created_at, updated_at)
SELECT 'cr-la-daily', id, 'daily', '06:00', 'Asia/Shanghai', 'confirmed',
       '🟢 腾讯官方《方舟必修课：战斗玩法介绍》原文：「每次进入都会消耗50点共鸣气息'
       || '（每日6:00恢复100点共鸣气息）」；「讨伐星辰护卫的意志会在每天早上 6:00 恢复次数」。'
       || '官方《1月28日更新公告丨系统优化篇》：「每日委托为每天6:00重置，且一天只能做三次」。'
       || '三项官方口径一致指向每日 06:00。',
       'https://lostark.qq.com/web202304/m_detail.html?docid=9510092126047599246',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='la';

-- 命运方舟：周常每周三 06:00 重置（★ 是周三，不是周一）
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url,
   enabled, created_at, updated_at)
SELECT 'cr-la-weekly', id, 'weekly', '06:00', 3, 'Asia/Shanghai', 'confirmed',
       '🟢 腾讯官方《游戏特色玩法介绍》原文：「每周一个角色限一次；每周入场限制和奖励将在每周三6:00重置」'
       || '（深渊地牢）；「公会委托为每周三6:00重置」。'
       || '官方 2026-01-28《1月28日更新公告丨系统优化篇》：里程碑「周常任务」每周三凌晨 6 点重置、'
       || '周常积分每周获取上限 300 分。'
       || ' ⚠️ 国服周重置锚点是**周三 06:00** 不是周一，按周一排周程会错两天。',
       'https://fz.qq.com/cp/a20230331info/index.html?docid=17574133063506133046',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='la';

-- 黑色沙漠：世界王每周委托每周四 00:00 重置
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url,
   enabled, created_at, updated_at)
SELECT 'cr-bdo-weekly', id, 'weekly', '00:00', 4, 'Asia/Shanghai', 'confirmed',
       '🟢 腾讯官方《世界王出现地点与时刻》原文：「进行头目击杀每周任务(每周可进行3次)」'
       || '「※ 每周任务于每周四00点重置」；「在晨曦之国出现的4种世界首领中，每个首领每周最多可获得1次讨伐奖励」。'
       || ' ⚠️ 这是官方站唯一一处给出明确周期的表述。'
       || ' ⚠️ 网传「每日任务 7 个 / 每周任务 7 个 / 周一重置」在官方站无任何对应原文，一律不采信。'
       || ' ⚠️ 本条只覆盖世界王周常；反复任务（每日）与挑战任务（Y 键）官方未给重置时点，故未建规则。',
       'https://bd.qq.com/cp/a20240715gwyqyy/newsdetail.shtml?newsid=18489994',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='bdo';

-- ══════════ 以下游戏刻意留空，不编造 ══════════
-- 冒险岛 079：怀旧服为私服，重置时间不固定（已观测到周三/周二均停机），连周几都不固定。
-- PoE2 / 火炬之光 / 永恒之塔2：赛季制或无可靠公开口径，不填。

-- ══════════ 任务模板 reset_at 回填（仅当为空）══════════

UPDATE task_templates SET reset_at='07:30', reset_confidence='confirmed',
       updated_at=strftime('%s','now')*1000
 WHERE game_id=(SELECT id FROM games WHERE code='zsx') AND cycle='daily'
   AND (reset_at IS NULL OR reset_at='');

UPDATE task_templates SET reset_at='07:30', reset_confidence='confirmed',
       updated_at=strftime('%s','now')*1000
 WHERE game_id=(SELECT id FROM games WHERE code='zsx') AND cycle='weekly'
   AND (reset_at IS NULL OR reset_at='');

UPDATE task_templates SET reset_at='06:00', reset_confidence='estimate',
       updated_at=strftime('%s','now')*1000
 WHERE game_id=(SELECT id FROM games WHERE code='dnf') AND cycle='weekly'
   AND (reset_at IS NULL OR reset_at='');

UPDATE task_templates SET reset_at='06:00', reset_confidence='confirmed',
       updated_at=strftime('%s','now')*1000
 WHERE game_id=(SELECT id FROM games WHERE code='dnf') AND cycle='daily'
   AND (reset_at IS NULL OR reset_at='');

UPDATE task_templates SET reset_at='00:00', reset_confidence='estimate',
       updated_at=strftime('%s','now')*1000
 WHERE game_id=(SELECT id FROM games WHERE code='mhxy') AND cycle='daily'
   AND (reset_at IS NULL OR reset_at='');

-- ══════════ PoE2 赛季结束事件（一次性事件，非周期重置）══════════
--
-- 🟢 核实来源（GGG 官方论坛《Path of Exile 2: Forbidden Rites FAQ》，
--    Natalia_GGG 2026-08-31，https://www.pathofexile.com/forum/view-thread/4000430）：
--      原答："Is this a one-month-long event? No. Forbidden Rites will run until the
--             1.0 full release and will end alongside Runes of Aldur."
--      → 当前活动联赛 0.5.5《Forbidden Rites》（09-04 开）与 0.5.0 的挑战联赛
--        Runes of Aldur **同时**随 1.0 正式版结束；官方只公布日期 2026-12-11（PST），
--        **未公布精确时刻**。
--    ⚠️ 本行 v4.12.3 更正：旧名写「0.5.0 赛季结束」不完整（漏掉当前在跑的 0.5.5），
--       旧 source_url 指向粉丝站 seasontimer.live 却标 confirmed —— 与
--       confidence 的定义（只给官方或本人实测）不符，已换成官方 FAQ 链接。
--    ⚠️ start_at 里的 20:00 UTC 来自第三方声明，官方未公布精确时刻；保留该值仅作
--       倒计时锚点（落在官方公布的 12-11 PST 当日之内），精确到分的时刻**待官方公布**。
--    ⚠️ 官方口径是 PST/UTC，直接当北京日期用会差一天；本项目一律按毫秒值存。

INSERT OR IGNORE INTO game_events
  (uuid, game_id, event_type, name, start_at, claim_end_at, confidence, source_url,
   remind_json, created_at)
SELECT 'ev-poe2-season-end-050', id, 'season_end',
       'PoE2 0.5.5 / Runes of Aldur 赛季结束 · 1.0 正式版上线',
       1797019200000, 1797019200000, 'confirmed',
       'https://www.pathofexile.com/forum/view-thread/4000430',
       '[{"offset_min":20160},{"offset_min":10080},{"offset_min":4320}]',
       strftime('%s','now')*1000
  FROM games WHERE code='poe2';
