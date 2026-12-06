-- 成本项与手续费规则 seed
-- ⚠️ 全部为占位示例，金额需用户按实际情况修改。
--    这里只提供「常见项」的结构示范，不替用户决定花多少钱。

-- 1) 常见成本项（默认禁用，用户启用后填真实金额）
INSERT OR IGNORE INTO cost_items
  (uuid, name, kind, amount_cents, period, scope, useful_life_months, note, enabled, created_at, updated_at)
VALUES
 ('ci-elec',  '电费（示例：300W × 4h/天）', 'electricity', 2160, 'monthly', 'global', NULL,
  '按 300W、每天 4 小时、0.6 元/度估算。请按实际功率与电价修改', 0, strftime('%s','now')*1000, strftime('%s','now')*1000),
 ('ci-hw',    '电脑折旧（示例：6000元/36月）', 'hardware', 600000, 'one_time', 'global', 36,
  '按整机 6000 元、寿命 36 个月摊。请按实际配置修改', 0, strftime('%s','now')*1000, strftime('%s','now')*1000),
 ('ci-net',   '宽带（示例：100元/月）', 'other', 10000, 'monthly', 'global', NULL,
  '按实际宽带费修改', 0, strftime('%s','now')*1000, strftime('%s','now')*1000);

-- DNF 月卡/会员（示例，禁用待启用）
INSERT OR IGNORE INTO cost_items
  (uuid, name, kind, amount_cents, period, scope, scope_ref, game_id, note, enabled, created_at, updated_at)
SELECT 'ci-dnf-card', 'DNF 相关支出（示例）', 'subscription', 3000, 'monthly', 'game', g.id, g.id,
  '请按实际填写（如黑钻、会员等）', 0, strftime('%s','now')*1000, strftime('%s','now')*1000
  FROM games g WHERE g.code='dnf';

-- 2) DNF 金币寄售手续费档位（官方公开规则，标 confirmed）
--    报价/均价 < 40% 无法上架；40%-150% 收 5%（券 1%）；150%-160% 30%；
--    160%-170% 40%；170%-180% 50%；180%+ 95%
INSERT OR IGNORE INTO fee_rules
  (uuid, game_id, platform, ratio_min, ratio_max, fee_permille, is_rejected, note, confidence, created_at)
SELECT 'fr-dnf-1', g.id, '金币寄售', 0.0, 0.40, 0, 1, '低于均价 40% 无法上架', 'confirmed', strftime('%s','now')*1000
  FROM games g WHERE g.code='dnf';
INSERT OR IGNORE INTO fee_rules
  (uuid, game_id, platform, ratio_min, ratio_max, fee_permille, is_rejected, note, confidence, created_at)
SELECT 'fr-dnf-2', g.id, '金币寄售', 0.40, 1.50, 50, 0, '正常区间 5%（使用优惠券 1%）', 'confirmed', strftime('%s','now')*1000
  FROM games g WHERE g.code='dnf';
INSERT OR IGNORE INTO fee_rules
  (uuid, game_id, platform, ratio_min, ratio_max, fee_permille, is_rejected, note, confidence, created_at)
SELECT 'fr-dnf-3', g.id, '金币寄售', 1.50, 1.60, 300, 0, '偏离 150%-160% 惩罚性 30%', 'confirmed', strftime('%s','now')*1000
  FROM games g WHERE g.code='dnf';
INSERT OR IGNORE INTO fee_rules
  (uuid, game_id, platform, ratio_min, ratio_max, fee_permille, is_rejected, note, confidence, created_at)
SELECT 'fr-dnf-4', g.id, '金币寄售', 1.60, 1.70, 400, 0, '偏离 160%-170% 惩罚性 40%', 'confirmed', strftime('%s','now')*1000
  FROM games g WHERE g.code='dnf';
INSERT OR IGNORE INTO fee_rules
  (uuid, game_id, platform, ratio_min, ratio_max, fee_permille, is_rejected, note, confidence, created_at)
SELECT 'fr-dnf-5', g.id, '金币寄售', 1.70, 1.80, 500, 0, '偏离 170%-180% 惩罚性 50%', 'confirmed', strftime('%s','now')*1000
  FROM games g WHERE g.code='dnf';
INSERT OR IGNORE INTO fee_rules
  (uuid, game_id, platform, ratio_min, ratio_max, fee_permille, is_rejected, note, confidence, created_at)
SELECT 'fr-dnf-6', g.id, '金币寄售', 1.80, 999.0, 950, 0, '偏离 180%+ 最高 95%', 'confirmed', strftime('%s','now')*1000
  FROM games g WHERE g.code='dnf';

-- 3) 梦幻西游藏宝阁手续费（官方公开：交易额的 5%，最低 60 元）
--    ⚠️ 藏宝阁为【人民币交易】平台，与游戏币比例无关，此处仅登记费率结构
INSERT OR IGNORE INTO fee_rules
  (uuid, game_id, platform, ratio_min, ratio_max, fee_permille, is_rejected, note, confidence, created_at)
SELECT 'fr-mhxy-1', g.id, '藏宝阁', 0.0, 999.0, 50, 0,
  '藏宝阁手续费为交易额 5%（官方口径），具体以页面显示为准', 'confirmed', strftime('%s','now')*1000
  FROM games g WHERE g.code='mhxy';

-- ✅ 说明：以上金额均为示例占位且默认禁用（enabled=0），
--    需用户在「成本时薪」页启用并改为真实数值，否则不参与计算。
