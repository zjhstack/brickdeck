// BrickDeck 零 AI 内核 —— Lite 模式唯一依赖
//
// ⚠️ 本目录下不得出现任何输入模拟、内存读写、注入、Hook 代码。
//    BrickDeck 是网游决策支持工具，不是自动化工具。
//    详见 AGENTS.md 六条红线。

pub mod announcement;
pub mod auto_fill;
pub mod backup;
pub mod bundle;
pub mod brick;
pub mod boot;
pub mod market;
pub mod bulk_import;
// ★ v4.75.0：账号（分组）/ 角色手动排序的数据层真源。
pub mod account;
pub mod calibration;
pub mod capture;
pub mod checklist;
// ★ v4.124.0：统一可配置「打卡栏」核心逻辑（全局默认 + 板块覆盖合并 / 保存 / 删除 / 排序 / 提交 / 列表）
pub mod checkin_board;
pub mod completion;
pub mod cooldown;
pub mod cost;
// ★ v4.96.0（B1 榜单引擎）：本机榜（热播/新入/飙升）+ 电台榜 + CC 授权榜
pub mod charts;
// ★ v4.141.0：外部公开榜快照（Apple RSS v2，仅元数据）+ 快照差分 + 本机主题榜
pub mod external_charts;
// ★ v4.141.0：内容榜与来源台账（有声书榜 / CC0 图源目录 / 来源合规状态）
pub mod content_board;
// ★ v4.97.0（B3 本地 MV）：本地视频库（字节落盘 + asset 协议路径 + 续播位置）
pub mod video;
// ★ v4.128.0：本地有声书库（文件夹扫描落盘 + asset 协议路径 + 续播位置）
pub mod audiobook;
// ★ v4.59.0：加密账号凭证（Windows DPAPI 密文 BLOB，绕过 R7 红线）
pub mod credential;
// ★ v4.60.0：交易猫只读市场参考连接器（手写 MD5 签名 + SSRF 守卫 + 诚实覆盖，绝不编价/绝不参与到账）
pub mod jym;
pub mod currency;
pub mod cycle_reset;
pub mod data_conflict;
pub mod dnf_quota;
pub mod earnings;
pub mod events;
pub mod exchange;
pub mod guide;
pub mod health;
pub mod hotkey;
pub mod import_parser;
// ★ v4.17.0（P0-2）单实例保护：纯 std 实现，零新依赖（离线拿不到 tauri-plugin-single-instance）
pub mod instance;
// ★ v4.25.0 A1：道具编号域（显示名 → 规范编号）
pub mod item_registry;
// ★ v4.50.0：功能就绪度 —— 「这个软件里每一块功能现在到底能不能用」只有一处真源
pub mod capability;
pub mod outlier;
pub mod overlay;
pub mod price;
// ★ v4.49.4：开工就绪度 —— 「这款游戏在当前周期下到底有没有能点的东西」只有一处真源
pub mod readiness;
// ★ v4.51.0：首次数据引导 —— 把「打开软件 → 第一笔数据」的七个动作收敛成一次对话
//   （纪律：绝不自动造假数据，只写用户自己输入的数）
pub mod quickstart;
// ★ v4.94.0：副本运行策略（三档 run_mode + 本周手动覆盖）
//   长期策略挂在 task_templates 上；自动跳过是**派生状态**不落库；
//   只有用户的手动决定（"本周仍要打"）写进 task_overrides。
pub mod run_policy;
pub mod schedule;
pub mod scheduler;
// ★ v4.36.0（M-E2 系统级提醒）：Windows 通知 + 提示音，靠后端进程发，最小化也收得到
pub mod notifier;
// ★ v4.39.0：起外部进程的统一入口（必带 CREATE_NO_WINDOW，否则 GUI 程序起 powershell 弹黑框）
pub mod proc;
// ★ v4.42.0：上手进度 —— 首页引导卡的每一步都查真数据算出来（真库实测：用户有 25 账号 39 角色，但 0 条完成记录）
pub mod onboarding;
pub mod secrets;
pub mod skill;
pub mod staleness;
pub mod template;
pub mod version;
pub mod suggestion;
pub mod selfcheck;
pub mod roi;
pub mod ledger;
pub mod trend;
pub mod price_analysis;
pub mod route;
pub mod log;
pub mod payout;
pub mod risk;
pub mod integrity;
pub mod kb;
// ★ v4.21.0 联网 RAG：抓取来源页正文（只读 GET + SSRF 防护 + HTML→文本）
pub mod web;
pub mod web_search;

// ★ v4.29.0 全局总览：跨游戏横向汇总（只读聚合，零输入）
pub mod global_overview;

// ★ v4.31.0 金价行情采集：只读公开网页 GET（复用已有 reqwest blocking + SSRF 防护）
pub mod gold_source;
// ★ v4.34.0 金价快照：把每次采集落成本地时序，涨跌幅才有"上一期"可比
pub mod gold_snapshot;
// ★ v4.117.0 金价 → 汇率：把公开挂牌价接进收益折算链（真库 exchange_rates 长期为 0，
//   导致最近 5 天打卡收益全是 0）。只写 market 口径，绝不冒充用户成交价。
pub mod gold_bridge;
// ★ v4.121.0 周/月环比对比卡片：日历对齐的「本周 vs 上周 / 本月 vs 上月」（收益/时长/完成率）。
//   与 ledger_compare（滚动 N 天、无完成率、game_id 必填）分工，不重复——详见模块头表格。
pub mod period_compare;
// ★ v4.122.0 日收益对账中心：把「为什么日收益是 0」分成快照缺失 / 快照旧值 / 缺汇率 /
//   没产出 / 没单价五类，只对真能靠重算解决的那两类给按钮。重算只调既有唯一真源。
pub mod reconcile_audit;
// ★ v4.33.0 M-E4 个人待办：与排班引擎互补的「人自己的待办」，纯本地 SQLite，零新依赖
pub mod todo;
// ★ v4.35.0（G5-C）语音：离线 TTS（Windows SAPI）+ 本地 Whisper ASR，零新依赖、不联网
// ★ v4.76.0 星元趋势（P1-1）：按账号每日的星元登记 + 趋势聚合 + 一次性导入
pub mod xingyuan;
// ★ v4.92.0 阶段 A（P0）：画廊 + 音乐存储迁移到 SQLite（C1/G1/M1）
pub mod gallery;
pub mod music;
// ★ v4.93.0（M4）：电台 ICY 元数据（当前曲名）—— 必须后端做，前端过不了 CORS
pub mod radio;
// ★ v4.95.0（B4）：Radio Browser 在线电台目录（多镜像并行轮询 + SSRF 守卫
//   + 只认 lastcheckok 不靠探活 + HLS 源头剔除 + 进程内 TTL 缓存）
pub mod radio_browser;

// ★ v4.98.0 设置与存储：应用路径唯一口径（把历史上分裂的两个数据根显式分开）
pub mod paths;
// ★ v4.98.0 设置持久化：`settings` 表通用读写（此前各模块各写一份私有 helper）
pub mod settings;
// ★ v4.98.0 缓存扫描与清理（只清缓存/日志/导出产物；孤儿文件必须用户勾选）
pub mod cache;
// ★ v4.98.0 开机自启：只写 HKCU Run，绝不靠近 Winlogon（那里存着明文登录密码）
pub mod autostart;
// ★ v4.142.0：带出处的人工精选清单（抖音 / 古风榜唯一合法内容来源）
pub mod curated;
// ★ v4.142.0：CC0 机构真实藏品（Met v1.1 / Cleveland，可合法下载展示，原图不落盘）
pub mod cc0_artworks;
// ★ v4.143.0：Magnatune keyless CC 可播榜（真实音频直链，让排行榜里的歌真的能播）
pub mod magnatune;
// ★ v4.144.0：榜单联网预热后台化（独立 DB 连接 + 全局去重 + emit 通知），
//   解决「首开音乐板块卡几分钟」与「切歌被同步联网持锁饿死」。
pub mod chart_prefetch;
// ★ v4.146.0：中文可播曲库——酷我官方公开接口（搜索/取址）+ 酷狗排行榜元数据。
//   只在线播放不落盘；取不到如实报错，绝不摆假播放键。
pub mod online_music;
// ★ v4.149.0：在线 MV——酷狗官方公开接口（搜索/热榜/取址）。
//   只在线播放不落盘；MKV 容器如实标注；取不到如实报错。不碰 B站/YT/抖音解析红线。
pub mod online_mv;
// ★ v4.150.0：统一媒体源（NASA 官方视频/直播 + HLS 档位解析 + 可用性探测 + 外部播放器）
pub mod media_hub;
// ★ v4.150.0：统一播放流水（视频/直播/短视频/MV/音乐/有声书，一张表）
pub mod media_plays;
// ★ v4.150.0：图片下载源（Met/Cleveland/NASA 多源 + 源配置 + 存入画廊）
pub mod image_sources;
// ★ v4.158.0：通用任务打卡栏（任意场景按天打卡，脱离游戏板块）
pub mod task_check;
