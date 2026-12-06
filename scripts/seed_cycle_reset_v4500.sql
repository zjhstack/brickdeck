-- ════════════════════════════════════════════════════════════════════════
-- v4.50.0 联网核实入库：周期重置规则修正 + 新增 + 赛季事件 + 三条红线攻略
-- 核实日期：2026-10-06（联网核实，来源分级见各条 note）
-- ════════════════════════════════════════════════════════════════════════
--
-- ★ 为什么这次要动 cycle_reset_rules：
--   本轮联网核实拿到一条**与既有种子冲突**的 A 级信息 ——
--   梦幻西游电脑版（时间服 + 畅玩服）**每周二 8:00 停机例行维护**，
--   而既有种子 `cr-mhxy-weekly` 写的是「周一 00:00 / unconfirmed」
--   （原 note 写着来源措辞为"一般来说"，置信度低，请自行核对）。
--   ⇒ 现在有了官方维护公告，这条 `unconfirmed` 猜测就该被替换掉。
--     倒计时按错的日子算，用户的周常规划就是错的。
--
-- ★ 本脚本的重点不是"补了多少条"，而是三条"不该补"的判断：
--   ① `cr-tx3-weekly` 是**唯一 enabled=0** 的新规则 —— 天下3 维护日在周二/周三之间交替，
--      官方无固定口径。给一个可能错的星期几，倒计时就会**持续误导**用户；写错比不写更糟。
--   ② 梦幻西游的修正用**带条件的 UPDATE**（只在仍是 `unconfirmed` 时改）：
--      用户自己填过就说明他有别的依据，不许覆盖。
--   ③ 冒险岛 / 天下3 的 `reset_at` 一条都没回填 —— 前者怀旧服私服停机日不固定，
--      后者连星期几都定不下来。宁可留白，不可编造。
--
-- ★ 幂等与「尊重用户改动」纪律（与既有 seed 一致）：
--   ① 新增规则一律 `INSERT OR IGNORE`（uuid 唯一）；
--   ② 修正用**带条件的 UPDATE**：只在 `confidence='unconfirmed'`（即用户没改过）时才动。
--      换成 confirmed 或 estimate 都说明用户自己填过，**不许覆盖**；
--   ③ `game_events` / `guide_entries` **没有 UNIQUE 约束**，`INSERT OR IGNORE` 去不了重，
--      故一律用 `WHERE NOT EXISTS (uuid=...)` / `WHERE NOT EXISTS (title=...)`。
--
-- ★ 采信纪律：
--   标 `confirmed` 的必须有官方公告原文；只有多源一致的标 `estimate`；
--   拿不准的一律 `enabled=0`（不产生倒计时），并把"为什么不敢给"写进 note。
--
-- ★ 正文换行约定：guide_entries.body 里的换行一律写成**字面 \n**（反斜杠 + n 两个字符），
--   由 `core::guide` 读取时归一化成真换行。守卫「种子正文的字面换行必须在读取时归一化」
--   钉的就是这条。直接写真换行会破坏它（第一版就踩了：写成多行 || 拼接 ⇒ 守卫变红）。

-- ══════════ ① 梦幻西游：周常重置日修正（周一 00:00 → 周二 08:00）══════════
-- 来源：网易官方维护公告 xyq.163.com/jyc/update/20260930/39387_1315606.html
--       （时间服 8:00–9:30、畅玩服 8:00–9:00，8:30 开放预排队）
-- ★ 只在仍是 unconfirmed 时改 —— 用户自己填过就不动。
UPDATE cycle_reset_rules
   SET reset_time='08:00',
       reset_weekday=2,
       confidence='confirmed',
       source_url='https://xyq.163.com/jyc/update/20260930/39387_1315606.html',
       note='每周二 8:00 停机例行维护即周常刷新节点（时间服 8:00–9:30，畅玩服 8:00–9:00，8:30 开放预排队）。来源为网易官方维护公告。原种子写的是「周一 00:00 / unconfirmed」（来源措辞为"一般来说"），v4.50.0 联网核实后按官方公告修正为周二 08:00。',
       updated_at=strftime('%s','now')*1000
 WHERE uuid='cr-mhxy-weekly'
   AND confidence='unconfirmed';

-- 梦幻西游「副本竞速」第二赛季（官方公告，属活动不是周期规则）
INSERT INTO game_events (uuid, game_id, event_type, name, start_at, end_at, confidence, source_url, created_at)
SELECT 'ev-mhxy-race-s2-v4500', id, 'activity',
       '梦幻西游「副本竞速」第二赛季（第一赛季 2026-10-09 08:00 结算）',
       1791504000000, 1793923200000, 'confirmed',
       'https://xyq.163.com/jyc/update/20260930/39387_1315606.html',
       strftime('%s','now')*1000
  FROM games WHERE code='mhxy'
 AND NOT EXISTS (SELECT 1 FROM game_events WHERE uuid='ev-mhxy-race-s2-v4500');

-- ══════════ ② 魔兽世界：国服周四维护，团本 / 周常 CD 周四重置 ══════════
-- 来源分级 **B**（dvg.cn / haoccd.com 多源一致，且与游戏内惯例相符），故标 estimate。
-- ⚠️ 只给周常（weekly）与英雄副本日重置（daily）；不给团本的 03:00 / 07:00 两次分档 ——
--    本表 UNIQUE(game_id, cycle) 一次只能存一条 daily，写哪一个都会丢掉另一个，
--    写错比不写更糟。需要团本分档请在「周期重置」页手填。
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url,
   enabled, created_at, updated_at)
SELECT 'cr-wow-weekly', id, 'weekly', '03:00', 4, 'Asia/Shanghai', 'estimate',
       '国服例行维护为每周四，团本与周常 CD 同在周四重置：03:00 重置随机团队 + 周常任务 + 每周勇气点数，07:00 重置普通团队与英雄团队。 ⚠️ 07:00 那次在本表里放不下（一次只能存一条 weekly），需要请自行核对后在设置里改。 来源为多源攻略站一致口径（B 级），非官方公告，故标 estimate。无更新当周不维护。',
       NULL,
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='wow';

INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, timezone, confidence, note, source_url,
   enabled, created_at, updated_at)
SELECT 'cr-wow-daily', id, 'daily', '03:00', 'Asia/Shanghai', 'estimate',
       '英雄副本每日凌晨 3:00 重置；祖阿曼、黑龙等每 3 天重置（凌晨 3 点）。 ⚠️ 祖阿曼类「每 3 天」不是 daily，本表表达不了，不填。 来源为多源攻略站一致口径（B 级），故标 estimate。',
       NULL,
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='wow';

-- WoW 12.1.5 上线（官方版本公告）
INSERT INTO game_events (uuid, game_id, event_type, name, start_at, client_version, confidence, source_url, created_at)
SELECT 'ev-wow-1215-v4500', id, 'launch',
       '魔兽世界 12.1.5 正式服上线（新单首领团队副本 / 新地下堡 / 武器饰品项链额外升级前置）',
       1792036800000, '12.1.5', 'confirmed',
       'https://worldofwarcraft.blizzard.com/zh-tw/news/24296142',
       strftime('%s','now')*1000
  FROM games WHERE code='wow'
 AND NOT EXISTS (SELECT 1 FROM game_events WHERE uuid='ev-wow-1215-v4500');

INSERT INTO game_events (uuid, game_id, event_type, name, start_at, confidence, source_url, created_at)
SELECT 'ev-wow-eternal-v4500', id, 'launch',
       '《魔兽世界：无限》全球正式上线（新种族天裔 / 1–60 级经典区域重构 / 传承成长系统）',
       1793851200000, 'confirmed',
       'https://worldofwarcraft.blizzard.com/zh-tw/news/24296142',
       strftime('%s','now')*1000
  FROM games WHERE code='wow'
 AND NOT EXISTS (SELECT 1 FROM game_events WHERE uuid='ev-wow-eternal-v4500');

INSERT INTO guide_entries (game_id, category, title, summary, body, source_url, source_type, confidence, tags, sort_order, created_at, updated_at)
SELECT id, 'pitfall',
       '魔兽世界：唯一合规通道是官方时光徽章，金价以你服拍卖行为准',
       '人民币购时光徽章 → 拍卖行卖徽章换金币；或用金币买徽章 → 兑换游戏时间 / 战网点。价格由官方按供需调控、随服务器浮动。',
       '网上流传的 WoW 金价数字（"28 万金/枚""40–55 万金/枚""64 万金/枚"等）互相矛盾，\n且全部来自内容农场，**一律不予采信**。\n实际值以你所在服务器拍卖行的实时成交为准。\n本工具因此不预置任何 WoW 金价常量；你要用就在「汇率台账」填你自己服上的实测值。',
       NULL, 'official', 'confirmed',
       '时光徽章,官方通道,金价', 80, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='wow'
 AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE title='魔兽世界：唯一合规通道是官方时光徽章，金价以你服拍卖行为准');

-- ══════════ ③ 大话西游2：经典版每周三 8:00 维护 ══════════
-- 来源分级 **A**（官方维护公告 xy2.163.com/news/notice/20260924/15207_1315022.html）
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url,
   enabled, created_at, updated_at)
SELECT 'cr-dhxy2-weekly', id, 'weekly', '08:00', 3, 'Asia/Shanghai', 'confirmed',
       '经典版每周三 8:00–9:30 例行维护，即周常刷新节点。同期补丁 Patch3.0.326（2026-09-30 维护发布）。 ⚠️ 免费版（dh2.163.com）另有独立的每周维护日，未核实，故只登记经典版。 另：国庆活动奖励改为不再集中在凌晨 0 点统一刷新（2026 怀旧服公告明确）。',
       'https://xy2.163.com/news/notice/20260924/15207_1315022.html',
       1, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='dhxy2';

-- 「梦渊奇谭」第九赛季延长至 10-15
INSERT INTO game_events (uuid, game_id, event_type, name, end_at, confidence, source_url, created_at)
SELECT 'ev-dhxy2-mengyuan-s9-v4500', id, 'season_end',
       '大话西游2 经典版「梦渊奇谭」第九赛季延长结束（第十赛季相应调整）',
       1791993600000, 'confirmed',
       'https://xy2.163.com/news/notice/20260924/15207_1315022.html',
       strftime('%s','now')*1000
  FROM games WHERE code='dhxy2'
 AND NOT EXISTS (SELECT 1 FROM game_events WHERE uuid='ev-dhxy2-mengyuan-s9-v4500');

-- ══════════ ④ 天下3：维护日周二 / 周三交替 —— 故意不给 weekday ══════════
-- ★ 本脚本里**唯一 enabled=0** 的新规则，理由写在这里：
--   联网核实到 2026-09-30（周三）与 10-07（周三）两次维护，但攻略普遍说「近期为周三/周二交替」，
--   官方未公开固定口径。给一个可能错的星期几，倒计时就会**持续误导**用户；
--   而 enabled=0 = 不产生倒计时，note 里说清"为什么不敢给"，比给个错的强。
INSERT OR IGNORE INTO cycle_reset_rules
  (uuid, game_id, cycle, reset_time, reset_weekday, timezone, confidence, note, source_url,
   enabled, created_at, updated_at)
SELECT 'cr-tx3-weekly', id, 'weekly', NULL, NULL, 'Asia/Shanghai', 'unconfirmed',
       '天下3 有每周例行维护（周常随之刷新），但近期维护日在**周二 / 周三之间交替**（已核实 2026-09-30、10-07 均为周三），官方未公开固定口径。 ⚠️ 因此本条 enabled=0：不产生倒计时。请在游戏内确认你所在大区的实际维护日后，到「周期重置」页自行填入。',
       'https://tx3.163.com/news/20260929/9399_1315348.html',
       0, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='tx3';

-- 天下3 S4 赛季开战
INSERT INTO game_events (uuid, game_id, event_type, name, start_at, confidence, source_url, created_at)
SELECT 'ev-tx3-s4-v4500', id, 'season_start',
       '天下3「弱水三千」S4 赛季开战（第二届天下全国竞技赛）；10-07 版本更新后开启双护神佑、炽尊英豪榜',
       1791504000000, 'confirmed',
       'https://tx3.163.com/news/20260929/9399_1315348.html',
       strftime('%s','now')*1000
  FROM games WHERE code='tx3'
 AND NOT EXISTS (SELECT 1 FROM game_events WHERE uuid='ev-tx3-s4-v4500');

-- ══════════ ⑤ 剑网3：《苍生铸世》10-29 公测 = 全量重置节点 ══════════
-- ★ 本轮对搬砖影响最大的结构性改动：等级上限 130 → 50，数值体系全重构，
--   赛季货币重置 ⇒ **旧赛季攒下的收益模型整体作废**，必须重新算。
INSERT INTO game_events (uuid, game_id, event_type, name, start_at, client_version, confidence, source_url, remind_json, created_at)
SELECT 'ev-jx3-cangsheng-v4500', id, 'season_start',
       '剑网3《苍生铸世》公测：等级上限 130 → 50，数值/成长/升级流程全体系重构，赛季货币重置 —— 旧收益模型作废，需重算',
       1793246400000, '苍生铸世', 'confirmed',
       'https://jx3.xoyo.com/announce/gg.html?id=1335768',
       '[{"offset_min":10080},{"offset_min":1440},{"offset_min":60}]',
       strftime('%s','now')*1000
  FROM games WHERE code='jx3'
 AND NOT EXISTS (SELECT 1 FROM game_events WHERE uuid='ev-jx3-cangsheng-v4500');

-- 剑网3 赛季货币 → 金币的官方结算兑换表（A 级公告原文，可直接用于净收益估算）
INSERT INTO guide_entries (game_id, category, title, summary, body, source_url, source_type, confidence, tags, game_version, sort_order, created_at, updated_at)
SELECT id, 'method',
       '剑网3 赛季货币结算金币的官方兑换表（暗影千机赛季结算公告原文）',
       '账号活跃分 ≥550 分、且角色满足「装备分 70 万 / 华裳宝鉴 2000 分 / 赛季段位家园分类 4000 分」三者之一，即可把赛季货币结算成金币。',
       '侠行点 50:1 金；威名点 400:1 金；战阶每阶 150 金；飞沙令 3:1 金；桃李值 3:1 金；浪客笺 16:1 金；\n休闲点 300:1 金；鸣铮玉 300:1 金。\n不达标则折算为**不可交易**的一级五行石。结算后这些货币的周上限会重置。\n⚠️ 《苍生铸世》10-29 公测后这套体系整体重构，本表届时需重新核实。\n本工具不预置任何收益金额；实际到手以官方公告与你的游戏内面板为准。',
       'https://jx3.xoyo.com/index/index.html', 'official', 'confirmed',
       '赛季,结算,金币,兑换', '暗影千机', 60, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='jx3'
 AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE title='剑网3 赛季货币结算金币的官方兑换表（暗影千机赛季结算公告原文）');

-- 剑网3 10-29 等级压回 50 级的搬砖影响说明（写清"为什么收益要重算"）
INSERT INTO guide_entries (game_id, category, title, summary, body, source_url, source_type, confidence, tags, sort_order, created_at, updated_at)
SELECT id, 'pitfall',
       '剑网3《苍生铸世》10-29：等级压回 50 级，搬砖收益要整体重算',
       '新资料片把等级上限从 130 压回 50，数值体系、成长系统、升级流程系统性重构，紫武橙武数值差距缩小。结论：本工具里按旧赛季算出来的收益与回本进度，在 10-29 之后不可继续沿用。',
       '三件必须知道的事：\n① 等级 130 → 50：现有 130 级角色新赛季从 30 级起，新角色从 1 级起 —— 意味着要重新练级，时间成本结构变了。\n② 数值与成长重做、砍掉部分重复日常：能做的搬砖项变少，单项收益也变。\n③ 特殊货币「浪客笺 / 奇境宝钞」新赛季暂不开放；战阶相关货币（战意江湖令·日/月、战意江湖符）重置。\n⚠️ 本工具不会自动替你重算收益模型。请在 10-29 之后重新录一批真实产出数据，用「打卡」页 + 「物价台账」页，以你自己的实测数字为准。\n任何"新赛季日入多少"的说法都来自内容农场，未核实，请不要采信。',
       'https://jx3.xoyo.com/announce/gg.html?id=1335768', 'official', 'confirmed',
       '赛季,重置,等级,收益重算', 61, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='jx3'
 AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE title='剑网3《苍生铸世》10-29：等级压回 50 级，搬砖收益要整体重算');

-- ══════════ ⑥ 永恒之塔2：官方禁止第三方买卖 Kinah / Quna（红线）══════════
-- ★ 本次联网核实里**唯一一条官方明文、且后果写明**的红线。
--   与其它「避坑」条目不同，这条的后果是**账号能不能保住**。
INSERT INTO guide_entries (game_id, category, title, summary, body, source_url, source_type, confidence, tags, sort_order, created_at, updated_at)
SELECT id, 'pitfall',
       '永恒之塔2：官方明文禁止第三方买卖 Kinah / Quna，最高终止账号',
       'NCsoft 明文警告，第三方买卖 Kinah / Quna 违反服务条款，后果最高为终止账号，且官方措辞是「第一次也是唯一一次警告」。',
       '这是本工具所有避坑条目里后果最重的一条 —— 其它条目说的是"效率低""容易被骗"，这一条说的是**账号还在不在**。\nBrickDeck 是只读台账：既不提供、也不推荐任何第三方买卖渠道，更不提供任何规避检测的做法。\n请把金币产出留在游戏内，走官方途径（若有）。\n若你已经在这类平台上交易过，请自行评估风险，并到「账号」页把该账号标为高风险。',
       NULL, 'official', 'confirmed',
       '第三方交易,封号,红线,Kinah,Quna', 70, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='aion2'
 AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE title='永恒之塔2：官方明文禁止第三方买卖 Kinah / Quna，最高终止账号');

INSERT INTO guide_entries (game_id, category, title, summary, body, source_url, source_type, confidence, tags, sort_order, created_at, updated_at)
SELECT id, 'pitfall',
       '永恒之塔2 全球版：官方明文禁止第三方买卖 Kinah / Quna，最高终止账号',
       '全球版与国服是同一款产品的区服视角，NCsoft 的封禁警告同样适用。',
       '与国服同一条官方警告，区服不同、规则相同。\n本工具是只读台账，不提供也不推荐任何第三方买卖渠道，更不提供规避检测的做法。',
       NULL, 'official', 'confirmed',
       '第三方交易,封号,红线,Kinah,Quna', 70, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='aion2g'
 AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE title='永恒之塔2 全球版：官方明文禁止第三方买卖 Kinah / Quna，最高终止账号');

-- ══════════ ⑦ 结构事实：没有「金价」的游戏，别让用户去找一个不存在的汇率 ══════════
INSERT INTO guide_entries (game_id, category, title, summary, body, source_url, source_type, confidence, tags, sort_order, created_at, updated_at)
SELECT id, 'pitfall',
       '流放之路2 没有「金币」这个概念，别去找它的金价',
       'POE2 不存在通用金币，市场以混沌石 / 神圣石 / 崇高石计价，官方只提供异步兑换。',
       '这意味着：**POE2 没有「1 元 = 多少游戏币」这种汇率**。\n你在别处看到的"POE2 金价"要么是别的游戏，要么是内容农场编的。\n本工具因此不会为 POE2 预置任何汇率，也不建议你去别处找。\n本工具不预置任何收益金额；实际价值以你游戏内实际成交与官方公告为准。',
       NULL, 'official', 'confirmed',
       '汇率,无金价,计价单位', 80, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games WHERE code='poe2'
 AND NOT EXISTS (SELECT 1 FROM guide_entries WHERE title='流放之路2 没有「金币」这个概念，别去找它的金价');

-- ══════════ ⑧ reset_at 回填（仅当为空，不覆盖用户已填）══════════
UPDATE task_templates SET reset_at='03:00', reset_confidence='estimate',
       updated_at=strftime('%s','now')*1000
 WHERE game_id=(SELECT id FROM games WHERE code='wow') AND cycle='daily'
   AND (reset_at IS NULL OR reset_at='');

UPDATE task_templates SET reset_at='03:00', reset_confidence='estimate',
       updated_at=strftime('%s','now')*1000
 WHERE game_id=(SELECT id FROM games WHERE code='wow') AND cycle='weekly'
   AND (reset_at IS NULL OR reset_at='');

UPDATE task_templates SET reset_at='08:00', reset_confidence='confirmed',
       updated_at=strftime('%s','now')*1000
 WHERE game_id=(SELECT id FROM games WHERE code='dhxy2') AND cycle='weekly'
   AND (reset_at IS NULL OR reset_at='');
