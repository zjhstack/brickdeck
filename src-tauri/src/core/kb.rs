// 本地知识检索（零下载关键词召回）
// ══════════════════════════════════════════════════════════════
// ⚠️ 这是 RAG「语义向量召回」的**离线可行版**：本机没有嵌入模型（无 bge-m3 之类
//    GGUF），做不了向量化。所以改用纯 Rust 的**词频 / 短语重合**打分，
//    从攻略库（guide_entries）与游戏更新记录（game_updates）里召回最相关的若干条。
//    ★ 零新增依赖、零下载、完全离线 —— 用户明确「本地模型不要下、按规划继续」，
//      本功能即为该约束下的 RAG 落地形态。
//
// ★ 安全：召回结果只含本应用自己的文字资料（攻略/更新），绝不含任何密钥/授权码。
//   调用方负责在提示词里明确"只依据以下资料回答"。

use rusqlite::Connection;
use serde::Serialize;

// 攻略库现有查询（list_guides / list_updates）作为召回的数据源，复用同一套口径
use crate::core::guide;
// ★ v4.11.0：云端嵌入（语义召回）。未配置/失败时自动退回下面的关键词召回。

#[derive(Debug, Clone, Serialize)]
pub struct KbHit {
    /// "guide" | "update"
    pub source: String,
    pub id: i64,
    pub title: String,
    /// 攻略 = 分类中文名；更新 = "版本 · 来源"
    pub category: String,
    /// 截断后的正文摘要（去换行）
    pub snippet: String,
    /// 相关度（>=0，越大越相关；0 表示完全不沾边）
    pub score: f32,
    /// ★ v4.21.0：该条目登记的来源网址（攻略/更新的 source_url）。
    ///   供「联网 RAG」据它去抓来源页正文，并作为回答的出处。可能为空串。
    pub url: String,
}

/// 检索结果：`mode` 说明本次用的是哪种召回，供界面如实显示。
#[derive(Debug, Clone, Serialize)]
pub struct KbResult {
    /// "semantic"（云端向量语义召回） | "keyword"（本地关键词召回）
    pub mode: String,
    pub hits: Vec<KbHit>,
}

// 字段权重：标题最重，正文最轻
const W_TITLE: f32 = 3.0;
const W_TAGLOC: f32 = 2.0; // tags / location / version
const W_SUMMARY: f32 = 1.5;
const W_BODY: f32 = 1.0;

/// 把查询切成词项，同时保留整句作为短语。
///
/// ★ 中文没有空白，整句作为一个词项时 `score_field` 的 phrase 分支仍能整句命中；
///   英文/多关键词用空白切分，各词项独立计分。常见标点也当分隔符，避免把
///   "银两,日常" 当成一个整体词。
fn tokenize(q: &str) -> (Vec<String>, String) {
    let phrase = q.trim().to_lowercase();
    let mut terms: Vec<String> = phrase
        .split(|c: char| {
            c.is_whitespace() || c == ',' || c == '，' || c == ';' || c == '；' || c == '/' || c == '、'
        })
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    // 去重（保留顺序）
    let mut seen = std::collections::HashSet::new();
    terms.retain(|t| seen.insert(t.clone()));
    (terms, phrase)
}

/// 对单个文本字段打分：
///   - 整句短语出现 → 大权重（标题级命中）
///   - 各词项出现次数累加（子串匹配，对中文子串也有效）
fn score_field(text: &str, weight: f32, terms: &[String], phrase: &str) -> f32 {
    if weight == 0.0 {
        return 0.0;
    }
    let t = text.to_lowercase();
    let mut s = 0.0f32;
    if !phrase.is_empty() && t.contains(phrase) {
        s += weight * 5.0;
    }
    for term in terms {
        if term.is_empty() {
            continue;
        }
        // ★ 子串计数：用 str::matches 避免引入 regex 依赖；对中文子串同样有效
        let cnt = t.matches(term.as_str()).count();
        if cnt > 0 {
            s += weight * (cnt as f32);
        }
    }
    s
}

/// 截断正文成单行摘要（最多 max 个字符，超出加省略号）
fn snippet_of(text: &str, max: usize) -> String {
    let flat: String = text.chars().map(|c| if c == '\n' { ' ' } else { c }).collect();
    let n = flat.chars().count();
    if n > max {
        format!("{}…", flat.chars().take(max).collect::<String>())
    } else {
        flat
    }
}

/// 关键词召回：在攻略库 + 更新记录里做加权词频打分，取 top_k 条。
///
/// ★ 直接复用 guide::list_guides / list_updates 取全量（按 game_id 过滤后内存算），
///   与攻略库现有查询口径一致，零新增 SQL、零新增参数绑定风险。
///   这是**离线兜底**：云端嵌入不可用（未配置 / 断网 / 限流）时保证检索仍能用。
pub fn keyword_search(conn: &Connection, game_id: i64, query: &str, top_k: usize) -> Result<Vec<KbHit>, String> {
    let (terms, phrase) = tokenize(query);
    if terms.is_empty() {
        return Ok(Vec::new()); // 空查询直接返回空，不浪费计算
    }

    let mut hits: Vec<KbHit> = Vec::new();

    // ── 攻略条目 ──
    let guides = guide::list_guides(conn, game_id, None, None, None, None)?;
    for g in &guides {
        let mut s = 0.0f32;
        s += score_field(&g.title, W_TITLE, &terms, &phrase);
        s += score_field(&g.tags, W_TAGLOC, &terms, &phrase);
        s += score_field(&g.location, W_TAGLOC, &terms, &phrase);
        s += score_field(&g.summary, W_SUMMARY, &terms, &phrase);
        s += score_field(&g.body, W_BODY, &terms, &phrase);
        if s > 0.0 {
            let snippet = if !g.summary.is_empty() {
                snippet_of(&g.summary, 120)
            } else {
                snippet_of(&g.body, 120)
            };
            hits.push(KbHit {
                source: "guide".into(),
                id: g.id,
                title: g.title.clone(),
                category: g.category_label.clone(),
                snippet,
                score: s,
                url: g.source_url.clone(),
            });
        }
    }

    // ── 游戏更新记录 ──
    let updates = guide::list_updates(conn, game_id, None)?;
    for u in &updates {
        let mut s = 0.0f32;
        s += score_field(&u.title, W_TITLE, &terms, &phrase);
        s += score_field(&u.version, W_TAGLOC, &terms, &phrase);
        s += score_field(&u.summary, W_SUMMARY, &terms, &phrase);
        s += score_field(&u.impact, W_SUMMARY, &terms, &phrase);
        s += score_field(&u.body, W_BODY, &terms, &phrase);
        if s > 0.0 {
            let cat = if u.version.trim().is_empty() {
                u.source_label.clone()
            } else {
                format!("{} · {}", u.version, u.source_label)
            };
            let snippet = if !u.summary.is_empty() {
                snippet_of(&u.summary, 120)
            } else if !u.impact.is_empty() {
                snippet_of(&u.impact, 120)
            } else {
                snippet_of(&u.body, 120)
            };
            hits.push(KbHit {
                source: "update".into(),
                id: u.id,
                title: u.title.clone(),
                category: cat,
                snippet,
                score: s,
                url: u.source_url.clone(),
            });
        }
    }

    // 按分数降序，取 top_k
    hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    hits.truncate(top_k);
    Ok(hits)
}

// ───────────────────────── 语义召回（云端嵌入）─────────────────────────

/// 语义召回的相似度下限。低于此值视为「不相关」—— 宁可返回空（→ 关键词兜底），
/// 也不把噪声塞进 AI 上下文。
const SEMANTIC_MIN: f32 = 0.35;

/// 一条待召回的文档（攻略或更新），带拼好的检索文本
struct Doc {
    source: &'static str,
    id: i64,
    title: String,
    category: String,
    /// 拼给嵌入模型的全文（标题置前且重复一次，提升标题命中的权重）
    text: String,
    snippet: String,
    /// ★ v4.21.0：来源网址，随命中回传以支持「联网 RAG」抓取
    url: String,
}

fn collect_docs(conn: &Connection, game_id: i64) -> Result<Vec<Doc>, String> {
    let mut docs: Vec<Doc> = Vec::new();
    for g in guide::list_guides(conn, game_id, None, None, None, None)? {
        let text = format!(
            "{}\n{}\n{}\n{}\n{}\n{}",
            g.title, g.category_label, g.location, g.tags, g.summary, g.body
        );
        let snippet = if !g.summary.is_empty() {
            snippet_of(&g.summary, 120)
        } else {
            snippet_of(&g.body, 120)
        };
        docs.push(Doc {
            source: "guide",
            id: g.id,
            title: g.title,
            category: g.category_label,
            text,
            snippet,
            url: g.source_url,
        });
    }
    for u in guide::list_updates(conn, game_id, None)? {
        let cat = if u.version.trim().is_empty() {
            u.source_label.clone()
        } else {
            format!("{} · {}", u.version, u.source_label)
        };
        let text = format!("{}\n{}\n{}\n{}\n{}", u.title, cat, u.summary, u.impact, u.body);
        let snippet = if !u.summary.is_empty() {
            snippet_of(&u.summary, 120)
        } else if !u.impact.is_empty() {
            snippet_of(&u.impact, 120)
        } else {
            snippet_of(&u.body, 120)
        };
        docs.push(Doc {
            source: "update",
            id: u.id,
            title: u.title,
            category: cat,
            text,
            snippet,
            url: u.source_url,
        });
    }
    Ok(docs)
}

/// ★ v4.161.0：分阶段召回的中间产物。
///
/// 阶段 ①（**持短锁**）：从库里读出待召回文档 + 先算好关键词召回结果。
/// 阶段 ②（**放锁后**）：v4.167.0 起为纯本地关键词返回（云端嵌入已随 AI 板块移除）。
///
/// ★ 历史原因（保留说明）：旧版此处会联网做嵌入，放在主库 Mutex<Connection> 里
///   曾冻住整个应用几十秒。v4.167.0 移除嵌入后本段已不联网，但两段式结构保留，
///   以免将来再接回任何联网能力时重犯同一个错。
pub struct KbPrepared {
    /// 待召回文档（阶段 ① 从库里读出，之后不再需要连接）
    docs: Vec<Doc>,
    /// 关键词召回结果（阶段 ① 算好）
    keyword_hits: Vec<KbHit>,
}

/// 阶段 ①：读文档 + 关键词召回。**只读库、不联网**，可以在短锁内完成。
pub fn prepare(
    conn: &Connection,
    game_id: i64,
    query: &str,
    top_k: usize,
) -> Result<KbPrepared, String> {
    let (terms, _) = tokenize(query);
    if terms.is_empty() {
        return Ok(KbPrepared { docs: Vec::new(), keyword_hits: Vec::new() });
    }
    let docs = collect_docs(conn, game_id)?;
    let keyword_hits = keyword_search(conn, game_id, query, top_k)?;
    Ok(KbPrepared { docs, keyword_hits })
}

/// 阶段 ②：对外的检索入口（**可能联网**，调用方须已释放数据库锁）。
/// 语义召回优先，失败 / 无命中则退回关键词召回。
/// ★ 永远返回一个 `mode`，界面据此如实显示本次用的是哪种召回。
pub fn search_prepared(p: &KbPrepared, _query: &str, _top_k: usize) -> KbResult {
    // ★ v4.167.0：云端嵌入随 AI 板块移除，检索固定走本地关键词召回。
    //   `mode` 仍如实返回，界面无需改动。
    KbResult { mode: "keyword".into(), hits: p.keyword_hits.clone() }
}

/// 对外入口：语义召回优先，失败 / 无命中则退回关键词召回。
/// ★ 永远返回一个 `mode`，界面据此如实显示本次用的是哪种召回。
///
/// ⚠️ 旧版单入口（内部联网）。保留给不需要拆锁的调用方 / 单测；
///   IPC 层请改用 `prepare` + `search_prepared`（放锁后联网）。
pub fn search(
    conn: &Connection,
    game_id: i64,
    query: &str,
    top_k: usize,
) -> Result<KbResult, String> {
    let (terms, _) = tokenize(query);
    if terms.is_empty() {
        return Ok(KbResult { mode: "keyword".into(), hits: Vec::new() });
    }
    Ok(KbResult { mode: "keyword".into(), hits: keyword_search(conn, game_id, query, top_k)? })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::guide;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        crate::data::migrate::run(&c).unwrap();
        c
    }

    fn first_game(c: &Connection, code: &str) -> i64 {
        c.query_row("SELECT id FROM games WHERE code=?1", rusqlite::params![code], |r| r.get(0))
            .unwrap()
    }

    /// 清空某游戏 seed 来的攻略/更新，避免断言被无关词干扰
    fn clear_game(c: &Connection, game_id: i64) {
        for e in guide::list_guides(c, game_id, None, None, None, None).unwrap() {
            guide::delete_guide(c, e.id).unwrap();
        }
        for u in guide::list_updates(c, game_id, None).unwrap() {
            guide::delete_update(c, u.id).unwrap();
        }
    }

    #[test]
    fn 空查询返回空而不报错() {
        let c = mem();
        let g = first_game(&c, "zsx");
        let r = keyword_search(&c, g, "   ", 5).unwrap();
        assert!(r.is_empty(), "空查询不该召回任何东西");
    }

    #[test]
    fn 无嵌入模型也能靠词频召回() {
        // ★ v4.10.2 核心守卫：本机没有 bge-m3 之类的嵌入模型，
        //   零下载前提下必须仍能从攻略库/更新记录召回相关条目。
        let c = mem();
        let g = first_game(&c, "zsx");
        clear_game(&c, g);

        guide::save_guide(
            &c,
            &guide::SaveGuide {
                id: None,
                game_id: g,
                category: "equip_spot".into(),
                title: "北荒战云掉落点".into(),
                summary: "每日银两产出".into(),
                body: "在北荒地图击败精英怪可掉落银两".into(),
                location: "北荒".into(),
                source_url: String::new(),
                source_type: "community".into(),
                confidence: "unconfirmed".into(),
                tags: "银两,日常".into(),
                game_version: String::new(),
                sort_order: None,
            },
        )
        .unwrap();
        guide::save_update(
            &c,
            &guide::SaveUpdate {
                id: None,
                game_id: g,
                version: "1.2".into(),
                title: "版本更新：新增北荒副本".into(),
                summary: String::new(),
                body: "本次更新开放北荒副本，影响日常搬砖路线".into(),
                impact: "搬砖路线变化".into(),
                source_url: String::new(),
                source_type: "official".into(),
                confidence: "confirmed".into(),
                announced_at: Some(1_700_000_000_000),
            },
        )
        .unwrap();

        // 中文整句查询应命中攻略
        let r = keyword_search(&c, g, "北荒 银两", 5).unwrap();
        assert!(!r.is_empty(), "应该召回至少一条");
        assert!(
            r.iter().any(|h| h.source == "guide" && h.title.contains("北荒")),
            "应召回攻略：{}",
            r.iter().map(|h| h.title.as_str()).collect::<Vec<_>>().join(" / ")
        );
        assert!(r[0].score > 0.0, "命中条目分数应 > 0");

        // 英文/多词关键词也能召回更新
        let r2 = keyword_search(&c, g, "副本 路线", 5).unwrap();
        assert!(r2.iter().any(|h| h.source == "update"), "应召回更新记录");

        // 返回结构字段完整、无非空
        for h in r.iter().chain(r2.iter()) {
            assert!(!h.title.is_empty());
            assert!(!h.category.is_empty());
            assert!(h.score >= 0.0);
        }
    }

    #[test]
    fn 完全不相关的查询不召回() {
        let c = mem();
        let g = first_game(&c, "zsx");
        let r = keyword_search(&c, g, "zzzz不存在的词zzzz", 5).unwrap();
        assert!(r.is_empty(), "不相关查询应返回空");
    }

    #[test]
    fn top_k上限生效() {
        let c = mem();
        let g = first_game(&c, "zsx");
        clear_game(&c, g);
        for i in 0..8 {
            guide::save_guide(
                &c,
                &guide::SaveGuide {
                    id: None,
                    game_id: g,
                    category: "method".into(),
                    title: format!("测试条目 {}", i).into(),
                    summary: format!("银两产出 {}", i).into(),
                    body: String::new(),
                    location: String::new(),
                    source_url: String::new(),
                    source_type: "community".into(),
                    confidence: "unconfirmed".into(),
                    tags: String::new(),
                    game_version: String::new(),
                    sort_order: None,
                },
            )
            .unwrap();
        }
        let r = keyword_search(&c, g, "银两", 3).unwrap();
        assert_eq!(r.len(), 3, "top_k 应截断到 3 条");
    }

    #[test]
    fn 命中条目带出来源网址供联网抓取() {
        // ★ v4.21.0 守卫：命中必须带出 source_url，否则「联网 RAG」无从抓来源页。
        let c = mem();
        let g = first_game(&c, "zsx");
        clear_game(&c, g);
        guide::save_guide(
            &c,
            &guide::SaveGuide {
                id: None,
                game_id: g,
                category: "method".into(),
                title: "银两速刷".into(),
                summary: String::new(),
                body: String::new(),
                location: String::new(),
                source_url: "https://example.com/guide-1".into(),
                source_type: "community".into(),
                confidence: "unconfirmed".into(),
                tags: String::new(),
                game_version: String::new(),
                sort_order: None,
            },
        )
        .unwrap();
        let r = keyword_search(&c, g, "银两", 5).unwrap();
        assert!(
            r.iter().any(|h| h.url == "https://example.com/guide-1"),
            "命中应带出 source_url 供联网抓取；实际：{:?}",
            r.iter().map(|h| h.url.as_str()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn 标题命中分数高于仅正文命中() {
        let c = mem();
        let g = first_game(&c, "zsx");
        clear_game(&c, g);
        guide::save_guide(
            &c,
            &guide::SaveGuide {
                id: None,
                game_id: g,
                category: "method".into(),
                title: "暗影结晶".into(),
                summary: String::new(),
                body: "普通产出".into(),
                location: String::new(),
                source_url: String::new(),
                source_type: "community".into(),
                confidence: "unconfirmed".into(),
                tags: String::new(),
                game_version: String::new(),
                sort_order: None,
            },
        )
        .unwrap();
        guide::save_guide(
            &c,
            &guide::SaveGuide {
                id: None,
                game_id: g,
                category: "method".into(),
                title: "普通任务".into(),
                summary: String::new(),
                body: "暗影结晶 是某材料".into(),
                location: String::new(),
                source_url: String::new(),
                source_type: "community".into(),
                confidence: "unconfirmed".into(),
                tags: String::new(),
                game_version: String::new(),
                sort_order: None,
            },
        )
        .unwrap();
        let r = keyword_search(&c, g, "暗影结晶", 5).unwrap();
        assert!(r.len() >= 2, "两个条目都应命中");
        // 标题命中的应排在第一（分数更高）
        assert_eq!(r[0].title, "暗影结晶", "标题命中应优先于仅正文命中");
    }
}
