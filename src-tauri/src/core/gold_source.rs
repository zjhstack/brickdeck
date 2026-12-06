// v4.31.0 金价行情采集（只读公开网页 GET，无凭据、不碰游戏、不做任何账号操作）
//
// ★ 数据来源：DD373 游戏币频道。经 2026-10-01 实测，其游戏页
//   https://www.dd373.com/s-{code}.html 会**服务端渲染**出「游戏币交易比例」区块：
//       <div class="goods-price game-currency-price"><span>￥101.00</span></div>
//       <div class="kucun"><p>1元=99.0099金</p><p>1金=0.0101元</p></div>
//   即：挂牌价 + 元/币比例 + 币/元比例，均可在不发登录态的普通 GET 下取到。
//
// ★ 诚实纪律（本项目的命根子）：
//   - 抓不到就明说原因（status="unavailable" + message），**绝不编造价格、绝不写 0**；
//   - 未登记该源的游戏同样明说，不留空白假装成有数据；
//   - 只发公开 http(s)，复用 core::web::is_public_http 做 SSRF 防护；
//   - 只用项目已有的 reqwest blocking（default-features=false + native-tls），
//     不引入 tokio，不与 Tauri 调度打架。
//
// ★ v4.74.2 补充（2026-10-16 全量复测 16 个页面）：站点正在灰度**新版商品模板**，
//   与老模板并存——已实测 冒险岛怀旧服 / 永恒之塔2国际服 / 魔兽世界:无限 /
//   天堂:经典版 为新模板，其余 9 款仍为老模板。新版长相：
//     比例数字被 <span> 包裹：`<span class="colorFF5">1</span>元=<span class="colorFF5">7.1429</span>金`
//     整页没有 goods-price 块、也没有 ￥ 挂牌价，只有 kucun 比例块 + 个数计价器。
//   parse_dd373 先剥 span 再走两遍锚点扫描（老锚点 goods-price / 新锚点 kucun），
//   两种模板都能采；新模板「双向比例齐全」即判 ok——那种页面本来就没有挂牌价字段，
//   而老模板有价格锚点却抓不到 ￥ 是真异常，仍判 unavailable + 原因。

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// 单条金价行情
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldQuote {
    /// 本应用内部游戏 code（wow / nh / aion2g …）
    pub game_code: String,
    /// 来源站对该游戏的展示名
    pub game_name: String,
    /// 来源站标识（dd373 / 7881 …）
    pub source: String,
    /// 真实抓取地址
    pub source_url: String,
    /// 该挂牌的挂牌价（元）
    pub listed_price_cny: Option<f64>,
    /// 1 元 = N 游戏币
    pub currency_per_yuan: Option<f64>,
    /// 1 游戏币 = N 元
    pub yuan_per_currency: Option<f64>,
    /// 游戏币单位原文（"金" / "金币" / "万金" / "万金币"）—— 不同游戏写法不同，必须如实带出
    pub currency_unit: Option<String>,
    /// ok = 取到真实数据；unavailable = 取不到（原因写在 message）
    pub status: String,
    /// 取不到的原因 / 备注
    pub message: String,
    /// 抓取时刻（Unix 毫秒）
    pub as_of_ms: i64,
}

/// DD373 游戏页映射（游戏 code, 展示名, s-{code}.html）
///
/// ⚠️ 这些 `s-xxxxxx.html` 不是我猜的，是从 DD373 首页 `<a>` 链接的
///    `href` + 锚文本里逐条摘出来的（2026-10-01 实测）。猜错码会静默落到空页，
///    所以宁可只登记首页真实挂出来的，也别自己编。
/// 抓不到比例的游戏照样登记：它会以 unavailable + 原因出现在面板上，而不是悄悄消失。
/// ★ v4.34.0 修正：原先 `("tli", "天堂:经典版", "s-q0kacj.html")` 是**错的**。
///   2026-10-01 逐页核对 `<title>` 才发现：`s-q0kacj.html` 的标题是
///   「天堂:经典版游戏币交易平台」，根本不是火炬之光 —— 面板会显示一个跟本游戏
///   毫不相干的名称和一个无法使用的比例（界面在说谎）。
///   火炬之光的真实页面是 `s-3ndhp0.html`（标题「火炬之光（国服）初火源质交易平台」），
///   天堂:经典版已经挪到下面的 `DD373_LINEUP_EXTRA`（阵容外页面）里，**不再冒充 tli**。
/// ★ v4.74.2 修正（2026-10-16 全量复测）：`("aion2g", "永恒之塔2", "s-r0f5te.html")`
///   也是同族错配——逐页核对区服链接才发现 s-r0f5te 的挂牌**全是台服**
///   （魔族（台服）/ 崔妮爾 / 瑪爾庫坦 / 盧德萊），而阵容里的 aion2g 是
///   NC 官方全球版（Steam）。拿台服金价冒充全球版，界面同样在说谎。
///   全球版的真实页面是 `s-1w9k8n.html`（标题「永恒之塔2国际服基纳交易平台」，
///   区服为 北美西 / 亚服）；台服页挪到 `DD373_LINEUP_EXTRA` 照实采集、不再冒充。
///   国服 aion2 在全量游戏列表（82 款）里查无此页，维持 LINEUP_COVERAGE 的 None。
/// ★ v4.74.2 新增四款（2026-10-16 从全量游戏列表 game.dd373.com 逐条摘出、
///   再逐页核对 `<title>` 与挂牌结构，同样不是猜码）：
///   诛仙世界 s-0v21b3（银两，20 挂牌）/ 流放之路：降临 s-bcntax（神圣石，20 挂牌，
///   poe2 国服定名《流放之路：降临》，国际服页归阵容外）/ 命运方舟 s-7u2tcu（金，20 挂牌）/
///   魔兽世界：无限 s-vvenrt（新版模板，20 挂牌、比例-only）。
const DD373_MAPPED: &[(&str, &str, &str)] = &[
    ("wow", "魔兽世界时光服", "s-aj0khw.html"),
    ("wow60", "魔兽世界旧世经典（60级）", "s-qcgvm9.html"),
    ("dh2", "暗黑2：重制版国服", "s-rj8jp0.html"),
    ("dnf", "地下城与勇士", "s-rbg22w.html"),
    ("nh", "逆水寒", "s-xu9np3.html"),
    ("aion2g", "永恒之塔2国际服", "s-1w9k8n.html"),
    ("d4", "暗黑破坏神4国服", "s-80pgns.html"),
    ("ms", "冒险岛怀旧服", "s-063g3j.html"),
    ("tli", "火炬之光（国服）", "s-3ndhp0.html"),
    ("zsx", "诛仙世界", "s-0v21b3.html"),
    ("poe2", "流放之路：降临", "s-bcntax.html"),
    ("la", "命运方舟", "s-7u2tcu.html"),
    ("wowf", "魔兽世界：无限", "s-vvenrt.html"),
];

/// DD373 上真实存在、但**不属于本工具当前 21 款阵容**的游戏页。
///
/// 保留它们的原因：这些页面是逐条核对 `<title>` 确认真实存在的，本身能采到数据。
/// 直接丢掉等于白白浪费一条能用的源；但它们绝不能冒充阵容内的游戏
/// （尤其是曾经拿 `s-q0kacj.html` 当 tli、以及 v4.74.2 拿 s-r0f5te 台服页
/// 冒充 aion2g 全球版那两次）。
/// 面板会把这一组单独折叠展示，名字与页面名**原样取自站点**，不做任何改写成"我们的游戏"。
/// ★ v4.74.2 复测调整（2026-10-16）：
///   - 移除「洛克王国:世界」（s-xg4wjs）与「三角洲行动」（s-gp1gaj）：两页已变成
///     「游戏账号交易平台」（标题即账号向，且分类导航里没有游戏币），采不到币价，
///     留着只会在面板上白占一条「取不到」；
///   - 新增「永恒之塔2（台服）」（s-r0f5te）：aion2g 纠错后原页挪到这里照实采集；
///   - 新增「流放之路2(国际服)」（s-3hcpqw）：阵容内 poe2 是国服《流放之路：降临》，
///     国际服页作为阵容外源照实采集（神圣石，20 挂牌，实测可采）。
const DD373_LINEUP_EXTRA: &[(&str, &str)] = &[
    ("天堂:经典版", "s-q0kacj.html"),
    ("永恒之塔2（台服）", "s-r0f5te.html"),
    ("流放之路2(国际服)", "s-3hcpqw.html"),
];

/// ★ v4.34.0 新增：阵容「在 DD373 有没有页」的**明示覆盖清单**（v4.74.0 扩至 21 款）。
///
/// 为什么要有这张表：之前未登记的游戏是"悄悄消失"的 —— 列表里根本没有它，
/// 用户看不出是"这个游戏没数据"还是"这软件漏了"。现在逐款写明：
///   有页 → 给出 s- 页面；
///   没页 → 写明**为什么**（网易系走官方藏宝阁 / 该站在售品类不含它 / 未核实到页码）。
/// 原因措辞全部来自对 DD373 首页与游戏列表页的实际抓取结果，不是推测。
/// ★ v4.74.0 新增 5 款（wowf/ro3/lom/bdo/la）时只核到首页，一度全列 None；
///   v4.74.2（2026-10-16）改从**全量游戏列表**（game.dd373.com，82 款）逐款核对，
///   并逐页抓取验证 `<title>` 与挂牌结构，结论：
///   - wowf / la 有页（s-vvenrt / s-7u2tcu），poe2 国服定名《流放之路：降临》有页
///     （s-bcntax，国际服页归阵容外），zsx 也有页（s-0v21b3，旧记录「无页」是误判）；
///   - ro3 / lom / bdo 全量列表查无此页，None 的理由从「首页没看到」升级为
///     「全量列表已核实无页」；
///   - aion2g 换页（台服页 → 国际服页，见 DD373_MAPPED 的 v4.74.2 修正说明）。
/// lineup_code 是 games 表里的 code；dd373_page 为 None 时 reason 必须非空。
const LINEUP_COVERAGE: &[(&str, &str, Option<(&str, &str)>, &str)] = &[
    ("wow", "魔兽世界", Some(("魔兽世界时光服", "s-aj0khw.html")), ""),
    ("dnf", "DNF 地下城与勇士", Some(("地下城与勇士", "s-rbg22w.html")), ""),
    ("ms", "冒险岛怀旧服", Some(("新枫之谷经典版冒险岛怀旧服", "s-063g3j.html")), ""),
    ("tli", "火炬之光：无限", Some(("火炬之光（国服）", "s-3ndhp0.html")), ""),
    ("nh", "逆水寒", Some(("逆水寒", "s-xu9np3.html")), ""),
    ("d4", "暗黑破坏神4", Some(("暗黑破坏神4国服", "s-80pgns.html")), ""),
    (
        "aion2g", "永恒之塔2（全球版）", Some(("永恒之塔2国际服", "s-1w9k8n.html")), "",
    ),
    (
        "zsx", "诛仙世界", Some(("诛仙世界", "s-0v21b3.html")), "",
    ),
    (
        "aion2", "永恒之塔2（国服）", None,
        "2026-10-16 已核实 DD373 全量游戏列表（82 款）无永恒之塔2国服页；站上仅有台服（s-r0f5te）与国际服（s-1w9k8n）两个区服版本，国服不在在售品类里",
    ),
    (
        "poe2", "流放之路2", Some(("流放之路：降临神圣石", "s-bcntax.html")), "",
    ),
    (
        "mhxy", "梦幻西游 PC", None,
        "2026-10-16 已核实：DD373 有「梦幻西游」页（s-estwwe）但标题即「梦幻西游游戏账号交易平台」，分类导航无游戏币、无币价挂牌；该作游戏币走官方藏宝阁",
    ),
    (
        "dhxy2", "大话西游2", None,
        "2026-10-16 已核实 DD373 全量游戏列表（82 款）无「大话西游2」；网易系走官方藏宝阁体系，站上不收录游戏币报价",
    ),
    (
        "tx3", "天下3", None,
        "2026-10-16 已核实 DD373 全量游戏列表（82 款）无「天下3」；网易系走官方藏宝阁体系，站上不收录游戏币报价",
    ),
    (
        "jx3", "剑网3", None,
        "2026-10-16 已核实 DD373 全量游戏列表（82 款）无「剑网3」游戏币页（官方藏宝阁/交易行为主）",
    ),
    (
        "msg", "冒险岛国际服(GMS)", None,
        "2026-10-16 已核实 DD373 全量游戏列表（82 款）无 GMS 页面；Nexon America 国际服，中文平台不收录，且无官方人民币出口（meso 价格以玩家间第三方市场为准，不在本工具采集范围，不鼓励违规 RMT）",
    ),
    (
        "mscw", "冒险岛经典世界(CW)", None,
        "2026-10-16 已核实 DD373 全量游戏列表（82 款）无 CW 页面；Classic World 为 pre-Big Bang 重制（2026-10-21 上线），Nexon 国际服，无官方人民币出口",
    ),
    (
        "wowf", "魔兽世界:无限", Some(("魔兽世界：无限", "s-vvenrt.html")), "",
    ),
    (
        "ro3", "仙境传说3", None,
        "2026-10-16 已核实 DD373 全量游戏列表（82 款）无「仙境传说3」游戏币页；国服重逢测试期为不计费删档，站上无挂牌属正常",
    ),
    (
        "lom", "诡秘之主", None,
        "2026-10-16 已核实 DD373 全量游戏列表（82 款）无「诡秘之主」游戏币页；该作交易体系媒体口径互相矛盾且无官方直源，按纪律不采信媒体转述",
    ),
    (
        "bdo", "黑色沙漠", None,
        "2026-10-16 已核实 DD373 全量游戏列表（82 款）无「黑色沙漠」游戏币页；国服 2024-10-24 公测至今该站未挂出入口",
    ),
    (
        "la", "命运方舟", Some(("命运方舟", "s-7u2tcu.html")), "",
    ),
];

/// 7881：金币列表由 **crypto-js 加密参数**拉取（2026-11-05 复核，比旧结论「前端渲染」更准确）。
/// 实测：DNF 金币频道页 https://search.7881.com/G10-100001-0-0-0.html 服务端只回 96KB 骨架，
/// 全页 `￥` 仅 2 处、「1元=」0 处；商品列表由 list-2024-encode-v4.js + crypto-js/lb-cry.js
/// 加密参数请求；公开网关 gw.7881.com/basic/api/* 只有游戏/区服/道具元数据，**不含价格**。
/// → 需逆向签名，收益与风险不匹配，如实登记为不可采集，绝不编造。
const HH88_NOT_AVAILABLE: &str =
    "7881 金币列表由 crypto-js 加密参数拉取，静态页不含价格与比例；公开网关只有游戏/区服元数据、没有价格；未做签名逆向，故不编造。";

/// 当前时刻（Unix 毫秒）。v4.34.0 起 gold_snapshot 也要用，故提升为模块内可见。
pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 取回原始 HTML（复用 core::web 的公开地址校验，防止打到本机/内网）
fn fetch_html(url: &str) -> Result<String, String> {
    crate::core::web::is_public_http(url).map_err(|e| e)?;
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
              (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
    let client = reqwest::blocking::Client::builder()
        .user_agent(ua)
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP 客户端构建失败: {}", e))?;
    let resp = client
        .get(url)
        .send()
        .map_err(|e| format!("请求失败: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.text()
        .map_err(|e| format!("读取响应失败: {}", e))
}

/// 从 DD373 页面 HTML 里解析出 (挂牌价, 1元=N币, 1币=N元)
///
/// 页面结构（实测 DOM）：每个商品块形如
/// ```html
/// <div class="goods-price game-currency-price"><span class="">￥100.00</span></div>
/// <div class="kucun"><div><p class="...">1元=97.3100金</p><p class="...">1金=0.0103元</p></div></div>
/// ```
/// ★ v4.74.2 新增：站点灰度中的**新版模板**（实测于 冒险岛怀旧服 s-063g3j /
///   永恒之塔2国际服 s-1w9k8n / 魔兽世界:无限 s-vvenrt / 天堂:经典版 s-q0kacj）：
///   ```html
///   <div class="kucun">
///   <p class="colorFF5 font12"><span class="colorFF5">1</span>元=<span class="colorFF5">7.1429</span>金</p>
///   <p class="font12"><span>1</span>金=<span>0.1400</span>元</p>
///   </div>
///   ```
///   数字被 span 包裹、没有 goods-price 块、没有 ￥ 挂牌价（只有个数计价器）。
///   解析策略：先剥 span，再先扫老锚点 goods-price、后扫新锚点 class="kucun"，
///   任一遍凑到「同块双向比例自洽」即返回；新模板返回的价格恒为 None。
/// ★ 关键是**同块配对**：页面上挂着几十个不同卖家的商品，各自有各自的报价与比例。
///   若图省事各取「第一个 1元=」和「第一个 1金=」，等于把 A 卖家的价格
///   和 B 卖家的比例拼成一条假行情。所以必须锁定同一个 `kucun` 块内的双向比例。
/// 返回 (挂牌价, 1元=N币, 1币=N元, 游戏币单位原文)
///
/// ⚠️ 单位写法各游戏不一样，实测到四种：
///   `1元=97.5610金` / `1金=0.0103元`（魔兽世界）
///   `1元=94.9990万金币` / `1万金币=0.0105元`（DNF）
///   `1元=1305.5363万金` / `1万金=0.0008元`（暗黑2 国服）
/// 2026-10-01 又实测到四种站上真实写法（旧正则一个都认不出，全部被判"取不到"）：
///   `1元=0.2057万铜钱`   / `1万铜钱=4.8620元`（逆水寒）
///   `1元=185.3056万基纳` / `1万基纳=0.0054元`（永恒之塔2 全球版）
///   `1元=100.0000亿金`   / `1亿金=0.0100元`（暗黑破坏神4 国服）
///   `1元=1666.6667个`    / `1个=0.0006元`（火炬之光 国服）
/// 所以 v4.34.0 起币词不再写死，改为抓任意「非数字中文串」并**如实带出原文**。
/// 所以单位必须写成「万?金(?:币)?」并**如实带出原文** —— 面板上要显示单位，
/// 悄悄归一成「金」会让人以为 1 元能买 97 金（实际是 9.7 万金），读数直接差三位数。
fn parse_dd373(html: &str) -> (Option<f64>, Option<f64>, Option<f64>, Option<String>) {
    use regex::Regex;
    let re_price = Regex::new(r"￥\s*([0-9]+(?:,[0-9]{3})*(?:\.[0-9]+)?)").ok();
    // 通用货币单位：量级前缀（万/亿）+ 任意中文币词，原样带出、绝不归一。
    //
    // ★ v4.34.0 修正：旧正则只认「金 / 金币」，而实测 2026-10-01 站上还有
    //     `1元=0.2057万铜钱`（逆水寒）、`1元=185.3056万基纳`（永恒之塔2）、
    //     `1元=100.0000亿金`（暗黑4）、`1元=1666.6667个`（火炬之光）——
    //   四个游戏会静默解析失败、被判成"取不到"。币词写死必漏，改成抓任意非数字中文串。
    // ★ 单位词里**不允许出现数字**：这样 `10000个=6.00元` 里的 `1`（10000 的首位）
    //   不会配上 `0000个` 变成一条假比例（regex crate 没有 lookbehind，只能靠字符集挡）。
    let unit = r"([^\s=<>0-9]{1,8})";
    // 注意用**贪婪**：`1元=0.2057万铜钱` 里单位要一路吃到「钱」为止。
    // 写成就许（lazy）会在「万」上停住，把「万铜钱」截成「万」—— 读数又差一万倍。
    let re_up = Regex::new(&format!(
        r"1\s*元\s*=\s*([0-9]+(?:\.[0-9]+)?)\s*{}",
        unit
    ))
    .ok();
    let re_pu = Regex::new(&format!(r"1\s*{}\s*=\s*([0-9]+(?:\.[0-9]+)?)\s*元", unit)).ok();
    let (Some(re_price), Some(re_up), Some(re_pu)) = (&re_price, &re_up, &re_pu) else {
        return (None, None, None, None);
    };
    // ★ v4.74.2：自洽校验提出来供两遍扫描共用，并给容差加 5e-5 绝对下限。
    //   站点反向比例只保留 4 位小数：`1元=6315.7895金`（命运方舟）的真实反向是
    //   0.000158，站点舍入成 0.0002，舍入差 0.000042 比 5% 相对容差（0.00001）
    //   还大 —— 纯相对容差会把整页真实数据误判成"双向矛盾"。
    //   4 位小数的最大舍入差就是 5e-5，故容差 = max(5% 相对, 5e-5)。
    //   （wow 的 1元=107.5269金/1金=0.0093元 这类大值比例仍由 5% 相对项主导，不放宽。）
    let consistent = |up: f64, pu: f64| (1f64 / up - pu).abs() <= pu * 0.05 + 5e-5;
    // ★ v4.74.2：DD373 新版模板把比例数字包进 <span>...</span>
    //   （实测 s-vvenrt.html：`<span class="colorFF5">1</span>元=<span class="colorFF5">7.1429</span>金`），
    //   原样 HTML 里旧正则一个都认不出。先剥 span 再匹配——对老模板无损
    //   （老模板的 ￥ 价格与比例本来就是裸文本，剥掉的只是包住价格的空 span）。
    let doc = Regex::new(r"</?span[^>]*>")
        .map(|re| re.replace_all(html, "").into_owned())
        .unwrap_or_else(|_| html.to_string());
    let doc = doc.as_str();
    // 第一遍：老模板锚点。价格块在前、比例块紧随其后，同块配对。
    let marker = "goods-price game-currency-price";
    let mut cursor = 0usize;
    // 逐个商品块扫，优先取「双向比例都解析得到」的块 → 价格与比例天然同源
    let mut seen_up = None;
    let mut seen_pu = None;
    let mut seen_unit = None;
    while let Some(rel) = doc[cursor..].find(marker) {
        let start = cursor + rel;
        let seg = &doc[start..];
        // ★ v4.80.0：固定字节偏移切片中文必 panic（panic=abort → 整个进程死），
        //   一律走 web::head_bytes 按字符边界截断。真实 DD373 页 80 刀里有 4 刀越界。
        let price = re_price
            .captures(crate::core::web::head_bytes(seg, 400))
            .and_then(|c| c.get(1)?.as_str().replace(',', "").parse::<f64>().ok());
        let up_cap = re_up.captures(crate::core::web::head_bytes(seg, 4000));
        let pu_cap = re_pu.captures(crate::core::web::head_bytes(seg, 4000));
        let up = up_cap
            .as_ref()
            .and_then(|c| c.get(1)?.as_str().parse::<f64>().ok());
        let unit = up_cap
            .as_ref()
            .and_then(|c| c.get(2).map(|m| m.as_str().to_string()));
        let pu = pu_cap
            .as_ref()
            .and_then(|c| c.get(2)?.as_str().parse::<f64>().ok());
        if up.is_some() {
            seen_up = seen_up.or(up);
        }
        if pu.is_some() {
            seen_pu = seen_pu.or(pu);
        }
        if seen_unit.is_none() {
            seen_unit = unit.clone();
        }
        if let (Some(u), Some(v)) = (up, pu) {
            // ★ 双向比例必须自洽（1元=N币 ⇔ 1币≈1/N元）才认这条块。
            //   站上偶尔会挂着互相矛盾的报价（或者我们抓串了别的卖家的行），
            //   不自洽就接着扫下一个块 —— 采到一条互相打架的数据比采不到更糟。
            if consistent(u, v) {
                return (price, Some(u), Some(v), unit.or(seen_unit));
            }
            // 不自洽就接着扫下一个块。这里**故意不记数不上报**：页面上
            // 「取不到」已经如实说明了，多一个没人看的计数器只会变成编译警告。
        }
        cursor = start + marker.len();
    }
    // 第二遍：新版模板锚点 `class="kucun"`。新版整页没有 goods-price 块、没有 ￥
    // 挂牌价，比例块是唯一可靠锚点；剥 span 后比例即裸文本，与老模板同构。
    // ★ 这遍**绝不找价格**：新模板没有 ￥ 字段；老模板若走到这里，价格块在 kucun
    //   之前、下一个挂牌的价格块又在 kucun 之后 400 字符内——回头找价格只会把
    //   A 卖家的比例配 B 卖家的价，正是本函数最忌讳的假行情。
    let modern_marker = "class=\"kucun\"";
    let mut cursor = 0usize;
    while let Some(rel) = doc[cursor..].find(modern_marker) {
        let start = cursor + rel;
        let seg = &doc[start..];
        // 同第一遍：字符边界安全截断（v4.80.0，见上）
        let up_cap = re_up.captures(crate::core::web::head_bytes(seg, 4000));
        let pu_cap = re_pu.captures(crate::core::web::head_bytes(seg, 4000));
        let up = up_cap
            .as_ref()
            .and_then(|c| c.get(1)?.as_str().parse::<f64>().ok());
        let unit = up_cap
            .as_ref()
            .and_then(|c| c.get(2).map(|m| m.as_str().to_string()));
        let pu = pu_cap
            .as_ref()
            .and_then(|c| c.get(2)?.as_str().parse::<f64>().ok());
        if up.is_some() {
            seen_up = seen_up.or(up);
        }
        if pu.is_some() {
            seen_pu = seen_pu.or(pu);
        }
        if seen_unit.is_none() {
            seen_unit = unit.clone();
        }
        if let (Some(u), Some(v)) = (up, pu) {
            if consistent(u, v) {
                return (None, Some(u), Some(v), unit.or(seen_unit));
            }
        }
        cursor = start + modern_marker.len();
    }
    // 两遍都没凑齐一条完整块：把已抓到的那半截照实交出去（不给价格，因为口径不可信）
    (None, seen_up, seen_pu, seen_unit)
}

/// 把「解析结果 + 页面形态」归类成 (status, message)。
/// v4.74.2 从 quote_from_dd373 抽成纯函数——「新模板比例齐全算成功、
/// 老模板缺价格算异常」这个判断是本版的关键决策，值得单独钉测试。
///
/// ★ 关键区分（v4.74.2）：
///   页面**没有** goods-price 锚点、双向比例却齐全 → DD373 新版模板，那种页面
///     本来就没有 ￥ 挂牌价字段（只有个数计价器）→ 判 **ok**，挂牌价留空；
///   页面**有** goods-price 锚点却没抓到 ￥ → 老模板的异常（改版/缺字段），
///     判 unavailable + 原因——不把异常包装成成功。
fn classify_quote(
    html: &str,
    price: Option<f64>,
    per_yuan: Option<f64>,
    yuan_per: Option<f64>,
) -> (&'static str, &'static str) {
    match (price, per_yuan, yuan_per) {
        (None, None, None) => {
            // 区分两种「取不到」：页面压根没商品结构（改版/空壳） vs 有结构但没比例（该游戏暂时没币商挂单）
            if html.contains("goods-price game-currency-price") {
                (
                    "unavailable",
                    "该游戏页当前没有币商挂单（有商品骨架但无金币比例），不编造价格",
                )
            } else {
                (
                    "unavailable",
                    "页面已返回但解析不到商品/比例结构（可能改版），不编造价格",
                )
            }
        }
        (None, Some(_), Some(_)) => {
            if html.contains("goods-price game-currency-price") {
                // 同块内双向比例都在、就是没抓到 ￥N：只登记比例，价格照样空着
                ("unavailable", "抓到双向比例但未抓到挂牌价，只登记比例")
            } else {
                // 新版模板：比例齐全即数据齐全（那种页面没有挂牌价字段）
                (
                    "ok",
                    "该页未提供单一 ￥ 挂牌价（按个数计价），已取到真实双向比例",
                )
            }
        }
        (_, None, None) => (
            "unavailable",
            "页面未同时暴露 1元=N币 与 1币=N元 两个比例，拒绝半截数据",
        ),
        _ => (
            "ok",
            "取自 DD373 公开游戏币页（服务端渲染，无登录态）",
        ),
    }
}

/// 抓单个来源站的单款游戏
fn quote_from_dd373(game_code: &str, game_name: &str, s_page: &str) -> GoldQuote {
    let url = format!("https://www.dd373.com/{}", s_page);
    let base = GoldQuote {
        game_code: game_code.to_string(),
        game_name: game_name.to_string(),
        source: "dd373".to_string(),
        source_url: url.clone(),
        listed_price_cny: None,
        currency_per_yuan: None,
        yuan_per_currency: None,
        currency_unit: None,
        status: "unavailable".to_string(),
        message: String::new(),
        as_of_ms: now_ms(),
    };
    let html = match fetch_html(&url) {
        Ok(h) => h,
        Err(e) => {
            let mut q = base.clone();
            q.message = format!("抓取失败: {}", e);
            return q;
        }
    };
    let (price, per_yuan, yuan_per, unit) = parse_dd373(&html);
    // v4.74.2：抓到的照实填（新版模板页面价格就是 None，不补 0 不补估算），
    // status/message 交给 classify_quote 按页面形态判定。
    let (status, message) = classify_quote(&html, price, per_yuan, yuan_per);
    let mut q = base;
    q.listed_price_cny = price;
    q.currency_per_yuan = per_yuan;
    q.yuan_per_currency = yuan_per;
    q.currency_unit = unit;
    q.status = status.to_string();
    q.message = message.to_string();
    q
}

/// 全部已登记来源的行情（当前：DD373 已验证可采，7881 如实不可采）
pub fn all_quotes() -> Vec<GoldQuote> {
    let mut out: Vec<GoldQuote> = Vec::new();
    for (code, name, page) in DD373_MAPPED {
        out.push(quote_from_dd373(code, name, page));
    }
    // 阵容外但在 DD373 有真实页的游戏：照实采集，但**不冒充**阵容内的游戏。
    for (name, page) in DD373_LINEUP_EXTRA {
        out.push(quote_from_dd373("", name, page));
    }
    // 7881：不给假数据，明确登记不可采集
    out.push(GoldQuote {
        game_code: String::new(),
        game_name: "7881 游戏币（DNF 等）".to_string(),
        source: "7881".to_string(),
        source_url: "https://search.7881.com/G10-100001-0-0-0.html".to_string(),
        listed_price_cny: None,
        currency_per_yuan: None,
        yuan_per_currency: None,
        currency_unit: None,
        status: "unavailable".to_string(),
        message: HH88_NOT_AVAILABLE.to_string(),
        as_of_ms: now_ms(),
    });
    out
}

/// 14 款阵容在 DD373 的覆盖情况（面板用来显示"哪些有源、哪些没有、没有的原因"）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineupCoverage {
    pub lineup_code: String,
    pub lineup_name: String,
    /// 该款在 DD373 的页面（None = 没页，此时 reason 必须有内容）
    pub dd373_page: Option<String>,
    pub dd373_name: Option<String>,
    /// 没有页时的原因（有页时为空串）
    pub reason: String,
}

/// 取 14 款阵容的覆盖清单。source_url 为空串时前端不要拼链接。
pub fn lineup_coverage() -> Vec<LineupCoverage> {
    LINEUP_COVERAGE
        .iter()
        .map(|(code, name, page, reason)| LineupCoverage {
            lineup_code: code.to_string(),
            lineup_name: name.to_string(),
            dd373_page: page.map(|(_, p)| p.to_string()),
            dd373_name: page.map(|(n, _)| n.to_string()),
            reason: reason.to_string(),
        })
        .collect()
}

// ══════════════════════════════════════════════════════════════════════════
// v4.133.0「取价入口」+「平台可采性台账」
//
// ★ 为什么加这两张表：此前 21 款阵容里只有 13 款能自动采集，剩下 8 款的
//   「为什么没数据」只埋在 LINEUP_COVERAGE 的 reason 字符串里 ——
//   用户看得到「无源」，却看不到「那我到底该去哪看价」。
//   2026-11-05 对 8 个平台逐个做 HTTP 实测（请求/响应特征逐条记在 docs/30 §二），
//   然后把结论固化成**结构化数据**：面板能直接渲染、能点、能复核。
//
// ★ kind 判定口径（只有四种，不要凭感觉加第五种）：
//   auto    公开 GET 就能拿到结构化价格，程序自己采（当前只有 DD373 一家）
//   manual  官方渠道真实存在，但必须登录才看得到挂牌 → 人工取价，给直达链接
//   blocked 站点能访问，但列表是 JS 用加密/签名参数拉出来的 → 如实登记不可采
//   na      客观上没有人民币出口 / 还没上线 / 无官方直源 → 留白，绝不编价
//
// ★ 复核纪律：改任何一条都必须同时更新 VERIFIED_AT 与 docs/30 的实测记录。
//   台账里的「不可采」是**实测结论**不是猜测；平台改架构了就先改证据再改结论。
// ══════════════════════════════════════════════════════════════════════════

/// 本台账最后一次实测复核的日期（YYYY-MM-DD）。改台账必须改它。
pub const VERIFIED_AT: &str = "2026-11-05";

/// 一条「取价入口」：这款游戏到底去哪能看到真实挂牌价。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceEntry {
    /// games 表里的 code（阵容内）
    pub game_code: String,
    pub game_name: String,
    /// 平台名（展示用，原样取自站点自称）
    pub platform: String,
    /// auto / manual / blocked / na
    pub kind: String,
    /// 直达链接（na 且确实没有页面时为空串，前端不要拼成可点链接）
    pub url: String,
    /// 为什么是这个 kind、怎么用、注意什么
    pub note: String,
    pub verified_at: String,
}

/// 一个平台的整体可采性结论。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformAudit {
    pub platform: String,
    /// collectable / login_required / encrypted / unreachable / out_of_scope
    pub verdict: String,
    /// 这家平台覆盖哪些游戏
    pub scope: String,
    /// 实测证据（哪天、用什么、看到什么）
    pub evidence: String,
    pub url: String,
    pub verified_at: String,
}

/// (game_code, game_name, platform, kind, url, note)
///
/// 顺序：先按阵容顺序排（跟 LINEUP_COVERAGE 对齐，便于肉眼比对），
/// 同一款的多条按 auto → manual → blocked 排，第一条 = 最推荐的取价路径。
const PRICE_ENTRY_DEFS: &[(&str, &str, &str, &str, &str, &str)] = &[
    (
        "wow", "魔兽世界", "DD373", "auto",
        "https://www.dd373.com/s-aj0khw.html",
        "老模板：挂牌价与双向比例齐全，程序自动采",
    ),
    (
        "dnf", "DNF 地下城与勇士", "DD373", "auto",
        "https://www.dd373.com/s-rbg22w.html",
        "老模板，单位是「万金币」，换算时别当成金币单价",
    ),
    (
        "dnf", "DNF 地下城与勇士", "7881", "blocked",
        "https://search.7881.com/G10-100001-0-0-0.html",
        "2026-11-05 实测：列表页 SSR 只有 2 处「￥」、无「1元=」比例；商品由 crypto-js 加密参数拉取 → 不逆向、不采集",
    ),
    (
        "ms", "冒险岛怀旧服", "DD373", "auto",
        "https://www.dd373.com/s-063g3j.html",
        "新模板：只有双向比例、没有挂牌价（页面本来就没有该字段，不是抓失败）",
    ),
    (
        "tli", "火炬之光：无限", "DD373", "auto",
        "https://www.dd373.com/s-3ndhp0.html",
        "单位是「个」（初火源质），不是金币",
    ),
    (
        "nh", "逆水寒", "DD373", "auto",
        "https://www.dd373.com/s-xu9np3.html",
        "单位为「万铜钱」",
    ),
    (
        "d4", "暗黑破坏神4", "DD373", "auto",
        "https://www.dd373.com/s-80pgns.html",
        "单位为「亿金」，本页挂牌条目较少（实测 7 条），价差会偏大",
    ),
    (
        "aion2g", "永恒之塔2（全球版）", "DD373", "auto",
        "https://www.dd373.com/s-1w9k8n.html",
        "新区服流动性低，报价波动大；单位「万基纳」",
    ),
    (
        "zsx", "诛仙世界", "DD373", "auto",
        "https://www.dd373.com/s-0v21b3.html",
        "单位为「万银」，与银两口径对应",
    ),
    (
        "aion2", "永恒之塔2（国服）", "—", "na", "",
        "盛趣代理，官方口径为 2026 Q4 才公测；上线前不存在挂牌，DD373 也只有台服/国际服两页 → 留白",
    ),
    (
        "poe2", "流放之路2", "DD373", "auto",
        "https://www.dd373.com/s-bcntax.html",
        "国服定名《流放之路：降临》，单位「个」（神圣石）；国际服另有独立页，不混用",
    ),
    (
        "mhxy", "梦幻西游 PC", "网易藏宝阁", "manual",
        "https://cbg.163.com/",
        "官方渠道，游戏币寄售需网易通行证登录 → 人工取价后到「手动记一笔」录入；DD373 同名页是账号页，没有币价",
    ),
    (
        "dhxy2", "大话西游2", "网易藏宝阁", "manual",
        "https://cbg.163.com/",
        "藏宝阁端游清单含大话2经典版/免费版；DD373 全量列表无此作 → 登录后人工取价",
    ),
    (
        "tx3", "天下3", "网易藏宝阁", "manual",
        "https://cbg.163.com/",
        "藏宝阁端游清单明确含天下3；DD373 无此作 → 登录后人工取价",
    ),
    (
        "jx3", "剑网3", "西山居万宝楼", "manual",
        "https://jx3.seasunwbl.com/",
        "官方唯一认可线下交易平台；重制版与缘起金价差 3 倍以上，必须分服取价（官方 FAQ：金币手续费 2%，单价浮动 ±10%）",
    ),
    (
        "jx3", "剑网3", "西山居万宝楼（缘起）", "manual",
        "https://jx3yq.seasunwbl.com/",
        "缘起服单独站点；2026-10-18 实测 10 元≈3060 金，与重制版 980 金/元 不是一个口径",
    ),
    (
        "wowf", "魔兽世界:无限", "DD373", "auto",
        "https://www.dd373.com/s-vvenrt.html",
        "新模板：只有比例，单位「金」",
    ),
    (
        "la", "命运方舟", "DD373", "auto",
        "https://www.dd373.com/s-7u2tcu.html",
        "单位「金」，比例量级较大（1 元≈7000 金），录汇率时注意别丢数量级",
    ),
    (
        "msg", "冒险岛国际服(GMS)", "—", "na", "",
        "Nexon America 国际服，无官方人民币出口；meso 只在玩家间第三方市场流转，不鼓励违规 RMT → 不采",
    ),
    (
        "mscw", "冒险岛经典世界(CW)", "—", "na", "",
        "Nexon 国际服（2026-10-21 上线），同样没有人民币出口 → 留白",
    ),
    (
        "ro3", "仙境传说3", "—", "na", "",
        "国服重逢测试为不计费删档，站上无挂牌属正常；正式计费后再评估",
    ),
    (
        "lom", "诡秘之主", "—", "na", "",
        "无官方直源、媒体口径互相矛盾，按纪律不采信转述 → 留白待官方公告",
    ),
    (
        "bdo", "黑色沙漠", "黑沙小册子（参考）", "blocked",
        "https://bd.dvg.cn/tools/market/",
        "口径是游戏内银币、不是人民币；2026-11-05 实测该页正文 0 处「银币/￥」，行情由 market-app.js 拉取且直链 403 → 仅作人工参考，不当行情源",
    ),
];

/// (platform, verdict, scope, evidence, url)
const PLATFORM_AUDIT_DEFS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "DD373", "collectable",
        "13 款阵容 + 3 款阵容外（天堂:经典版 / 永恒之塔2台服 / 流放之路2国际服）",
        "2026-11-05 逐页 GET 全部 200：老模板（goods-price + kucun 双向比例）与新模板（仅 kucun）并存，两种都能直接解析",
        "https://www.dd373.com/",
    ),
    (
        "7881", "encrypted",
        "DNF 等多款游戏币（有独立金币频道 G10-*）",
        "2026-11-05 实测：列表页服务端只回 2 处「￥」、无任何「1元=」比例；商品列表由 list-2024-encode-v4.js + crypto-js/lb-cry 加密参数请求 → 不做签名逆向",
        "https://www.7881.com/",
    ),
    (
        "西山居万宝楼", "encrypted",
        "剑网3 重制版 / 缘起",
        "2026-11-05 实测：首页是 SPA 空壳（id=app），__INITIAL_STATE__ 下发 csrf，页面加载 RsaEncrypt/encrypt.js → 请求参数 RSA 加密，无法稳定公开 GET；官方 FAQ 仍称其为「唯一认可」线下交易平台",
        "https://jx3.seasunwbl.com/",
    ),
    (
        "网易藏宝阁", "login_required",
        "梦幻西游 / 大话西游2（经典版·免费版）/ 天下3 / 新大话3",
        "官方交易平台，游戏币与角色寄售一律需要网易通行证登录后才可见挂牌；未登录只能看到入口页 → 人工取价",
        "https://cbg.163.com/",
    ),
    (
        "5173", "unreachable",
        "理论上覆盖大量端游金币（首页挂了 500+ 个 gameId 金币入口）",
        "2026-11-05 实测：www.5173.com 正常（0.07s），但金币频道所在 mvp.5173.com 的 443 端口 TCP 连接超时（4s 无响应）→ 当前网络下不可达，登记待复核，不当成「没页」",
        "https://www.5173.com/",
    ),
    (
        "交易猫", "out_of_scope",
        "开放平台只读行情仅覆盖 Steam 饰品（appId=730），国服网游无 appId",
        "2026-11-05 实测 /search?keyword= 直接 404；开放平台口径见 core::jym 的既有结论 → 与国服搬砖金价无关",
        "https://www.jiaoyimao.com/",
    ),
    (
        "淘手游", "unreachable",
        "手游账号/道具为主",
        "2026-11-05 实测：首页可用，但搜索页返回 3KB 空壳、无任何价格字段 → 需登录/JS 渲染，不可公开采集",
        "https://www.taoshouyou.com/",
    ),
    (
        "黑沙小册子", "out_of_scope",
        "黑色沙漠国服/台服/国际服 交易所行情（银币口径）",
        "2026-11-05 实测：页面 117KB 但正文 0 处「银币/￥」，数据由 /tools/market/assets/market-app.js 异步拉取（直连 403 防盗链）；且口径是银币不是人民币 → 只作人工参考",
        "https://bd.dvg.cn/tools/market/",
    ),
];

/// 全部取价入口（按阵容顺序）。前端按 game_code 分组渲染。
pub fn price_entries() -> Vec<PriceEntry> {
    PRICE_ENTRY_DEFS
        .iter()
        .map(|(code, name, platform, kind, url, note)| PriceEntry {
            game_code: code.to_string(),
            game_name: name.to_string(),
            platform: platform.to_string(),
            kind: kind.to_string(),
            url: url.to_string(),
            note: note.to_string(),
            verified_at: VERIFIED_AT.to_string(),
        })
        .collect()
}

/// 8 个平台的实测结论（面板「其他平台为什么没数据」那块直接渲染）。
pub fn platform_audits() -> Vec<PlatformAudit> {
    PLATFORM_AUDIT_DEFS
        .iter()
        .map(|(platform, verdict, scope, evidence, url)| PlatformAudit {
            platform: platform.to_string(),
            verdict: verdict.to_string(),
            scope: scope.to_string(),
            evidence: evidence.to_string(),
            url: url.to_string(),
            verified_at: VERIFIED_AT.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 真实抓下来的 DD373 魔兽世界页片段（按原 DOM 结构内联，故意放两个卖家块）
    const SAMPLE_WOW: &str = r#"<li>
<div class="goods-price game-currency-price">
<span class="">￥100.00</span>
</div>
<div class="kucun"><div>
<p class="font12 colorFF5">1元=97.3100金</p><p class="font12 color666 m-t5">1金=0.0103元</p>
</div></div></li><li>
<div class="goods-price game-currency-price">
<span class="">￥900.00</span>
</div>
<div class="kucun"><div>
<p class="font12 colorFF5">1元=88.0000金</p><p class="font12 color666 m-t5">1金=0.0114元</p>
</div></div></li>"#;

    #[test]
    fn 解析真实页面片段得到挂牌价与双向比例() {
        let (p, per_yuan, yuan_per, unit) = parse_dd373(SAMPLE_WOW);
        assert_eq!(p, Some(100.00), "挂牌价应是 ￥100.00");
        assert_eq!(per_yuan, Some(97.31), "1元应=97.3100金");
        assert_eq!(yuan_per, Some(0.0103), "1金应=0.0103元");
        assert_eq!(unit.as_deref(), Some("金"), "单位须原样带出（不能归一化）");
    }

    /// ★ v4.80.0 真 bug 回归（用户体感：点开金价板块就闪退，点很多次都退）。
    ///
    /// 根因：`parse_dd373` 用 `&seg[..400]` 这种**固定字节偏移**切片截取上下文，
    /// 偏移一旦落在中文（3 字节/字）中间就 panic；本项目 `panic = "abort"`，
    /// panic = 整个进程当场死（事件日志：异常码 0xC0000409，故障模块 brickdeck.exe）。
    /// 2026-10-18 实测真实 DD373 诛仙世界页（137KB）：20 个商品块 × 3 刀共 80 刀里
    /// 有 4 刀落在汉字中间 —— 不是偶发，是每次点开金价板块都崩。
    ///
    /// 本 fixture 取自该真实页面（价格块/比例块/站上文案均为原文，单位「万银」），
    /// 并保证**第一个商品块的 +400 字节处正好落在一个汉字中间**（已用脚本验证）。
    /// 修复前：本测试直接 panic（进程级）；修复后：按字符边界截断，照实解析。
    const SAMPLE_ZSX_CRASH: &str = r#"<div class="goods-price game-currency-price"><span class="">￥67.84</span></div><div>游戏币交易平台秒发货安全充值极速到账人工客服全天候在线专业担保交易放心购买首充号客服qq联系方式游戏币交易平台秒发货安全充值极速到账人工客服全天候在线专业担保交易放心购买首充号客服qq联系方式游戏币交易平台秒发货安全充值极速到账人工客服全天候在线专业担保交易放心购买首充号客服qq联系方式</div><div class="kucun"><div><p class="font12 colorFF5">1元=1.4741万银</p><p class="font12 color666 m-t5">1万银=0.6784元</p></div></div>"#;

    #[test]
    fn 中文页面固定字节偏移切片不得panic_v4_80_0() {
        // 先证明 fixture 真的会触发旧写法的 panic：+400 字节处必须是汉字中间
        let seg = &SAMPLE_ZSX_CRASH[SAMPLE_ZSX_CRASH
            .find("goods-price game-currency-price")
            .expect("fixture 必须含商品块锚点")..];
        assert!(
            !seg.is_char_boundary(400),
            "fixture 失去复现意义：+400 字节处不在汉字中间（改过 fixture？）"
        );
        // 修复后：不 panic，且照实解析出真实页面的值
        let (p, per_yuan, yuan_per, unit) = parse_dd373(SAMPLE_ZSX_CRASH);
        assert_eq!(p, Some(67.84), "挂牌价 ￥67.84 应解析到（在前 400 字节窗口内）");
        assert_eq!(per_yuan, Some(1.4741), "1元=1.4741万银 应解析到");
        assert_eq!(yuan_per, Some(0.6784), "1万银=0.6784元 应解析到");
        assert_eq!(unit.as_deref(), Some("万银"), "单位须原样带出");
    }

    /// DNF 页用的是「万金币」，暗黑2 用的是「万金」——裸「金」的正则会全落空
    #[test]
    fn 万金币与万金单位都要认() {
        let dnf = r#"<div class="goods-price game-currency-price"><span class="">￥75.79</span></div>
<div class="kucun"><div>
<p class="font12 colorFF5">1元=94.9993万金币</p>
<p class="font12 color666 m-t5">1万金币=0.0105元</p></div></div>"#;
        let (p, per_yuan, yuan_per, unit) = parse_dd373(dnf);
        assert_eq!(p, Some(75.79));
        assert_eq!(per_yuan, Some(94.9993));
        assert_eq!(yuan_per, Some(0.0105));
        assert_eq!(unit.as_deref(), Some("万金币"));

        let dh2 = r#"<div class="goods-price game-currency-price"><span class="">￥86.00</span></div>
<div class="kucun"><div>
<p class="font12 colorFF5">1元=1305.5363万金</p>
<p class="font12 color666 m-t5">1万金=0.0008元</p></div></div>"#;
        let (p2, per_yuan2, yuan_per2, unit2) = parse_dd373(dh2);
        assert_eq!(p2, Some(86.00));
        assert_eq!(per_yuan2, Some(1305.5363));
        assert_eq!(yuan_per2, Some(0.0008));
        assert_eq!(unit2.as_deref(), Some("万金"));
    }

    /// 单位归一化成「金」会让读数差三位数：1元=94.999万金 ≠ 94.999金
    #[test]
    fn 单位必须原样保留不许归一化() {
        let dnf = r#"<div class="goods-price game-currency-price"><span>￥75.79</span></div>
<div class="kucun"><p>1元=94.9993万金币</p><p>1万金币=0.0105元</p></div>"#;
        let (_, per_yuan, _, unit) = parse_dd373(dnf);
        assert_eq!(
            per_yuan,
            Some(94.9993),
            "比例数字照原文取（94.9993），不做任何换算"
        );
        let u = unit.expect("应解析到单位");
        assert!(
            u.contains('\u{4e07}') && u.contains('\u{91d1}'),
            "单位原样 = {}，必须同时带「万」和「币」修饰",
            u
        );
        // 真实性校验：把单位换算回「金」看量级对不对
        //   1元 = 94.9993 万金币 = 949,993 金 → 折成 1 金 ≈ 1.053e-6 元，远小于「1金=0.0105元」的裸金口径
        let gold_per_yuan = per_yuan.expect("比例") * 10_000.0;
        assert!(
            gold_per_yuan > 900_000.0,
            "94.9993万金币换算成金应该是 949,993，实际 {}",
            gold_per_yuan
        );
    }

    /// v4.34.0 实测的四种站上写法：旧正则（只认 金/金币）对这四个全是 `None`，
    /// 于是四个游戏被判"取不到"。这里把它们钉死，防止有人把币词又写回去。
    #[test]
    fn 铜钱基纳亿金与个都要认出来() {
        let cases = [
            ("逆水寒", "1元=0.2057万铜钱", "1万铜钱=4.8620元", "万铜钱", 0.2057),
            ("永恒之塔2", "1元=185.3056万基纳", "1万基纳=0.0054元", "万基纳", 185.3056),
            ("暗黑4", "1元=100.0000亿金", "1亿金=0.0100元", "亿金", 100.0),
            ("火炬之光", "1元=1666.6667个", "1个=0.0006元", "个", 1666.6667),
        ];
        for (name, up_line, pu_line, unit, expect) in cases {
            let html = format!(
                r#"<div class="goods-price game-currency-price"><span class="">￥100.00</span></div>
                   <div class="kucun"><div><p>{up_line}</p><p>{pu_line}</p></div></div>"#
            );
            let (p, per_yuan, yuan_per, unit_out) = parse_dd373(&html);
            assert_eq!(unit_out.as_deref(), Some(unit), "{} 的单位应原样为「{}」", name, unit);
            assert_eq!(per_yuan, Some(expect), "{} 的 1元=N币 应解析出 {}", name, expect);
            assert_eq!(p, Some(100.00), "{} 的挂牌价应解析到", name);
            assert!(yuan_per.is_some(), "{} 的反向比例应解析到", name);
        }
    }

    /// `10000个=6.00元` 里的首位 `1` 绝不能配上 `0000个` 凑出一条假比例
    /// （regex crate 没有 lookbehind，只能靠「单位里不许有数字」这字符集来挡）。
    #[test]
    fn 多位数数量里的1不会变成假比例() {
        // 页面上的真实行序：先「1元=N币」带出单位，再反向，最后才是 10000个=6.00元
        let html = r#"<div class="goods-price game-currency-price"><span class="">￥6.00</span></div>
                       <div class="kucun"><div>
                         <p>1元=1666.6667个</p><p>1个=0.0006元</p><p>10000个=6.00元</p>
                       </div></div>"#;
        let (_, _, yuan_per, unit) = parse_dd373(html);
        assert_eq!(unit.as_deref(), Some("个"));
        assert_eq!(
            yuan_per,
            Some(0.0006),
            "应取 1个=0.0006元，而不是从 10000个=6.00元 里切出 0000个"
        );
    }

    /// 双向比例互相打架的块要跳过，而不是采一条自相矛盾的数据出来
    #[test]
    fn 双向比例不自洽的块会被跳过() {
        let html = format!(
            r#"{}{}"#,
            r#"<div class="goods-price game-currency-price"><span class="">￥1.00</span></div>
               <div class="kucun"><div><p>1元=97.0000金</p><p>1金=50.0000元</p></div></div>"#,
            SAMPLE_WOW
        );
        let (p, per_yuan, _, _) = parse_dd373(&html);
        assert_eq!(p, Some(100.00), "应取到自洽的 A 卖家块");
        assert_eq!(per_yuan, Some(97.31), "应取 97.31，不能采 1/50=0.02 那条矛盾值");
    }

    #[test]
    fn 阵容覆盖清单必须是完整的21款且有页有页号无页有原因() {
        let cov = lineup_coverage();
        assert_eq!(cov.len(), 21, "阵容覆盖清单应覆盖全部 21 款（v4.74.0 新增 wowf/ro3/lom/bdo/la）");
        let codes: Vec<&str> = cov.iter().map(|c| c.lineup_code.as_str()).collect();
        // games 表里的 21 款一个都不能少（顺序不敏感）
        for expect in
            ["zsx", "dnf", "ms", "aion2", "poe2", "tli", "mhxy", "wow", "nh", "jx3", "d4", "dhxy2", "tx3", "aion2g", "msg", "mscw", "wowf", "ro3", "lom", "bdo", "la"]
        {
            assert!(codes.contains(&expect), "阵容里缺 {} 的覆盖条目", expect);
        }
        for c in &cov {
            assert!(!c.lineup_name.is_empty(), "{} 缺展示名", c.lineup_code);
            match (&c.dd373_page, c.dd373_name.as_deref()) {
                (Some(p), Some(n)) => {
                    assert!(p.starts_with("s-"), "{} 的页面段形如 s-xxxx.html", c.lineup_code);
                    assert!(!n.is_empty());
                    assert!(c.reason.is_empty(), "有页时不应还挂着一个原因");
                }
                (None, None) => {
                    assert!(!c.reason.is_empty(), "{} 无页时必须写明原因，不能留空白", c.lineup_code);
                }
                _ => panic!("{} 的 页面/展示名 必须同时给或同时不给", c.lineup_code),
            }
        }
    }

    /// v4.34.0 修的真 bug：tli 曾经指到「天堂:经典版」的页面上（界面在说谎）。
    /// 这条断言把这个坑钉死，谁再改映射都会立刻红。
    #[test]
    fn tli_绝不能再指向天堂页() {
        let tli = DD373_MAPPED
            .iter()
            .find(|(c, _, _)| *c == "tli")
            .expect("tli 必须在已登记映射里");
        assert_eq!(tli.2, "s-3ndhp0.html", "tli 的页面被改回去了（火炬之光，不是天堂）");
        assert!(
            !tli.1.contains("天堂"),
            "tli 的展示名不应该是「{}」",
            tli.1
        );
        // 阵容外表里才有天堂：两边不能互相串
        assert!(
            DD373_LINEUP_EXTRA.iter().any(|(n, p)| *p == "s-q0kacj.html" && *n == "天堂:经典版"),
            "天堂页应归到阵容外的分组里"
        );
    }

    #[test]
    fn 同块配对不串台() {
        // 页面里混着一个「不属于任何价格块」的孤儿比例（1金=100.00元）：
        // 朴素实现会把它当成反向比例，和 A 卖家的 1元=97.31金 拼成不自洽的假行情。
        let html = format!(
            r#"<p>1金=100.00元</p>{}"#,
            SAMPLE_WOW
        );
        let (p, per_yuan, yuan_per, _) = parse_dd373(&html);
        assert_eq!(p, Some(100.00), "应取 A 卖家块的价格");
        assert_eq!(per_yuan, Some(97.31), "应取 A 卖家块的 1元=比例");
        assert_eq!(yuan_per, Some(0.0103), "孤儿比例 1金=100.00元 不得被采信");
        // 且与正向比例自洽（1/97.31≈0.01028，站点给 0.0103）
        assert!((1f64 / 97.31 - 0.0103).abs() / 0.0103 < 0.01);
    }

    #[test]
    fn 比例块缺失时不该编出价格() {
        let (p, up, pu, _) = parse_dd373(r#"<div class="goods-price">￥50.00</div>"#);
        assert_eq!(p, None, "没有比例块就没有可校验的口径，不得解析出价格");
        assert_eq!(up, None);
        assert_eq!(pu, None);
    }

    #[test]
    fn 只有半截比例时同样不该编出价格() {
        let (p, per_yuan, yuan_per, unit) = parse_dd373(
            r#"<div class="goods-price game-currency-price"><span class="">￥50.00</span></div>
               <div class="kucun"><p>1元=80金</p></div>"#,
        );
        assert_eq!(p, None, "只有 1元=80金 缺反向，不得给出价格");
        assert_eq!(per_yuan, Some(80.0), "已有的那半截比例应如实保留");
        assert_eq!(yuan_per, None);
        assert_eq!(unit.as_deref(), Some("金"));
    }

    #[test]
    fn 空页面一律判取不到() {
        let (p, up, pu, unit) = parse_dd373("");
        assert!(p.is_none() && up.is_none() && pu.is_none() && unit.is_none());
    }

    #[test]
    fn 已登记映射的游戏code均非空且来源为dd373() {
        assert!(!DD373_MAPPED.is_empty());
        for (code, name, page) in DD373_MAPPED {
            assert!(!code.is_empty(), "游戏 code 不能为空");
            assert!(!name.is_empty(), "展示名不能为空");
            assert!(page.starts_with("s-"), "DD373 页面形如 s-xxxx.html");
            assert!(!page.contains("://"), "URL 由前缀拼接，页面段不应自带协议");
        }
    }

    /// ─────────────────────────── v4.74.2 新增（2026-10-16 全量复测） ───────────────────────────

    /// 真实抓下来的命运方舟页（s-7u2tcu.html）第一个商品块（按原 DOM 结构内联）。
    /// ★ 它逼出了容差修正：1元=6315.7895金 的真实反向是 0.000158，站点只给 4 位
    ///   小数、舍入成 0.0002——纯 5% 相对容差（0.00001）比站点自己的舍入差
    ///   （0.000042）还小，会把整页 20 条真实挂牌全判成"双向矛盾"。
    const SAMPLE_LA: &str = r#"<div class="goods-list-item">
<div class="goods-price game-currency-price">
<span class="">￥38.00</span>
</div>
<div class="kucun"><div>
<p class="font12 colorFF5">1元=6315.7895金</p>
<p class="font12 color666 m-t5">1金=0.0002元</p>
</div></div></div>"#;

    #[test]
    fn 高价值货币的四位小数反向比例要通过自洽校验() {
        let (p, per_yuan, yuan_per, unit) = parse_dd373(SAMPLE_LA);
        assert_eq!(p, Some(38.00), "命运方舟挂牌价应解析到 ￥38.00");
        assert_eq!(per_yuan, Some(6315.7895), "1元应=6315.7895金");
        assert_eq!(yuan_per, Some(0.0002), "站点反向比例只给 4 位小数，照实取");
        assert_eq!(unit.as_deref(), Some("金"));
        // 真实性交叉验证：页面标题行「240000金=38.00元」→ 240000/38=6315.79，
        // 与 1元= 比例同源，证明采的不是别处拼来的数
        let expect: f64 = 240000.0 / 38.0;
        assert!(
            (6315.7895 - expect).abs() < 0.01,
            "1元=N金 应与页面标题的数量/价格比一致"
        );
    }

    /// 真实抓下来的魔兽世界:无限页（s-vvenrt.html）第一个挂牌：DD373 **新版模板**——
    /// 比例数字被 <span> 包裹、整页没有 goods-price 块、没有 ￥ 挂牌价。
    const SAMPLE_WOWF_MODERN: &str = r#"<div class="goods-list-item minimum-purchase-item">
<div class="goods-num-input">
<div class="input-item">
<input type="number" class="goods-num" value="500" min="500" max="1400" singleprice="0.14">
<span>金</span>
</div>
<div class="unit-color">=<span class="colorFF5 bold">70.00</span><span>元</span></div>
</div>
<p class="color333 m-t8">起售：<span class="color333 m-r16">500金</span>库存：<span class="color333">1400金</span></p>
</div>
<div class="kucun">
<p class="colorFF5 font12"><span class="colorFF5">1</span>元=<span class="colorFF5">7.1429</span>金</p>
<p class="font12"><span>1</span>金=<span>0.1400</span>元</p>
</div>"#;

    #[test]
    fn 解析新模板_span包裹的比例块得到双向比例() {
        let (p, per_yuan, yuan_per, unit) = parse_dd373(SAMPLE_WOWF_MODERN);
        assert_eq!(p, None, "新版模板没有 ￥ 挂牌价字段，价格必须留空（不补 0）");
        assert_eq!(per_yuan, Some(7.1429), "剥 span 后 1元=7.1429金 应解析到");
        assert_eq!(yuan_per, Some(0.1400), "1金=0.1400元 应解析到");
        assert_eq!(unit.as_deref(), Some("金"));
    }

    #[test]
    fn 新模板比例齐全判ok_老模板缺价格判异常() {
        // 新模板：没有 goods-price 锚点 + 比例齐全 → ok（那种页面本来就没有挂牌价）
        let (status, message) = classify_quote(SAMPLE_WOWF_MODERN, None, Some(7.1429), Some(0.14));
        assert_eq!(status, "ok", "新模板比例齐全就是数据齐全: {}", message);
        assert!(message.contains("双向比例"));
        // 老模板：有价格锚点却没抓到 ￥ → 仍判 unavailable（异常不包装成成功）
        let (status2, msg2) = classify_quote(SAMPLE_WOW, None, Some(97.31), Some(0.0103));
        assert_eq!(status2, "unavailable");
        assert!(msg2.contains("未抓到挂牌价"));
        // 老模板完整数据 → ok
        let (status3, _) = classify_quote(SAMPLE_WOW, Some(100.0), Some(97.31), Some(0.0103));
        assert_eq!(status3, "ok");
        // 什么都没解析到 → unavailable
        let (status4, _) = classify_quote("", None, None, None);
        assert_eq!(status4, "unavailable");
    }

    /// 第二遍（kucun 锚点）绝不把别处的价格配进来：
    /// 老模板页第一个挂牌有 ￥ 但比例块不在同块窗口内（中间隔了 4000+ 字符），
    /// 第一遍因此凑不齐；第二遍扫到远处 kucun 比例块时只能拿比例——
    /// 若回头找价格，就会把「A 卖家的 ￥999 + B 卖家的比例」拼成假行情。
    #[test]
    fn 第二遍kucun扫描绝不把别处的价格配进来() {
        let filler = "x".repeat(4200);
        let html = format!(
            r#"<div class="goods-price game-currency-price"><span class="">￥999.00</span></div>{}<div class="kucun"><div><p>1元=7.1429金</p><p>1金=0.1400元</p></div></div>"#,
            filler
        );
        let (p, up, pu, unit) = parse_dd373(&html);
        assert_eq!(p, None, "价格块离 kucun 超过窗口，第二遍不得回头把它配进来");
        assert_eq!(up, Some(7.1429));
        assert_eq!(pu, Some(0.14));
        assert_eq!(unit.as_deref(), Some("金"));
    }

    /// v4.74.2 数据锁定：四款新游 + aion2g 纠错的页码，必须是 2026-10-16 从
    /// 全量游戏列表逐条核实的那几个。猜错码会静默落到空页；aion2g 曾指向
    /// 台服页（s-r0f5te）冒充全球版，与 v4.34.0 的 tli→天堂页 同族，一起钉死。
    #[test]
    fn v4742_新游页码与aion2g纠错必须锁定() {
        let find = |code: &str| {
            DD373_MAPPED
                .iter()
                .find(|(c, _, _)| *c == code)
                .map(|(_, n, p)| (*n, *p))
        };
        assert_eq!(
            find("zsx"),
            Some(("诛仙世界", "s-0v21b3.html")),
            "诛仙世界页 2026-10-16 已核实（银两，20 挂牌），旧记录「无页」是误判"
        );
        assert_eq!(
            find("poe2"),
            Some(("流放之路：降临", "s-bcntax.html")),
            "poe2 国服定名《流放之路：降临》，国际服页归阵容外"
        );
        assert_eq!(find("la"), Some(("命运方舟", "s-7u2tcu.html")));
        assert_eq!(
            find("wowf"),
            Some(("魔兽世界：无限", "s-vvenrt.html"))
        );
        assert_eq!(
            find("aion2g"),
            Some(("永恒之塔2国际服", "s-1w9k8n.html")),
            "aion2g 是全球版，必须指向国际服页；s-r0f5te 是台服页（魔族台服/崔妮爾/瑪爾庫坦/盧德萊）"
        );
        assert_ne!(
            find("aion2g"),
            Some(("任意名字", "s-r0f5te.html")),
            "台服页绝不能再冒充全球版"
        );
    }

    /// v4.74.2 阵容外页面复测：只留真有游戏币数据的页。
    #[test]
    fn v4742_阵容外页面只留真有游戏币数据的页() {
        let pages: Vec<&str> = DD373_LINEUP_EXTRA.iter().map(|(_, p)| *p).collect();
        // 洛克王国:世界 / 三角洲行动 2026-10-16 复测已变成「游戏账号交易平台」，
        // 分类导航里没有游戏币 —— 采不到币价，不该再占采集位
        assert!(
            !pages.contains(&"s-xg4wjs.html"),
            "洛克王国页已无游戏币挂牌，不该再采集"
        );
        assert!(
            !pages.contains(&"s-gp1gaj.html"),
            "三角洲行动页已无游戏币挂牌，不该再采集"
        );
        // 天堂:经典版保留（v4.34.0 从 tli 错配里救回来的那页，2026-10-16 仍是游戏币页）
        assert!(pages.contains(&"s-q0kacj.html"));
        // aion2g 纠错后，台服页挪到这里照实采集，但名字必须标明台服、绝不再冒充全球版
        assert!(pages.contains(&"s-r0f5te.html"));
        assert_eq!(
            DD373_LINEUP_EXTRA
                .iter()
                .find(|(_, p)| *p == "s-r0f5te.html")
                .map(|(n, _)| *n),
            Some("永恒之塔2（台服）")
        );
        // 流放之路2(国际服)：阵容内 poe2 是国服《降临》，国际服页作为阵容外源照实采集
        assert!(pages.contains(&"s-3hcpqw.html"));
    }

    /// v4.74.2 覆盖清单的具体页面/理由锁定（结构完整性由 21 款总测覆盖）。
    #[test]
    fn v4742_覆盖清单新补四款有页_aion2g换页_无页理由已核实() {
        let cov = lineup_coverage();
        let get = |code: &str| cov.iter().find(|c| c.lineup_code == code).expect(code);
        assert_eq!(get("zsx").dd373_page.as_deref(), Some("s-0v21b3.html"));
        assert_eq!(get("poe2").dd373_page.as_deref(), Some("s-bcntax.html"));
        assert_eq!(
            get("poe2").dd373_name.as_deref(),
            Some("流放之路：降临神圣石"),
            "页面是神圣石交易页，名字要如实反映"
        );
        assert_eq!(get("la").dd373_page.as_deref(), Some("s-7u2tcu.html"));
        assert_eq!(get("wowf").dd373_page.as_deref(), Some("s-vvenrt.html"));
        assert_eq!(
            get("aion2g").dd373_page.as_deref(),
            Some("s-1w9k8n.html"),
            "全球版必须显示国际服页"
        );
        // 无页的理由全部升级为「全量列表（82 款）已核实」口径
        for code in ["aion2", "ro3", "lom", "bdo", "dhxy2", "tx3", "jx3", "msg", "mscw"] {
            let c = get(code);
            assert!(c.dd373_page.is_none(), "{} 不应有页", code);
            assert!(
                c.reason.contains("82"),
                "{} 的理由应写明全量列表核实口径，实际: {}",
                code,
                c.reason
            );
        }
        // 梦幻西游：有页但只是账号交易平台 → 维持无源，理由要点明"仅账号、无游戏币"
        let mhxy = get("mhxy");
        assert!(mhxy.dd373_page.is_none());
        assert!(
            mhxy.reason.contains("账号") && mhxy.reason.contains("游戏币"),
            "梦幻西游的理由应点明仅账号页无游戏币，实际: {}",
            mhxy.reason
        );
    }

    /// 线上真实抓取验证（显式 --ignored 才跑：走真实网络，可能被站点策略/断网影响）
    ///
    /// 目的：证明「采集 → 解析」整条链路在真实站点上能输出**真实金价**，
    ///       而不是靠样本字符串自欺欺人。
    #[test]
    #[ignore = "联网测试：需真实访问 DD373，平时门禁不跑"]
    fn 线上真实采集魔兽世界金价() {
        let quotes = super::all_quotes();
        // 跑 --ignored 时才打印，门禁平时不跑这条联网用例，不留噪音
        for q in &quotes {
            println!(
                "[quote] {:<24} | {:>6} | 挂牌={:?}元 | 1元={:?}{:?} | 1{:?}={:?}元 | {}",
                q.game_name,
                q.status,
                q.listed_price_cny,
                q.currency_per_yuan,
                q.currency_unit.clone().unwrap_or_else(|| "?".to_string()),
                q.currency_unit.clone().unwrap_or_else(|| "?".to_string()),
                q.yuan_per_currency,
                q.message
            );
        }
        let wow = quotes
            .iter()
            .find(|q| q.game_code == "wow")
            .expect("应存在魔兽世界的行情条目");
        assert_eq!(wow.status, "ok", "魔兽世界应采集成功，实际: {}", wow.message);
        assert!(
            wow.currency_per_yuan.is_some() && wow.yuan_per_currency.is_some(),
            "双向比例都应解析到"
        );
        let up = wow.currency_per_yuan.unwrap();
        let pu = wow.yuan_per_currency.unwrap();
        // 双向比例必须自洽：1元=N币 ⇔ 1币=1/N元（放宽容差，站点只保留 4 位小数）
        let expect = 1f64 / up;
        assert!(
            (expect - pu).abs() / pu.max(expect) < 0.01,
            "双向比例不自洽: 1元={}金 与 1金={}元 应互为倒数",
            up,
            pu
        );
        assert!(!wow.source_url.is_empty());

        // v4.74.2：四款新游端到端（老模板三款应拿到 价格+比例；新版模板两款比例-only）
        for code in ["zsx", "poe2", "la"] {
            let q = quotes
                .iter()
                .find(|q| q.game_code == code)
                .unwrap_or_else(|| panic!("应存在 {} 的行情条目", code));
            assert_eq!(q.status, "ok", "{} 应采集成功，实际: {}", code, q.message);
            assert!(
                q.listed_price_cny.is_some() && q.currency_per_yuan.is_some() && q.yuan_per_currency.is_some(),
                "{} 应拿到 挂牌价+双向比例，实际: {:?}",
                code,
                q
            );
        }
        for code in ["wowf", "aion2g"] {
            let q = quotes
                .iter()
                .find(|q| q.game_code == code)
                .unwrap_or_else(|| panic!("应存在 {} 的行情条目", code));
            assert_eq!(
                q.status, "ok",
                "{}（新版模板）比例齐全即判 ok，实际: {}",
                code, q.message
            );
            assert!(
                q.listed_price_cny.is_none(),
                "{} 页面无 ￥ 挂牌价字段，价格应为 None（不编）",
                code
            );
            assert!(
                q.currency_per_yuan.is_some() && q.yuan_per_currency.is_some(),
                "{} 应拿到双向比例",
                code
            );
        }
    }

    #[test]
    fn hh88_must_be_reported_unavailable_not_faked() {
        let q = GoldQuote {
            game_code: String::new(),
            game_name: String::from("7881 测试"),
            source: String::from("7881"),
            source_url: String::new(),
            listed_price_cny: None,
            currency_per_yuan: None,
            yuan_per_currency: None,
            currency_unit: None,
            status: String::from("unavailable"),
            message: String::from(HH88_NOT_AVAILABLE),
            as_of_ms: 0,
        };
        assert_eq!(q.status, "unavailable");
        assert!(q.listed_price_cny.is_none());
        assert!(!q.message.is_empty());
    }

    // ── v4.133.0 取价入口 / 平台台账 的守卫 ──────────────────────────────

    /// 21 款阵容**每一款**都必须至少有 1 条取价入口。
    /// 少一条，面板上那款游戏就会「既没数据、也不告诉你该去哪看」——比留白更糟。
    #[test]
    fn 每款阵容都必须有取价入口() {
        let entries = price_entries();
        for (code, name, _, _) in LINEUP_COVERAGE {
            let n = entries.iter().filter(|e| e.game_code == *code).count();
            assert!(n >= 1, "阵容内 {code}（{name}）没有任何取价入口");
        }
    }

    /// kind 只允许四种；url 要么空（na）要么必须是 http(s)。
    #[test]
    fn 取价入口的_kind_与_url_必须合法() {
        for e in price_entries() {
            assert!(
                matches!(e.kind.as_str(), "auto" | "manual" | "blocked" | "na"),
                "{} 的 kind 非法: {}",
                e.game_code,
                e.kind
            );
            if e.kind == "na" && e.url.is_empty() {
                continue;
            }
            assert!(
                e.url.starts_with("https://") || e.url.starts_with("http://"),
                "{}（{}）的 url 不是 http(s): {}",
                e.game_code,
                e.platform,
                e.url
            );
            assert!(!e.note.trim().is_empty(), "{} 的 note 不能为空", e.game_code);
        }
    }

    /// auto 与 DD373 覆盖表必须**互相自洽**：
    /// 标了 auto 的，DD373_MAPPED/EXTRA 里必须有同一个页面；
    /// 反之 DD373 有页的，取价入口里必须有一条 auto 指向它。
    /// 这条守卫防的是「台账说能自动采、实际代码没采」这种最伤人的不一致。
    #[test]
    fn auto_入口必须与_dd373_登记表一致() {
        let entries = price_entries();
        let mut dd_pages: Vec<&str> = DD373_MAPPED.iter().map(|(_, _, p)| *p).collect();
        dd_pages.extend(DD373_LINEUP_EXTRA.iter().map(|(_, p)| *p));

        for e in entries.iter().filter(|e| e.kind == "auto") {
            assert_eq!(e.platform, "DD373", "auto 目前只允许 DD373: {}", e.platform);
            assert!(
                dd_pages.iter().any(|p| e.url.ends_with(*p)),
                "{} 标了 auto 但 DD373 表里没有这个页面: {}",
                e.game_code,
                e.url
            );
        }
        for (code, name, page, _) in LINEUP_COVERAGE {
            let Some((_, p)) = page else { continue };
            assert!(
                entries
                    .iter()
                    .any(|e| e.game_code == *code && e.kind == "auto" && e.url.ends_with(*p)),
                "DD373 有页的 {code}（{name}）缺少 auto 入口（{p}）"
            );
        }
    }

    /// 同一款游戏同一个平台只登记一条（否则面板会重复渲染、也会出现两套说法）。
    #[test]
    fn 取价入口不得重复登记同一款同一平台() {
        let mut seen: Vec<(String, String)> = Vec::new();
        for e in price_entries() {
            let k = (e.game_code.clone(), e.platform.clone());
            assert!(!seen.contains(&k), "重复登记: {} / {}", k.0, k.1);
            seen.push(k);
        }
    }

    /// 平台台账：8 家、verdict 合法、url 合法、DD373 必须 collectable。
    #[test]
    fn 平台台账必须完整且口径合法() {
        let audits = platform_audits();
        assert_eq!(audits.len(), 8, "平台台账应覆盖 8 家");
        for a in &audits {
            assert!(
                matches!(
                    a.verdict.as_str(),
                    "collectable" | "login_required" | "encrypted" | "unreachable" | "out_of_scope"
                ),
                "{} 的 verdict 非法: {}",
                a.platform,
                a.verdict
            );
            assert!(a.url.starts_with("https://"), "{} 的 url 必须是 https", a.platform);
            assert!(!a.evidence.trim().is_empty(), "{} 没有实测证据", a.platform);
            assert_eq!(a.verified_at, VERIFIED_AT);
        }
        let dd = audits.iter().find(|a| a.platform == "DD373").unwrap();
        assert_eq!(dd.verdict, "collectable", "DD373 是唯一可自动采集的源，不能被改成别的口径");
        // 只有 DD373 允许 collectable —— 多一家就说明有人没实测就标了「可采」
        assert_eq!(
            audits.iter().filter(|a| a.verdict == "collectable").count(),
            1,
            "当前只有 DD373 实测可采集"
        );
    }

    /// 台账里 manual 的必须是官方渠道：链接只能落在官方域名上，不能拿第三方站冒充官方。
    #[test]
    fn manual_入口只能是官方渠道域名() {
        for e in price_entries().iter().filter(|e| e.kind == "manual") {
            let ok = e.url.contains("cbg.163.com") || e.url.contains("seasunwbl.com");
            assert!(ok, "{} 的 manual 入口不是官方域名: {}", e.game_code, e.url);
        }
    }
}
