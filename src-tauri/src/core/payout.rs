// T-FIN-08 变现路径提示卡片（v4.5.0 / M-B1）
//
// ⚠️ 本模块**只做提示**，不产生任何变现行为，也不承诺任何收益。
//   - 只列「官方」渠道类别（拍卖行 / 官方寄售 / 官方回收等），不列任何第三方、非官方、私下交易。
//   - 不编造成交价、收益率、回本周期。所有数值以用户自己的汇率台账 / 账本为准。
//   - 附风险提醒（账号安全、平台手续费、汇率波动、官方封禁）。
//   这正好补上架构审计里确认的「M-B1 变现提示卡片缺失」。
//
// 架构定位：纯逻辑层（core/*），函数签名 `fn payout_guide(conn, game_id) -> Result<_, String>`，
// 与 cost/exchange 同构；不依赖 Tauri State（DI 由 ipc 层负责）。每条关键路径都写结构化日志。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::log;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayoutChannel {
    /// 渠道类别（如「游戏内拍卖行」「官方寄售系统」）
    pub name: String,
    /// 说明：去哪里、注意什么
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskNote {
    /// 风险等级：high / mid / low
    pub level: String,
    pub text: String,
}

/// ★ v4.30.0：每游戏「官方变现结算」实证信息（只写官方已公布的渠道与费率）。
///
/// 数据源：各游戏官方藏宝阁 / 官方 Market / 官方公告（核实日期 2026-09-30）。
/// 严守「诚实纪律」：
///   - 不编造成交价 / 收益率 / 回本周期，费率只写官方已公布的百分比与门槛；
///   - 不含任何 http 网址（不把可能失效 / 钓鱼的链接递给用户）；
///   - 不列任何第三方 / 私下交易渠道；
///   - `rmb_channel=false` 时明确「无官方人民币提现通道」（这正是用户反馈"搬不到钱"的根因）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficialCashout {
    /// 官方结算渠道名称（如「藏宝阁」「Market」）
    pub channel: String,
    /// 官方已公布的费率 / 手续费说明（不编数字，只写官方口径）
    pub fee_note: String,
    /// 会员 / 门槛要求（无则 None）
    pub membership_gate: Option<String>,
    /// 是否有官方人民币提现 / 充值通道（false = 只能游戏内循环，无法直接落地人民币）
    pub rmb_channel: bool,
    /// 补充说明（无则 None）
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayoutGuide {
    pub game_code: Option<String>,
    pub game_name: Option<String>,
    /// 官方变现渠道类别（绝不列第三方 / 私下交易）
    pub channels: Vec<PayoutChannel>,
    /// ★ v4.30.0：已核实的官方变现结算（按游戏 code 查表，未核实游戏为 None）
    pub official_cashout: Option<OfficialCashout>,
    /// 风险提醒
    pub risks: Vec<RiskNote>,
    /// 固定免责声明（不承诺收益）
    pub disclaimer: String,
    pub generated_at: i64,
}

/// 各游戏通用的官方渠道类别。
///
/// ★ 刻意**不写具体网址**：本工具无法核实每个游戏当下的官方地址，
///   编一个 URL 等于把一个可能失效 / 钓鱼的链接递给用户 —— 那比不给更糟。
///   只给类别 + 「以官网公告为准」的提示，用户自己从游戏官网进。
fn official_channels() -> Vec<PayoutChannel> {
    vec![
        PayoutChannel {
            name: "游戏内拍卖行 / 交易行".into(),
            note: "最稳妥：币 / 物在游戏内闭环，不离开账号体系。留意官方手续费与每日上限。".into(),
        },
        PayoutChannel {
            name: "官方寄售 / 官方交易平台".into(),
            note: "部分游戏有官方寄售系统（游戏币↔点券 / 官方货币）。只走游戏官网入口，不点邮件 / 私聊发来的链接。".into(),
        },
        PayoutChannel {
            name: "官方周边 / 回收活动".into(),
            note: "赛季 / 节日官方常开回收活动，价由官方定。以官网公告为准，不预判价格。".into(),
        },
    ]
}

fn risk_notes() -> Vec<RiskNote> {
    vec![
        RiskNote {
            level: "high".into(),
            text: "私下 / 第三方交易有账号被盗、被找回、被封禁风险；本工具不推荐也不提供任何第三方渠道。".into(),
        },
        RiskNote {
            level: "mid".into(),
            text: "到手价受平台手续费（最高可跳到 95%）与汇率波动影响；没记自己的成交价前，本工具不会替你折算。".into(),
        },
        RiskNote {
            level: "mid".into(),
            text: "任何「稳赚」「保底」「内部价」都可能是诈骗。收益是否发生、发生多少，只由你自己的账本说了算。".into(),
        },
        RiskNote {
            level: "low".into(),
            text: "多开 / 脚本违反用户协议，可能连带封号。本工具只读感知，绝不帮你做这些。".into(),
        },
    ]
}

const DISCLAIMER: &str = "本卡片只做渠道提示与风险提醒，不承诺、不保证任何收益。\
是否变现、走哪条路、能换多少，请以你自己的账本与官方公告为准。\
BrickDeck 是只读决策工具，绝不操作游戏、绝不代你交易。";

/// ★ v4.30.0：各游戏「官方变现结算」实证查表（只收录已向官方核实的游戏）。
///
/// 未在此表的游戏返回 None → 卡片回退到通用渠道 + 风险提醒（不静默丢功能）。
/// 费率只写官方已公布的口径；不编收益数字、不含 http、不列第三方。
fn official_cashout_for(code: &str) -> Option<OfficialCashout> {
    match code {
        // 梦幻西游（网易自研）：藏宝阁官方寄售，人民币走网易支付。
        "mhxy" => Some(OfficialCashout {
            channel: "藏宝阁（网易官方寄售）".into(),
            fee_note: "卖家信息费 5%（按交易额扣除）；角色寄售最低 60 元、最高 1000 元。".into(),
            membership_gate: None,
            rmb_channel: true,
            note: Some("梦幻币与角色均经藏宝阁官方结算，人民币到账走网易支付；具体费率以藏宝阁帮助页为准。".into()),
        }),
        // 大话西游2（网易自研）：藏宝阁官方寄售，大话币立买立取、卖家考察期 3 天。
        "dhxy2" => Some(OfficialCashout {
            channel: "藏宝阁（网易官方寄售）".into(),
            fee_note: "大话币信息费 6%（按交易额扣除）；卖家售款需经 3 天考察期方可提取；角色寄售另计信息费。".into(),
            membership_gate: None,
            rmb_channel: true,
            note: Some("大话币立买立取、卖家考察期 3 天；具体以藏宝阁帮助页为准。".into()),
        }),
        // 天下3（网易自研）：藏宝阁官方寄售，天下币 5%、跨服另付 10%+100。
        "tx3" => Some(OfficialCashout {
            channel: "藏宝阁（网易官方寄售）".into(),
            fee_note: "天下币信息费 5%（上限 1000 元）；跨服购物买方另付交易额×10%+100 元（200~3000 元）。".into(),
            membership_gate: None,
            rmb_channel: true,
            note: Some("藏宝阁为天下3 唯一官方人民币结算入口；角色与太初翅膀成交有 15 分钟抽签期。".into()),
        }),
        // 逆水寒（网易自研）：黄金服/畅玩服自由交易，但藏宝阁铜钱/道具暂未开放。
        "nh" => Some(OfficialCashout {
            channel: "藏宝阁（网易官方寄售，部分开放）".into(),
            fee_note: "黄金服/畅玩服支持游戏内自由交易；但藏宝阁的铜钱/道具交易暂未开放，角色交易后续开放。".into(),
            membership_gate: None,
            rmb_channel: false,
            note: Some("当前搬砖产出的铜钱/道具尚无官方人民币结算通道，需等藏宝阁开放对应品类；游戏内自由交易仅限玩家间交换，不落地人民币。具体以官方公告为准。".into()),
        }),
        // 魔兽世界（国服网易运营）：时光徽章官方买金/卖金换月卡，无人民币直接提现。
        "wow" => Some(OfficialCashout {
            channel: "时光徽章 / 拍卖行（官方）".into(),
            fee_note: "时光徽章为官方买金/卖金换游戏时间的渠道；拍卖行为官方交易枢纽。".into(),
            membership_gate: None,
            rmb_channel: false,
            note: Some("国服由网易运营；时光徽章官方买金、卖金换月卡，不提供人民币直接提现。第三方金价网站数字非官方，不采信。".into()),
        }),
        // 永恒之塔2 全球版（NC / Steam）：Market 唯一枢纽，需会员，无官方人民币通道。
        "aion2g" => Some(OfficialCashout {
            channel: "Market（NC 官方交易枢纽）".into(),
            fee_note: "Market 为唯一玩家间交易枢纽（直接 P2P 交易已关闭）；买入需有效会员。".into(),
            membership_gate: Some("买入需有效会员，约 15 美元/月".into()),
            rmb_channel: false,
            note: Some("全球版无官方人民币提现通道；NC 对 RMT 与外挂零容忍。基纳产出只能经 Market 在游戏内循环，无法直接换人民币。".into()),
        }),
        _ => None,
    }
}

/// 取当前游戏的变现提示。
///
/// ★ 入参只用到 game_id（依赖注入走的是 ipc 层的 State<Db>，这里仍是纯函数）。
///   游戏信息查不到时，仍返回通用提示（不报错、不静默丢功能）。
pub fn payout_guide(conn: &Connection, game_id: i64) -> Result<PayoutGuide, String> {
    let (code, name) = match conn
        .query_row(
            "SELECT code, name_cn FROM games WHERE id = ?1",
            rusqlite::params![game_id],
            |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<String>>(1)?)),
        )
        .ok()
    {
        Some(t) => t,
        None => (None, None),
    };

    log::info_kv(
        "payout",
        "guide",
        "生成变现提示卡片",
        &[
            ("game_id".into(), game_id.to_string()),
            ("has_game".into(), (code.is_some()).to_string()),
        ],
    );

    Ok(PayoutGuide {
        game_code: code.clone(),
        game_name: name,
        channels: official_channels(),
        official_cashout: code.as_deref().and_then(official_cashout_for),
        risks: risk_notes(),
        disclaimer: DISCLAIMER.into(),
        generated_at: chrono::Utc::now().timestamp_millis(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::migrate;

    #[test]
    fn 提示卡片结构完整() {
        let c = Connection::open_in_memory().unwrap();
        migrate::run(&c).unwrap();
        let g = payout_guide(&c, 1).unwrap();
        assert!(!g.channels.is_empty(), "至少要有官方渠道类别");
        assert!(!g.risks.is_empty(), "至少要给风险提醒");
        assert!(g.disclaimer.contains("不承诺"), "免责声明必须明确不承诺收益");
        // 风险等级只能是 high / mid / low
        for r in &g.risks {
            assert!(
                ["high", "mid", "low"].contains(&r.level.as_str()),
                "未知风险等级: {}",
                r.level
            );
        }
    }

    #[test]
    fn 渠道不指向第三方或编造网址() {
        let c = Connection::open_in_memory().unwrap();
        migrate::run(&c).unwrap();
        let g = payout_guide(&c, 1).unwrap();
        for ch in &g.channels {
            assert!(!ch.note.contains("http"), "渠道说明不得编造成交网址");
            assert!(!ch.name.contains("第三方"), "只列官方渠道");
        }
    }

    #[test]
    fn 游戏查不到也返回通用提示() {
        let c = Connection::open_in_memory().unwrap();
        migrate::run(&c).unwrap();
        // 不存在的 game_id 不应报错（不静默丢功能）
        let g = payout_guide(&c, 999999).unwrap();
        assert!(g.game_code.is_none());
        assert!(!g.channels.is_empty());
    }

    #[test]
    fn 已核实游戏返回官方结算信息() {
        assert!(official_cashout_for("mhxy").is_some(), "梦幻西游应有官方结算");
        assert!(official_cashout_for("dhxy2").is_some(), "大话西游2应有官方结算");
        assert!(official_cashout_for("tx3").is_some(), "天下3应有官方结算");
        assert!(official_cashout_for("nh").is_some(), "逆水寒应有官方结算");
        assert!(official_cashout_for("wow").is_some(), "魔兽世界应有官方结算");
        assert!(official_cashout_for("aion2g").is_some(), "永恒之塔2全球版应有官方结算");
        assert!(official_cashout_for("nonexistent_code").is_none(), "未核实游戏应回退通用提示");
    }

    #[test]
    fn 官方结算如实标注人民币通道且不含编造网址() {
        // 有官方人民币通道的游戏
        let mhxy = official_cashout_for("mhxy").unwrap();
        assert!(mhxy.rmb_channel, "梦幻西游有官方人民币通道");
        assert!(!mhxy.fee_note.contains("http"), "费率说明不得编网址");
        assert!(!mhxy.channel.contains("第三方"), "只列官方渠道");
        // 无官方人民币通道的游戏（正是"搬不到钱"的根因，必须如实标 false）
        let aion2g = official_cashout_for("aion2g").unwrap();
        assert!(!aion2g.rmb_channel, "全球版无官方人民币提现通道");
        assert!(aion2g.membership_gate.is_some(), "全球版买入需会员门槛");
        let nh = official_cashout_for("nh").unwrap();
        assert!(!nh.rmb_channel, "逆水寒铜钱/道具暂无官方人民币结算");
        let wow = official_cashout_for("wow").unwrap();
        assert!(!wow.rmb_channel, "魔兽世界时光徽章不提供人民币直接提现");
    }
}
