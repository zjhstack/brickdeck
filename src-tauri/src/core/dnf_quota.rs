// T-TASK-07 DNF 非等价交易额度分档计算器
//
// ★ 修正此前的错误认知：额度不是固定 20 亿，而是【按账号最高名望分档】。
//   依据：DNF 官方 2025-09-24 公告（0925 版本）
//   来源：https://dnf.qq.com/webplat/info/news_version3/119/495/498/m21449/202509/975840.shtml
//
// ⚠️ 关键：这是【账号最高名望】，不是单角色名望，也不是角色数量。
//    用户 DNF 有 6 个账号 / 80 个角色 —— 角色再多也不能提高额度。

use serde::{Deserialize, Serialize};

/// 额度分档表（按账号最高名望降序匹配）
const TIERS: [(i64, i64); 10] = [
    (80000, 2_000_000_000), // 20 亿
    (75000, 1_500_000_000), // 15 亿
    (70000, 1_000_000_000), // 10 亿
    (65000, 700_000_000),   // 7 亿
    (55000, 500_000_000),   // 5 亿
    (45000, 400_000_000),   // 4 亿
    (40000, 300_000_000),   // 3 亿
    (35000, 200_000_000),   // 2 亿
    (30000, 100_000_000),   // 1 亿
    (0, 50_000_000),        // 0.5 亿
];

pub const QUOTA_EFFECTIVE_FROM: &str = "2025-09-24";
pub const QUOTA_SOURCE_URL: &str =
    "https://dnf.qq.com/webplat/info/news_version3/119/495/498/m21449/202509/975840.shtml";

/// 按账号最高名望查询每月非等价交易额度（单位：金币）
pub fn quota_for_fame(highest_fame: i64) -> i64 {
    for (threshold, quota) in TIERS.iter() {
        if highest_fame >= *threshold {
            return *quota;
        }
    }
    TIERS.last().map(|t| t.1).unwrap_or(50_000_000)
}

/// 额度使用状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotaStatus {
    pub highest_fame: i64,
    pub monthly_quota: i64,
    pub used: i64,
    pub remaining: i64,
    pub usage_rate: f64,
    /// 预警等级：none / warn(80%) / high(90%) / critical(95%)
    pub alert_level: String,
    pub effective_from: String,
    pub source_url: String,
}

impl QuotaStatus {
    pub fn compute(highest_fame: i64, used: i64) -> Self {
        let quota = quota_for_fame(highest_fame);
        let remaining = (quota - used).max(0);
        let rate = if quota > 0 {
            used as f64 / quota as f64
        } else {
            1.0
        };
        let alert = if rate >= 0.95 {
            "critical"
        } else if rate >= 0.90 {
            "high"
        } else if rate >= 0.80 {
            "warn"
        } else {
            "none"
        };
        Self {
            highest_fame,
            monthly_quota: quota,
            used,
            remaining,
            usage_rate: rate,
            alert_level: alert.to_string(),
            effective_from: QUOTA_EFFECTIVE_FROM.to_string(),
            source_url: QUOTA_SOURCE_URL.to_string(),
        }
    }
}

/// 金币寄售手续费（按报价偏离均价惩罚，非固定税率）
///
/// | 报价 vs 均价 | 手续费 |
/// |---|---|
/// | < 40% | 无法上架 |
/// | 40%–150% | 5%（优惠券 1%） |
/// | 150%–160% | 30% |
/// | 160%+ | 40% → 50% → 最高 95% |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConsignmentFee {
    /// 无法上架
    Rejected,
    /// 可上架，费率
    Rate { permille: i64 },
}

pub fn consignment_fee(list_price: f64, avg_price: f64, use_coupon: bool) -> ConsignmentFee {
    if avg_price <= 0.0 {
        return ConsignmentFee::Rejected;
    }
    let ratio = list_price / avg_price;
    if ratio < 0.40 {
        return ConsignmentFee::Rejected;
    }
    let permille = if ratio <= 1.50 {
        if use_coupon {
            10
        } else {
            50
        } // 1% / 5%
    } else if ratio <= 1.60 {
        300 // 30%
    } else if ratio <= 1.70 {
        400 // 40%
    } else if ratio <= 1.80 {
        500 // 50%
    } else {
        950 // 95%
    };
    ConsignmentFee::Rate { permille }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 分档边界正确() {
        assert_eq!(quota_for_fame(80000), 2_000_000_000);
        assert_eq!(quota_for_fame(79999), 1_500_000_000);
        assert_eq!(quota_for_fame(75000), 1_500_000_000);
        assert_eq!(quota_for_fame(74999), 1_000_000_000);
        assert_eq!(quota_for_fame(30000), 100_000_000);
        assert_eq!(quota_for_fame(29999), 50_000_000);
        assert_eq!(quota_for_fame(0), 50_000_000);
    }

    #[test]
    fn 角色数不影响额度() {
        // 80 个角色但名望低，额度仍然很低 —— 这是关键修正点
        assert_eq!(quota_for_fame(10000), 50_000_000);
    }

    #[test]
    fn 预警等级正确() {
        let s = QuotaStatus::compute(80000, 1_600_000_000); // 80%
        assert_eq!(s.alert_level, "warn");
        let s = QuotaStatus::compute(80000, 1_800_000_000); // 90%
        assert_eq!(s.alert_level, "high");
        let s = QuotaStatus::compute(80000, 1_900_000_000); // 95%
        assert_eq!(s.alert_level, "critical");
        let s = QuotaStatus::compute(80000, 100_000_000); // 5%
        assert_eq!(s.alert_level, "none");
    }

    #[test]
    fn 超额不产生负剩余() {
        let s = QuotaStatus::compute(30000, 999_999_999);
        assert_eq!(s.remaining, 0);
    }

    #[test]
    fn 寄售手续费分档正确() {
        assert_eq!(
            consignment_fee(30.0, 100.0, false),
            ConsignmentFee::Rejected
        );
        assert_eq!(
            consignment_fee(100.0, 100.0, false),
            ConsignmentFee::Rate { permille: 50 }
        );
        assert_eq!(
            consignment_fee(100.0, 100.0, true),
            ConsignmentFee::Rate { permille: 10 }
        );
        assert_eq!(
            consignment_fee(155.0, 100.0, false),
            ConsignmentFee::Rate { permille: 300 }
        );
        assert_eq!(
            consignment_fee(200.0, 100.0, false),
            ConsignmentFee::Rate { permille: 950 }
        );
    }
}
