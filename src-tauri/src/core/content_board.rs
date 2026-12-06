// ★ v4.141.0：内容榜与来源台账（有声书榜 / 图源目录 / 来源合规状态）
//
// 为什么不塞进 charts.rs：那 7+6 个分区是**音乐播放器**的页签契约，被
// musicCharts.contract.test.ts 钉死；这里是跨模块的「来源治理 + 有声书」视图，
// 用独立类型与独立页签，零侵入现有面板、零回归风险。
//
// 合规口径（2026-11-13 全网复核，别放宽）：
//   · 中文有声小说**没有**可合法自动接入的榜/源（央广/国图禁爬虫、喜马拉雅/懒人
//     B2B 签约、蜻蜓/番茄有表演者权）→ 只做「本机库统计」+「LibriVox 公版目录」。
//   · LibriVox 全部录音为 Public Domain，官方明说第三方 app 可分享再分享；
//     但其音频托管在 archive.org，本环境三次探活 000 → 大陆可达性未实测，只给
//     目录元数据与出处，不承诺能播、不下载音频。
//   · 画廊「可下载 + 可展示 + 可做缩略图」全干净的只有 CC0 机构图库。
//     Unsplash / Pexels API 禁 re-host（Pexels 已停发新 key）；故宫 / 国博禁 APP
//     数字展示；Google / 百度图片 / Pinterest / Wallhaven 权利不明 → 全部排除。
//   · Met Museum 的 `/public/collection/v1/search` 已于 2026-10-01 退役（410），
//     必须用 v1.1。这条是本轮实测最容易踩的变更。
//
// 三态纪律同 charts.rs：ok / error（带原因）/ hidden，取不到绝不伪装成空榜。

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::core::web;

const LIBRIVOX_URL: &str = "https://librivox.org/api/feed/audiobooks/?format=json&limit=20&sort_order=desc";
const LIBRIVOX_TIMEOUT_SECS: u64 = 10;
const LIBRIVOX_MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct BoardEntry {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub subtitle: String,
    pub metric: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub metric_label: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail_url: String,
    /// 来源 / 授权 / 覆盖范围 / 可用性 / 维护信息的补充说明。
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// ★ v4.142.0：CC0 真实藏品的预览图 / 官方原图直链（静态目录条目为 None）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    /// 结构化合规状态（已接入 / 待复测 / 已下线 / 禁止接入…）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// 最近一次核实日期 YYYY-MM-DD（R1：超 90 天应转 stale）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BoardSection {
    pub code: String,
    pub title: String,
    /// 'ok' | 'error' —— 本版没有需要故意隐藏的分区，但字段保留以统一契约。
    pub status: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub error: String,
    pub entries: Vec<BoardEntry>,
}

fn ok(code: &str, title: &str, entries: Vec<BoardEntry>) -> BoardSection {
    BoardSection { code: code.into(), title: title.into(), status: "ok".into(), error: String::new(), entries }
}

fn err(code: &str, title: &str, e: String) -> BoardSection {
    BoardSection { code: code.into(), title: title.into(), status: "error".into(), error: e, entries: Vec::new() }
}

fn e(
    id: &str,
    title: &str,
    subtitle: &str,
    license: &str,
    detail_url: &str,
    note: &str,
) -> BoardEntry {
    BoardEntry {
        id: id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        metric: 0,
        metric_label: String::new(),
        license: license.into(),
        detail_url: detail_url.into(),
        note: note.into(),
        image_url: None,
        download_url: None,
        status: None,
        verified_at: None,
    }
}

/// ★ v4.142.0：给静态台账套上结构化状态 + 核实日期（R1 复核周期的可视化基础）。
/// 状态表漏一条就立刻在单测里判红，避免「有条目但没标合规状态」。
fn apply_status(v: Vec<BoardEntry>, table: &[(&str, &str, &str)]) -> Vec<BoardEntry> {
    v.into_iter()
        .map(|mut x| {
            let hit = table.iter().find(|(id, _, _)| *id == x.id);
            let (s, d) = hit
                .map(|(_, s, d)| (*s, *d))
                .expect("静态台账每条都必须登记状态与核实日期");
            x.status = Some(s.into());
            x.verified_at = Some(d.into());
            x
        })
        .collect()
}

// ── 有声书：本机库统计（零外部授权风险，数据必须是用户自己导入的） ──

fn ab_new(conn: &Connection, limit: usize) -> Result<Vec<BoardEntry>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, COALESCE(author,''), source FROM audiobooks
             WHERE deleted_at IS NULL ORDER BY created_at DESC LIMIT ?1",
        )
        .map_err(|x| format!("本机有声书查询失败：{}", x))?;
    let rows = stmt
        .query_map([limit as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))
        })
        .map_err(|x| format!("本机有声书读取失败：{}", x))?
        .filter_map(Result::ok)
        .map(|(id, title, author, source)| {
            e(
                &id,
                &title,
                &format!("{} · {}", author, if source == "librivox" { "LibriVox 目录" } else { "本机导入" }),
                "本机资产",
                "",
                "按本机导入时间排序；不联网、不编条目。",
            )
        })
        .collect();
    Ok(rows)
}

fn ab_progress(conn: &Connection, limit: usize) -> Result<Vec<BoardEntry>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT b.id, b.title, COALESCE(b.author,''), COUNT(c.id)
             FROM audiobooks b
             JOIN audiobook_chapters c ON c.book_id=b.id AND c.deleted_at IS NULL AND c.position_ms > 0
             WHERE b.deleted_at IS NULL
             GROUP BY b.id, b.title, b.author
             ORDER BY MAX(c.updated_at) DESC LIMIT ?1",
        )
        .map_err(|x| format!("在听榜查询失败：{}", x))?;
    let rows = stmt
        .query_map([limit as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?))
        })
        .map_err(|x| format!("在听榜读取失败：{}", x))?
        .filter_map(Result::ok)
        .map(|(id, title, author, n)| {
            let mut x = e(&id, &title, &author, "本机资产", "", "按章节续播位置生成；没有播过的书不进榜。");
            x.metric = n;
            x.metric_label = "章已听".into();
            x
        })
        .collect();
    Ok(rows)
}

// ── LibriVox 公版新书（仅元数据） ──────────────────────────────

#[derive(Debug, Deserialize)]
struct LibriVoxFeed {
    #[serde(default)]
    books: Option<Vec<LibriVoxBook>>,
}

#[derive(Debug, Deserialize)]
struct LibriVoxBook {
    /// 实测不同版本里 id 可能是数字也可能是字符串 —— 用 Value 兜住，不因类型变化判整份失败。
    id: serde_json::Value,
    title: String,
    #[serde(default)]
    totaltime: Option<String>,
    #[serde(default)]
    url_librivox: Option<String>,
    #[serde(default)]
    language: Option<String>,
}

fn ab_librivox() -> Result<Vec<BoardEntry>, String> {
    let text = web::http_get_text(LIBRIVOX_URL, LIBRIVOX_TIMEOUT_SECS, LIBRIVOX_MAX_BYTES)
        .map_err(|x| format!("LibriVox 公版目录取不到：{}", x))?;
    let feed: LibriVoxFeed = serde_json::from_str(&text)
        .map_err(|x| format!("LibriVox 返回结构异常：{}", x))?;
    let books = feed.books.unwrap_or_default();
    if books.is_empty() {
        return Err("LibriVox 公版目录返回 0 条；按纪律不把它当成「没有新书」。".into());
    }
    Ok(books
        .iter()
        .map(|b| {
            let lang = b.language.clone().unwrap_or_default();
            let dur = b.totaltime.clone().unwrap_or_default();
            let subtitle = if dur.is_empty() { lang } else { format!("{} · 时长 {}", lang, dur) };
            e(
                &format!("lv:{}", b.id),
                &b.title,
                &subtitle,
                "Public Domain",
                b.url_librivox.as_deref().unwrap_or("https://librivox.org/"),
                "官方 API keyless。仅元数据；音频托管 archive.org，大陆可达性未实测，不承诺可播、不下载音频。",
            )
        })
        .collect())
}

// ── 画廊图源目录（CC0 / 公共领域，可下载 + 可展示） ─────────────

const GALLERY_STATUS: &[(&str, &str, &str)] = &[
    ("met", "本版新接入", "2026-11-14"),
    ("cleveland", "本版新接入", "2026-11-14"),
    ("artic", "待复测", "2026-11-13"),
    ("commons", "待复测", "2026-11-13"),
    ("excluded", "已排除", "2026-11-13"),
];

fn gallery_sources() -> Vec<BoardEntry> {
    apply_status(vec![
        e(
            "met",
            "The Metropolitan Museum of Art（大都会艺术博物馆）",
            "CC0 · keyless · 2026-11-13 实测 200 · 须服务端调用（无 CORS）",
            "CC0",
            "https://metmuseum.github.io/",
            "端点 /public/collection/v1.1/search?isPublicDomain=true&hasImages=true（v1 已于 2026-10-01 退役返回 410，别再用）；objects/{id} 给 primaryImage / primaryImageSmall。可下载、可再分发、可用于展示；限流 80 req/s。维护：Met Open Access。",
        ),
        e(
            "cleveland",
            "Cleveland Museum of Art（克利夫兰艺术博物馆）",
            "CC0 · keyless · 2026-11-13 实测 200 · 须服务端调用（无 CORS）",
            "CC0",
            "https://www.clevelandart.org/open-access",
            "端点 openaccess-api.clevelandart.org/api/artworks/?cc0=1；字段 share_license_status=CC0、images、date_added_to_oa。官方原文「can be used in any application ... all without fees or restriction」。",
        ),
        e(
            "artic",
            "Art Institute of Chicago（芝加哥艺术博物馆）",
            "CC0 · keyless · 本环境 403 Cloudflare（未实测成功）",
            "CC0（待复测）",
            "https://www.artic.edu/open-access",
            "api.artic.edu/api/v1/artworks 字段 image_id / is_public_domain / thumbnail。条款含「and the Terms and Conditions of this website」，比纯 CC0 多一层；接入前需在目标网络复测。",
        ),
        e(
            "commons",
            "Wikimedia Commons（MediaWiki API）",
            "逐文件 CC / PD · keyless · 本环境超时（未实测成功）",
            "逐文件核验",
            "https://www.mediawiki.org/wiki/API:Imageinfo",
            "list=mostviewed 可产「最多浏览」；每条必须按 extmetadata 核许可并署名，WMF 不担保版权状态。要求描述性 User-Agent + 串行 maxlag。不可批量当 CC0 用。",
        ),
        e(
            "excluded",
            "明确排除：Unsplash / Pexels / 故宫 / 国博 / 图片搜索聚合站",
            "禁 re-host 或禁 APP 数字展示或权利不明",
            "不可用",
            "https://help.unsplash.com/api-guidelines/unsplash-api-guidelines",
            "Unsplash API 必须热链 photo.urls 且禁壁纸类 / 禁自动化；Pexels 2026-09-30 起停发新 key；故宫明确不授权 APP 数字展示、禁数据挖掘；国博禁商业、禁自动采集；Google/百度图片、Pinterest/花瓣、Wallhaven 权利状态不可核验。",
        ),
    ], GALLERY_STATUS)
}

// ── 来源合规台账（把本轮全网调研结论落到界面，不留在文档里） ────

const REGISTRY_STATUS: &[(&str, &str, &str)] = &[
    ("src_cc0", "本版新接入", "2026-11-14"),
    ("src_apple", "已接入", "2026-11-14"),
    ("src_magnatune", "本版新接入 · 可播", "2026-11-15"),
    ("src_srg", "已接入", "2026-11-13"),
    ("src_rb", "已接入 · 仅元数据", "2026-11-13"),
    ("src_librivox", "已接入", "2026-11-13"),
    ("src_limited", "受限", "2026-11-13"),
    ("src_retired", "已下线", "2026-11-13"),
    ("src_banned", "禁止接入", "2026-11-13"),
];

fn source_registry() -> Vec<BoardEntry> {
    apply_status(vec![
        e(
            "src_cc0",
            "Met v1.1 / Cleveland Open Access · CC0 真实藏品",
            "本版新接入 · keyless · 2026-11-14 实测 200 · 可下载可展示",
            "CC0",
            "https://metmuseum.github.io/",
            "两家官方 API 逐件核验 isPublicDomain=true / share_license_status=CC0 且确有官方图直链；只存 URL，原图绝不落本机。v1 search 已于 2026-10-01 退役（410），必须用 v1.1。用户点「载入」才联网。",
        ),
        e(
            "src_apple",
            "Apple Marketing Tools RSS v2 · 热门歌曲榜 / MV 榜",
            "已接入 · keyless · 每日 · CN / US · 仅元数据",
            "accommodation（无 SLA）",
            "https://performance-partners.apple.com/tools",
            "实测 us/cn songs 与 us music-videos 均 200；无 preview/audio 字段。有限流（快速连拉 502），本项目串行 + 6 小时新鲜期 + 90 天快照。feed.copyright 归 Apple，封面不可再分发。",
        ),
        e(
            "src_magnatune",
            "Magnatune JSON API · 可播热门 / 新歌 / 中式古典榜",
            "本版新接入 · keyless · 2026-11-15 实测 200 · 有真实音频直链",
            "CC BY-NC-SA 1.0（非商用 + 署名 + 相同方式共享）",
            "https://magnatune.com/info/api",
            "官方原文「whole catalog is open: use it in your app, site, player or AI agent」「Free, no key needed, 120 requests a minute」。/api/tracks?sort=popular|new、q=chinese、genre=world 四类实测 200，preview_mp3 为整曲 MP3（HTTP 200 audio/mpeg）。★ 免费版每 30 秒叠一段 Magnatune 口播水印，条目已如实标注并显示官方 credit 与专辑页；本项目只在线播放，不下载、不缓存音频字节、不 re-host。古风榜是中式古典 / World 近似，不是专名古风曲库。",
        ),
        e(
            "src_srg",
            "SRG SSR · Radio Swiss Classic / Jazz",
            "本版新接入 · 官方公布直链 · 2026-11-13 实测 200",
            "公开网络直播（仅在线收听）",
            "https://radioswissclassic.ch/en/reception/internet",
            "四要件齐备：官方逐条公布 URL + 官方码率 + 官方明说 worldwide + 官方允许自行加入播放器。大陆可达性未实测。",
        ),
        e(
            "src_rb",
            "Radio Browser · 电台热榜",
            "已接入 · keyless · 目录数据 Public Domain",
            "目录 PD；流内容未担保",
            "https://www.radio-browser.info/",
            "只用于电台元数据/热度榜。url_resolved 指向社区提交的第三方流，权利未核验 → 绝不批量写进 sourceLibrary.ts。",
        ),
        e(
            "src_librivox",
            "LibriVox · 公版有声书目录",
            "已接入 · keyless · Public Domain",
            "Public Domain",
            "https://librivox.org/api/info",
            "官方明说第三方 app 可 share and re-share。无 top/new 排序，只有 sort_order（按 id）与 since 增量 → 本版做「最新入藏」不做「下载榜」。音频托管 archive.org，大陆可达性未实测。",
        ),
        e(
            "src_limited",
            "受限（条款合格但本版不接）",
            "Jamendo / ccMixter / Internet Archive / Smithsonian",
            "需 key 或需复测",
            "https://devportal.jamendo.com/api_terms_of_use",
            "Jamendo 需 client_id 且缓存/离线条款待确认；ccMixter 直链必须带 Referer（实测无 Referer 403）+ 按 lic 过滤 CC；IA advancedsearch 可按下载量排序但本环境全部域名超时；Smithsonian API 需 key。★ Magnatune 已于 v4.143.0 从本档移出并正式接入（见上条）。",
        ),
        e(
            "src_retired",
            "已下线 / 不可申请",
            "抖音开放平台音乐榜 · Met API v1 · Rijksmuseum 旧 API",
            "不可用",
            "https://developer.open-douyin.com/forum/bulletin/post/672d828be9f6234d658c8dd2",
            "抖音 billboard_music 2024-11-05 起停发、11-29 起分批回收；Met /public/collection/v1/search 2026-10-01 起 410；Rijksmuseum 旧 API 410 Gone。替代：抖音→本机编辑清单（未导入前保持空）、Met→v1.1、Rijks→Cleveland CC0。",
        ),
        e(
            "src_banned",
            "硬排除",
            "商业曲库 / 第三方解锁 / 聚合爬虫 / 官方 MV 下载",
            "禁止接入",
            "https://www.radiofrance.fr/comment-ecouter-radio-france",
            "网易云/QQ音乐/酷狗/酷我/Spotify/Apple Music 无个人开发者完整播放授权；洛雪自定义源、MusicFree、Listen1、NeteaseCloudMusicApi、yt-dlp、B 站音频提取均排除；FMA 条款禁深链、NPR 禁第三方直连、BBC 境外封锁、DI.fm 禁捕获流；官方 MV 不可下载，只能做仅元数据榜。",
        ),
    ], REGISTRY_STATUS)
}

/// 一次取全 6 个分区。单个分区取不到只拖垮它自己。
/// `fetch_remote=false` = 离线/测试模式，不发起 LibriVox 请求（Rust 单测必须零联网）。
pub fn list_board(conn: &Connection, fetch_remote: bool) -> Vec<BoardSection> {
    let limit = 20usize;
    let mut out = Vec::with_capacity(6);
    out.push(match ab_new(conn, limit) {
        Ok(v) => ok("ab_new", "有声书 · 新入", v),
        Err(x) => err("ab_new", "有声书 · 新入", x),
    });
    out.push(match ab_progress(conn, limit) {
        Ok(v) => ok("ab_progress", "有声书 · 在听", v),
        Err(x) => err("ab_progress", "有声书 · 在听", x),
    });
    if fetch_remote {
        out.push(match ab_librivox() {
            Ok(v) => ok("ab_librivox", "有声书 · 公版新入（LibriVox）", v),
            Err(x) => err("ab_librivox", "有声书 · 公版新入（LibriVox）", x),
        });
    } else {
        out.push(err(
            "ab_librivox",
            "有声书 · 公版新入（LibriVox）",
            "离线/测试模式，本次未发起联网请求；这不是「没有公版新书」。".into(),
        ));
    }
    out.push(ok("gallery_sources", "画廊图源目录 · 可合法下载展示", gallery_sources()));
    // ★ v4.142.0：CC0 真实藏品。默认 0 条 = **用户尚未点「载入」**，不是「没有藏品」；
    //   沿用 A8「用户点才联网，绝不后台自动抓」。载入结果由前端 state 渲染，不写库。
    out.push(ok("cc0_artworks", "CC0 机构 · 公版藏品", Vec::new()));
    out.push(ok("source_registry", "来源合规台账", source_registry()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!("../data/migrations/0061_audiobooks.sql")).unwrap();
        c
    }

    #[test]
    fn 图源目录与来源台账是静态可核实清单且标了授权() {
        let g = gallery_sources();
        assert!(g.len() >= 4);
        for x in &g {
            assert!(!x.license.is_empty(), "{} 没标授权", x.title);
            assert!(!x.detail_url.is_empty(), "{} 没给官方依据", x.title);
            assert!(!x.note.is_empty(), "{} 没写来源/覆盖/维护信息", x.title);
            assert!(x.status.is_some(), "{} 没标结构化状态", x.title);
            assert!(x.verified_at.is_some(), "{} 没标核实日期", x.title);
        }
        let s = source_registry();
        assert!(s.len() >= 7);
        for x in &s {
            assert!(!x.detail_url.is_empty(), "{} 没给官方依据", x.title);
            assert!(x.status.is_some(), "{} 没标结构化状态", x.title);
            assert!(x.verified_at.is_some(), "{} 没标核实日期", x.title);
        }
    }

    #[test]
    fn 本机有声书榜空库时是ok空列表而非error() {
        let c = mem();
        assert!(ab_new(&c, 20).unwrap().is_empty());
        assert!(ab_progress(&c, 20).unwrap().is_empty());
    }

    #[test]
    fn 已软删的有声书不进榜() {
        let c = mem();
        c.execute(
            "INSERT INTO audiobooks (id,title,author,source,created_at,updated_at,deleted_at)
             VALUES ('a','A','作者','local',1,1,NULL),('b','B','作者','local',2,2,999)",
            [],
        )
        .unwrap();
        let rows = ab_new(&c, 20).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "a");
    }

    #[test]
    fn 在听榜只认有续播位置的章节() {
        let c = mem();
        c.execute(
            "INSERT INTO audiobooks (id,title,author,source,created_at,updated_at) VALUES ('a','A','','local',1,1)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO audiobook_chapters (id,book_id,title,index_no,position_ms,created_at,updated_at)
             VALUES ('c1','a','第一章',0,0,1,1)",
            [],
        )
        .unwrap();
        assert!(ab_progress(&c, 20).unwrap().is_empty());
        c.execute("UPDATE audiobook_chapters SET position_ms=1234, updated_at=2 WHERE id='c1'", []).unwrap();
        let rows = ab_progress(&c, 20).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].metric, 1);
    }

    #[test]
    fn 六个分区顺序固定() {
        let c = mem();
        let secs = list_board(&c, false);
        assert_eq!(
            secs.iter().map(|s| s.code.as_str()).collect::<Vec<_>>(),
            vec!["ab_new", "ab_progress", "ab_librivox", "gallery_sources", "cc0_artworks", "source_registry"]
        );
        for s in &secs {
            // 静态目录分区必须 ok；本机分区在空库上也必须 ok（0 条是真实的 0 条）。
            if s.code != "ab_librivox" {
                assert_eq!(s.status, "ok", "{} 不该是 error", s.code);
            }
        }
    }
}
