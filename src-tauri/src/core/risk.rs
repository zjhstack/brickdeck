// T-RISK-01 风险总览评估面（v4.6.0 / M-C 风险族 T-G01–G07）
//
// ⚠️ 本模块**只评估、不操作**。它汇总分散在各处的风险判断（账号安全 / 封号、
//    汇率跳档 / 数据陈旧 / 收益可信度 / 周限额度红线 / 多开合规），给用户一页总览。
//    - 不读游戏内存、不模拟输入、不注入（红线 R1/R2/R3）。
//    - 不做任何写操作，纯查询。
//    - 每一条风险都带「证据」——展示数据实际说了什么，不吓人也不粉饰。
//
// ★ 架构定位：与 payout / cost / exchange 同构的纯逻辑层
//    `fn risk_assessment(conn, game_id) -> Result<RiskReport, String>`，
//    依赖注入走 ipc 层的 State<Db>；每条关键路径写结构化日志（core::log）。
//
// ★ 数据诚实铁律：查不到就如实说"无数据可评估"，绝不编一个风险等级。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

// ★ v4.75.0：周键集合改复用 checklist::week_window，本文件不再直接碰
//   completion / Datelike（曾经的"自己拼日历键"就是一处口径分叉缺陷）。
use crate::core::log;

/// 单条风险信号
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskItem {
    /// 风险编号：G01..G07
    pub code: String,
    /// 风险标题
    pub title: String,
    /// 等级：high | mid | low | info
    pub level: String,
    /// 给用户看的解释
    pub text: String,
    /// 证据：数据实际显示了什么（如"近 30 天 12 条完成记录中 9 条依赖过期估算"）
    pub evidence: String,
}

/// 风险总览报告
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RiskReport {
    pub game_code: Option<String>,
    pub game_name: Option<String>,
    pub generated_at: i64,
    pub items: Vec<RiskItem>,
    /// 最高风险等级
    pub max_level: String,
    /// 一句话总结
    pub summary: String,
}

/// 风险等级排序权重（越大越紧急）
fn level_weight(l: &str) -> i64 {
    match l {
        "high" => 3,
        "mid" => 2,
        "low" => 1,
        _ => 0, // info
    }
}

fn level_label(l: &str) -> &'static str {
    match l {
        "high" => "高",
        "mid" => "中",
        "low" => "低",
        _ => "提示",
    }
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// 当前周的「周期键集合」—— 与打卡写入口径、配额池口径**同一份定义**。
///
/// ★ v4.75.0 之前这里自己用 `cycle_key_calendar` 拼「周一 + 7 个日键」，
///   与 completion::cycle_key_for 的**规则感知**口径是两套：
///   用户一旦配了「每日 06:00」这类规则，凌晨 6 点前打的卡键落在前一天，
///   风险总览按日历日拼的键集合就匹配不上 —— 配额统计漏算，
///   而注释里还写着"保证和打卡写入时完全对得上"（界面在说谎）。
///   现在直接复用 checklist::week_window（单/多规则两种口径都在那里）。
fn week_keys(conn: &Connection, game_id: i64) -> Vec<String> {
    crate::core::checklist::week_window(conn, game_id, now_ms())
}

/// 取某游戏的风险总览。game_id 查不到时仍返回报告（items 为空，不报错、不丢功能）。
pub fn risk_assessment(conn: &Connection, game_id: i64) -> Result<RiskReport, String> {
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
        "risk",
        "assessment",
        "生成风险总览",
        &[
            ("game_id".into(), game_id.to_string()),
            ("has_game".into(), (code.is_some()).to_string()),
        ],
    );

    let mut items: Vec<RiskItem> = Vec::new();

    // ── G01 账号封禁 / 风险状态 ──
    items.push(account_status_risk(conn, game_id));
    // ── G02 多开 / 批量运营合规 ──
    items.push(multi_open_risk(conn, game_id));
    // ── G03 汇率跳档 ──
    items.push(rate_jump_risk(conn, game_id));
    // ── G04 数据陈旧（产出 / 汇率记录老化）──
    items.push(data_stale_risk(conn, game_id));
    // ── G05 收益可信度（过度依赖过期估算）──
    items.push(earnings_trust_risk(conn, game_id));
    // ── G06 周限额度红线 ──
    items.extend(quota_redline_risks(conn, game_id));
    // ── G07 任务模板覆盖不足（近空 → 排班不可靠）──
    items.push(template_coverage_risk(conn, game_id));
    // ── G08 官方明文禁止第三方买卖游戏币（2026-10-06 联网核实）──
    if let Some(it) = rmt_ban_risk(code.as_deref()) {
        items.push(it);
    }

    // 去掉 info 级别里"无数据可评估"之外的噪音？保留 info 作为提示，但总结只算 high/mid/low。
    let max_level = items
        .iter()
        .map(|i| level_weight(&i.level))
        .max()
        .unwrap_or(0);
    let max_level = match max_level {
        3 => "high",
        2 => "mid",
        1 => "low",
        _ => "info",
    }
    .to_string();

    let actionable = items
        .iter()
        .filter(|i| i.level == "high" || i.level == "mid")
        .count();
    // ★ v4.41.0：真正「评估过并给出结论」的项数。
    //   level == "info" 的项是**数据不足、无从评估**，不是"评估过且没问题"。
    //   旧版只数 actionable，于是一场全 info 的扫描会输出
    //   「共 7 项信号，均为提示级，未发现需立即关注的风险」——
    //   实际上**什么都没评估出来**，这是空真陈述（见 `AGENTS.md` §8.7）。
    let assessed = items.iter().filter(|i| i.level != "info").count();
    let info_n = items.len() - assessed;

    let summary = if items.is_empty() {
        "暂无可评估的数据。".to_string()
    } else if assessed == 0 {
        format!(
            "共 {} 项信号，全部因数据不足无法评估——这不等于「未发现风险」。\
             录入账号、完成几次任务、记一笔真实成交价后，这里才会给出结论。",
            items.len()
        )
    } else if actionable == 0 && info_n > 0 {
        format!(
            "共 {} 项信号：{} 项已评估且无需立即关注，另有 {} 项因数据不足无法评估。",
            items.len(),
            assessed,
            info_n
        )
    } else if actionable == 0 {
        format!("共 {} 项信号，均已评估，未发现需立即关注的风险。", items.len())
    } else if info_n > 0 {
        // 有需关注项时也要交代：还有一批根本没评出来，别让用户以为"就这几项"
        format!(
            "共 {} 项信号，{} 项需关注（最高级别：{}）；另有 {} 项因数据不足无法评估。\
             详见下方逐项证据。",
            items.len(),
            actionable,
            level_label(&max_level),
            info_n
        )
    } else {
        format!(
            "共 {} 项信号，{} 项需关注（最高级别：{}）。详见下方逐项证据。",
            items.len(),
            actionable,
            level_label(&max_level)
        )
    };

    Ok(RiskReport {
        game_code: code,
        game_name: name,
        generated_at: now_ms(),
        items,
        max_level,
        summary,
    })
}

/// G01 账号封禁 / 风险状态
fn account_status_risk(conn: &Connection, game_id: i64) -> RiskItem {
    let (banned, warn, active) = conn
        .query_row(
            "SELECT
                COALESCE(SUM(CASE WHEN status='banned' THEN 1 ELSE 0 END),0),
                COALESCE(SUM(CASE WHEN status='warn'   THEN 1 ELSE 0 END),0),
                COALESCE(SUM(CASE WHEN status='active' THEN 1 ELSE 0 END),0)
             FROM accounts WHERE game_id=?1",
            rusqlite::params![game_id],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
        )
        .unwrap_or((0, 0, 0));

    if banned > 0 {
        RiskItem {
            code: "G01".into(),
            title: "账号封禁".into(),
            level: "high".into(),
            text: format!("该游戏有 {} 个账号处于封禁状态。被封账号切勿再用同一设备/网络登录其他号，避免连带。", banned),
            evidence: format!("accounts.status='banned' 共 {} 个", banned),
        }
    } else if warn > 0 {
        RiskItem {
            code: "G01".into(),
            title: "账号异常标记".into(),
            level: "mid".into(),
            text: format!("该游戏有 {} 个账号被标记为异常（warn）。建议核对这些账号的最近活动与登录环境。", warn),
            evidence: format!("accounts.status='warn' 共 {} 个；正常 active {} 个", warn, active),
        }
    } else if active == 0 {
        RiskItem {
            code: "G01".into(),
            title: "账号状态".into(),
            level: "info".into(),
            text: "该游戏还没有录入账号，无法评估账号风险。".into(),
            evidence: "accounts 中该游戏 0 条".into(),
        }
    } else {
        RiskItem {
            code: "G01".into(),
            title: "账号状态正常".into(),
            level: "low".into(),
            text: format!("该游戏 {} 个账号状态均为正常（active），无封禁或异常标记。", active),
            evidence: format!("active {} 个，banned 0，warn 0", active),
        }
    }
}

/// G02 多开 / 批量运营合规风险（只读提示，本工具绝不协助多开）
fn multi_open_risk(conn: &Connection, game_id: i64) -> RiskItem {
    let active: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM accounts WHERE game_id=?1 AND status IN ('active','idle','warn')",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    let (level, text) = if active == 0 {
        (
            "info",
            "该游戏没有录入账号，无多开运营可评估。".to_string(),
        )
    } else if active > 10 {
        (
            "mid",
            format!(
                "该游戏录入了 {} 个活跃账号。同时多开大量客户端违反多数游戏的用户协议，\
                 一旦被判定为工作室/批量运营，可能连带封号。BrickDeck 只读感知，绝不帮你做多开或脚本。",
                active
            ),
        )
    } else {
        (
            "low",
            format!(
                "该游戏录入 {} 个活跃账号。多开客户端违反多数游戏用户协议，请自行评估合规风险。\
                 BrickDeck 只读感知，绝不协助多开或脚本。",
                active
            ),
        )
    };

    RiskItem {
        code: "G02".into(),
        title: "多开 / 批量运营合规".into(),
        level: level.into(),
        text,
        evidence: format!("活跃账号 {} 个", active),
    }
}

/// G03 汇率跳档（单币种相邻观测价的最大跳幅）
fn rate_jump_risk(conn: &Connection, game_id: i64) -> RiskItem {
    let mut st = match conn.prepare(
        "SELECT currency_code, cents_per_unit, observed_at
           FROM exchange_rates
          WHERE game_id=?1 AND currency_code IS NOT NULL AND TRIM(currency_code)<>''
          ORDER BY currency_code, observed_at",
    ) {
        Ok(s) => s,
        Err(e) => {
            return RiskItem {
                code: "G03".into(),
                title: "汇率跳档".into(),
                level: "info".into(),
                text: "汇率台账查询失败。".into(),
                evidence: e.to_string(),
            }
        }
    };
    let rows = st
        .query_map(rusqlite::params![game_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        });

    let rows = match rows {
        Ok(r) => r,
        Err(e) => {
            return RiskItem {
                code: "G03".into(),
                title: "汇率跳档".into(),
                level: "info".into(),
                text: "汇率台账读取失败。".into(),
                evidence: e.to_string(),
            }
        }
    };

    // 逐币种计算相邻观测的最大百分比跳幅
    let mut last: Option<(String, f64)> = None;
    let mut worst: f64 = 0.0;
    let mut worst_cur = String::new();
    let mut samples = 0i64;
    for r in rows.flatten() {
        let (cur, val) = (r.0, r.1);
        samples += 1;
        if let Some((ref lc, lv)) = last {
            if lc == &cur && lv != 0.0 {
                let jump = (val - lv).abs() / lv.abs();
                if jump > worst {
                    worst = jump;
                    worst_cur = cur.clone();
                }
            }
        }
        last = Some((cur, val));
    }

    if samples < 2 {
        return RiskItem {
            code: "G03".into(),
            title: "汇率跳档".into(),
            level: "info".into(),
            text: "汇率台账里该游戏样本不足（少于 2 条），无法评估跳档。记下你自己的真实成交价后这里会开始评估。".into(),
            evidence: format!("有效样本 {} 条", samples),
        };
    }

    // 跳幅 > 40% 视为显著（游戏经济波动大，阈值放宽，仅作提示）
    if worst > 0.4 {
        RiskItem {
            code: "G03".into(),
            title: "汇率显著跳档".into(),
            level: "mid".into(),
            text: format!(
                "币种「{}」相邻两次记录最大跳幅约 {:.0}%。游戏内经济波动可能意味着版本/活动冲击，\
                 折算到手价时建议用最新一笔成交价，别拿旧汇率硬套。",
                worst_cur,
                worst * 100.0
            ),
            evidence: format!("{} 最大跳幅 {:.1}%", worst_cur, worst * 100.0),
        }
    } else {
        RiskItem {
            code: "G03".into(),
            title: "汇率平稳".into(),
            level: "low".into(),
            text: "该游戏记录的汇率未见显著跳档。".into(),
            evidence: format!("{} 条样本，最大跳幅 {:.1}%", samples, worst * 100.0),
        }
    }
}

/// G04 数据陈旧（最近一次完成记录 / 最近一次汇率记录距今天数）
fn data_stale_risk(conn: &Connection, game_id: i64) -> RiskItem {
    let day = 86_400_000i64;
    let now = now_ms();

    let last_done: Option<i64> = conn
        .query_row(
            "SELECT MAX(tc.completed_at)
               FROM task_completions tc JOIN accounts a ON a.id=tc.account_id
              WHERE a.game_id=?1",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let last_rate: Option<i64> = conn
        .query_row(
            "SELECT MAX(observed_at) FROM exchange_rates WHERE game_id=?1",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let done_age = last_done.map(|t| (now - t) / day);
    let rate_age = last_rate.map(|t| (now - t) / day);

    // 30 天视为"开始失真"阈值
    let mut flags = Vec::new();
    if let Some(a) = done_age {
        if a > 30 {
            flags.push(format!("完成记录已 {} 天未更新", a));
        }
    }
    if let Some(a) = rate_age {
        if a > 30 {
            flags.push(format!("汇率记录已 {} 天未更新", a));
        }
    }

    // ★ v4.41.0：两条时间戳都没有 = 该游戏一条数据都没有。
    //   旧版直接落进 `flags.is_empty()` 分支，输出「完成记录与汇率记录都在近期更新，
    //   排班/收益数据较可靠」——**一条记录都没有却声称数据可靠**，典型的空真陈述（假绿）。
    if done_age.is_none() && rate_age.is_none() {
        RiskItem {
            code: "G04".into(),
            title: "数据新鲜度".into(),
            level: "info".into(),
            text: "该游戏还没有任何完成记录和汇率记录，无从判断数据新鲜度。\
                   做完几次任务、记一笔真实成交价后，这里才会开始评估。"
                .into(),
            evidence: "完成记录 0 条，汇率记录 0 条".into(),
        }
    } else if flags.is_empty() {
        // 只有一侧有数据时，不许把另一侧也一起说成"近期更新"
        let missing = match (done_age.is_some(), rate_age.is_some()) {
            (true, false) => "；该游戏还没有汇率记录，汇率侧的时效性无从判断",
            (false, true) => "；该游戏还没有完成记录，完成侧的时效性无从判断",
            _ => "",
        };
        RiskItem {
            code: "G04".into(),
            title: "数据新鲜度".into(),
            level: "low".into(),
            text: format!("已有记录都在近期更新，排班/收益数据暂未失真{}。", missing),
            evidence: format!(
                "最近完成 {} 天前，最近汇率 {} 天前",
                done_age.map(|a| a.to_string()).unwrap_or("无记录".into()),
                rate_age.map(|a| a.to_string()).unwrap_or("无记录".into())
            ),
        }
    } else {
        RiskItem {
            code: "G04".into(),
            title: "数据陈旧".into(),
            level: "mid".into(),
            text: format!(
                "{}。太久没新数据，排班与收益估计会失真——做完几次任务、记一笔最新成交价即可刷新。",
                flags.join("；")
            ),
            evidence: format!(
                "完成记录年龄 {:?} 天，汇率记录年龄 {:?} 天",
                done_age, rate_age
            ),
        }
    }
}

/// G05 收益可信度（近 30 天完成记录中，依赖过期/估算值的比例）
fn earnings_trust_risk(conn: &Connection, game_id: i64) -> RiskItem {
    let day = 86_400_000i64;
    let cutoff = now_ms() - 30 * day;

    let (total, stale): (i64, i64) = conn
        .query_row(
            "SELECT COUNT(*),
                    COALESCE(SUM(CASE WHEN fill_confidence IN ('stale','unknown') OR fill_source='template_estimate' THEN 1 ELSE 0 END),0)
               FROM task_completions tc JOIN accounts a ON a.id=tc.account_id
              WHERE a.game_id=?1 AND tc.completed_at >= ?2",
            rusqlite::params![game_id, cutoff],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )
        .unwrap_or((0, 0));

    if total == 0 {
        return RiskItem {
            code: "G05".into(),
            title: "收益可信度".into(),
            level: "info".into(),
            text: "近 30 天没有完成记录，无法评估收益数据可信度。".into(),
            evidence: "近 30 天完成 0 条".into(),
        };
    }

    let ratio = stale as f64 / total as f64;
    if ratio > 0.5 {
        RiskItem {
            code: "G05".into(),
            title: "收益过度依赖估算".into(),
            level: "mid".into(),
            text: format!(
                "近 30 天 {} 条完成记录中，约 {:.0}% 依赖过期或模板估算值，而非你的实测。\
                 收益数字可能偏高/偏低，建议多完成几次真实任务让系统用滚动均值回填。",
                total,
                ratio * 100.0
            ),
            evidence: format!("估算/过期占比 {:.0}%", ratio * 100.0),
        }
    } else {
        RiskItem {
            code: "G05".into(),
            title: "收益可信度良好".into(),
            level: "low".into(),
            text: format!("近 30 天 {} 条完成记录中，多数基于实测值，收益数据较可信。", total),
            evidence: format!("估算/过期占比 {:.0}%", ratio * 100.0),
        }
    }
}

/// G06 周限额度红线（每个配额池本周消耗 vs 周上限）
fn quota_redline_risks(conn: &Connection, game_id: i64) -> Vec<RiskItem> {
    let pools: Vec<(String, String, String, i64)> = match conn.prepare(
        "SELECT code, name, COALESCE(unit,''), weekly_cap
           FROM quota_pools WHERE game_id=?1",
    ) {
        Ok(mut s) => match s.query_map(rusqlite::params![game_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        }) {
            Ok(rows) => rows.flatten().collect(),
            Err(_) => return Vec::new(),
        },
        Err(_) => return Vec::new(),
    };

    if pools.is_empty() {
        return vec![RiskItem {
            code: "G06".into(),
            title: "周限额度".into(),
            level: "info".into(),
            text: "该游戏没有配置周限配额池（如银两袋周限）。有跨副本共享周限的玩法时，在这里建池即可监控红线。".into(),
            evidence: "quota_pools 该游戏 0 条".into(),
        }];
    }

    let keys = week_keys(conn, game_id);
    // 把周期键拼成 IN (?,?,...) 占位符
    let placeholders = {
        let mut s = String::new();
        for (i, _) in keys.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push('?');
            s.push_str(&(3 + i).to_string());
        }
        s
    };
    let mut out = Vec::new();
    for (code, name, unit, cap) in pools {
        // 本周消耗：按 task_completions.cycle_key 落在「周键 + 7 日键」内的记录合计
        // （与打卡写入口径一致，避免漏算 daily/weekly 两种周期键）
        // ★ v4.73.0：乘 COALESCE(tc.runs, 1) —— 一条记录可代表多次通关
        //   （与 checklist::quota_status 同口径；两处各算一套就会一个说打满一个说没打满）。
        let sql = format!(
            "SELECT COALESCE(SUM(COALESCE(t.quota_units_per_run,0) * COALESCE(tc.runs,1)),0)
               FROM task_completions tc JOIN task_templates t ON t.id=tc.template_id
              WHERE t.game_id=?1 AND t.quota_pool_code=?2 AND t.archived_at IS NULL
                AND tc.cycle_key IN ({})",
            placeholders
        );
        let mut prms: Vec<rusqlite::types::Value> =
            vec![rusqlite::types::Value::Integer(game_id), rusqlite::types::Value::Text(code.clone())];
        prms.extend(keys.iter().cloned().map(rusqlite::types::Value::Text));

        let used: i64 = conn
            .query_row(&sql, rusqlite::params_from_iter(prms), |r| r.get(0))
            .unwrap_or(0);

        let ratio = if cap > 0 { used as f64 / cap as f64 } else { 0.0 };
        // ★ v4.41.0：cap<=0（没填周限上限）时 ratio 恒为 0，旧版会落进 else 分支输出
        //   「消耗 X / 0，远未到红线」——**上限都不知道，凭什么说远未到红线**（假绿）。
        let (level, text) = if cap <= 0 {
            (
                "info",
                format!(
                    "「{}」没有设置周限上限（weekly_cap={}），无从判断是否接近红线。\
                     到配额池里填上该玩法的官方周上限，这里才会开始监控。",
                    name, cap
                ),
            )
        } else if used >= cap {
            (
                "high",
                format!(
                    "「{}」本周已消耗 {} / {} {}，触及周限红线——打满后其余副本不再产出。\
                     本周内不要再为该池安排产出任务。",
                    name, used, cap, unit
                ),
            )
        } else if ratio >= 0.8 {
            (
                "mid",
                format!(
                    "「{}」本周已消耗 {} / {} {}（约 {:.0}%），接近周限红线，注意预留。",
                    name,
                    used,
                    cap,
                    unit,
                    ratio * 100.0
                ),
            )
        } else {
            (
                "low",
                format!("「{}」本周消耗 {} / {} {}，远未到红线。", name, used, cap, unit),
            )
        };

        out.push(RiskItem {
            code: "G06".into(),
            title: format!("周限额度·{}", name),
            level: level.into(),
            text,
            evidence: format!("used={} cap={} ratio={:.2}", used, cap, ratio),
        });
    }
    out
}

/// G07 任务模板覆盖不足（近空 → 排班/打卡依据薄弱）
/// ★ v4.50.0：G08 —— 官方明文禁止第三方买卖游戏币。
///
/// # 为什么这条要单列一条规则（G01~G07 都是"数据层面的风险"，这一条不是）
///
/// 2026-10-06 联网核实到的**唯一一条官方明文、且后果写明**的红线：
/// NCsoft 明文警告 AION2 第三方买卖 Kinah / Quna 违反服务条款，
/// 后果**最高为终止账号**，且官方措辞是「第一次也是唯一一次警告」。
///
/// 这与 G01~G07 有本质区别：那七条说的是「你的数据可能不准 / 你的配置可能超限」，
/// 这一条说的是**账号还在不在**。混在数据风险里，用户会按前者的紧迫度对待它。
///
/// # 口径纪律
///
/// 1. **只写官方明文写过的东西。** 措辞里不夸大也不软化：官方说"最高终止账号"，
///    这里就写"最高"，不改成"可能封号"。
/// 2. **不带任何绕过建议。** 本工具是只读台账，绝不提供规避检测的做法
///    （项目红线：与任何具备输入能力的工具零耦合）。
/// 3. **code 用查表，不写死游戏名。** 区服视角不同但产品相同（`aion2` / `aion2g`），
///    两条都列上；表里没有的游戏**不许**被这条规则误伤。
const RMT_BANNED: &[(&str, &str, &str)] = &[
    (
        "aion2",
        "Kinah / Quna",
        "NCsoft 明文警告：第三方买卖 Kinah / Quna 违反服务条款，后果最高为终止账号，\
         且官方措辞为「第一次也是唯一一次警告」。",
    ),
    (
        "aion2g",
        "Kinah / Quna",
        "全球版为同一款产品的区服视角，官方警告同样适用。",
    ),
];

/// G08：只在命中的游戏上返回；其它游戏返回 `None`（不产生噪音项）。
fn rmt_ban_risk(game_code: Option<&str>) -> Option<RiskItem> {
    let code = game_code?;
    let (_, currency, official) = RMT_BANNED.iter().find(|(c, _, _)| *c == code)?;
    Some(RiskItem {
        code: "G08".into(),
        title: "官方禁止第三方买卖该游戏币".into(),
        // ★ 定为 high：这一条的后果是账号能不能保住，不是数据准不准。
        level: "high".into(),
        text: format!(
            "{official}\n\
             这一条与本工具其它风险不是一类：其它说的是「数据可能不准」，\
             这一条说的是**账号还在不在**。\n\
             BrickDeck 是只读台账，不提供也不推荐任何第三方买卖渠道，更不提供规避检测的做法。\
             若你已经在这类平台上交易过，请自行评估风险并到「账号」页把该账号标为高风险。"
        ),
        evidence: format!("{}：官方禁止第三方买卖 {}", code, currency),
    })
}

fn template_coverage_risk(conn: &Connection, game_id: i64) -> RiskItem {
    let total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM task_templates WHERE game_id=?1 AND archived_at IS NULL",
            rusqlite::params![game_id],
            |r| r.get(0),
        )
        .unwrap_or(0);

    if total == 0 {
        RiskItem {
            code: "G07".into(),
            title: "任务模板覆盖".into(),
            level: "mid".into(),
            text: "该游戏还没有任何任务模板。排班与打卡将失去依据——BrickDeck 不编攻略，\
                  请把你在游戏里实际在做的事，到「任务模板」页逐条记成模板，系统会自动排班。".into(),
            evidence: "task_templates 该游戏 0 条".into(),
        }
    } else if total < 5 {
        RiskItem {
            code: "G07".into(),
            title: "任务模板偏少".into(),
            level: "low".into(),
            text: format!(
                "该游戏仅有 {} 条任务模板，覆盖可能不全。发现新的日常/周常值得刷，就去「任务模板」补一条，排班会更准。",
                total
            ),
            evidence: format!("task_templates 该游戏 {} 条", total),
        }
    } else {
        RiskItem {
            code: "G07".into(),
            title: "任务模板覆盖".into(),
            level: "low".into(),
            // ★ v4.41.0：旧版写「覆盖较完整」——系统并不知道该游戏实际有多少日常/周常，
            //   "完整"是**推测**不是检测。改成只说查到的事实 + 明说无从核对。
            text: format!(
                "该游戏有 {} 条任务模板。是否覆盖了该游戏全部日常/周常，系统无从核对——\
                 以你在游戏里实际在做的事为准，发现漏了就去「任务模板」补一条。",
                total
            ),
            evidence: format!("task_templates 该游戏 {} 条", total),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::migrate;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        migrate::run(&c).unwrap();
        c
    }

    /// 用带 ut_ 前缀的唯一 code，避免与 seed 内置七款游戏（zsx/dnf/...）撞 UNIQUE
    /// ★ v4.50.0：把 `migrate::run()` seed 的真实游戏删掉，让夹具完全由测试掌控。
    ///
    /// 起因：G08 的三条用例第一次跑全红，报的是
    /// `UNIQUE constraint failed: games.code` —— 不是规则写错，是
    /// **种子已经插了 aion2 / aion2g / zsx / mhxy / dnf**，我再插一次撞了唯一约束。
    /// 若不删，断言实际在测种子数据，而不是在测 G08。
    fn purge_seeded_games(c: &Connection, codes: &[&str]) {
        for code in codes {
            c.execute("DELETE FROM games WHERE code = ?1", rusqlite::params![code])
                .unwrap();
        }
    }

    fn seed_game(c: &Connection, code: &str) -> i64 {
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, risk_level, created_at, updated_at)
             VALUES (?1,?2,?3,'medium',0,0)",
            rusqlite::params![format!("g-{}", code), code, code],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn seed_account(c: &Connection, game_id: i64, status: &str) {
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, status, created_at, updated_at)
             VALUES (?1,?2,'acc',?3,0,0)",
            rusqlite::params![format!("a-{}-{}", game_id, status), game_id, status],
        )
        .unwrap();
    }

    #[test]
    fn 报告结构完整且含七类风险() {
        let c = mem();
        let gid = seed_game(&c, "ut_zsx");
        let r = risk_assessment(&c, gid).unwrap();
        // 7 类：G01..G07；G06 至少有 1 条（无池时也是 1 条 info）
        assert!(r.items.len() >= 7, "风险项不足 7 类：{}", r.items.len());
        for code in ["G01", "G02", "G03", "G04", "G05", "G06", "G07"] {
            assert!(r.items.iter().any(|i| i.code == code), "缺少风险 {}", code);
        }
        assert!(["high", "mid", "low", "info"].contains(&r.max_level.as_str()));
        assert!(!r.summary.is_empty());
    }

    #[test]
    fn 封禁账号触发高等级() {
        let c = mem();
        let gid = seed_game(&c, "ut_dnf");
        seed_account(&c, gid, "banned");
        let r = risk_assessment(&c, gid).unwrap();
        let g01 = r.items.iter().find(|i| i.code == "G01").unwrap();
        assert_eq!(g01.level, "high");
        assert!(g01.evidence.contains("banned"));
    }

    #[test]
    fn 游戏查不到也返回报告不报错() {
        let c = mem();
        let r = risk_assessment(&c, 999999).unwrap();
        assert!(r.game_code.is_none());
        assert!(!r.items.is_empty());
    }

    #[test]
    fn 无汇率样本时如实说明不可评估() {
        let c = mem();
        let gid = seed_game(&c, "ut_mhxy");
        let r = risk_assessment(&c, gid).unwrap();
        let g03 = r.items.iter().find(|i| i.code == "G03").unwrap();
        assert_eq!(g03.level, "info");
        assert!(g03.text.contains("样本不足") || g03.evidence.contains("0"));
    }

    // ────────────────────────────────────────────────────────────
    // ★ v4.41.0：风险总览里的「空真陈述」防回归守卫
    //
    //   旧缺陷三处，都是"没评出来"被说成了"评过了、没问题"：
    //     ① G04 一条记录都没有 → 「都在近期更新，数据较可靠」
    //     ② 总览总结           → 「均为提示级，未发现需立即关注的风险」
    //     ③ G06 周限上限为 0   → 「消耗 0/0，远未到红线」
    // ────────────────────────────────────────────────────────────

    fn add_pool(c: &Connection, gid: i64, tag: &str, cap: i64) {
        c.execute(
            "INSERT INTO quota_pools (code, game_id, name, unit, weekly_cap, confidence)
             VALUES (?1,?2,'测试池','个',?3,'unconfirmed')",
            rusqlite::params![format!("p-{}-{}", gid, tag), gid, cap],
        )
        .unwrap();
    }

    #[test]
    fn 零数据时g04如实说无从判断而不是说数据可靠() {
        let c = mem();
        let gid = seed_game(&c, "ut_g04");
        let r = risk_assessment(&c, gid).unwrap();
        let g04 = r.items.iter().find(|i| i.code == "G04").unwrap();
        assert_eq!(g04.level, "info", "无完成记录也无汇率记录时应为 info");
        assert!(g04.text.contains("无从判断"), "实际文案：{}", g04.text);
        assert!(
            !g04.text.contains("较可靠"),
            "一条记录都没有，不许说数据较可靠"
        );
    }

    #[test]
    fn 数据不足时总结不许说成已评估无风险() {
        let c = mem();
        let gid = seed_game(&c, "ut_sum");
        let r = risk_assessment(&c, gid).unwrap();
        let info_n = r.items.iter().filter(|i| i.level == "info").count();
        assert!(info_n > 0, "空游戏应有多项因数据不足无法评估");
        assert!(
            r.summary.contains("数据不足"),
            "总结必须交代有多少项没评出来，实际：{}",
            r.summary
        );
        assert!(
            !r.summary.contains("均已评估"),
            "明明有 {} 项没评出来，不许说均已评估",
            info_n
        );
    }

    #[test]
    fn 周限上限为0时如实说无从判断而不是远未到红线() {
        let c = mem();
        let gid = seed_game(&c, "ut_cap0");
        add_pool(&c, gid, "z0", 0);
        let r = risk_assessment(&c, gid).unwrap();
        let g06 = r.items.iter().find(|i| i.code == "G06").unwrap();
        assert_eq!(g06.level, "info");
        assert!(g06.text.contains("无从判断"), "实际文案：{}", g06.text);
        assert!(
            !g06.text.contains("远未到红线"),
            "上限都还没设，凭什么说远未到红线"
        );
    }

    #[test]
    fn 周限上限正常时照常判红线() {
        let c = mem();
        let gid = seed_game(&c, "ut_capok");
        add_pool(&c, gid, "z1", 10);
        let r = risk_assessment(&c, gid).unwrap();
        let g06 = r.items.iter().find(|i| i.code == "G06").unwrap();
        // used=0 / cap=10 → 真的远未到红线，这时说"远未到红线"才是真话
        assert_eq!(g06.level, "low", "实际 {}", g06.level);
        assert!(g06.text.contains("远未到红线"), "实际文案：{}", g06.text);
    }

    /// ★ v4.50.0：G08 —— 官方明文禁止第三方买卖游戏币。
    #[test]
    fn 官方禁止第三方买卖的游戏必须报最高级风险() {
        let c = mem();
        // ★ `migrate::run()` 已经 seed 了 aion2 / aion2g（14 款真实游戏），
        //   直接再插会撞 UNIQUE。先把这两款删掉，让夹具完全由本测试掌控 ——
        //   否则断言实际在测种子数据，不是在测 G08 的规则。
        purge_seeded_games(&c, &["aion2", "aion2g"]);
        let gid = seed_game(&c, "aion2");
        let r = risk_assessment(&c, gid).unwrap();
        let g08 = r.items.iter().find(|i| i.code == "G08").expect("aion2 必须有 G08");
        // ★ 后果是账号能不能保住，不是数据准不准 ⇒ 必须是 high
        assert_eq!(g08.level, "high", "实际 {}", g08.level);
        assert!(g08.text.contains("终止账号"), "必须写明官方写明的后果：{}", g08.text);
        assert!(g08.text.contains("Kinah"), "必须点名被禁的币种");
        // ★ 红线规则不许夹带"绕过"建议
        assert!(
            !g08.text.contains("如何绕过"),
            "文案里出现了不该出现的东西：{}",
            g08.text
        );
    }

    /// 未在表里的游戏不许被 G08 误伤（红线规则最怕的就是"张冠李戴"）。
    #[test]
    fn 表里没有的游戏不会被红线规则误伤() {
        let c = mem();
        purge_seeded_games(&c, &["zsx", "mhxy", "dnf"]);
        for code in ["ut_normal", "zsx", "mhxy", "dnf"] {
            let gid = seed_game(&c, code);
            let r = risk_assessment(&c, gid).unwrap();
            assert!(
                !r.items.iter().any(|i| i.code == "G08"),
                "{} 不该出现 G08",
                code
            );
        }
    }

    /// 全球版（aion2g）是同一款产品的区服视角，同样命中。
    #[test]
    fn 全球版同样命中第三方买卖红线() {
        let c = mem();
        purge_seeded_games(&c, &["aion2g"]);
        let gid = seed_game(&c, "aion2g");
        let r = risk_assessment(&c, gid).unwrap();
        assert!(r.items.iter().any(|i| i.code == "G08"));
    }
}
