-- policy_note 修正：v4.74.0（2026-10-16 调研核实）
-- ══════════════════════════════════════════════════
-- ★ 为什么单独一个文件：games 行由 SEED_ACCOUNTS 以 INSERT OR IGNORE 播种，
--   对已存在的旧库行**不会**更新文本。要补信息只能走显式 UPDATE。
-- ★ 幂等：每条 UPDATE 都带 `policy_note NOT LIKE '%标记%'` 守卫，
--   重复执行不会二次追加；用户若在界面手工改过 note，只要不含标记仍会补写
--   （补写是追加不是覆盖，不丢用户文字）。
-- ★ 只改 games.policy_note 文本，绝不碰角色/打卡/账本/模板。

-- 流放之路2：补国服定名、转免方向、组队掉落下调
UPDATE games SET policy_note = policy_note || ' ★ v4.74.0 补（官方直源）：国服定名《流放之路:降临》（腾讯发行，poe2.qq.com）；公测（转免）预约已官宣（官网新闻 2026-05-09），媒体（IT之家 2026-08-27 科隆展报道）称 2026-12-18 转免+1.0 完整版本，日期以官方后续公告为准；国服专属组队稀有通货掉落在 +75% 基础上再 -20%（官网公告 2026-05-27）；基准通货 chaos 沿用国际服口径。',
 updated_at = strftime('%s','now')*1000
 WHERE code='poe2' AND policy_note NOT LIKE '%v4.74.0 补%';

-- 魔兽世界：补四条产品线并行说明
UPDATE games SET policy_note = policy_note || ' ★ v4.74.0 补（官方直源 shop.battlenet.com.cn）：魔兽现四条产品线并行——正式服 / 《魔兽世界:“无限”》（2026-11-05 全球同步上线，游戏时间制）/ 经典怀旧服 / 泰坦重铸服务器「时光」；部分礼包物品跨正式服+无限+时光通用，不可用于经典怀旧服。「无限」为独立新产品线（见 games 表 wowf 行），资产与数据不可互相外推。',
 updated_at = strftime('%s','now')*1000
 WHERE code='wow' AND policy_note NOT LIKE '%v4.74.0 补%';
