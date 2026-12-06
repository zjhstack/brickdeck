-- 本文件由 scripts/gen_brick_profiles.py 生成，**不要手改**（改数据去改生成器再重跑）
--
-- ★ v4.90.0 搬砖图鉴：每款游戏一份「怎么搬砖」的结构化档案。
--   ★ v4.90.1 复核：删除 4 款「搬不了砖 / 产品存疑」的条目，并修正 CS2 的真实产出量级。
--
-- 数据纪律（详见生成器文件头，改数据前必读）：
--   ① price_is_example=1 = 示例值（无实时来源），界面必须显著标注。
--   ② price_unit 是量纲，**不同量纲之间不可比较、不可混排**。
--   ③ sources 的 type 分 official/platform/media/community，媒体口径不冒充官方。
--   ④ 不收录「换 U / 提现加密货币」类项目（合规红线）。
--   ⑤ v4.90.1 准入标准：产品必须真实在运营 + 有完整的「产出→变现」闭环 + 两个以上独立来源印证。

-- 〇、v4.90.1 清理（幂等）：移除复核后判定不达标的条目
--    dota2 / tf2 / rust：免费掉落几乎无价值或产出路径不明确，
--      TF2 社区指南原文「靠掉落赚不到钱，只能当作种子资金」——属交易套利不是搬砖。
--    td2：三个来源给的公测时间互相矛盾（5/31、8/15、Q4），腾讯官网只有老版天刀，
--      产品是否存在都存疑，不收录。
--    这 4 款是 v4.90.0 新增的空壳，用户在上面没有账号/角色/模板，删除不影响任何数据。
DELETE FROM game_brick_profiles WHERE game_id IN (SELECT id FROM games WHERE code IN ('dota2','tf2','rust','td2'));
DELETE FROM games WHERE code IN ('dota2','tf2','rust','td2');

-- 一、新增游戏条目（uuid UNIQUE + code UNIQUE → INSERT OR IGNORE 天然幂等）
INSERT OR IGNORE INTO games (uuid, code, name_cn, vendor, risk_level, base_currency, policy_note, created_at, updated_at)
SELECT 'g-brick-cs2', 'cs2', '反恐精英2(CS2)', 'Valve', 'medium', 'skin', '★ 低产出·重资产型：Prime 账号每周掉落补给包裹，单号月产仅十几元量级，规模化（上百号）才有意义；账号需 Prime（约 $15/个），Valve 禁止自动化 farming', strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM games WHERE code='cs2');

INSERT OR IGNORE INTO games (uuid, code, name_cn, vendor, risk_level, base_currency, policy_note, created_at, updated_at)
SELECT 'g-brick-wf', 'wf', '星际战甲(Warframe)', 'Digital Extremes', 'low', 'plat', 'Prime 部件/Mod 可交易，白金为流通货币；社区市场 warframe.market 询价', strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM games WHERE code='wf');

INSERT OR IGNORE INTO games (uuid, code, name_cn, vendor, risk_level, base_currency, policy_note, created_at, updated_at)
SELECT 'g-brick-yy16', 'yy16', '燕云十六声', '网易', 'medium', 'baoqian', '销金窟（官方交易）为主渠道；体力做商品变现，需加入指定门派', strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM games WHERE code='yy16');

INSERT OR IGNORE INTO games (uuid, code, name_cn, vendor, risk_level, base_currency, policy_note, created_at, updated_at)
SELECT 'g-brick-dnd', 'dnd', 'Dark and Darker', 'Ironmace', 'medium', 'gold', '装备道具自由交易，蓝装单价低、极品高价；需熟悉副本机制', strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM games WHERE code='dnd');

INSERT OR IGNORE INTO games (uuid, code, name_cn, vendor, risk_level, base_currency, policy_note, created_at, updated_at)
SELECT 'g-brick-tlbb', 'tlbb', '天龙八部2', '搜狐畅游', 'high', 'gold', '惩凶打图/跑商双线；老区稳定，需多号协同，注意门派投入', strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM games WHERE code='tlbb');

INSERT OR IGNORE INTO games (uuid, code, name_cn, vendor, risk_level, base_currency, policy_note, created_at, updated_at)
SELECT 'g-brick-eve', 'eve', 'EVE:晨曦', 'CCP/网易', 'medium', 'isk', '行星开发/跑商/团战；ISK 与月卡(PLEX)挂钩，长线项目', strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM games WHERE code='eve');

INSERT OR IGNORE INTO games (uuid, code, name_cn, vendor, risk_level, base_currency, policy_note, created_at, updated_at)
SELECT 'g-brick-df', 'df', '三角洲行动', '腾讯/天美', 'medium', 'hafu', '烽火地带摸金跑刀 → 哈夫币 → 交易行出货；零成本起号，死了物资全丢', strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM games WHERE code='df');

-- 二、档案（按 game_id 一对一；WHERE NOT EXISTS 守卫，重复执行不覆盖用户改动）
INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-zsx', (SELECT id FROM games WHERE code='zsx'),
  'MMORPG（赛季制端游）', 'PC端游',
  '[{"k": "打金", "d": "日常/周常 + 副本金银产出"}, {"k": "材料", "d": "采集与制造材料挂交易行"}, {"k": "挖宝", "d": "藏宝图/挖宝产出（★ 2026-10-20 用户自报：当前唯一剩余搬砖活动）"}, {"k": "代练", "d": "赛季等级、装备打造代练"}]', '[{"k": "银两", "d": "日常与副本产出，区服极差约 2%"}, {"k": "打造材料", "d": "采集/制造，赛季初价高"}, {"k": "装备词条", "d": "极品词条单价高但不可预期"}]',
  '银两', 'silver',
  '[{"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "诛仙世界有页，主流区服挂牌"}, {"name": "游戏内交易行", "kind": "official", "url": "", "note": "官方交易行，手续费按游戏内规则"}]',
  0.68, 0.71, '元/万银', '2026-10-18 调研（docs/调研_20261018_搬砖市场行情与平台费率.md）：主流区服 0.68~0.71 元/万银，区服极差约 2%', 0,
  800, 3000, '兼职单号 ~ 多号日常轮换（区间为量级参考）；媒体(diablofans)另报散人日收益约 60~100 元，口径与行情采集不同，仅供参考',
  '赛季制：赛季末金价通常回落，别在末期囤货。多开同步属违规行为，八部委新规后封号率显著上升。',
  '[{"name": "《诛仙世界》官方网站（完美世界·维护公告证实 S4 赛季与日常机制）", "url": "https://zxsj.wanmei.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026-10-18 搬砖市场行情调研（本地归档）", "url": "", "type": "community", "checked_at": "2026-10-20"}, {"name": "诛仙世界 S4 散人日收益媒体口径（diablofans·媒体，仅供参考）", "url": "https://www.diablofans.com.cn/", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '18 角色为真实名册（用户自录）；行情以自己每天存快照为准，公开渠道无历史价格序列接口。当前赛季：S4「碧落凡心」（官网维护公告证实赛季与日常机制仍在运营）。用户 2026-10-20 自报当前进度：全部角色已搬至 90万星元量级、银两袋已全部拿完、修炼进度满 2000、可打副本均已在打卡栏勾选完成，目前只剩挖宝活动在进行中。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='zsx'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-dnf', (SELECT id FROM games WHERE code='dnf'),
  '横版格斗 MMORPG', 'PC端游',
  '[{"k": "打金", "d": "多号轮换刷副本产出金币；**当前版本核心搬砖图「生命巡礼」（115级、无门票、8疲劳/次、约16秒/把、满疲劳纯金币约47~50万+约20个可交易巡礼之印），承接原「妖气追踪」定位（千海天版本已删除妖气追踪/妖怪歼灭）"}, {"k": "材料", "d": "副本材料/卡片（如可交易巡礼之印、黑牙变换书等）"}, {"k": "账号", "d": "成品号交易"}]', '[{"k": "金币", "d": "副本产出，主要变现物"}, {"k": "巡礼之印", "d": "可交易材料，版本硬通货"}, {"k": "材料/卡片", "d": "副产物，随版本波动"}, {"k": "成品号", "d": "练度号一次性出售"}]',
  '金币', 'gold',
  '[{"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "DNF 为交易量最大的品类之一；实盘挂牌可见单价"}, {"name": "5173", "kind": "third_party", "url": "https://www.5173.com/", "note": "老牌平台，注意手续费与提现规则"}, {"name": "游戏内官方寄售系统", "kind": "official", "url": "https://dnf.qq.com/", "note": "★ 走官方寄售变现最稳（私下交易易碰黑金被连坐封号）；dnf.qq.com 为官网"}]',
  0.011, 0.02, '元/万金', '★ 2026-10-20 多源核实纠偏：旧值 0.5~1.2 元/万金 量级严重偏高（约 40~100 倍）。真实寄售加权约 1元≈50~90万金，即 1万金≈0.011~0.02元：DD373 实盘挂牌 1万金≈0.0112元（广西区 2026-08-31）、18183 2026-10 跨五≈1:67.4万/跨一≈1:78~82万、guhive/3dmplay 媒体口径 1:50~1:60万。**跨区差异极大，实时金价请以「金价采集」页实抓为准**', 1,
  500, 3000, '★ 媒体口径（2026-10，多源）：单角色满疲劳日收益约 2~15 元（生命巡礼约47~50万金+材料/卡片；英豪难度可到180~220万金≈3.6~4.4元）。多号党 8~15 号/天 → 月约 1000~4500 元（区间含此量级，非承诺）。用户自身 6~7 年零处罚，产品定位是「额度管理」不是风险告警',
  '★ 高风险：额度按账号最高名望分档（0.5亿~20亿/月）；不同步多开效率低，但用同步器即违规，八部委新规后封号率极高。2026 年 TP 检测升级 AI 行为识别，**脚本 100% 封三年、无解封**。本质是计件体力活。',
  '[{"name": "DNF 官方网站", "url": "https://dnf.qq.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "DD373 DNF 金币实盘挂牌（第三方平台）", "url": "https://www.dd373.com/", "type": "platform", "checked_at": "2026-10-20"}, {"name": "2026-10 DNF 金表/金币比例速查（18183·媒体）", "url": "https://www.18183.hl.cn/walkthroughs/dnfjblxzmz2026n10yjbbljtjgybzsysdsz", "type": "media", "checked_at": "2026-10-20"}, {"name": "DNF 千海天版本搬砖地图（diablofans·媒体）", "url": "https://www.diablofans.com.cn/wz/403315.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 DNF 搬砖赚 RMB 全攻略（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/firstimpression/2026ndnfbzzrmbqgllkynyr3kdlmlznzdm", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '用户已搬砖 6~7 年零处罚；行情以自己每天存快照为准，公开渠道无历史价格序列接口。当前版本：千海天/金秋（115级），米歇尔攻坚战 2026-09-10 上线（10月审判模式）；生命巡礼为当前 T0 搬砖图（替代被删的妖气追踪）。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='dnf'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-ms', (SELECT id FROM games WHERE code='ms'),
  '横版 MMORPG（怀旧服）', 'PC端游',
  '[{"k": "打金", "d": "刷怪/BOSS 产出枫币"}, {"k": "材料", "d": "采集与制造"}, {"k": "账号", "d": "练度号"}]', '[{"k": "枫币", "d": "主要流通货币"}, {"k": "装备/卷轴", "d": "高价品，波动大"}]',
  '枫币', 'meso',
  '[{"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "冒险岛怀旧服有页"}, {"name": "交易猫", "kind": "third_party", "url": "https://www.jiaoyimao.com/", "note": "手游/账号类为主，端游金币需确认有页"}]',
  0.05, 0.065, '元/万枫币', '★ 2026-10-20 多源核实纠偏：旧值 0.5~1.5 元/万枫币 量级偏高（约 10~25 倍）。DD373 实盘(2026-10-12 国服/漂漂猪) 1元=16.75万金 → 1万金≈0.0597元；docs/14 §12(2026-10-19) 国服 1万金≈¥0.058 相互印证。⚠️ 怀旧服金价崩盘极快（开服≈1.2元/万金 → 8月 0.25~0.3 → 10月 0.06），实时以当日实抓为准', 0,
  300, 1500, '区间为量级参考，非承诺',
  '★ 社区口径提示：怀旧服金价波动大、封号案例多（媒体称封号 4 万+）。一人一号、两台物理机、无同步器是前提（见 docs/05）。',
  '[{"name": "冒险岛怀旧服官网", "url": "https://mxdc.web.sdo.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 下半年搬砖游戏盘点", "url": "https://www.wz1580.com/6677.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '用户两个账号为两个独立身份、两台物理电脑、无同步器 —— 行为序列天然不同步。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='ms'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-aion2', (SELECT id FROM games WHERE code='aion2'),
  'MMORPG', 'PC端游',
  '[{"k": "打金", "d": "副本（如火神副本）产出基纳"}, {"k": "材料", "d": "采集与制作"}, {"k": "OBS", "d": "OBS 点数/装备"}]', '[{"k": "基纳", "d": "主流通货"}, {"k": "装备/强化石", "d": "高价品"}]',
  '基纳', 'kinah',
  '[{"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "国服金价页"}, {"name": "游戏内交易行", "kind": "official", "url": "", "note": "官方交易渠道"}]',
  0.35, 0.55, '元/万基纳', '2026 下半年社区盘点：1 万基纳 ≈ 0.45 元（媒体口径，非官方报价）', 0,
  600, 2500, '媒体口径：火神副本 2500 装等，保底 60 万基纳/5 分钟（需自行验证）',
  '装等门槛决定效率（2500 装等才有保底产出）；金价随版本与工作室产能波动。',
  '[{"name": "永恒之塔2 国服官网", "url": "https://aion2.sdo.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 下半年搬砖游戏盘点", "url": "https://www.wz1580.com/6677.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='aion2'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-aion2g', (SELECT id FROM games WHERE code='aion2g'),
  'MMORPG（Steam 全球版）', 'PC端游（Steam）',
  '[{"k": "打副本", "d": "克劳/火神本三星等副本产基纳（每日每角色限打 2 把，一组 4 角色轮转）"}, {"k": "打深渊", "d": "采集奥德、打深渊基纳（大号路线）"}, {"k": "生活", "d": "采集/制造产出可交易物资"}, {"k": "账号", "d": "练度号/多开号交易"}]', '[{"k": "基纳", "d": "主流通货"}, {"k": "装备/材料", "d": "国际服交易"}]',
  '基纳', 'kina',
  '[{"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "国际服页（此前误指台服页，v4.74.2 已纠正）"}, {"name": "Steam", "kind": "platform", "url": "https://store.steampowered.com/", "note": "游戏发行平台，非物品交易"}]',
  0.04, 0.2, '元/万基纳', '★ 2026-10-20 多源核实纠偏：旧值 0.3~0.6 元/万基纳 量级偏高（约 5~10 倍）。实测汇率按区服差异大：DD373 实盘(2026-10)欧服 1000万≈39元(0.039)、亚服 1000万=100元(0.10)；专业玩家 2026-09 韩服 1000万≈160~200元(0.16~0.20)；wz1580 2026-10 国际服好区 1000万≈50~60元。综合 1 万基纳≈0.04~0.20 元', 0,
  300, 1500, '媒体口径（2026-10，多源）：一组 4 角色日打克劳约 2 元+/把（欧服低、韩服高）；单号满肝日产 650~900 万基纳（专业玩家·韩服），收益随区服汇率与版本剧烈波动；区间为量级参考',
  '国际服需处理跨区支付与汇率；粉钻等导致物价持续崩盘；外服同 IP 多开易连坐。此前曾误挂台服页（区服全是魔族台服），选页务必核对区服。',
  '[{"name": "AION 2 全球版官网", "url": "https://aion2.plaync.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026-10 搬砖实测盘点（wz1580·媒体）", "url": "https://www.wz1580.com/6771.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='aion2g'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-poe2', (SELECT id FROM games WHERE code='poe2'),
  'ARPG（赛季制）', 'PC端游',
  '[{"k": "通货", "d": "刷图产出通货（混沌/崇高）"}, {"k": "装备", "d": "高价值暗金与手工装备"}, {"k": "代练", "d": "赛季开荒代练/代打"}]', '[{"k": "通货", "d": "混沌石为计价基准"}, {"k": "暗金/手工装备", "d": "高价品，赛季初最贵"}, {"k": "圣物", "d": "赛季机制产物"}]',
  '混沌石', 'chaos',
  '[{"name": "游戏内交易站", "kind": "community", "url": "https://www.pathofexile.com/trade", "note": "官方交易站（检索用，交易在游戏内完成）"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "国服（流放之路:降临）相关页"}]',
  0.8, 1.5, '元/混沌石', '示例值：通货价格随赛季快速变化（赛季初最高），实时值以游戏内交易站为准', 1,
  1500, 5000, '媒体口径：单日 150~500 元（赛季初），中后期回落',
  '赛季制：赛季初是价格高峰，中后期断崖式下跌，囤货必亏。国际服与国服（降临）经济不互通。',
  '[{"name": "流放之路官方站", "url": "https://www.pathofexile.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 搬砖最火十大游戏（社区盘点）", "url": "https://2026banzhuanzuihuoshidayouxi.lol/", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='poe2'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-tli', (SELECT id FROM games WHERE code='tli'),
  'ARPG（赛季制）', 'PC端游',
  '[{"k": "通货", "d": "刷图产出通货"}, {"k": "材料", "d": "赛季机制材料"}, {"k": "代练", "d": "赛季开荒"}]', '[{"k": "通货", "d": "赛季制计价"}, {"k": "契灵/装备", "d": "高价品"}]',
  '灰烬', 'ember',
  '[{"name": "游戏内交易", "kind": "official", "url": "", "note": "官方交易渠道"}, {"name": "交易猫", "kind": "third_party", "url": "https://www.jiaoyimao.com/", "note": "需确认该游戏是否有页"}]',
  0.6, 1.2, '元/万灰烬', '示例值：赛季制价格波动大，实时值以游戏内为准', 1,
  900, 3000, '社区口径：赛季初单开日 50~80 元，中期 30~50 元',
  '赛季制：赛季初收益最高、随后回落。配置建议 1 主号 + 2 小号（社区口径）。',
  '[{"name": "火炬之光：无限官网", "url": "https://tli.xd.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 下半年搬砖游戏盘点", "url": "https://www.wz1580.com/6677.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='tli'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-mhxy', (SELECT id FROM games WHERE code='mhxy'),
  '回合制 MMORPG', 'PC端游',
  '[{"k": "打金", "d": "五开打图/活动产出"}, {"k": "账号", "d": "成品号（129/175 五开）"}, {"k": "代练", "d": "日常/活动代做"}]', '[{"k": "梦幻币", "d": "主流通货"}, {"k": "装备/宝宝", "d": "高价品"}, {"k": "成品号", "d": "一次性出售"}]',
  '梦幻币', 'mhbar',
  '[{"name": "藏宝阁", "kind": "official", "url": "https://cbg.163.com/", "note": "网易官方交易平台，账号/角色交易最稳"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "梦幻为老牌品类"}]',
  0.07, 0.1, '元/万梦幻币', '★ 2026-10-20 多源核实纠偏：旧值 1.0~1.6 元/万梦幻币 量级偏高（约 13~20 倍）。多源收敛于 1元≈10~13万梦幻币 → 1万梦幻币≈0.077~0.10元：docs/14 §1(藏宝阁 2026-10-19) 100元≈1000~1300万、guhive 2026 1元=11~12万、3dmplay 2026 秋 国子监 1元≈10.5~10.8万、idctop 3000万≈220~260元。⚠️ 搜狐 farming 文「3.3万换1块」为离群值（差 3~4 倍），不采信', 0,
  3000, 8000, '媒体口径：五开月入 3000~8000+（需先投入 3000~22000 元买号）',
  '★ 门槛最高：129 级五开约 3000 元、175 高质量五开 1.8~2.2 万元。经济系统 20 年未崩，但入场成本高，不适合零预算新手。',
  '[{"name": "梦幻西游官网", "url": "https://xyq.163.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 游戏搬砖排行榜（8 款实测）", "url": "https://h5detail.yiyouliao.com/rivers/newsfeed/1536235174142947329/ID3FS0ZF80CZOH3.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '运营 20 年、10 年金币购买力波动不超过 10%（媒体口径），是搬砖圈「铁饭碗」。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='mhxy'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-wow', (SELECT id FROM games WHERE code='wow'),
  'MMORPG', 'PC端游',
  '[{"k": "双采", "d": "采矿+采药刷原生材料"}, {"k": "代练", "d": "带新手刷升级副本/代打"}, {"k": "账号", "d": "稀有坐骑/成就号出售"}]', '[{"k": "金币", "d": "主流通货"}, {"k": "原材料", "d": "制造业需求稳定"}, {"k": "成品号", "d": "坐骑/成就号"}]',
  '金币', 'gold',
  '[{"name": "游戏内拍卖行", "kind": "official", "url": "", "note": "官方拍卖行（金币不可直接换 RMB）"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "魔兽金币页"}]',
  170, 600, '元/万金', '2026 下半年社区盘点：时光服 1 万金约 170 元，硬核服 1 万金超 600 元（服类型决定收益差 3 倍）', 0,
  1500, 6000, '社区口径：双采单号日 3 小时约 30~60 元；地心之战单角色日 200~400 元（媒体口径，需自验）',
  '★ 选服比努力重要：同服型不同服收益差可达 3 倍。金价常年稳定是最大优势，版本更新也不易砸手里。需要 1~2 天熟悉刷新点。',
  '[{"name": "魔兽世界官网", "url": "https://www.wowchina.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 下半年搬砖游戏盘点", "url": "https://www.wz1580.com/6677.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='wow'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-nh', (SELECT id FROM games WHERE code='nh'),
  'MMORPG（黄金服）', 'PC端游',
  '[{"k": "押镖", "d": "日常押镖"}, {"k": "采集/制造", "d": "庄园种植、采集制药"}, {"k": "副本", "d": "稀有道具"}, {"k": "代练", "d": "日常一条龙"}]', '[{"k": "铜钱", "d": "主流通货"}, {"k": "稀有道具/词条装备", "d": "极品词条单价高"}]',
  '铜钱', 'coin',
  '[{"name": "藏宝阁", "kind": "official", "url": "https://cbg.163.com/", "note": "网易官方"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "逆水寒页"}]',
  0.8, 1.4, '元/万铜钱', '示例值：黄金服为新体系、波动较大，实时值请实抓', 1,
  800, 5000, '媒体口径：兼职单号 800~1500；全职 5 号 3000~5000；36 号多开可达 10000+（含官方补贴，需自验）',
  '★ 新体系未经长期考验：官方「长青计划」补贴是否退坡、稀有道具价格能否撑住都不确定。优势是零门槛（月卡即可、35 级解锁交易）。',
  '[{"name": "逆水寒官网", "url": "https://n.163.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 游戏搬砖排行榜（8 款实测）", "url": "https://h5detail.yiyouliao.com/rivers/newsfeed/1536235174142947329/ID3FS0ZF80CZOH3.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='nh'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-jx3', (SELECT id FROM games WHERE code='jx3'),
  'MMORPG（武侠）', 'PC端游/互通',
  '[{"k": "挖宝", "d": "挖宝出古董"}, {"k": "材料", "d": "门派声望材料"}, {"k": "代练", "d": "团本/装备牌子代打"}]', '[{"k": "金币", "d": "主流通货"}, {"k": "古董/材料", "d": "挖宝产物"}, {"k": "装备牌子", "d": "赛季初价高"}]',
  '金币', 'gold',
  '[{"name": "游戏内交易行", "kind": "official", "url": "", "note": "官方交易行"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "剑网3 页"}]',
  10, 16, '元/万金', '★ 2026-10-20 多源核实纠偏：旧值 0.7~1.3 元/万金 量级偏低（约 10~20 倍）。多源收敛于 1元≈650~1000金 → 1万金≈10~16元：DD373 实盘(2026-09-20) 1元=654金、docs/14 §9(2026-10-18) 重制版 1元≈980金、jx3box 官方社区「1:8」即 10元=8000金(1万金≈12.5元)、搜狐 2026 860金=1元。⚠️ 缘起版本更贵（1元≈306金 → 1万金≈33元），版本/区服差异大', 0,
  800, 2500, '社区口径：单号日 2~3 小时稳定 20~50 元；熟手多开 4~5 号日 100+',
  '官方对批量刷金有风控，手动搬砖一般不会触发；提现走正规平台通常当天到账。⚠️ 原 www.jx3.com 已被博彩站劫持，官网请用 jx3.xoyo.com。',
  '[{"name": "剑网3 官网（西山居）", "url": "https://jx3.xoyo.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 稳定出金网游实测", "url": "https://www.game79.cn/archive/2026nhnwdcjdwyynxxslmkbzxmsctj", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='jx3'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-d4', (SELECT id FROM games WHERE code='d4'),
  'ARPG（赛季制）', 'PC/主机',
  '[{"k": "事件循环刷金", "d": "s14：开放世界事件点循环（碎峰者平原东部 6 事件点，10 分钟/趟约 80~120 万金/小时，零装备门槛）；凯基斯坦开箱+Boss 顺路（1 小时 80~100 万金）"}, {"k": "无底坑速刷", "d": "s14 改版后 1~20 层循环（8~12 分钟/趟，50 万+固定金+传奇/暗金，毕业角色 250 万+/小时）"}, {"k": "世界Boss混摸", "d": "每 30 分钟刷新，造成伤害即拿奖励，零成本攒金"}, {"k": "梦魇地牢", "d": "40~50 层短流程宝箱（150~200 万金/小时，顺带升级雕文/刷传奇）"}, {"k": "市场套利", "d": "开荒期低收高卖消耗品/材料/底材（一单数十万金，需懂供需）"}, {"k": "代练", "d": "赛季开荒/通行证代肝/巅峰代练"}, {"k": "账号", "d": "赛季号"}]', '[{"k": "金币", "d": "流通货币"}, {"k": "暗金/传奇", "d": "单件 120~180 元（媒体口径）"}, {"k": "符文/遗忘之魂/材料", "d": "单件 5~8 元（媒体口径）"}, {"k": "成品号", "d": "赛季号"}]',
  '金币', 'gold',
  '[{"name": "官方交易行", "kind": "official", "url": "", "note": "★ 媒体(3dmplay)称 2026 官方交易行提现通道已打通（支付宝/银行卡，24h），需自验"}, {"name": "第三方平台", "kind": "third_party", "url": "", "note": "暴雪用户协议限制 RMT，私下交易与第三方平台有封号风险"}]',
  0.4, 1.0, '元/万金', '示例值：D4 金币无稳定公开金价（随赛季通胀与玩家存量剧烈波动），实时值请实抓；★ 旧稿 0.4~1.0 元/万金 量级未必准，仅作量级参考', 1,
  800, 5000, '媒体口径（2026，多源）：零氪散人 30~80 元/天、副业 150~280 元/天（梦魇速刷+通行证代肝）；区间为量级参考，非承诺',
  '★ 暴雪风控 2.0：检测到自动打怪/拾取外挂 100% 永久封禁，散人也不要碰；★ 官方对 RMT 限制明确，账号与金币交易存在封号风险；赛季制导致赛季末价值快速衰减。',
  '[{"name": "暗黑破坏神4 官网", "url": "https://news.blizzard.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "s14 怎么刷金币（去秀手游·媒体）", "url": "http://www.quxiu.com:8080/news/2510811.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "s14 刷金币攻略（91单机·媒体）", "url": "https://www.91danji.com/soft/1481733.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 D4 搬砖变现/风控（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/experts/2026ahphs4bzytnzdslkxs3tbxwtlgl", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '赛季制 ARPG：赛季初收益最高、随后回落。金币购买力随赛季通胀快速稀释，囤金必亏。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='d4'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-dhxy2', (SELECT id FROM games WHERE code='dhxy2'),
  '回合制 MMORPG', 'PC端游',
  '[{"k": "五开刷日常", "d": "五环、客栈、200 环、大雁塔、孤竹城、秘境降妖、定心除魔、押镖（一组 3 小时约 400 万大话币/周保底）"}, {"k": "卖游戏币", "d": "日常/副本产出的大话币攒够额度挂藏宝阁出售（老区金价稳）"}, {"k": "卖道具材料", "d": "补天、超级金柳露、仙器碎片、星魂、天赋材料"}, {"k": "职业系统", "d": "种植/畜牧/采矿挂机产出原料（25% 系统回收）"}, {"k": "倒卖装备召唤兽", "d": "低买高卖装备/召唤兽"}, {"k": "账号", "d": "养号变现（搬半年到一年卖号常能回本）"}]', '[{"k": "大话币", "d": "主流通货"}, {"k": "装备/宝宝", "d": "高价品"}, {"k": "补天/仙器碎片", "d": "稀缺道具溢价高"}]',
  '大话币', 'dhb',
  '[{"name": "藏宝阁", "kind": "official", "url": "https://cbg.163.com/", "note": "网易官方；★ 所有交易走官方藏宝阁，无私下被骗风险，变现顺畅"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "大话西游2 页"}]',
  0.02, 0.03, '元/万大话币', '★ 2026-10-20 多源核实纠偏：旧值 0.9~1.5 元/万大话币 量级严重偏高（约 35~60 倍）。媒体(3dmplay/慈云游戏网 2026 调研)报老区藏宝阁 100 元≈3800~4200 万大话币 → 1 万大话币≈0.024~0.026 元；汇率稳定近 8 年（浮动<5%）', 1,
  800, 6000, '媒体口径（2026，多源）：五开月 4000~6000 元（4 组 2 转 140 级、4 小时/天）；调研 1500~4000 元（68% 五开玩家区间）；新区前 2 月 800~1200 元；零氪 300~500 万大话币/天≈10~15 元/天。区间为量级参考',
  '老牌回合制，经济稳定（汇率 8 年浮动<5%）但门槛在于练度/多开投入；★ 手动五开官方允许，脚本第 7 代行为检测 24h 内必封（号上物资点卡全没）；藏宝阁提现规则与手续费注意。',
  '[{"name": "大话西游2 官网", "url": "https://xy2.163.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 新大话西游2 适配度实测（guhive·媒体）", "url": "https://www.guhive.com/veteran-talk/2026nxdhxy2hwmlkbzqhdspdsc", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 五开搬砖入门（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/264894.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "大话西游2 要点卡/赚点卡（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/qa/dhxy2ydkmyhwjjm2026zxsfjzylkzdkscmd", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '经济系统稳定近 20 年、大话币对人民币汇率为圈内最稳之一，是搬砖圈「铁饭碗」；手动五开正常玩法，切忌脚本。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='dhxy2'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-tx3', (SELECT id FROM games WHERE code='tx3'),
  'MMORPG（国风）', 'PC端游',
  '[{"k": "多开日常流", "d": "1 主号+2 辅号刷宝鉴任务/三仙六魔/大荒奇石（金币主来源）"}, {"k": "副本材料倒卖", "d": "高级副本稀有材料（九天雷鸣/逆天之愿）低买高卖"}, {"k": "生活技能", "d": "制甲/锻造（带特技装备）/挖矿/采药"}, {"k": "周末活动", "d": "流光城/梦境（金币+稀有道具产出高峰）"}, {"k": "元魂珠", "d": "蜃气珠刷东海余韵/轻功秘籍、竹木珠采集（月收益+47%）"}, {"k": "王朝军资", "d": "多开刷 10 人团本/天梯，军资挂寄售换金币（变现率 85%+）"}, {"k": "代练", "d": "副本/成就代打"}]', '[{"k": "金币", "d": "主流通货"}, {"k": "稀有材料/装备", "d": "随版本波动"}, {"k": "军资", "d": "可挂寄售变现"}]',
  '金币', 'gold',
  '[{"name": "藏宝阁", "kind": "official", "url": "https://cbg.163.com/", "note": "网易官方"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "天下3 页"}]',
  0.6, 1.2, '元/万金', '示例值：天下3 金价长期稳定（18 年常青，物价十几年未崩），但无公开实时报价，实时值以藏宝阁为准', 1,
  300, 3000, '媒体口径：毕业翎羽单角色 3h/天 月入 200~300 元（多开翻倍）；刷军资搬砖玩家月 2000~3000 元（3dmplay 2026 夏）；区间为量级参考',
  '新手门槛高、玩法杂，没老玩家带难上手；官方对批量刷金有风控，手动搬砖一般不触发；提现走藏宝阁最稳。',
  '[{"name": "天下3 官网", "url": "https://tx3.163.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 天下3 军资搬砖（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/259766.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 天下3 日入万金搬砖攻略（guhive·媒体）", "url": "https://www.guhive.com/bounty-wall/2026tx3qrwlxpdmxxzybklwjjjpzslhz", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='tx3'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-msg', (SELECT id FROM games WHERE code='msg'),
  '横版 MMORPG（国际服 GMS）', 'PC端游',
  '[{"k": "刷怪/BOSS", "d": "刷怪与 BOSS 产枫币"}, {"k": "联盟每日", "d": "150 级+ 角色做联盟每日（创世结晶碎片挂交易行，单角色日≈200 万枫币）"}, {"k": "周常副本", "d": "普通阿卡伊勒/希拉/扎昆（可交易道具，野队门槛低）"}, {"k": "材料", "d": "核心宝石/咒语痕迹/纯白卷轴挂拍卖行"}, {"k": "账号", "d": "练度号（6 个搬砖角色轮转）"}]', '[{"k": "枫币", "d": "主流通货"}, {"k": "创世结晶碎片", "d": "版本材料高价"}, {"k": "装备/卷轴", "d": "高价品"}]',
  '枫币', 'meso',
  '[{"name": "第三方交易平台", "kind": "third_party", "url": "", "note": "国际服交易需自行甄别平台资质（PlayerAuctions 等）"}, {"name": "Nexon 官方", "kind": "official", "url": "https://www.nexon.com/maplestory/news", "note": "官方新闻（不提供交易）"}]',
  2.5, 3.0, '元/亿枫币', '★ 2026-10-20 单位与量级纠偏：旧值 0.4~1.2 元/万枫币 单位错配（市场以亿计）。PlayerAuctions 2026-10-07 实时追踪：4000M 枫币=$15.18 → 1 亿枫币≈$0.38≈¥2.7（波动 2.5~3.0）', 0,
  400, 1500, '媒体口径（guhive 2026-07）：6 个搬砖角色日产≈1200 万枫币≈40 元（覆盖月卡）；单号零散更低，多号放大',
  '★ GMS 需全英文、禁汉化（打汉化可能被封号），门槛高导致目前不怎么卷；跨区支付/语言/风控；Nexon 对 RMT 有明确处罚条款。创世之境版本。',
  '[{"name": "MapleStory 官方新闻", "url": "https://www.nexon.com/maplestory/news", "type": "official", "checked_at": "2026-10-20"}, {"name": "MapleStory Global Mesos Price Tracker 2026（PlayerAuctions·第三方追踪）", "url": "https://www.playerauctions.com/market-price-tracker/maple-story/", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 暑期 GMS 搬砖路线（guhive·媒体）", "url": "https://www.guhive.com/bounty-wall/cxkqcmxd2026sqbzgllkd3tzcszbclzdkx", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='msg'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-mscw', (SELECT id FROM games WHERE code='mscw'),
  '横版 MMORPG（经典世界 CW）', 'PC端游',
  '[{"k": "周常副本", "d": "鲁塔比斯四傻/扎昆/黑龙/希拉（水晶币/灵魂碎片/低概率可交易装备）"}, {"k": "联盟/Link", "d": "练 Link（恶女/黑骑/阴阳师等）与联盟币换经验券/纯白卷轴放大收益"}, {"k": "材料", "d": "核心宝石/咒语痕迹/可疑附加方块/纯白卷轴挂拍卖行"}, {"k": "航海/次元图书馆", "d": "版本补贴稳定金币"}, {"k": "账号", "d": "练度号"}]', '[{"k": "枫币", "d": "主流通货"}, {"k": "可交易核心宝石", "d": "高价品"}, {"k": "稀有装备", "d": "高价品"}]',
  '枫币', 'meso',
  '[{"name": "第三方交易平台", "kind": "third_party", "url": "", "note": "需自行甄别（藏宝阁无此版本，走第三方）"}, {"name": "Nexon 官方", "kind": "official", "url": "https://www.nexon.com/", "note": "官方站"}]',
  5, 11, '元/万枫币', '★ 2026-10-20 二次订正（单位改回按「万」计）：经典世界/国际服为新开服、枫币稀缺，市场按万计价。DD373 实盘(2026-10-16 国际服/北美NA) 1万金=5.46元；wz1580 2026-10-20 经典世界实测 1万金≈8~10元（开服曾 40 元→30→20→快速崩盘中）。⚠️ 崩盘极快，实时以当日实抓为准；与 GMS 成熟服(1万金≈0.0003元)、国服怀旧服(≈0.06元) 不是同一量级，勿混用', 0,
  200, 1200, '媒体口径（18183 2026-08）：平民单角色周常一圈约 20 分钟产 3.2~4.5 亿枫币≈80~120 元/月（15 分钟/天）；多号/多时间放大',
  '★ CW 为独立经济体系（与 GMS 不互通）；刚开服币值波动极大（开服 1 万金币≈40 元→跌至 8~10 元）；官方对多开与 RMT 有规定。',
  '[{"name": "Nexon 官方站", "url": "https://www.nexon.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026-08 冒险岛平民搬砖指南（18183·媒体）", "url": "https://www.18183.hl.cn/collectibles/2026n8ymxdpmbzzn15fzwkzfbd8gxqmd", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 冒险岛打工选服（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/mxdsf-faq/2026mxddgxsmfsygbbbzqdbkznqzl", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='mscw'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-wowf', (SELECT id FROM games WHERE code='wowf'),
  'MMORPG（怀旧服）', 'PC端游',
  '[{"k": "双采", "d": "采矿+采药（德鲁伊/骑士飞行形态最优，效率 +30%）；WLK 风暴峭壁/冰冠冰川泰坦神铁、冰莲花"}, {"k": "带刷", "d": "法师带刷 STSM 后门（20~25 金/人·趟）；猎人/贼单刷厄运贡品（180~220 金/小时）；术士单刷法力陵墓（TBC 日均 1.2~1.8 万金）"}, {"k": "金团/带本", "d": "ICC 普通团每人分红 5000+ 金；稀有坐骑/橙武碎片分红翻 3~5 倍"}, {"k": "代练", "d": "大秘境带躺、稀有坐骑/角斗士龙代刷代打（无敌/飞机头 300~500 元/次）"}, {"k": "拍卖行倒爷", "d": "周一周二低价扫材料、周末团本期高价抛（ROI 高但需版本理解）"}, {"k": "日常任务", "d": "CTM 日常+双采（1 小时 500~900 金）"}]', '[{"k": "金币", "d": "主流通货"}, {"k": "原材料", "d": "泰坦神铁/冰莲花/源质矿等"}, {"k": "成品号/坐骑", "d": "稀有坐骑、成就号"}]',
  '金币', 'gold',
  '[{"name": "游戏内拍卖行", "kind": "official", "url": "", "note": "官方拍卖行；★ 国服怀旧服走官方时光徽章通道最稳（90% 封号风险来自私下交易）"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "魔兽相关页"}]',
  150, 280, '元/万金', '★ 2026-10-20 多源核实纠偏：旧值 150~500 元/万金 上限偏高。怀旧服金价随年代跳水：60 服 1 金≈0.012 元、永久 70/TBC≈0.026 元（流动性差）、WLK（当前国服）≈0.017~0.021 元（8~9 万金=1 张时光徽章）、正式服≈0.021~0.024 元。即 1 万金≈120~280 元。服类型/年代决定价格，实时以时光徽章为准', 1,
  1000, 5000, '媒体口径（2026，多源）：WLK ICC 期带本/双采单号日 100~170 元（带本日入 5000~10000 金）、休闲双采日 30~80 元；区间为量级参考',
  '★ 选服比努力重要：同服型不同服收益差可达 3 倍。★ 暴雪封号潮：Warden 检测外挂/脚本，裸连 vs 环境隔离存活率差 73%（媒体监测）；走官方时光徽章通道最稳。金价常年稳定是最大优势。',
  '[{"name": "魔兽世界官网", "url": "https://www.wowchina.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "怀旧服怎么赚金币快（今日头条·社区）", "url": "https://www.toutiao.com/a1873664642147332", "type": "media", "checked_at": "2026-10-20"}, {"name": "怀旧服金价参考表（开方游戏·媒体）", "url": "http://www.kaifangcha.com/wow/42950.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 魔兽双服赚钱门道（guhive·媒体）", "url": "https://www.guhive.com/bounty-wall/2026mssjsfzqmdpdlkynyrsqdlmljkpm", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '怀旧服经济随版本/年代剧烈波动：60 服金价最稳、WLK 落袋最多、CTM 开服首月暴利但中期崩盘快。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='wowf'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-ro3', (SELECT id FROM games WHERE code='ro3'),
  'MMORPG（RO 第三代·国服首测）', 'PC端游（限号删档测试）',
  '[{"k": "挂机刷怪", "d": "31 级开自动战斗/24h 挂机（高倍模式每日 1 小时）；打 BOSS 有排名/参与/首刀/尾刀奖励"}, {"k": "MVP/mini Boss", "d": "每日野外 5 次 MVP + 10 次 mini（掉落+排名）"}, {"k": "卡片系统", "d": "蓝色以上卡片可交易、BOSS 红卡价值极高（核心搬砖点）"}, {"k": "生活采集", "d": "野外/生活材料摆摊（城镇+野外均可）"}, {"k": "副本竞拍", "d": "副本装备图纸/制作（品质随机）"}, {"k": "公会押镖", "d": "跑商产银币"}]', '[{"k": "Z币", "d": "交易行主流流通货币"}, {"k": "卡片/红卡", "d": "高价品"}, {"k": "副本装备", "d": "已鉴定无上限可交易"}]',
  'Z币（银币）', 'zeny',
  '[{"name": "游戏内交易行+摆摊", "kind": "official", "url": "", "note": "官方交易行（未鉴定装备有限价、已鉴定装备上限 99 亿）+ 野外/城镇摆摊"}, {"name": "第三方平台", "kind": "third_party", "url": "", "note": "公测后线下兑换比例/封号尺度待官方明确，需自行甄别"}]',
  0.5, 1.2, '元/万Zeny', '示例值：RO3 为 2026-08 国服首测删档新游，暂无公开稳定金价（双币制：Z 币流通、铸币仅自耗）；公测兑换比例待定，实时以公测后为准', 1,
  300, 1500, '媒体口径（2026-08 首测）：删档期产出靠副本/组队，独狼不友好、收益上限取决于固定队；单号基准参考同期其他砖约 160~180 元/月（非全自动）；区间为量级参考，公测后需重核',
  '★ 新游(2026-08 国服首测删档)：产出靠副本机制、独狼不友好、需固定队；限价机制（未鉴定装备限价、卡片自由定价）；公测兑换比例/封号尺度未定；不宜作为主项目，等公测再决策。',
  '[{"name": "仙境传说3 官方（B站游戏代理）", "url": "https://www.biligame.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "RO3 首测搬砖报告（什么值得买·社区）", "url": "https://post.smzdm.com/p/a5rdrq2l/", "type": "media", "checked_at": "2026-10-20"}, {"name": "首日初见 RO3（17173·媒体）", "url": "https://news.17173.com/content/08282026/133036103.shtml", "type": "media", "checked_at": "2026-10-20"}, {"name": "9 月搬砖游戏推荐含 RO3（今日头条·社区）", "url": "https://m.toutiao.com/article/7679067783572767266", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='ro3'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-lom', (SELECT id FROM games WHERE code='lom'),
  'MMORPG（开放世界）', 'PC端游',
  '[{"k": "材料", "d": "采集与副本材料"}, {"k": "代练", "d": "开荒/成就代打"}]', '[{"k": "材料", "d": "视版本开放的交易内容而定"}]',
  '（官方未公布通货）', '',
  '[{"name": "游戏内交易", "kind": "official", "url": "", "note": "以官方开放口径为准"}]',
  NULL, NULL, '', '未采集：官方未公布统一流通货币与公开报价，故不给区间（诚实留空）', 1,
  NULL, NULL, '未采集：无可靠公开口径，不给区间',
  '★ 社区口径提示：诡秘之主「窗口期约 2 天」，热度衰退极快，搬砖信息全部标注 ai_unverified，不宜作为主项目。',
  '[{"name": "诡秘之主官网", "url": "https://lom.qq.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 下半年搬砖游戏盘点", "url": "https://www.wz1580.com/6677.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '官方未公布通货的字段一律留空（产品红线：不编造）。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='lom'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-bdo', (SELECT id FROM games WHERE code='bdo'),
  'MMORPG（沙盒）', 'PC端游',
  '[{"k": "刷怪搬砖", "d": "56 级觉醒后废弃矿山→Mediah 流浪盗贼据点（约 2000 万银币/小时）；熟练后瓦伦西亚沙漠（约 3500 万/小时）；带满宠物 +30% 效率"}, {"k": "生活搬砖", "d": "炼金/料理：满熟练灵药约 12 万银币/瓶，8 小时约 3000 瓶→纯赚约 2 亿银币（比刷怪稳定）"}, {"k": "自动钓鱼", "d": "挂网自动钓鱼攒银币"}, {"k": "每日/周常", "d": "拉拉的伟da发现与面包→暗影碎片→摩诺斯饰品；贡品捐献；讨伐/古代遗迹；亚特鲁的试炼；勇猛之地"}, {"k": "账号", "d": "练度号"}]', '[{"k": "银币", "d": "主流通货"}, {"k": "加工品/装备", "d": "高价品"}, {"k": "摩诺斯饰品", "d": "暗影碎片加工高价品"}, {"k": "交易所物资", "d": "生活产出挂交易所"}]',
  '银币', 'silver',
  '[{"name": "游戏内交易所", "kind": "official", "url": "", "note": "官方交易所；★ 国服支持银币兑换珍珠（充值货币），珍珠购可交易时装/宠物再挂交易所变现"}, {"name": "私下交易", "kind": "third_party", "url": "", "note": "需自行甄别，注意违反官方交易规则被封号风险"}]',
  0.001, 0.0015, '元/万银币', '★ 2026-10-20 多源核实纠偏：旧值 0.5~1.1 元/万银币 量级严重偏高（约 400~900 倍）。媒体(3dmplay)报 2026-07 国服汇率 1 亿银币≈12 元 → 1 万银币≈0.0012 元。波动大，实时以游戏内为准', 1,
  1500, 6000, '媒体口径（2026-07，国服）：成熟搬砖党一天 8 小时 150~200 元；区间为量级参考，非承诺',
  '生活玩法（加工/贸易）需要较长时间养成贡献度；周期重置为周四 00:00（官方原文规则 cr-bdo-weekly）。★ 变现走官方交易所/珍珠体系最稳，私下交易违反官方规则有封号风险。',
  '[{"name": "黑色沙漠官网", "url": "https://bdo.qq.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 黑色沙漠入坑/搬砖/PVP（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/firstimpression/2026hssmrkbkkfsjmmoxzybzpvpsz3gywl", "type": "media", "checked_at": "2026-10-20"}, {"name": "黑色沙漠赚钱篇（台服官方 Wiki）", "url": "https://www.tw.playblackdesert.com/Wiki/Default?wikiNo=593", "type": "official", "checked_at": "2026-10-20"}]', '2026-10-20', '开放世界沙盒：刷怪/生活双线，生活（炼金/料理/贸易）需长期养成贡献度，但比刷怪稳定。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='bdo'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-la', (SELECT id FROM games WHERE code='la'),
  'MMORPG（动作）', 'PC端游',
  '[{"k": "混沌副本", "d": "545 装等进，每日魔方发 3 票、箱奖 400~500 金（分 3 阶段，单场 <3 分钟）"}, {"k": "每日/周常委托", "d": "每日委托 + 周常本产金与材料"}, {"k": "生活技能", "d": "植物采集（有概率出白金场门票）"}, {"k": "材料倒卖", "d": "铭刻书/材料/装备图纸挂交易行"}, {"k": "代练", "d": "团本代打/装备打分"}]', '[{"k": "金币", "d": "主流通货"}, {"k": "铭刻书/材料", "d": "可交易高价品"}, {"k": "白金场门票", "d": "生活产出稀有门票"}]',
  '金币', 'gold',
  '[{"name": "游戏内交易行", "kind": "official", "url": "", "note": "官方交易行；金币不可直接换 RMB，变现走第三方有封号风险"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "命运方舟页"}]',
  0.009, 0.012, '元/万金', '★ 2026-10-20 二次订正：初稿误信搜狐/guhive farming 文「6500 金币=100 元」量级严重偏高（约万倍级偏差）。实际国服实时交易平台(7881 2026-10-19 跨一~跨七)报 0.0102~0.0114 元/万金（1 元≈89~96 万金）；与 docs/14 §16 欧服 $48~49/2000K(≈1.75 元/万金) 同属「每万金几分钱」量级。旧值 0.6~1.2 元/万金 亦为示例占位、偏离实测', 0,
  300, 1200, '媒体口径（2026）：单号每日 2~3 小时日常+副本，月入 300~1200 元（guhive 零氪月 300~500；Q3 榜单 300~1200）',
  '★ 官方打击工作室：同 IP 登录账号≤3 个、禁用同步器多开（判定工作室封号清金）。★ 周重置锚点是周三 06:00（不是周一）——按周一排周程会错两天。2026-01-28 五个老系统已下架，老攻略失效。国际服（美/欧/韩）汇率差更大但更吃英文+加速器。',
  '[{"name": "命运方舟官网", "url": "https://la.qq.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 最适合打金搬砖端游榜（搜狐游戏·媒体）", "url": "https://wtr26@game.sohu.com/a/1071312119_121870549", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026-07 命运方舟新赛季搬砖（guhive·媒体）", "url": "https://www.guhive.com/rumors-chat/2026n7ymyfzglgwyzqyxsjbzzytzqznlkngsdytd/", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='la'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-cs2', (SELECT id FROM games WHERE code='cs2'),
  'FPS（竞技）', 'Steam',
  '[{"k": "周掉落", "d": "★ 唯一稳定路径：Prime 账号每周升 1 级领一次「补给包裹」（4 选 2），多数人选武器箱+皮肤"}, {"k": "规模化", "d": "★ 收益全靠账号数量堆：单号每周只能领 1 次，所以必须多号轮转"}, {"k": "倒卖", "d": "低买高卖（属投机，不是搬砖，需懂市场且占用本金）"}]', '[{"k": "武器箱", "d": "★ 流动性最好、最建议选的一项，均价约 $1.7/个"}, {"k": "武器皮肤", "d": "多数几分钱，极少数可到数十至数百美元"}, {"k": "贴纸/喷漆", "d": "次主流，价值低"}]',
  '皮肤 / Steam 钱包余额', 'skin',
  '[{"name": "Steam 社区市场", "kind": "steam", "url": "https://steamcommunity.com/market/", "note": "Valve 官方，手续费约 5%+10%，**只进 Steam 钱包、不能提现到银行卡**"}, {"name": "第三方饰品站/交易商", "kind": "third_party", "url": "", "note": "要换现金只能走这里（Buff/C5/Skinport 等），存在被骗与封号风险"}]',
  3, 15, '元/个（武器箱）', '2026 年多家攻略站与 farming 社区一致口径：补给包裹里武器箱均价约 $1.7（¥12 上下），普通皮肤多在 $0.03~0.5；具体以 Steam 市场实时价为准', 0,
  15, 60, '★【单号口径】1 个 Prime 账号周掉落均值 $0.5~2 → 月约 ¥15~60。**规模化才谈得上收益**：100 号月约 $600（¥4000 量级），但账号成本 $15~17/个（100 号约 ¥1.1 万），回本 2.5~3.5 个月',
  '★ 三条硬约束：① **单号产出极低**（月十几元），不要指望一个号赚钱；② **Valve 明确不允许自动化 farming**（bot 挂机），被查到会封号；③ **Steam 钱包余额不能提现**，换现金必须走第三方，风险显著更高。另外有 7 天交易冷却影响周转，开箱是负期望行为、不要靠开箱搬砖。',
  '[{"name": "CS2 每周掉落 farming 收益测算（社区）", "url": "https://noobs2pro.com/?p=17292", "type": "community", "checked_at": "2026-10-20"}, {"name": "CS2 farm 规模与回本周期测算（社区）", "url": "https://csfarm.pro/guides/kak-sozdat-fermu-cs2", "type": "community", "checked_at": "2026-10-20"}, {"name": "Steam 社区市场（官方平台）", "url": "https://steamcommunity.com/market/", "type": "platform", "checked_at": "2026-10-20"}]', '2026-10-20', '⚠️ 此前版本把「Steam 有市场」误当成「能搬砖」，且月收益写成了 300~3000 元（那是规模化后的量级）。v4.90.1 已按真实单号产出改正，并补上 Prime 门槛与封号风险。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='cs2'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-wf', (SELECT id FROM games WHERE code='wf'),
  '第三人称刷宝射击', 'Steam',
  '[{"k": "刷 Prime", "d": "刷遗迹出 Prime 部件出售"}, {"k": "Mod", "d": "高价值 Mod 交易"}, {"k": "代练", "d": "开荒/段位代打"}]', '[{"k": "Prime 部件/套装", "d": "主流交易品"}, {"k": "稀有 Mod", "d": "高价品"}, {"k": "白金", "d": "流通货币"}]',
  '白金', 'plat',
  '[{"name": "warframe.market", "kind": "community", "url": "https://warframe.market/", "note": "社区询价/撮合主力站"}, {"name": "Steam 社区市场", "kind": "steam", "url": "https://steamcommunity.com/market/", "note": "部分可交易外观"}]',
  0.05, 500, '元/件', '示例量级：白金与部件价格随版本与 Prime 轮换波动，实时值请在 warframe.market 查询', 1,
  400, 2000, '区间为量级参考，非承诺',
  'Prime 部件价格随「入库/出库」周期剧烈波动，新 Prime 刚出时最贵。交易必须在游戏内完成，站外交易有被骗风险。',
  '[{"name": "Warframe 官网", "url": "https://www.warframe.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "warframe.market（社区）", "url": "https://warframe.market/", "type": "community", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='wf'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-yy16', (SELECT id FROM games WHERE code='yy16'),
  '开放世界武侠 ARPG', 'PC/移动端',
  '[{"k": "体力做货", "d": "450 体力/天 做商品卖销金窟"}, {"k": "采集", "d": "采集材料"}, {"k": "代练", "d": "副本/成就代打"}]', '[{"k": "宝钱", "d": "销金窟流通货币"}, {"k": "商品/材料", "d": "体力产出物"}]',
  '宝钱', 'baoqian',
  '[{"name": "销金窟", "kind": "official", "url": "", "note": "官方交易渠道"}, {"name": "藏宝阁", "kind": "official", "url": "https://cbg.163.com/", "note": "网易官方账号/角色交易"}]',
  0.5, 1.2, '元/万宝钱', '示例值：销金窟价格随供需浮动，实时值以游戏内为准', 1,
  600, 2000, '社区口径：体力做货一周净约 79 万宝钱（前提：加入青溪门派）',
  '社区口径：销金窟路线**必须加入青溪门派**才能跑通；体力上限 450/天 决定收益天花板。新游经济体系未长期验证。',
  '[{"name": "燕云十六声官网", "url": "https://yy16.163.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 下半年搬砖游戏盘点", "url": "https://www.wz1580.com/6677.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='yy16'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-dnd', (SELECT id FROM games WHERE code='dnd'),
  'Extraction 地牢（中世纪）', 'PC端游',
  '[{"k": "刷装备", "d": "下副本带出装备出售"}, {"k": "材料", "d": "副本材料"}, {"k": "代练", "d": "带新手/代打"}]', '[{"k": "蓝装", "d": "社区口径单件 10~20 元"}, {"k": "橙装/极品紫装", "d": "社区口径单件 500 元+"}, {"k": "金币", "d": "流通货币"}]',
  '金币', 'gold',
  '[{"name": "游戏内交易", "kind": "official", "url": "", "note": "装备道具自由交易"}, {"name": "第三方平台", "kind": "third_party", "url": "", "note": "需自行甄别"}]',
  10, 500, '元/件', '2026 年中媒体盘点：蓝装单件 10~20 元，橙装/极品紫装单件普遍 500 元+（媒体口径，非官方报价）', 0,
  800, 4000, '社区口径：出货极品可一次赚回半个月生活费，但完全看运气，不可预期',
  '★ 收益高度随机（看副本出货），不适合作为稳定现金流。门槛是必须熟悉副本机制与撤离路线，新手死亡率极高。',
  '[{"name": "2026 年中热门网游盘点（媒体）", "url": "https://www.3dmplay.com.cn/trends/2026nzrmwypxbzqpdlkbzsjdfbzmx", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '2026-06 国服公测（媒体口径）；官方站域名未核实前不写死，见来源链接。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='dnd'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-tlbb', (SELECT id FROM games WHERE code='tlbb'),
  'MMORPG（武侠）', 'PC端游',
  '[{"k": "惩凶打图", "d": "30 级起，稳定日常"}, {"k": "跑商", "d": "40 级起，需多号协同"}, {"k": "账号", "d": "练度号"}]', '[{"k": "金币", "d": "主流通货"}, {"k": "珍兽/装备", "d": "高价品"}]',
  '金币', 'gold',
  '[{"name": "游戏内摆摊", "kind": "official", "url": "", "note": "摆摊交易"}, {"name": "交易猫", "kind": "third_party", "url": "https://www.jiaoyimao.com/", "note": "账号类交易"}]',
  0.6, 1.3, '元/万金', '示例值：老区/新区差异大，实时值请实抓', 1,
  800, 2500, '社区口径：1 主 4 小配置；零氪优先奶妈/肉盾门派',
  '★ 别碰高投入的输出门派（社区口径）。多号协同是收益前提，也就意味着多开风险自担。',
  '[{"name": "2026 年中热门网游盘点（媒体）", "url": "https://www.3dmplay.com.cn/trends/2026nzrmwypxbzqpdlkbzsjdfbzmx", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 下半年搬砖游戏盘点", "url": "https://www.wz1580.com/6677.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='tlbb'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-eve', (SELECT id FROM games WHERE code='eve'),
  '太空沙盒 MMORPG', 'PC端游',
  '[{"k": "行星开发", "d": "低门槛被动产出"}, {"k": "跑商", "d": "星际贸易"}, {"k": "团战", "d": "打团战/刷异常"}]', '[{"k": "ISK", "d": "主流通货"}, {"k": "PLEX（月卡）", "d": "ISK 与月卡挂钩"}, {"k": "舰船/装备", "d": "高价品"}]',
  'ISK', 'isk',
  '[{"name": "游戏内市场", "kind": "official", "url": "", "note": "官方市场"}, {"name": "藏宝阁", "kind": "official", "url": "https://cbg.163.com/", "note": "网易官方账号交易"}]',
  0.02, 0.06, '元/百万ISK', '示例值：ISK 与 PLEX（月卡，官方 ISK↔游戏时长兑换机制）挂钩、随供需浮动，实时值请实抓', 1,
  1500, 6000, '媒体口径：零氪注册 7 天解锁权限，单号日 1 小时行星开发约 2000 元/月（偏乐观，需自验）；跑商/团战可翻 3~5 倍。另有媒体称「零氪 38% 月均超 100 万亿 ISK」——该数字跨度极大、来源单一且存疑，未采纳为收益依据',
  '★ 长线项目：需要数周养成与大量前置知识，短期看不到收益。舰船损失是真实亏损（PVP 风险自担）。',
  '[{"name": "EVE 晨曦官网（网易运营）", "url": "https://evepc.163.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 年中热门网游盘点（媒体）", "url": "https://www.3dmplay.com.cn/trends/2026nzrmwypxbzqpdlkbzsjdfbzmx", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 网游搬砖指南（guhive·媒体，含 EVE 100万亿ISK 存疑数据）", "url": "https://www.guhive.com/", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '2026-07「星核版本」降低了行星开发与跑商门槛（媒体口径）。端游国服 Serenity（晨曦）由网易运营，官网 evepc.163.com 有 2026-07 官方公告，确认仍在运营。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='eve'));

INSERT INTO game_brick_profiles
  (uuid, game_id, genre, platform_os, methods_json, outputs_json,
   currency_name, currency_code, platforms_json,
   price_low, price_high, price_unit, price_basis, price_is_example,
   monthly_low, monthly_high, monthly_basis,
   risk_note, sources_json, data_updated_at, note, created_at, updated_at)
SELECT 'bp-df', (SELECT id FROM games WHERE code='df'),
  'FPS（撤离/摸金）', 'PC/移动端',
  '[{"k": "跑刀摸金", "d": "★ 零成本起号：只带刀进「烽火地带」，搜高价值物资后撤离，死了最多损失时间"}, {"k": "交易行倒货", "d": "军需处低价换高级弹/耗材 → 晚间玩家高峰挂售，溢价 30%+，不用进图"}, {"k": "刷精密零件", "d": "全面战场（32v32）组队打坦克/直升机掉零件，人均约 150 万/局"}, {"k": "护航代肝", "d": "带老板过图 40~80 元/小时，或代刷哈夫币（技术型，天花板最高）"}]', '[{"k": "哈夫币", "d": "主流通货，交易行出货"}, {"k": "金条/显卡/钥匙卡", "d": "硬通货，单件可到数十至数百元"}, {"k": "精密零件", "d": "约 50 万哈夫币/个"}, {"k": "高级弹/医疗包", "d": "倒货标的"}]',
  '哈夫币', 'hafu',
  '[{"name": "游戏内交易行", "kind": "official", "url": "", "note": "官方交易渠道，扣手续费，最稳但只到哈夫币"}, {"name": "闲鱼/代售平台", "kind": "third_party", "url": "", "note": "哈夫币换现金主要走这里（媒体口径约 1:13~1:17），注意防骗"}]',
  20, 30, '元/千万哈夫币', '2026 年搜狐游戏、今日头条及多家攻略站一致口径：1000 万哈夫币 ≈ 20~30 元（随行情浮动，非官方报价）', 0,
  1500, 5000, '媒体/社区口径：新手跑刀日 100~200 元、倒货日 200~300 元，此处按每周玩 5 天、保守折算为月 1500~5000；技术型做护航/代肝可更高',
  '★ 三条硬约束：① **无官方人民币出口** —— 交易行只到哈夫币，换现金必须走闲鱼/代售等第三方，有被骗与被判违规交易的风险；② **撤离失败则这趟白干**（物资全丢，这是摸金模式的固有风险）；③ 腾讯对脚本与工作室打击严格，外挂必封。另：物价随赛季波动，赛季初/活动期溢价最高。',
  '[{"name": "2026 年 5 个正规游戏变现平台（搜狐游戏·媒体）", "url": "https://game.sohu.com/a/1080118750_122282806", "type": "media", "checked_at": "2026-10-20"}, {"name": "三角洲行动搬砖玩法与变现渠道（今日头条·社区）", "url": "https://www.toutiao.com/a7616861134079754795", "type": "community", "checked_at": "2026-10-20"}, {"name": "跑刀流收益与路线实测（攻略站·媒体）", "url": "https://www.huisensy.com/hszx06/64134.html", "type": "media", "checked_at": "2026-10-20"}]', '2026-10-20', '收录依据：三个相互独立的来源对「跑刀摸金 → 哈夫币 → 交易行 → 第三方换现金」这条闭环的描述一致，且给出了可核对的单价（1000 万哈夫币 ≈ 20~30 元）。',
  strftime('%s','now')*1000, strftime('%s','now')*1000
 WHERE NOT EXISTS (SELECT 1 FROM game_brick_profiles WHERE game_id=(SELECT id FROM games WHERE code='df'));

-- 一·乙、时间戳纠错（★ 守卫式：只修 created_at=0 的历史坏行，幂等）
--    成因：生成 SQL 时 strftime('%s') 被多套了一层 % 格式化，变成 strftime('%%s')，
--    SQLite 把它解释成字面「%s」而不是秒数，*1000 后得 0。
UPDATE game_brick_profiles SET created_at=strftime('%s','now')*1000, updated_at=strftime('%s','now')*1000 WHERE created_at=0;

-- 一·补、v4.90.1 数据纠错（★ 守卫式 UPDATE：只在值仍是旧错值时才刷）
--    守卫条件写死旧值特征 → ① 幂等，刷完就不再命中；
--    ② 不覆盖用户：你自己改过的值（已不是错值）不会被回退；
--    ③ 可审计：条件里的旧值就是一份「原来错成什么样」的记录。
--    cs2：v4.90.1 收益口径纠错：原值把「100 号规模化」的量级当成单号写给，且没写 Prime 门槛与封号风险；真实单号月产是 ¥15~60
UPDATE game_brick_profiles SET
  genre='FPS（竞技）', platform_os='Steam',
  methods_json='[{"k": "周掉落", "d": "★ 唯一稳定路径：Prime 账号每周升 1 级领一次「补给包裹」（4 选 2），多数人选武器箱+皮肤"}, {"k": "规模化", "d": "★ 收益全靠账号数量堆：单号每周只能领 1 次，所以必须多号轮转"}, {"k": "倒卖", "d": "低买高卖（属投机，不是搬砖，需懂市场且占用本金）"}]', outputs_json='[{"k": "武器箱", "d": "★ 流动性最好、最建议选的一项，均价约 $1.7/个"}, {"k": "武器皮肤", "d": "多数几分钱，极少数可到数十至数百美元"}, {"k": "贴纸/喷漆", "d": "次主流，价值低"}]',
  currency_name='皮肤 / Steam 钱包余额', currency_code='skin', platforms_json='[{"name": "Steam 社区市场", "kind": "steam", "url": "https://steamcommunity.com/market/", "note": "Valve 官方，手续费约 5%+10%，**只进 Steam 钱包、不能提现到银行卡**"}, {"name": "第三方饰品站/交易商", "kind": "third_party", "url": "", "note": "要换现金只能走这里（Buff/C5/Skinport 等），存在被骗与封号风险"}]',
  price_low=3, price_high=15, price_unit='元/个（武器箱）', price_basis='2026 年多家攻略站与 farming 社区一致口径：补给包裹里武器箱均价约 $1.7（¥12 上下），普通皮肤多在 $0.03~0.5；具体以 Steam 市场实时价为准', price_is_example=0,
  monthly_low=15, monthly_high=60, monthly_basis='★【单号口径】1 个 Prime 账号周掉落均值 $0.5~2 → 月约 ¥15~60。**规模化才谈得上收益**：100 号月约 $600（¥4000 量级），但账号成本 $15~17/个（100 号约 ¥1.1 万），回本 2.5~3.5 个月',
  risk_note='★ 三条硬约束：① **单号产出极低**（月十几元），不要指望一个号赚钱；② **Valve 明确不允许自动化 farming**（bot 挂机），被查到会封号；③ **Steam 钱包余额不能提现**，换现金必须走第三方，风险显著更高。另外有 7 天交易冷却影响周转，开箱是负期望行为、不要靠开箱搬砖。', sources_json='[{"name": "CS2 每周掉落 farming 收益测算（社区）", "url": "https://noobs2pro.com/?p=17292", "type": "community", "checked_at": "2026-10-20"}, {"name": "CS2 farm 规模与回本周期测算（社区）", "url": "https://csfarm.pro/guides/kak-sozdat-fermu-cs2", "type": "community", "checked_at": "2026-10-20"}, {"name": "Steam 社区市场（官方平台）", "url": "https://steamcommunity.com/market/", "type": "platform", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='⚠️ 此前版本把「Steam 有市场」误当成「能搬砖」，且月收益写成了 300~3000 元（那是规模化后的量级）。v4.90.1 已按真实单号产出改正，并补上 Prime 门槛与封号风险。',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='cs2') AND price_unit='元/件' AND monthly_low=300 AND monthly_high=3000;
--    dnf：★ 2026-10-20 多源核实纠偏：旧值 price_low=0.5/price_high=1.2 元/万金 量级严重偏高（约 40~100 倍）。真实寄售加权约 1元≈50~90万金（DD373 实盘 1万金≈0.0112元、18183 跨五≈1:67.4万、guhive/3dmplay 1:50~1:60万），即 1万金≈0.011~0.02元。同步 enrichment：当前版本千海天/金秋 + 生命巡礼 T0 搬砖图 + 官方寄售变现 + 多源比例来源。
UPDATE game_brick_profiles SET
  genre='横版格斗 MMORPG', platform_os='PC端游',
  methods_json='[{"k": "打金", "d": "多号轮换刷副本产出金币；**当前版本核心搬砖图「生命巡礼」（115级、无门票、8疲劳/次、约16秒/把、满疲劳纯金币约47~50万+约20个可交易巡礼之印），承接原「妖气追踪」定位（千海天版本已删除妖气追踪/妖怪歼灭）"}, {"k": "材料", "d": "副本材料/卡片（如可交易巡礼之印、黑牙变换书等）"}, {"k": "账号", "d": "成品号交易"}]', outputs_json='[{"k": "金币", "d": "副本产出，主要变现物"}, {"k": "巡礼之印", "d": "可交易材料，版本硬通货"}, {"k": "材料/卡片", "d": "副产物，随版本波动"}, {"k": "成品号", "d": "练度号一次性出售"}]',
  currency_name='金币', currency_code='gold', platforms_json='[{"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "DNF 为交易量最大的品类之一；实盘挂牌可见单价"}, {"name": "5173", "kind": "third_party", "url": "https://www.5173.com/", "note": "老牌平台，注意手续费与提现规则"}, {"name": "游戏内官方寄售系统", "kind": "official", "url": "https://dnf.qq.com/", "note": "★ 走官方寄售变现最稳（私下交易易碰黑金被连坐封号）；dnf.qq.com 为官网"}]',
  price_low=0.011, price_high=0.02, price_unit='元/万金', price_basis='★ 2026-10-20 多源核实纠偏：旧值 0.5~1.2 元/万金 量级严重偏高（约 40~100 倍）。真实寄售加权约 1元≈50~90万金，即 1万金≈0.011~0.02元：DD373 实盘挂牌 1万金≈0.0112元（广西区 2026-08-31）、18183 2026-10 跨五≈1:67.4万/跨一≈1:78~82万、guhive/3dmplay 媒体口径 1:50~1:60万。**跨区差异极大，实时金价请以「金价采集」页实抓为准**', price_is_example=1,
  monthly_low=500, monthly_high=3000, monthly_basis='★ 媒体口径（2026-10，多源）：单角色满疲劳日收益约 2~15 元（生命巡礼约47~50万金+材料/卡片；英豪难度可到180~220万金≈3.6~4.4元）。多号党 8~15 号/天 → 月约 1000~4500 元（区间含此量级，非承诺）。用户自身 6~7 年零处罚，产品定位是「额度管理」不是风险告警',
  risk_note='★ 高风险：额度按账号最高名望分档（0.5亿~20亿/月）；不同步多开效率低，但用同步器即违规，八部委新规后封号率极高。2026 年 TP 检测升级 AI 行为识别，**脚本 100% 封三年、无解封**。本质是计件体力活。', sources_json='[{"name": "DNF 官方网站", "url": "https://dnf.qq.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "DD373 DNF 金币实盘挂牌（第三方平台）", "url": "https://www.dd373.com/", "type": "platform", "checked_at": "2026-10-20"}, {"name": "2026-10 DNF 金表/金币比例速查（18183·媒体）", "url": "https://www.18183.hl.cn/walkthroughs/dnfjblxzmz2026n10yjbbljtjgybzsysdsz", "type": "media", "checked_at": "2026-10-20"}, {"name": "DNF 千海天版本搬砖地图（diablofans·媒体）", "url": "https://www.diablofans.com.cn/wz/403315.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 DNF 搬砖赚 RMB 全攻略（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/firstimpression/2026ndnfbzzrmbqgllkynyr3kdlmlznzdm", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='用户已搬砖 6~7 年零处罚；行情以自己每天存快照为准，公开渠道无历史价格序列接口。当前版本：千海天/金秋（115级），米歇尔攻坚战 2026-09-10 上线（10月审判模式）；生命巡礼为当前 T0 搬砖图（替代被删的妖气追踪）。',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='dnf') AND price_unit='元/万金' AND monthly_low=500 AND monthly_high=2000;
--    d4：2026-10-20  enrichment + monthly 口径更新：补 s14 刷金路径与多源收益；monthly_low/high 从 500/2000 抬到 800/5000 以覆盖媒体（零氪 30~80 元/天、副业 150~280 元/天）量级
UPDATE game_brick_profiles SET
  genre='ARPG（赛季制）', platform_os='PC/主机',
  methods_json='[{"k": "事件循环刷金", "d": "s14：开放世界事件点循环（碎峰者平原东部 6 事件点，10 分钟/趟约 80~120 万金/小时，零装备门槛）；凯基斯坦开箱+Boss 顺路（1 小时 80~100 万金）"}, {"k": "无底坑速刷", "d": "s14 改版后 1~20 层循环（8~12 分钟/趟，50 万+固定金+传奇/暗金，毕业角色 250 万+/小时）"}, {"k": "世界Boss混摸", "d": "每 30 分钟刷新，造成伤害即拿奖励，零成本攒金"}, {"k": "梦魇地牢", "d": "40~50 层短流程宝箱（150~200 万金/小时，顺带升级雕文/刷传奇）"}, {"k": "市场套利", "d": "开荒期低收高卖消耗品/材料/底材（一单数十万金，需懂供需）"}, {"k": "代练", "d": "赛季开荒/通行证代肝/巅峰代练"}, {"k": "账号", "d": "赛季号"}]', outputs_json='[{"k": "金币", "d": "流通货币"}, {"k": "暗金/传奇", "d": "单件 120~180 元（媒体口径）"}, {"k": "符文/遗忘之魂/材料", "d": "单件 5~8 元（媒体口径）"}, {"k": "成品号", "d": "赛季号"}]',
  currency_name='金币', currency_code='gold', platforms_json='[{"name": "官方交易行", "kind": "official", "url": "", "note": "★ 媒体(3dmplay)称 2026 官方交易行提现通道已打通（支付宝/银行卡，24h），需自验"}, {"name": "第三方平台", "kind": "third_party", "url": "", "note": "暴雪用户协议限制 RMT，私下交易与第三方平台有封号风险"}]',
  price_low=0.4, price_high=1.0, price_unit='元/万金', price_basis='示例值：D4 金币无稳定公开金价（随赛季通胀与玩家存量剧烈波动），实时值请实抓；★ 旧稿 0.4~1.0 元/万金 量级未必准，仅作量级参考', price_is_example=1,
  monthly_low=800, monthly_high=5000, monthly_basis='媒体口径（2026，多源）：零氪散人 30~80 元/天、副业 150~280 元/天（梦魇速刷+通行证代肝）；区间为量级参考，非承诺',
  risk_note='★ 暴雪风控 2.0：检测到自动打怪/拾取外挂 100% 永久封禁，散人也不要碰；★ 官方对 RMT 限制明确，账号与金币交易存在封号风险；赛季制导致赛季末价值快速衰减。', sources_json='[{"name": "暗黑破坏神4 官网", "url": "https://news.blizzard.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "s14 怎么刷金币（去秀手游·媒体）", "url": "http://www.quxiu.com:8080/news/2510811.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "s14 刷金币攻略（91单机·媒体）", "url": "https://www.91danji.com/soft/1481733.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 D4 搬砖变现/风控（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/experts/2026ahphs4bzytnzdslkxs3tbxwtlgl", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='赛季制 ARPG：赛季初收益最高、随后回落。金币购买力随赛季通胀快速稀释，囤金必亏。',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='d4') AND price_unit='元/万金' AND monthly_low=500 AND monthly_high=2000;
--    bdo：★ 2026-10-20 多源核实纠偏：旧值 price_low=0.5/price_high=1.1 元/万银币 量级严重偏高（约 400~900 倍）。真实 1亿银币≈12元（3dmplay 2026-07 国服）→ 1万银币≈0.0012元。同步 enrichment：刷怪/生活双线 + 国服银币兑珍珠变现 + 多源。
UPDATE game_brick_profiles SET
  genre='MMORPG（沙盒）', platform_os='PC端游',
  methods_json='[{"k": "刷怪搬砖", "d": "56 级觉醒后废弃矿山→Mediah 流浪盗贼据点（约 2000 万银币/小时）；熟练后瓦伦西亚沙漠（约 3500 万/小时）；带满宠物 +30% 效率"}, {"k": "生活搬砖", "d": "炼金/料理：满熟练灵药约 12 万银币/瓶，8 小时约 3000 瓶→纯赚约 2 亿银币（比刷怪稳定）"}, {"k": "自动钓鱼", "d": "挂网自动钓鱼攒银币"}, {"k": "每日/周常", "d": "拉拉的伟da发现与面包→暗影碎片→摩诺斯饰品；贡品捐献；讨伐/古代遗迹；亚特鲁的试炼；勇猛之地"}, {"k": "账号", "d": "练度号"}]', outputs_json='[{"k": "银币", "d": "主流通货"}, {"k": "加工品/装备", "d": "高价品"}, {"k": "摩诺斯饰品", "d": "暗影碎片加工高价品"}, {"k": "交易所物资", "d": "生活产出挂交易所"}]',
  currency_name='银币', currency_code='silver', platforms_json='[{"name": "游戏内交易所", "kind": "official", "url": "", "note": "官方交易所；★ 国服支持银币兑换珍珠（充值货币），珍珠购可交易时装/宠物再挂交易所变现"}, {"name": "私下交易", "kind": "third_party", "url": "", "note": "需自行甄别，注意违反官方交易规则被封号风险"}]',
  price_low=0.001, price_high=0.0015, price_unit='元/万银币', price_basis='★ 2026-10-20 多源核实纠偏：旧值 0.5~1.1 元/万银币 量级严重偏高（约 400~900 倍）。媒体(3dmplay)报 2026-07 国服汇率 1 亿银币≈12 元 → 1 万银币≈0.0012 元。波动大，实时以游戏内为准', price_is_example=1,
  monthly_low=1500, monthly_high=6000, monthly_basis='媒体口径（2026-07，国服）：成熟搬砖党一天 8 小时 150~200 元；区间为量级参考，非承诺',
  risk_note='生活玩法（加工/贸易）需要较长时间养成贡献度；周期重置为周四 00:00（官方原文规则 cr-bdo-weekly）。★ 变现走官方交易所/珍珠体系最稳，私下交易违反官方规则有封号风险。', sources_json='[{"name": "黑色沙漠官网", "url": "https://bdo.qq.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 黑色沙漠入坑/搬砖/PVP（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/firstimpression/2026hssmrkbkkfsjmmoxzybzpvpsz3gywl", "type": "media", "checked_at": "2026-10-20"}, {"name": "黑色沙漠赚钱篇（台服官方 Wiki）", "url": "https://www.tw.playblackdesert.com/Wiki/Default?wikiNo=593", "type": "official", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='开放世界沙盒：刷怪/生活双线，生活（炼金/料理/贸易）需长期养成贡献度，但比刷怪稳定。',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='bdo') AND price_unit='元/万银币' AND monthly_low=800 AND monthly_high=2500;
--    dhxy2：★ 2026-10-20 多源核实纠偏：旧值 price_low=0.9/price_high=1.5 元/万大话币 量级严重偏高（约 35~60 倍）。真实 100元≈3800~4200万大话币（3dmplay/慈云 2026 调研）→ 1万大话币≈0.024~0.026元。同步 enrichment：五开日常/藏宝阁变现/多源。
UPDATE game_brick_profiles SET
  genre='回合制 MMORPG', platform_os='PC端游',
  methods_json='[{"k": "五开刷日常", "d": "五环、客栈、200 环、大雁塔、孤竹城、秘境降妖、定心除魔、押镖（一组 3 小时约 400 万大话币/周保底）"}, {"k": "卖游戏币", "d": "日常/副本产出的大话币攒够额度挂藏宝阁出售（老区金价稳）"}, {"k": "卖道具材料", "d": "补天、超级金柳露、仙器碎片、星魂、天赋材料"}, {"k": "职业系统", "d": "种植/畜牧/采矿挂机产出原料（25% 系统回收）"}, {"k": "倒卖装备召唤兽", "d": "低买高卖装备/召唤兽"}, {"k": "账号", "d": "养号变现（搬半年到一年卖号常能回本）"}]', outputs_json='[{"k": "大话币", "d": "主流通货"}, {"k": "装备/宝宝", "d": "高价品"}, {"k": "补天/仙器碎片", "d": "稀缺道具溢价高"}]',
  currency_name='大话币', currency_code='dhb', platforms_json='[{"name": "藏宝阁", "kind": "official", "url": "https://cbg.163.com/", "note": "网易官方；★ 所有交易走官方藏宝阁，无私下被骗风险，变现顺畅"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "大话西游2 页"}]',
  price_low=0.02, price_high=0.03, price_unit='元/万大话币', price_basis='★ 2026-10-20 多源核实纠偏：旧值 0.9~1.5 元/万大话币 量级严重偏高（约 35~60 倍）。媒体(3dmplay/慈云游戏网 2026 调研)报老区藏宝阁 100 元≈3800~4200 万大话币 → 1 万大话币≈0.024~0.026 元；汇率稳定近 8 年（浮动<5%）', price_is_example=1,
  monthly_low=800, monthly_high=6000, monthly_basis='媒体口径（2026，多源）：五开月 4000~6000 元（4 组 2 转 140 级、4 小时/天）；调研 1500~4000 元（68% 五开玩家区间）；新区前 2 月 800~1200 元；零氪 300~500 万大话币/天≈10~15 元/天。区间为量级参考',
  risk_note='老牌回合制，经济稳定（汇率 8 年浮动<5%）但门槛在于练度/多开投入；★ 手动五开官方允许，脚本第 7 代行为检测 24h 内必封（号上物资点卡全没）；藏宝阁提现规则与手续费注意。', sources_json='[{"name": "大话西游2 官网", "url": "https://xy2.163.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 新大话西游2 适配度实测（guhive·媒体）", "url": "https://www.guhive.com/veteran-talk/2026nxdhxy2hwmlkbzqhdspdsc", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 五开搬砖入门（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/264894.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "大话西游2 要点卡/赚点卡（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/qa/dhxy2ydkmyhwjjm2026zxsfjzylkzdkscmd", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='经济系统稳定近 20 年、大话币对人民币汇率为圈内最稳之一，是搬砖圈「铁饭碗」；手动五开正常玩法，切忌脚本。',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='dhxy2') AND price_unit='元/万大话币' AND monthly_low=800 AND monthly_high=2500;
--    wowf：★ 2026-10-20 多源核实纠偏：旧值 price_high=500 元/万金 上限偏高。怀旧服金价随年代跳水（60服 1金≈0.012元、WLK 当前国服≈0.017~0.021元）→ 1万金≈120~280元。同步 enrichment：双采/带刷/金团/倒爷 + 多源 + 暴雪封号潮风险。
UPDATE game_brick_profiles SET
  genre='MMORPG（怀旧服）', platform_os='PC端游',
  methods_json='[{"k": "双采", "d": "采矿+采药（德鲁伊/骑士飞行形态最优，效率 +30%）；WLK 风暴峭壁/冰冠冰川泰坦神铁、冰莲花"}, {"k": "带刷", "d": "法师带刷 STSM 后门（20~25 金/人·趟）；猎人/贼单刷厄运贡品（180~220 金/小时）；术士单刷法力陵墓（TBC 日均 1.2~1.8 万金）"}, {"k": "金团/带本", "d": "ICC 普通团每人分红 5000+ 金；稀有坐骑/橙武碎片分红翻 3~5 倍"}, {"k": "代练", "d": "大秘境带躺、稀有坐骑/角斗士龙代刷代打（无敌/飞机头 300~500 元/次）"}, {"k": "拍卖行倒爷", "d": "周一周二低价扫材料、周末团本期高价抛（ROI 高但需版本理解）"}, {"k": "日常任务", "d": "CTM 日常+双采（1 小时 500~900 金）"}]', outputs_json='[{"k": "金币", "d": "主流通货"}, {"k": "原材料", "d": "泰坦神铁/冰莲花/源质矿等"}, {"k": "成品号/坐骑", "d": "稀有坐骑、成就号"}]',
  currency_name='金币', currency_code='gold', platforms_json='[{"name": "游戏内拍卖行", "kind": "official", "url": "", "note": "官方拍卖行；★ 国服怀旧服走官方时光徽章通道最稳（90% 封号风险来自私下交易）"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "魔兽相关页"}]',
  price_low=150, price_high=280, price_unit='元/万金', price_basis='★ 2026-10-20 多源核实纠偏：旧值 150~500 元/万金 上限偏高。怀旧服金价随年代跳水：60 服 1 金≈0.012 元、永久 70/TBC≈0.026 元（流动性差）、WLK（当前国服）≈0.017~0.021 元（8~9 万金=1 张时光徽章）、正式服≈0.021~0.024 元。即 1 万金≈120~280 元。服类型/年代决定价格，实时以时光徽章为准', price_is_example=1,
  monthly_low=1000, monthly_high=5000, monthly_basis='媒体口径（2026，多源）：WLK ICC 期带本/双采单号日 100~170 元（带本日入 5000~10000 金）、休闲双采日 30~80 元；区间为量级参考',
  risk_note='★ 选服比努力重要：同服型不同服收益差可达 3 倍。★ 暴雪封号潮：Warden 检测外挂/脚本，裸连 vs 环境隔离存活率差 73%（媒体监测）；走官方时光徽章通道最稳。金价常年稳定是最大优势。', sources_json='[{"name": "魔兽世界官网", "url": "https://www.wowchina.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "怀旧服怎么赚金币快（今日头条·社区）", "url": "https://www.toutiao.com/a1873664642147332", "type": "media", "checked_at": "2026-10-20"}, {"name": "怀旧服金价参考表（开方游戏·媒体）", "url": "http://www.kaifangcha.com/wow/42950.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 魔兽双服赚钱门道（guhive·媒体）", "url": "https://www.guhive.com/bounty-wall/2026mssjsfzqmdpdlkynyrsqdlmljkpm", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='怀旧服经济随版本/年代剧烈波动：60 服金价最稳、WLK 落袋最多、CTM 开服首月暴利但中期崩盘快。',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='wowf') AND price_unit='元/万金' AND monthly_low=1000 AND monthly_high=4000;
--    aion2g：★ 2026-10-20 多源核实纠偏：旧值 price_low=0.3/price_high=0.6 元/万基纳 量级偏高（约 5~10 倍）。实测按区服：DD373 欧服 0.039/亚服 0.10、专业玩家 韩服 0.16~0.20、wz1580 国际服好区 0.05~0.06 → 综合 0.04~0.20。同步 enrichment：副本/深渊/生活/账号多线 + 多源。
UPDATE game_brick_profiles SET
  genre='MMORPG（Steam 全球版）', platform_os='PC端游（Steam）',
  methods_json='[{"k": "打副本", "d": "克劳/火神本三星等副本产基纳（每日每角色限打 2 把，一组 4 角色轮转）"}, {"k": "打深渊", "d": "采集奥德、打深渊基纳（大号路线）"}, {"k": "生活", "d": "采集/制造产出可交易物资"}, {"k": "账号", "d": "练度号/多开号交易"}]', outputs_json='[{"k": "基纳", "d": "主流通货"}, {"k": "装备/材料", "d": "国际服交易"}]',
  currency_name='基纳', currency_code='kina', platforms_json='[{"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "国际服页（此前误指台服页，v4.74.2 已纠正）"}, {"name": "Steam", "kind": "platform", "url": "https://store.steampowered.com/", "note": "游戏发行平台，非物品交易"}]',
  price_low=0.04, price_high=0.2, price_unit='元/万基纳', price_basis='★ 2026-10-20 多源核实纠偏：旧值 0.3~0.6 元/万基纳 量级偏高（约 5~10 倍）。实测汇率按区服差异大：DD373 实盘(2026-10)欧服 1000万≈39元(0.039)、亚服 1000万=100元(0.10)；专业玩家 2026-09 韩服 1000万≈160~200元(0.16~0.20)；wz1580 2026-10 国际服好区 1000万≈50~60元。综合 1 万基纳≈0.04~0.20 元', price_is_example=0,
  monthly_low=300, monthly_high=1500, monthly_basis='媒体口径（2026-10，多源）：一组 4 角色日打克劳约 2 元+/把（欧服低、韩服高）；单号满肝日产 650~900 万基纳（专业玩家·韩服），收益随区服汇率与版本剧烈波动；区间为量级参考',
  risk_note='国际服需处理跨区支付与汇率；粉钻等导致物价持续崩盘；外服同 IP 多开易连坐。此前曾误挂台服页（区服全是魔族台服），选页务必核对区服。', sources_json='[{"name": "AION 2 全球版官网", "url": "https://aion2.plaync.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026-10 搬砖实测盘点（wz1580·媒体）", "url": "https://www.wz1580.com/6771.html", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='aion2g') AND price_unit='元/万基纳' AND monthly_low=400 AND monthly_high=2000;
--    la：★ 2026-10-20 二次订正：初稿误信搜狐/guhive farming 文「6500 金币=100 元」量级严重偏高（约万倍级）。真实国服实时平台(7881 2026-10-19)报 0.0102~0.0114 元/万金（1 元≈89~96 万金）。同步 enrichment：混沌副本/委托/生活/倒卖 + 多源 + 工作室封号风险。
UPDATE game_brick_profiles SET
  genre='MMORPG（动作）', platform_os='PC端游',
  methods_json='[{"k": "混沌副本", "d": "545 装等进，每日魔方发 3 票、箱奖 400~500 金（分 3 阶段，单场 <3 分钟）"}, {"k": "每日/周常委托", "d": "每日委托 + 周常本产金与材料"}, {"k": "生活技能", "d": "植物采集（有概率出白金场门票）"}, {"k": "材料倒卖", "d": "铭刻书/材料/装备图纸挂交易行"}, {"k": "代练", "d": "团本代打/装备打分"}]', outputs_json='[{"k": "金币", "d": "主流通货"}, {"k": "铭刻书/材料", "d": "可交易高价品"}, {"k": "白金场门票", "d": "生活产出稀有门票"}]',
  currency_name='金币', currency_code='gold', platforms_json='[{"name": "游戏内交易行", "kind": "official", "url": "", "note": "官方交易行；金币不可直接换 RMB，变现走第三方有封号风险"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "命运方舟页"}]',
  price_low=0.009, price_high=0.012, price_unit='元/万金', price_basis='★ 2026-10-20 二次订正：初稿误信搜狐/guhive farming 文「6500 金币=100 元」量级严重偏高（约万倍级偏差）。实际国服实时交易平台(7881 2026-10-19 跨一~跨七)报 0.0102~0.0114 元/万金（1 元≈89~96 万金）；与 docs/14 §16 欧服 $48~49/2000K(≈1.75 元/万金) 同属「每万金几分钱」量级。旧值 0.6~1.2 元/万金 亦为示例占位、偏离实测', price_is_example=0,
  monthly_low=300, monthly_high=1200, monthly_basis='媒体口径（2026）：单号每日 2~3 小时日常+副本，月入 300~1200 元（guhive 零氪月 300~500；Q3 榜单 300~1200）',
  risk_note='★ 官方打击工作室：同 IP 登录账号≤3 个、禁用同步器多开（判定工作室封号清金）。★ 周重置锚点是周三 06:00（不是周一）——按周一排周程会错两天。2026-01-28 五个老系统已下架，老攻略失效。国际服（美/欧/韩）汇率差更大但更吃英文+加速器。', sources_json='[{"name": "命运方舟官网", "url": "https://la.qq.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 最适合打金搬砖端游榜（搜狐游戏·媒体）", "url": "https://wtr26@game.sohu.com/a/1071312119_121870549", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026-07 命运方舟新赛季搬砖（guhive·媒体）", "url": "https://www.guhive.com/rumors-chat/2026n7ymyfzglgwyzqyxsjbzzytzqznlkngsdytd/", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='la') AND price_unit='元/万金' AND monthly_low=700 AND monthly_high=2200;
--    msg：★ 2026-10-20 单位与量级纠偏：旧值 0.4~1.2 元/万枫币 单位错配（市场以亿计）。PlayerAuctions 2026-10-07 追踪 4000M=$15.18 → 1 亿枫币≈¥2.7。改用 元/亿枫币。同步 enrichment：联盟每日/周常副本/材料 + 多源。
UPDATE game_brick_profiles SET
  genre='横版 MMORPG（国际服 GMS）', platform_os='PC端游',
  methods_json='[{"k": "刷怪/BOSS", "d": "刷怪与 BOSS 产枫币"}, {"k": "联盟每日", "d": "150 级+ 角色做联盟每日（创世结晶碎片挂交易行，单角色日≈200 万枫币）"}, {"k": "周常副本", "d": "普通阿卡伊勒/希拉/扎昆（可交易道具，野队门槛低）"}, {"k": "材料", "d": "核心宝石/咒语痕迹/纯白卷轴挂拍卖行"}, {"k": "账号", "d": "练度号（6 个搬砖角色轮转）"}]', outputs_json='[{"k": "枫币", "d": "主流通货"}, {"k": "创世结晶碎片", "d": "版本材料高价"}, {"k": "装备/卷轴", "d": "高价品"}]',
  currency_name='枫币', currency_code='meso', platforms_json='[{"name": "第三方交易平台", "kind": "third_party", "url": "", "note": "国际服交易需自行甄别平台资质（PlayerAuctions 等）"}, {"name": "Nexon 官方", "kind": "official", "url": "https://www.nexon.com/maplestory/news", "note": "官方新闻（不提供交易）"}]',
  price_low=2.5, price_high=3.0, price_unit='元/亿枫币', price_basis='★ 2026-10-20 单位与量级纠偏：旧值 0.4~1.2 元/万枫币 单位错配（市场以亿计）。PlayerAuctions 2026-10-07 实时追踪：4000M 枫币=$15.18 → 1 亿枫币≈$0.38≈¥2.7（波动 2.5~3.0）', price_is_example=0,
  monthly_low=400, monthly_high=1500, monthly_basis='媒体口径（guhive 2026-07）：6 个搬砖角色日产≈1200 万枫币≈40 元（覆盖月卡）；单号零散更低，多号放大',
  risk_note='★ GMS 需全英文、禁汉化（打汉化可能被封号），门槛高导致目前不怎么卷；跨区支付/语言/风控；Nexon 对 RMT 有明确处罚条款。创世之境版本。', sources_json='[{"name": "MapleStory 官方新闻", "url": "https://www.nexon.com/maplestory/news", "type": "official", "checked_at": "2026-10-20"}, {"name": "MapleStory Global Mesos Price Tracker 2026（PlayerAuctions·第三方追踪）", "url": "https://www.playerauctions.com/market-price-tracker/maple-story/", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 暑期 GMS 搬砖路线（guhive·媒体）", "url": "https://www.guhive.com/bounty-wall/cxkqcmxd2026sqbzgllkd3tzcszbclzdkx", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='msg') AND price_unit='元/万枫币' AND monthly_low=400 AND monthly_high=1800;
--    mscw：★ 2026-10-20 二次订正（初稿误把单位改成「亿」，实际新开服枫币稀缺、按「万」计）：旧值 0.4~1.2 元/万枫币 量级偏低（约 5~25 倍）。DD373 国际服/NA(2026-10-16) 1万金=5.46元、wz1580(2026-10-20) 经典世界实测 8~10元 → 改 5~11 元/万枫币。同步 enrichment：周常副本/联盟/Link/材料 + 多源。
UPDATE game_brick_profiles SET
  genre='横版 MMORPG（经典世界 CW）', platform_os='PC端游',
  methods_json='[{"k": "周常副本", "d": "鲁塔比斯四傻/扎昆/黑龙/希拉（水晶币/灵魂碎片/低概率可交易装备）"}, {"k": "联盟/Link", "d": "练 Link（恶女/黑骑/阴阳师等）与联盟币换经验券/纯白卷轴放大收益"}, {"k": "材料", "d": "核心宝石/咒语痕迹/可疑附加方块/纯白卷轴挂拍卖行"}, {"k": "航海/次元图书馆", "d": "版本补贴稳定金币"}, {"k": "账号", "d": "练度号"}]', outputs_json='[{"k": "枫币", "d": "主流通货"}, {"k": "可交易核心宝石", "d": "高价品"}, {"k": "稀有装备", "d": "高价品"}]',
  currency_name='枫币', currency_code='meso', platforms_json='[{"name": "第三方交易平台", "kind": "third_party", "url": "", "note": "需自行甄别（藏宝阁无此版本，走第三方）"}, {"name": "Nexon 官方", "kind": "official", "url": "https://www.nexon.com/", "note": "官方站"}]',
  price_low=5, price_high=11, price_unit='元/万枫币', price_basis='★ 2026-10-20 二次订正（单位改回按「万」计）：经典世界/国际服为新开服、枫币稀缺，市场按万计价。DD373 实盘(2026-10-16 国际服/北美NA) 1万金=5.46元；wz1580 2026-10-20 经典世界实测 1万金≈8~10元（开服曾 40 元→30→20→快速崩盘中）。⚠️ 崩盘极快，实时以当日实抓为准；与 GMS 成熟服(1万金≈0.0003元)、国服怀旧服(≈0.06元) 不是同一量级，勿混用', price_is_example=0,
  monthly_low=200, monthly_high=1200, monthly_basis='媒体口径（18183 2026-08）：平民单角色周常一圈约 20 分钟产 3.2~4.5 亿枫币≈80~120 元/月（15 分钟/天）；多号/多时间放大',
  risk_note='★ CW 为独立经济体系（与 GMS 不互通）；刚开服币值波动极大（开服 1 万金币≈40 元→跌至 8~10 元）；官方对多开与 RMT 有规定。', sources_json='[{"name": "Nexon 官方站", "url": "https://www.nexon.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026-08 冒险岛平民搬砖指南（18183·媒体）", "url": "https://www.18183.hl.cn/collectibles/2026n8ymxdpmbzzn15fzwkzfbd8gxqmd", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 冒险岛打工选服（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/mxdsf-faq/2026mxddgxsmfsygbbbzqdbkznqzl", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='mscw') AND price_unit='元/万枫币' AND monthly_low=300 AND monthly_high=1500;
--    tx3：2026-10-20 enrichment：补多开日常流/副本材料倒卖/生活技能/周末活动/元魂珠/王朝军资多线 + 多源收益；monthly 从 600~2000 抬到 300~3000 以覆盖媒体（翎羽单角色月 200~300、军资搬砖月 2000~3000）。金价无公开实时报价，保持示例值。
UPDATE game_brick_profiles SET
  genre='MMORPG（国风）', platform_os='PC端游',
  methods_json='[{"k": "多开日常流", "d": "1 主号+2 辅号刷宝鉴任务/三仙六魔/大荒奇石（金币主来源）"}, {"k": "副本材料倒卖", "d": "高级副本稀有材料（九天雷鸣/逆天之愿）低买高卖"}, {"k": "生活技能", "d": "制甲/锻造（带特技装备）/挖矿/采药"}, {"k": "周末活动", "d": "流光城/梦境（金币+稀有道具产出高峰）"}, {"k": "元魂珠", "d": "蜃气珠刷东海余韵/轻功秘籍、竹木珠采集（月收益+47%）"}, {"k": "王朝军资", "d": "多开刷 10 人团本/天梯，军资挂寄售换金币（变现率 85%+）"}, {"k": "代练", "d": "副本/成就代打"}]', outputs_json='[{"k": "金币", "d": "主流通货"}, {"k": "稀有材料/装备", "d": "随版本波动"}, {"k": "军资", "d": "可挂寄售变现"}]',
  currency_name='金币', currency_code='gold', platforms_json='[{"name": "藏宝阁", "kind": "official", "url": "https://cbg.163.com/", "note": "网易官方"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "天下3 页"}]',
  price_low=0.6, price_high=1.2, price_unit='元/万金', price_basis='示例值：天下3 金价长期稳定（18 年常青，物价十几年未崩），但无公开实时报价，实时值以藏宝阁为准', price_is_example=1,
  monthly_low=300, monthly_high=3000, monthly_basis='媒体口径：毕业翎羽单角色 3h/天 月入 200~300 元（多开翻倍）；刷军资搬砖玩家月 2000~3000 元（3dmplay 2026 夏）；区间为量级参考',
  risk_note='新手门槛高、玩法杂，没老玩家带难上手；官方对批量刷金有风控，手动搬砖一般不触发；提现走藏宝阁最稳。', sources_json='[{"name": "天下3 官网", "url": "https://tx3.163.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 天下3 军资搬砖（3dmplay·媒体）", "url": "https://www.3dmplay.com.cn/259766.html", "type": "media", "checked_at": "2026-10-20"}, {"name": "2026 天下3 日入万金搬砖攻略（guhive·媒体）", "url": "https://www.guhive.com/bounty-wall/2026tx3qrwlxpdmxxzybklwjjjpzslhz", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='tx3') AND price_unit='元/万金' AND monthly_low=600 AND monthly_high=2000;
--    ro3：2026-10-20 enrichment：RO3 为 2026-08 国服首测删档新游，补挂机/MVP/卡片系统/生活/副本竞拍/公会押镖多线 + 多源；monthly 从 500~2000 抬到 300~1500（新游基准，公测后需重核）。金价无公开稳定报价，保持示例值。
UPDATE game_brick_profiles SET
  genre='MMORPG（RO 第三代·国服首测）', platform_os='PC端游（限号删档测试）',
  methods_json='[{"k": "挂机刷怪", "d": "31 级开自动战斗/24h 挂机（高倍模式每日 1 小时）；打 BOSS 有排名/参与/首刀/尾刀奖励"}, {"k": "MVP/mini Boss", "d": "每日野外 5 次 MVP + 10 次 mini（掉落+排名）"}, {"k": "卡片系统", "d": "蓝色以上卡片可交易、BOSS 红卡价值极高（核心搬砖点）"}, {"k": "生活采集", "d": "野外/生活材料摆摊（城镇+野外均可）"}, {"k": "副本竞拍", "d": "副本装备图纸/制作（品质随机）"}, {"k": "公会押镖", "d": "跑商产银币"}]', outputs_json='[{"k": "Z币", "d": "交易行主流流通货币"}, {"k": "卡片/红卡", "d": "高价品"}, {"k": "副本装备", "d": "已鉴定无上限可交易"}]',
  currency_name='Z币（银币）', currency_code='zeny', platforms_json='[{"name": "游戏内交易行+摆摊", "kind": "official", "url": "", "note": "官方交易行（未鉴定装备有限价、已鉴定装备上限 99 亿）+ 野外/城镇摆摊"}, {"name": "第三方平台", "kind": "third_party", "url": "", "note": "公测后线下兑换比例/封号尺度待官方明确，需自行甄别"}]',
  price_low=0.5, price_high=1.2, price_unit='元/万Zeny', price_basis='示例值：RO3 为 2026-08 国服首测删档新游，暂无公开稳定金价（双币制：Z 币流通、铸币仅自耗）；公测兑换比例待定，实时以公测后为准', price_is_example=1,
  monthly_low=300, monthly_high=1500, monthly_basis='媒体口径（2026-08 首测）：删档期产出靠副本/组队，独狼不友好、收益上限取决于固定队；单号基准参考同期其他砖约 160~180 元/月（非全自动）；区间为量级参考，公测后需重核',
  risk_note='★ 新游(2026-08 国服首测删档)：产出靠副本机制、独狼不友好、需固定队；限价机制（未鉴定装备限价、卡片自由定价）；公测兑换比例/封号尺度未定；不宜作为主项目，等公测再决策。', sources_json='[{"name": "仙境传说3 官方（B站游戏代理）", "url": "https://www.biligame.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "RO3 首测搬砖报告（什么值得买·社区）", "url": "https://post.smzdm.com/p/a5rdrq2l/", "type": "media", "checked_at": "2026-10-20"}, {"name": "首日初见 RO3（17173·媒体）", "url": "https://news.17173.com/content/08282026/133036103.shtml", "type": "media", "checked_at": "2026-10-20"}, {"name": "9 月搬砖游戏推荐含 RO3（今日头条·社区）", "url": "https://m.toutiao.com/article/7679067783572767266", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='ro3') AND price_unit='元/万Zeny' AND monthly_low=500 AND monthly_high=2000;
--    mhxy：★ 2026-10-20 多源核实纠偏：旧值 1.0~1.6 元/万梦幻币 量级偏高（约 13~20 倍）。多源收敛 1元≈10~13万梦幻币 → 0.077~0.10 元/万梦幻币（docs/14 §1 藏宝阁、guhive、3dmplay、idctop 四源一致；搜狐 farming 文「3.3万换1块」离群不采信）。
UPDATE game_brick_profiles SET
  genre='回合制 MMORPG', platform_os='PC端游',
  methods_json='[{"k": "打金", "d": "五开打图/活动产出"}, {"k": "账号", "d": "成品号（129/175 五开）"}, {"k": "代练", "d": "日常/活动代做"}]', outputs_json='[{"k": "梦幻币", "d": "主流通货"}, {"k": "装备/宝宝", "d": "高价品"}, {"k": "成品号", "d": "一次性出售"}]',
  currency_name='梦幻币', currency_code='mhbar', platforms_json='[{"name": "藏宝阁", "kind": "official", "url": "https://cbg.163.com/", "note": "网易官方交易平台，账号/角色交易最稳"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "梦幻为老牌品类"}]',
  price_low=0.07, price_high=0.1, price_unit='元/万梦幻币', price_basis='★ 2026-10-20 多源核实纠偏：旧值 1.0~1.6 元/万梦幻币 量级偏高（约 13~20 倍）。多源收敛于 1元≈10~13万梦幻币 → 1万梦幻币≈0.077~0.10元：docs/14 §1(藏宝阁 2026-10-19) 100元≈1000~1300万、guhive 2026 1元=11~12万、3dmplay 2026 秋 国子监 1元≈10.5~10.8万、idctop 3000万≈220~260元。⚠️ 搜狐 farming 文「3.3万换1块」为离群值（差 3~4 倍），不采信', price_is_example=0,
  monthly_low=3000, monthly_high=8000, monthly_basis='媒体口径：五开月入 3000~8000+（需先投入 3000~22000 元买号）',
  risk_note='★ 门槛最高：129 级五开约 3000 元、175 高质量五开 1.8~2.2 万元。经济系统 20 年未崩，但入场成本高，不适合零预算新手。', sources_json='[{"name": "梦幻西游官网", "url": "https://xyq.163.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 游戏搬砖排行榜（8 款实测）", "url": "https://h5detail.yiyouliao.com/rivers/newsfeed/1536235174142947329/ID3FS0ZF80CZOH3.html", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='运营 20 年、10 年金币购买力波动不超过 10%（媒体口径），是搬砖圈「铁饭碗」。',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='mhxy') AND price_unit='元/万梦幻币' AND monthly_low=3000 AND monthly_high=8000;
--    ms：★ 2026-10-20 多源核实纠偏：旧值 0.5~1.5 元/万枫币 量级偏高（约 10~25 倍）。DD373 实盘(2026-10-12 国服) 1元=16.75万金 → 1万金≈0.0597元，docs/14 §12(2026-10-19) 0.058 印证。怀旧服崩盘极快，实时以当日实抓为准。
UPDATE game_brick_profiles SET
  genre='横版 MMORPG（怀旧服）', platform_os='PC端游',
  methods_json='[{"k": "打金", "d": "刷怪/BOSS 产出枫币"}, {"k": "材料", "d": "采集与制造"}, {"k": "账号", "d": "练度号"}]', outputs_json='[{"k": "枫币", "d": "主要流通货币"}, {"k": "装备/卷轴", "d": "高价品，波动大"}]',
  currency_name='枫币', currency_code='meso', platforms_json='[{"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "冒险岛怀旧服有页"}, {"name": "交易猫", "kind": "third_party", "url": "https://www.jiaoyimao.com/", "note": "手游/账号类为主，端游金币需确认有页"}]',
  price_low=0.05, price_high=0.065, price_unit='元/万枫币', price_basis='★ 2026-10-20 多源核实纠偏：旧值 0.5~1.5 元/万枫币 量级偏高（约 10~25 倍）。DD373 实盘(2026-10-12 国服/漂漂猪) 1元=16.75万金 → 1万金≈0.0597元；docs/14 §12(2026-10-19) 国服 1万金≈¥0.058 相互印证。⚠️ 怀旧服金价崩盘极快（开服≈1.2元/万金 → 8月 0.25~0.3 → 10月 0.06），实时以当日实抓为准', price_is_example=0,
  monthly_low=300, monthly_high=1500, monthly_basis='区间为量级参考，非承诺',
  risk_note='★ 社区口径提示：怀旧服金价波动大、封号案例多（媒体称封号 4 万+）。一人一号、两台物理机、无同步器是前提（见 docs/05）。', sources_json='[{"name": "冒险岛怀旧服官网", "url": "https://mxdc.web.sdo.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 下半年搬砖游戏盘点", "url": "https://www.wz1580.com/6677.html", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='用户两个账号为两个独立身份、两台物理电脑、无同步器 —— 行为序列天然不同步。',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='ms') AND price_unit='元/万枫币' AND monthly_low=300 AND monthly_high=1500;
--    jx3：★ 2026-10-20 多源核实纠偏：旧值 0.7~1.3 元/万金 量级偏低（约 10~20 倍）。DD373 1元=654金、docs/14 §9 重制版 1元≈980金、jx3box 官方社区「1:8」、搜狐 860金=1元 四源收敛 → 1万金≈10~16元。
UPDATE game_brick_profiles SET
  genre='MMORPG（武侠）', platform_os='PC端游/互通',
  methods_json='[{"k": "挖宝", "d": "挖宝出古董"}, {"k": "材料", "d": "门派声望材料"}, {"k": "代练", "d": "团本/装备牌子代打"}]', outputs_json='[{"k": "金币", "d": "主流通货"}, {"k": "古董/材料", "d": "挖宝产物"}, {"k": "装备牌子", "d": "赛季初价高"}]',
  currency_name='金币', currency_code='gold', platforms_json='[{"name": "游戏内交易行", "kind": "official", "url": "", "note": "官方交易行"}, {"name": "DD373", "kind": "third_party", "url": "https://www.dd373.com/", "note": "剑网3 页"}]',
  price_low=10, price_high=16, price_unit='元/万金', price_basis='★ 2026-10-20 多源核实纠偏：旧值 0.7~1.3 元/万金 量级偏低（约 10~20 倍）。多源收敛于 1元≈650~1000金 → 1万金≈10~16元：DD373 实盘(2026-09-20) 1元=654金、docs/14 §9(2026-10-18) 重制版 1元≈980金、jx3box 官方社区「1:8」即 10元=8000金(1万金≈12.5元)、搜狐 2026 860金=1元。⚠️ 缘起版本更贵（1元≈306金 → 1万金≈33元），版本/区服差异大', price_is_example=0,
  monthly_low=800, monthly_high=2500, monthly_basis='社区口径：单号日 2~3 小时稳定 20~50 元；熟手多开 4~5 号日 100+',
  risk_note='官方对批量刷金有风控，手动搬砖一般不会触发；提现走正规平台通常当天到账。⚠️ 原 www.jx3.com 已被博彩站劫持，官网请用 jx3.xoyo.com。', sources_json='[{"name": "剑网3 官网（西山居）", "url": "https://jx3.xoyo.com/", "type": "official", "checked_at": "2026-10-20"}, {"name": "2026 稳定出金网游实测", "url": "https://www.game79.cn/archive/2026nhnwdcjdwyynxxslmkbzxmsctj", "type": "media", "checked_at": "2026-10-20"}]', data_updated_at='2026-10-20', note='',
  updated_at=strftime('%s','now')*1000
WHERE game_id=(SELECT id FROM games WHERE code='jx3') AND price_unit='元/万金' AND monthly_low=800 AND monthly_high=2500;

