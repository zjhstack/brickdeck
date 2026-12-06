// ★ v4.93.0（M4）：读 ICY 流元数据 —— 「现在到底在播哪首歌」
//
// ══════════════════════════════════════════════════════════════
// ★★ 为什么必须由后端来做（前端做不到）★★
//   ICY 元数据（SomaFM 等 SHOUTcast/Icecast 流的「当前曲名」）藏在**音频字节流中间**，
//   靠响应头 `icy-metaint` 指明「每隔 N 个音频字节就插一段元数据」。
//   要拿到它必须：请求带 `Icy-MetaData: 1` → 读响应头拿到 metaint → 数着字节读到元数据块。
//   前端 <audio> 只给音频不给元数据；而 fetch 直达流又会被 **CORS 拦住**（电台不放 CORS 头）。
//   后端 Rust 直连不受 CORS 限制 —— 这是本模块存在的全部理由。
//
// ★ 边界（与音乐模块一致）：只读元数据，不录制、不下载、不缓存音频，不破解任何东西。
//   连上读到第一块元数据就**立刻断开**，不持续占用带宽（一次约几十 KB）。
//
// ⚠️ SSRF：复用 core::web::is_public_http 同一套守卫 —— 用户传入的 url 一律先验公网。
// ══════════════════════════════════════════════════════════════

use std::io::Read;
use std::time::Duration;

use crate::core::web::is_public_http;

/// 连流超时（秒）。设短一点：这是每 30 秒轮询一次的高频调用，不能拖住界面。
const CONNECT_TIMEOUT_SECS: u64 = 6;
/// metaint 的合理上限（字节）。超过这个值说明对方头不靠谱，直接放弃解析而不是傻读。
const MAX_METAINT: usize = 1 << 20; // 1MB

/// ★ v4.132.0（A2）：「现在在播什么」不再只是一条字符串。
///
/// 电台的 StreamTitle 通行写法是 `艺人 - 曲名`（iTunes / SHOUTcast 惯例）。
/// 旧实现把整串原样丢给界面，于是「Bonobo - Kiara」只能挤在一行里当标题，
/// 没法把艺人单独加粗、也没法按艺人做任何事。
///
/// 拆开之后：
/// - `artist` = None 表示这条流没给艺人（纯曲名，或格式不是 `艺人 - 曲名`）——
///   **用 Option 而不是空串**：空串会让界面画出「空位 + 分隔符」，那是视觉谎报。
/// - `title` 一定非空（空/占位的情况在 `parse_stream_title` 已返回 None，根本走不到这）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NowPlaying {
    pub artist: Option<String>,
    pub title: String,
}

/// 把 `艺人 - 曲名` 拆成两段。
///
/// ★ 只认 **带空格** 的 `" - "`：
///   - 不认无空格的 `-`：曲名里自带连字符太常见（`Re-Make`、`Jay-Z`、`01-Intro`），
///     按裸 `-` 拆会把「Jay-Z - 99 Problems」拆成「Jay」+「Z - 99 Problems」。
///   - 只拆**第一处**：`A - B - C` 里 A 是艺人，B - C 是曲名（很多现场版就是这样命名）。
///   - 拆出来任一侧为空（`" - Title"` / `"Artist - "`）→ 视为没艺人，整串当曲名，
///     宁可不拆也不编一个空艺人出去。
fn split_artist_title(raw: &str) -> (Option<String>, String) {
    let whole = raw.trim().to_string();
    match whole.split_once(" - ") {
        Some((a, t)) => {
            let a = a.trim();
            let t = t.trim();
            if a.is_empty() || t.is_empty() {
                (None, whole)
            } else {
                (Some(a.to_string()), t.to_string())
            }
        }
        None => (None, whole),
    }
}

/// 从 ICY 元数据块里取出 StreamTitle。
/// 块格式通常是：`StreamTitle='Artist - Title';StreamUrl='...';`
fn parse_stream_title(block: &str) -> Option<String> {
    let marker = "StreamTitle='";
    let start = block.find(marker)? + marker.len();
    let rest = &block[start..];
    // 曲名以 `';` 结束；有些台只给 `'` 没有分号，两种都认
    let end = rest.find("';").or_else(|| rest.find('\''))?;
    let t = rest[..end].trim().to_string();
    // ★ 切歌间隙常见两种占位：整段空，或只有一个短横（" - "）。
    //   注意必须先 trim 再判断 —— 早先写成 `t == " - "` 是无效的（trim 后永远不相等），
    //   结果把 "-" 当成真曲名显示了出去。改成「trim 后只剩连字符/空白」就稳。
    if t.is_empty() || t.chars().all(|c| c == '-' || c.is_whitespace()) {
        return None;
    }
    Some(t)
}

/// 抓一次当前曲名（★ v4.132.0 / A2 起带艺人）。
///
/// 返回：
/// - `Ok(Some(NowPlaying))`：拿到了（`artist` 可能为 None = 这条流只给曲名）
/// - `Ok(None)`：这个流不带 ICY 元数据（很多 AAC 流/普通直链就是这样）—— **这不是错误**，
///   调用方应静默不显示，而不是弹「获取失败」吓人（那属于「界面在说谎」）。
/// - `Err(原因)`：真出问题了（SSRF 拦截、连不上、超时），如实返回给界面展示。
pub fn icy_now_playing(url: &str) -> Result<Option<NowPlaying>, String> {
    // ★ SSRF 守卫：与联网 RAG 抓网页同一套规则
    is_public_http(url)?;

    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(CONNECT_TIMEOUT_SECS))
        .user_agent("BrickDeck/4.93 (local music player; GET only)")
        .build()
        .map_err(|e| format!("初始化网络客户端失败：{}", e))?;

    let resp = client
        .get(url.trim())
        .header("Icy-MetaData", "1")
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "连接电台超时".to_string()
            } else if e.is_connect() {
                "连不上这个电台（地址可能已失效）".to_string()
            } else {
                format!("请求电台失败：{}", e)
            }
        })?;

    if !resp.status().is_success() {
        return Err(format!("电台返回 HTTP {}", resp.status().as_u16()));
    }

    // 响应头 icy-metaint：每隔多少音频字节插一段元数据。没有 = 这条流不支持 ICY。
    let metaint: usize = match resp
        .headers()
        .get("icy-metaint")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<usize>().ok())
    {
        Some(m) if m > 0 && m <= MAX_METAINT => m,
        _ => return Ok(None),
    };

    let mut stream = resp; // blocking::Response 实现了 std::io::Read

    // 1) 先吃掉 metaint 个音频字节，才轮到元数据块
    let mut audio = vec![0u8; metaint];
    stream
        .read_exact(&mut audio)
        .map_err(|e| format!("读取音频流失败：{}", e))?;

    // 2) 元数据块长度 = 1 字节 × 16
    let mut len_buf = [0u8; 1];
    stream
        .read_exact(&mut len_buf)
        .map_err(|e| format!("读取元数据长度失败：{}", e))?;
    let meta_len = (len_buf[0] as usize) * 16;
    if meta_len == 0 {
        return Ok(None); // 这一块是空的，下一块才有
    }

    // 3) 读元数据块本身（尾部的 \0 填充要去掉）
    let mut meta = vec![0u8; meta_len];
    stream
        .read_exact(&mut meta)
        .map_err(|e| format!("读取元数据失败：{}", e))?;
    while meta.last() == Some(&0) {
        meta.pop();
    }
    if meta.is_empty() {
        return Ok(None);
    }

    // ★ v4.132.0（A2）：拿到整串后拆出艺人；拆不开就是「只有曲名」，不是失败。
    Ok(parse_stream_title(&String::from_utf8_lossy(&meta)).map(|raw| {
        let (artist, title) = split_artist_title(&raw);
        NowPlaying { artist, title }
    }))
}

// ══════════════════════════════════════════════════════════════
// 单测（M4）
// ══════════════════════════════════════════════════════════════
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 解析StreamTitle_各种格式都对() {
        // 标准：曲名以 '; 结尾
        assert_eq!(
            parse_stream_title("StreamTitle='Bonobo - Kiara';StreamUrl='http://x';"),
            Some("Bonobo - Kiara".to_string())
        );
        // 只有曲名、没有后续字段
        assert_eq!(
            parse_stream_title("StreamTitle='Solo Track';"),
            Some("Solo Track".to_string())
        );
        // 有些台结尾只有单引号没有分号 —— 也要认出来，不能整条丢掉
        assert_eq!(
            parse_stream_title("StreamTitle='No Semicolon'"),
            Some("No Semicolon".to_string())
        );
        // ★ 连结束引号都没有 = 元数据块被截断。此时宁可不显示，也不要把半截歌名挂出去
        assert_eq!(parse_stream_title("StreamTitle='Truncated"), None);
        // 空曲名（切歌间隙）—— 视为没有，不显示空行
        assert_eq!(parse_stream_title("StreamTitle='';"), None);
        // 完全没有这个字段
        assert_eq!(parse_stream_title("StreamUrl='http://x';"), None);
        // 只有 " - " 这种占位，也没意义
        assert_eq!(parse_stream_title("StreamTitle=' - ';"), None);
    }

    // ★ v4.132.0（A2）：艺人拆分。每条断言都对应一个真实会出现的电台写法。
    #[test]
    fn 艺人拆分_只认带空格的短横且只拆第一处() {
        // 通行写法
        assert_eq!(
            split_artist_title("Bonobo - Kiara"),
            (Some("Bonobo".into()), "Kiara".into())
        );
        // 艺人名里带空格 / 曲名里带空格
        assert_eq!(
            split_artist_title("Massive Attack - Teardrop"),
            (Some("Massive Attack".into()), "Teardrop".into())
        );
        // 曲名里再带 " - "（现场版常见）：A 是艺人，其余整段是曲名
        assert_eq!(
            split_artist_title("Daft Punk - Around The World - Live"),
            (
                Some("Daft Punk".into()),
                "Around The World - Live".into()
            )
        );
        // ★ 无空格连字符**不能**拆：Jay-Z 是艺人名的一部分，不是分隔符
        assert_eq!(
            split_artist_title("Jay-Z - 99 Problems"),
            (Some("Jay-Z".into()), "99 Problems".into())
        );
        assert_eq!(
            split_artist_title("Jay-Z"),
            (None, "Jay-Z".into())
        );
        assert_eq!(
            split_artist_title("Re-Make/Re-Model"),
            (None, "Re-Make/Re-Model".into())
        );
        // 只有曲名
        assert_eq!(
            split_artist_title("Solo Track"),
            (None, "Solo Track".into())
        );
        // 一侧为空 → 不编空艺人，整串当曲名
        assert_eq!(
            split_artist_title(" - Title Only"),
            (None, "- Title Only".into())
        );
        assert_eq!(
            split_artist_title("Artist Only - "),
            (None, "Artist Only -".into())
        );
        // 前后空白要 trim 掉（有些台导出带 \r）
        assert_eq!(
            split_artist_title("  Air - La Femme d'Argent \r"),
            (Some("Air".into()), "La Femme d'Argent".into())
        );
    }

    #[test]
    fn 在播结构体_序列化成界面要的形状() {
        // 前端按 { artist, title } 取字段；改名/改嵌套会静默让界面不显示，这里钉死。
        let np = NowPlaying {
            artist: Some("Air".into()),
            title: "La Femme d'Argent".into(),
        };
        let j = serde_json::to_string(&np).unwrap();
        assert_eq!(j, r#"{"artist":"Air","title":"La Femme d'Argent"}"#);
        // 没艺人时必须显式 null（前端判 null 不画分隔符），不能省略字段
        let np2 = NowPlaying {
            artist: None,
            title: "Solo".into(),
        };
        let j2 = serde_json::to_string(&np2).unwrap();
        assert_eq!(j2, r#"{"artist":null,"title":"Solo"}"#);
    }

    #[test]
    fn SSRF守卫必须拦住内网地址() {
        // ★★ 必须断言**错误消息本身**，不能只写 is_err()。
        //    若只判 is_err()，把守卫删掉后连 127.0.0.1 会因「连接被拒」同样返回 Err，
        //    测试照样绿 —— 守卫没了却没人发现（正是「永远绿的守卫等于没守卫」）。
        //    守卫在发请求**之前**拦下，所以这几条不依赖网络，离线也能稳定通过。
        for bad in [
            "http://127.0.0.1:8000/stream",
            "http://localhost/stream",
            "http://192.168.1.1/stream",
            "http://10.0.0.5/stream",
        ] {
            let e = icy_now_playing(bad).expect_err(&format!("本该拦下却放行了：{}", bad));
            assert!(
                e.contains("不允许抓取本机或内网地址"),
                "{} 不是被守卫拦下的（守卫可能被删了），实际原因：{}",
                bad,
                e
            );
        }
        for bad in ["file:///etc/passwd", "ftp://example.com/x"] {
            let e = icy_now_playing(bad).expect_err(&format!("本该拦下却放行了：{}", bad));
            assert!(
                e.contains("只允许 http/https"),
                "{} 不是被协议白名单拦下的，实际原因：{}",
                bad,
                e
            );
        }
    }
}
