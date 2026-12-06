// 迁移执行器
//
// 规则：migrations/NNNN_*.sql 按编号升序执行，已合入的 migration 不得修改。
//
// ★ 关键设计（踩过坑，别改回去）：
//   1. 【全部用 include_str! 内嵌】，绝不读文件系统路径。
//      曾用相对路径 "src-tauri/src/data/migrations"，一旦工作目录不对就找不到，
//      回退到无条件执行全量 SQL，第二次启动必崩（table already exists）。
//   2. 【每条 migration 执行前先查 schema_migrations】，已执行则跳过。
//      不检查的话第二次启动必然重复建表。
//   3. 所有 CREATE TABLE / CREATE INDEX 都带 IF NOT EXISTS（双保险）。
//      即便 schema_migrations 记录丢了，重跑也不会炸。

use rusqlite::Connection;

/// migration 条目：版本号 + 名称 + 内嵌 SQL
struct Migration {
    version: i64,
    name: &'static str,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "0001_core",
        sql: include_str!("migrations/0001_core.sql"),
    },
    Migration {
        version: 2,
        name: "0002_task_templates",
        sql: include_str!("migrations/0002_task_templates.sql"),
    },
    Migration {
        version: 3,
        name: "0003_cycle_reset",
        sql: include_str!("migrations/0003_cycle_reset.sql"),
    },
    Migration {
        version: 4,
        name: "0004_cost_health",
        sql: include_str!("migrations/0004_cost_health.sql"),
    },
    Migration {
        version: 5,
        name: "0005_version_binding",
        sql: include_str!("migrations/0005_version_binding.sql"),
    },
    Migration {
        version: 6,
        name: "0006_announcement",
        sql: include_str!("migrations/0006_announcement.sql"),
    },
    Migration {
        version: 7,
        name: "0007_backup",
        sql: include_str!("migrations/0007_backup.sql"),
    },
    Migration {
        version: 8,
        name: "0008_hotkey_overlay",
        sql: include_str!("migrations/0008_hotkey_overlay.sql"),
    },
    Migration {
        version: 9,
        name: "0009_version_changelog",
        sql: include_str!("migrations/0009_version_changelog.sql"),
    },
    Migration {
        version: 10,
        name: "0010_outlier_guard",
        sql: include_str!("migrations/0010_outlier_guard.sql"),
    },
    Migration {
        version: 11,
        name: "0011_skills",
        sql: include_str!("migrations/0011_skills.sql"),
    },
    Migration {
        version: 12,
        name: "0012_cooldown",
        sql: include_str!("migrations/0012_cooldown.sql"),
    },
    Migration {
        version: 13,
        name: "0013_price",
        sql: include_str!("migrations/0013_price.sql"),
    },
    Migration {
        version: 14,
        name: "0014_reset_times",
        sql: include_str!("migrations/0014_reset_times.sql"),
    },
    Migration {
        version: 15,
        name: "0015_guide_library",
        sql: include_str!("migrations/0015_guide_library.sql"),
    },
    Migration {
        version: 16,
        name: "0016_fill_source_confirmed",
        sql: include_str!("migrations/0016_fill_source_confirmed.sql"),
    },
    Migration {
        version: 17,
        name: "0017_currency_alignment",
        sql: include_str!("migrations/0017_currency_alignment.sql"),
    },
    Migration {
        version: 18,
        name: "0018_data_conflict",
        sql: include_str!("migrations/0018_data_conflict.sql"),
    },
    Migration {
        version: 19,
        name: "0019_earning_evidence",
        sql: include_str!("migrations/0019_earning_evidence.sql"),
    },
    Migration {
        version: 20,
        name: "0020_market_quotes",
        sql: include_str!("migrations/0020_market_quotes.sql"),
    },
    Migration {
        version: 21,
        name: "0021_task_detection",
        sql: include_str!("migrations/0021_task_detection.sql"),
    },
    Migration {
        version: 22,
        name: "0022_zxsx_double_festival",
        sql: include_str!("migrations/0022_zxsx_double_festival.sql"),
    },
    Migration {
        version: 23,
        name: "0023_roi",
        sql: include_str!("migrations/0023_roi.sql"),
    },
    Migration {
        version: 24,
        name: "0024_route",
        sql: include_str!("migrations/0024_route.sql"),
    },
    Migration {
        version: 25,
        name: "0025_split_combined_tasks",
        sql: include_str!("migrations/0025_split_combined_tasks.sql"),
    },
    // ★ v3.3.0 同轮追加：0025 把「帮派参悟/补灵/钓鱼」拆对了名字，
    //   但**沿用了原模板的每周周期** —— 参悟与补灵其实是每日任务。
    //   拆名字只对了一半，周期也得逐条重认，所以补这一条。
    Migration {
        version: 26,
        name: "0026_fix_bangpai_cycle",
        sql: include_str!("migrations/0026_fix_bangpai_cycle.sql"),
    },
    // ★ v4.0.0：把副本从「一列塞多个」改成「**副本 × 难度** 一条动作」。
    //   判据沿用 0025/0026，补第三个维度：周期是动作的属性，**难度也是**。
    //   官方 7/8 公告原文：「【普通】……奖励**无获取次数限制**；
    //                      【困难】……奖励为**周获取限次**」——
    //   同一副本的两个难度连次数限制都不一样，显然不是同一个动作。
    //   同时新增 quota_pools（**跨副本共享**的周限池）：
    //   官方微博 7/8「大型银两袋（开启后获取 10000 银两，**每周可获取 10 次**）」
    //   —— 这个 10 是所有产出该袋的副本**合计**上限，不是单副本上限。
    //   用户原话「打满后其余副本不再产出」正是这个语义；不独立成池就表达不出来。
    Migration {
        version: 27,
        name: "0027_dungeon_model",
        sql: include_str!("migrations/0027_dungeon_model.sql"),
    },
    // ★ v4.0.0：与 0027 拆开 —— 0027 只加列建表，本文件搬数据。
    //   理由是**可测**：ALTER TABLE ADD COLUMN 不能重放，而"老库现场 → 跑迁移 → 断言"
    //   这条测试必须能重放数据搬迁那一段。schema 与 data 分开后两边都能独立验证。
    Migration {
        version: 28,
        name: "0028_dungeon_remap",
        sql: include_str!("migrations/0028_dungeon_remap.sql"),
    },
    // ★ v4.20.0 收益录入闭环：把手工录入收益从 revenue_cents 拆出到 manual_revenue_cents，
    //   revenue_cents 改由 reconcile_daily_revenue 派生（手工 + 当天场次收益之和）。
    Migration {
        version: 29,
        name: "0029_revenue_loop",
        sql: include_str!("migrations/0029_revenue_loop.sql"),
    },
    // ★ v4.24.0 A3 汇率录入体验：外部参考区间表（给「>3 倍量级比对」提供对照基准）。
    //   只作提醒，绝不覆盖用户录入的值。表上刻意用 game_code 而非外键，
    //   避开「迁移里 SELECT games.id 时 games 还是空 → 静默 0 行」的坑。
    Migration {
        version: 30,
        name: "0030_rate_reference",
        sql: include_str!("migrations/0030_rate_reference.sql"),
    },
    // ★ v4.25.0 A1 统一 item_code 编号域。
    //   背景：`item` 是中文显示名，而取值引擎/汇率台账用的是编号，
    //   两者混用已久（生成器注释原话「item 就是取值引擎的 item_code」）。
    //   同一个东西写成「银两」和「silver」就是两个编号 → 汇率查不到、观测值取不到。
    //   本迁移只建**编号域**（item_registry + item_alias），不动 items 表 ——
    //   items 是通货/定价清单，塞进 53 个非通货泛称会让价格面板出现
    //   "看起来能定价其实不能"的选项，那是典型的界面在说谎。
    Migration {
        version: 31,
        name: "0031_item_registry",
        sql: include_str!("migrations/0031_item_registry.sql"),
    },
    // v4.33.0 M-E4 个人待办（M-E4 / G1）。
    // 与排班引擎互补而非合并：排班管"游戏里的周期任务"，这里管"人自己的事"。
    // 详见 migrations/0032_personal_todo.sql 里的取舍说明。
    Migration {
        version: 32,
        name: "0032_personal_todo",
        sql: include_str!("migrations/0032_personal_todo.sql"),
    },
    // v4.34.0 金价本地快照 + 自动刷新配置。
    // 涨跌幅必须靠"两期快照"才算得出来，所以采集一次就落一条 append-only 记录；
    // 抓不到的行情也照样记一行（status + message 写明原因），避免"昨天有今天没"被误读。
    // 详见 migrations/0033_gold_snapshot.sql 里的取舍说明。
    Migration {
        version: 33,
        name: "0033_gold_snapshot",
        sql: include_str!("migrations/0033_gold_snapshot.sql"),
    },
    // v4.49.3 任务「完成粒度」：把"这条任务按角色完成还是按账号完成"变成模板自己的字段。
    // 起因是打卡页那个「账号级日常（不绑角色）」区块**永远是空的** ——
    // 此前"哪些模板是账号级"只能靠"有没有一条 character_id IS NULL 的完成记录"反推，
    // 那是循环定义：没打过卡就看不到，看不到就打不了卡。加这一列之后打卡页改为读声明。
    // 默认 'character' 对存量模板是唯一正确的读法（它们本来就在角色矩阵里）。
    // 详见 migrations/0034_task_completion_scope.sql 里的取舍说明。
    Migration {
        version: 34,
        name: "0034_task_completion_scope",
        sql: include_str!("migrations/0034_task_completion_scope.sql"),
    },
    // v4.59.0 加密账号凭证：集中管理各游戏账号密码，DPAPI 密文 BLOB 存储，绕过 R7 红线。
    // 详见 migrations/0035_credentials.sql 里的取舍说明。
    Migration {
        version: 35,
        name: "0035_credentials",
        sql: include_str!("migrations/0035_credentials.sql"),
    },
    // ★ v4.60.0 交易猫只读市场参考：游戏 → appId 映射表。
    //   只存 appId / method / 备注，绝不存行情；不进 exchange_rates；不参与 net_proceeds；不做 RMT 撮合。
    Migration {
        version: 36,
        name: "0036_jym",
        sql: include_str!("migrations/0036_jym.sql"),
    },
    Migration {
        version: 37,
        name: "0037_event_source_type",
        sql: include_str!("migrations/0037_event_source_type.sql"),
    },
    // ★ v4.67.0：收益「按数量 × 单价」通道。
    //   `account_health_daily.qty_revenue_cents` = 第四路录入（数量 × 台账单价折出的净金额），
    //   与其它三路并列、只由 `reconcile_daily_revenue` 相加进唯一真源 —— 不复用
    //   `manual_revenue_cents`，否则 MiniBar「写入今日收益」会把它整行覆盖掉。
    //   `item_registry.default_unit_price` = 台账查不到时的**可编辑默认值**（非价格真源）。
    Migration {
        version: 38,
        name: "0038_qty_earning_channel",
        sql: include_str!("migrations/0038_qty_earning_channel.sql"),
    },
    // ★ v4.72.0：「按数量 × 单价」通道的**单物品明细表**。
    //   补 v4.67.0 的缺口：add_qty_revenue 原来只把折成的钱累加进
    //   `account_health_daily.qty_revenue_cents`，**丢掉了 item_code + 数量** ——
    //   用户问「一共挖到几个天级挖宝材料」时系统答不上来，当日那笔钱也说不清由哪些物品凑成。
    //   明细与金额写在同一事务、清零对称删除；金额真源仍只有 qty_revenue_cents（本表不参与求和）。
    //   ⚠️ v4.72.0 之前的历史录入没有明细、补不回来，界面统计栏会明说「统计自 v4.72.0 起」。
    Migration {
        version: 39,
        name: "0039_qty_earning_lines",
        sql: include_str!("migrations/0039_qty_earning_lines.sql"),
    },
    // ★ v4.73.0：task_completions.runs —— 一条完成记录可表示「本周期做了 N 次」。
    //   修两件事：① 烽行险道每周 10 次、用户实际打 3 次，旧模型只能记 1 次
    //   （唯一索引 (模板,账号,角色,周期键) 决定了一周期一行，第 2、3 次被静默跳过）；
    //   ② 打卡矩阵对「周限 N 次」任务写死显示 1/N，做了 3 次也显示「已领 1/10」。
    //   不拆唯一索引（幂等性的根基），加列 DEFAULT 1 = 历史行行为零变化。
    //   runs 只驱动次数显示与配额池累计，不参与收益换算（产出仍按合计填）。
    Migration {
        version: 40,
        name: "0040_completion_runs",
        sql: include_str!("migrations/0040_completion_runs.sql"),
    },
    Migration {
        version: 41,
        name: "0041_character_sort_order",
        sql: include_str!("migrations/0041_character_sort_order.sql"),
    },
    // ★ v4.73.4 流畅度优化：补齐热点查询缺的索引。
    //   每条都对应一个实测热路径（check_outlier 每输完一个数字 blur 一次 /
    //   resolve_all_rewards 逐产出项查 lookup_calibration / earnings_summary 按账号+时间区间）。
    //   纯读路径加速，不改任何写入语义；全部 IF NOT EXISTS 幂等，重跑安全。详见 .sql 注释。
    Migration {
        version: 42,
        name: "0042_perf_indexes",
        sql: include_str!("migrations/0042_perf_indexes.sql"),
    },
    Migration {
        version: 43,
        name: "0043_task_template_sort_order",
        sql: include_str!("migrations/0043_task_template_sort_order.sql"),
    },
    // ★ v4.75.0：账号（分组）手动排序。与 0041（角色）/0043（模板）同一套
    //   哨兵排序键；回填口径 = 每游戏内 label 字典序，老用户零感知。
    Migration {
        version: 44,
        name: "0044_account_sort_order",
        sql: include_str!("migrations/0044_account_sort_order.sql"),
    },
    // ★ v4.75.0：周期重置规则支持同周期多条（去掉 UNIQUE(game_id, cycle)）。
    //   表重建式迁移，id/uuid 全保留；单条规则的老数据行为零变化。
    Migration {
        version: 45,
        name: "0045_cycle_reset_multi",
        sql: include_str!("migrations/0045_cycle_reset_multi.sql"),
    },
    // ★ v4.76.0：星元趋势日台账（按账号每日，镜像 account_health_daily 的收益粒度）。
    //   单一 amount 列 + 覆盖语义（手动录入 / 一次性导入 两条路径都写同一天的星元值）。
    Migration {
        version: 46,
        name: "0046_xingyuan_daily",
        sql: include_str!("migrations/0046_xingyuan_daily.sql"),
    },
    Migration {
        version: 47,
        name: "0047_brick_profiles",
        sql: include_str!("migrations/0047_brick_profiles.sql"),
    },
    // ★ v4.92.0 阶段 A（P0）：画廊 + 音乐存储迁移到 SQLite（C1/G1/M1）。
    //   元数据进 brickdeck.db，图片/音频字节落 <LOCALAPPDATA>/com.brickdeck.app/{gallery,music}/
    //   （与 brickdeck.db 同一数据根，见 db.rs::resolve_db_path 的口径说明）。
    Migration {
        version: 48,
        name: "0048_gallery_music",
        sql: include_str!("migrations/0048_gallery_music.sql"),
    },
    Migration {
        version: 49,
        name: "0049_run_policy",
        sql: include_str!("migrations/0049_run_policy.sql"),
    },
    // ★ v4.95.0（B4）：music_tracks 加 live 列（直播流不当点播渲染）+ soma 历史行置 1
    Migration {
        version: 50,
        name: "0050_music_live",
        sql: include_str!("migrations/0050_music_live.sql"),
    },
    // ★ v4.96.0（B1 榜单引擎）：music_plays 播放事实表。
    //   本机三榜（热播/新入/飙升）的数据源；count(*) 计数器拍不平时间序列，
    //   所以记流水不记数（见 .sql 头注释）。
    Migration {
        version: 51,
        name: "0051_music_plays",
        sql: include_str!("migrations/0051_music_plays.sql"),
    },
    // ★ v4.97.0（B3 本地 MV）：videos 本地视频表。字节落 video/ 目录、DB 只存
    //   元数据 + 相对路径，播放走 asset 协议（不经 base64，视频太大）。
    //   续播位置进库（用户资产，不该随清浏览器数据丢失）。
    Migration {
        version: 52,
        name: "0052_videos",
        sql: include_str!("migrations/0052_videos.sql"),
    },
    // ★ #56 B1：character_health_daily（单角色完成率每日快照，共享清单假设）。
    //   见 migrations/0053_character_health_daily.sql 的注释。写入由
    //   health::reconcile_character_health 负责（upsert_health 后并行写 + 打卡增删后重算）。
    Migration {
        version: 53,
        name: "0053_character_health_daily",
        sql: include_str!("migrations/0053_character_health_daily.sql"),
    },
    // ★ v4.99.0：修复 app_versions 三段数值列与 version 串不一致的历史数据
    //   （seed_version.sql 里 4.90.0~4.98.0 的 major 被写成 10，应为 4）。
    //   种子是 INSERT OR IGNORE、治不了已装机的老库，所以必须走迁移回填。
    //   详见 migrations/0054_fix_app_versions_semver.sql 头部注释。
    Migration {
        version: 54,
        name: "0054_fix_app_versions_semver",
        sql: include_str!("migrations/0054_fix_app_versions_semver.sql"),
    },
    // ★ P1 种子门控（v4.100.0）：建 seed_manifest 表，供 gated_seed 记录每个种子 SQL 的内容哈希。
    //   详见 migrations/0055_seed_manifest.sql 头部注释。
    Migration {
        version: 55,
        name: "0055_seed_manifest",
        sql: include_str!("migrations/0055_seed_manifest.sql"),
    },
    // ★ v4.108.0（M5）：music_tracks 加 tags 列（JSON 数组字符串，默认 '[]'），
    //   供歌单按标签筛选；详见 migrations/0056_music_tags.sql 头部注释。
    Migration {
        version: 56,
        name: "0056_music_tags",
        sql: include_str!("migrations/0056_music_tags.sql"),
    },
    // ★ v4.109.0（G3）：gallery_images 加 thumb_path（网格缩略图文件名，可空），
    //   详见 migrations/0057_gallery_thumb.sql 头部注释。
    Migration {
        version: 57,
        name: "0057_gallery_thumb",
        sql: include_str!("migrations/0057_gallery_thumb.sql"),
    },
    // ★ v4.114.0（G9）：gallery_images 加 author / origin（作者与来源，都可空），
    //   详见 migrations/0058_gallery_meta.sql 头部注释。
    Migration {
        version: 58,
        name: "0058_gallery_meta",
        sql: include_str!("migrations/0058_gallery_meta.sql"),
    },
    // ★ v4.124.0：统一可配置「打卡栏」子系统（checkin_field_defs / checkin_task_defs /
    //   checkin_submissions 三张表 + 全局默认种子）。详见 migrations/0059_checkin_board.sql。
    Migration {
        version: 59,
        name: "0059_checkin_board",
        sql: include_str!("migrations/0059_checkin_board.sql"),
    },
    // ★ v4.124.0 补丁：统一打卡栏全局默认任务类型扩围（补 achievement / pvp 两类，
    //   依据多源调研）。详见 migrations/0060_checkin_default_tasks_ext.sql。
    Migration {
        version: 60,
        name: "0060_checkin_default_tasks_ext",
        sql: include_str!("migrations/0060_checkin_default_tasks_ext.sql"),
    },
    // ★ v4.128.0：本地有声书库（audiobooks + audiobook_chapters）。
    //   文件字节落 %LOCALAPPDATA%\com.brickdeck.app\audiobook\<book_id>\\<n>.<ext>，
    //   库只存相对子路径；远程 LibriVox 章节只存 url 不下载。详见 core/audiobook.rs。
    Migration {
        version: 61,
        name: "0061_audiobooks",
        sql: include_str!("migrations/0061_audiobooks.sql"),
    },
    // ★ v4.128.0（音乐板块 · 热门榜指标）：music_tracks 加 rating 列（0~5 分），
    //   热门榜可按「评分」维度生成。详见 migrations/0062_music_rating.sql。
    Migration {
        version: 62,
        name: "0062_music_rating",
        sql: include_str!("migrations/0062_music_rating.sql"),
    },
    // ★ v4.140.0：0063 已封存为 tombstone（纯注释、零 SQL 语句）。
    //   v4.139.0 曾在此灌入 wowf 的游戏行 + 15 模板 + 7 攻略，结果毒化 seed 门控、
    //   打乱 games 自增 id（详见 0063 文件头与 DEVLOG）。内容已归位到 seed 阶段的批5。
    //   保留注册是为了让真库（已记录 version=63）升级路径与新库一致，且满足
    //   「migrations/ 每个 .sql 都必须注册且数量一一对应」守卫。迁移号只增不减。
    Migration {
        version: 63,
        name: "0063_wowf_templates",
        sql: include_str!("migrations/0063_wowf_templates.sql"),
    },
    // ★ v4.141.0：外部公开榜快照表。**只建表 + 建索引，零 INSERT**——
    //   遵守 v4.140.0 铁律「迁移阶段不得污染 seed 的 is_empty 门控表」。
    //   全新库跑完迁移后 chart_snapshots 必须仍为空（Rust 守卫会断言）。
    Migration {
        version: 64,
        name: "0064_content_charts",
        sql: include_str!("migrations/0064_content_charts.sql"),
    },
    // ★ v4.142.0：人工精选清单表（只建表零 INSERT，全新库跑完必须仍为空）
    Migration {
        version: 65,
        name: "0065_curated_chart",
        sql: include_str!("migrations/0065_curated_chart.sql"),
    },
    // ★ v4.143.0：Magnatune 可播榜快照（只建表零 INSERT，全新库跑完必须仍为空）
    Migration {
        version: 66,
        name: "0066_magnatune_charts",
        sql: include_str!("migrations/0066_magnatune_charts.sql"),
    },
    // ★ v4.145.0：有声书播放流水表（只建表零 INSERT，全新库跑完必须仍为空）
    Migration {
        version: 67,
        name: "0067_audiobook_plays",
        sql: include_str!("migrations/0067_audiobook_plays.sql"),
    },
    // ★ v4.150.0：统一播放流水（视频/直播/短视频/MV/音乐/有声书）。只建表零 INSERT。
    Migration {
        version: 68,
        name: "0068_media_plays",
        sql: include_str!("migrations/0068_media_plays.sql"),
    },
    // ★ v4.150.0：图片源用户覆盖配置（空表 = 全部用代码默认值）。只建表零 INSERT。
    Migration {
        version: 69,
        name: "0069_image_sources",
        sql: include_str!("migrations/0069_image_sources.sql"),
    },
    // ★ v4.158.0：通用任务打卡栏（脱离游戏板块，按本地日期记录）。只建表零 INSERT。
    Migration {
        version: 70,
        name: "0070_task_check",
        sql: include_str!("migrations/0070_task_check.sql"),
    },
    // ★ v4.167.0：AI 板块整体移除，删掉只服务于「AI 增强层」假开关的配置表。
    Migration {
        version: 71,
        name: "0071_drop_ai_adapter",
        sql: include_str!("migrations/0071_drop_ai_adapter.sql"),
    },
];

// seed 脚本（同样内嵌，避免依赖工作目录）
const SEED_ACCOUNTS: &str = include_str!("../../../scripts/seed_accounts.sql");
const SEED_FINANCE: &str = include_str!("../../../scripts/seed_finance.sql");
const SEED_ANNOUNCEMENT: &str = include_str!("../../../scripts/seed_announcement.sql");
// ★ v4.74.1：5 款新游公告源（wowf/ro3/lom/bdo/la）独立种子，**无条件执行**。
//   根因（v4.74.0 真 bug）：这 5 行原先放在 SEED_ANNOUNCEMENT 里，而该批被
//   `is_empty(announcement_sources)` 门控 —— 老库已有 16 行 → 整段跳过 →
//   INSERT OR IGNORE 永远不执行 → 5 个新源在任何旧库上都静默缺失
//   （v4.74.0 冒烟只复核了 games/guide/game_updates，漏看了 announcement_sources）。
//   这与本文件头记载的「门控条件与这次要不要写新数据无关」是同一族失败：
//   门控问「表空不空」，真问题该问「新种子灌过没有」。uuid 键 INSERT OR IGNORE
//   本身幂等，故新种子无条件执行；公告源无 UI 删除入口，不存在复活用户已删行的问题。
const SEED_ANNOUNCEMENT_V4741: &str = include_str!("../../../scripts/seed_announcement_v4741.sql");
// ★ v4.79.0：诛仙世界（zsx）公告源启用。同样是**无条件执行**的独立种子，
//   但形态是带守卫的 UPDATE 而不是 INSERT OR IGNORE —— zsx 行（uuid='as-zsx'）
//   在老库里早已存在（seed_announcement.sql 播种、20261011 修过 URL），
//   INSERT OR IGNORE 对已存在行完全空转，选择器永远配不进去。
//   守卫 = 旧 URL + 选择器为 NULL + 当前停用，四条件全命中才改一次；
//   跑完 url 变成 /main.html，第二次必然不命中。用户亲手停用的源不会被重新打开。
//   实测依据（2026-10-18 实抓 main.html）见种子文件头注释。
const SEED_ANNOUNCEMENT_ZSX_V4790: &str = include_str!("../../../scripts/seed_announcement_zsx_v4790.sql");
const SEED_VERSION: &str = include_str!("../../../scripts/seed_version.sql");
// 诛仙世界角色（用户真实提供的数据）
const SEED_ZSX_CHARS: &str = include_str!("../../../scripts/seed_zsx_characters.sql");
// 任务模板（由 data/tasks/*.json 生成）
const SEED_TASK_TPL: &str = include_str!("../../../scripts/seed_task_templates.sql");
// 内容扩围批1（2026-10-29）：aion2/msg/tlbb 任务模板 + 起步攻略（草稿 docs/_草稿_20261029_内容扩围批1.md 审查过）
const SEED_TPL_BATCH1_20261029: &str = include_str!("../../../scripts/seed_templates_batch1_20261029.sql");
// 内容扩围批2（2026-10-29）：wf（星际战甲）/ mscw（冒险岛经典世界）/ dnd（Dark and Darker）
//   任务模板 + 起步攻略。只补日常循环机制明确的 3 款；把握不足的（lom/ro3/wowf/yy16/df/eve/cs2）不硬编。
const SEED_TPL_BATCH2_20261029: &str = include_str!("../../../scripts/seed_templates_batch2_20261029.sql");
const SEED_TPL_BATCH3_20261030: &str = include_str!("../../../scripts/seed_templates_batch3_20261030.sql");
// 内容扩围批4（2026-10-30）：lom（诡秘之主）。ro3（未上线）/ eve（日常循环薄弱）留白。
const SEED_TPL_BATCH4_20261030: &str = include_str!("../../../scripts/seed_templates_batch4_20261030.sql");
// 内容扩围批5（2026-10-30）：wowf（魔兽世界:无限）15 条任务模板 + 7 条攻略。
// ★ v4.140.0 归位：v4.139.0 曾把它错误地提升为「迁移 0063」，在 games 表尚空时预置
//   wowf 游戏行并灌入 7 条攻略，导致全新库 games 自增 id 整体后移 + is_empty 门控被毒化
//   （详见 0063_wowf_templates.sql 的 tombstone 说明）。内容批次属于 **seed 阶段**，
//   必须放在 seed_verified_content()（= 所有 is_empty 门控之后、games 行就位之后）。
//   单一真源不变：data/tasks/wowf.json 保持 KB 元数据-only（空 cycles），生成器不产
//   tt-wowf-*，故不存在「两套 uuid 前缀双插」；本文件是 wowf 内容的唯一来源。
const SEED_TPL_BATCH5_WOWF_20261030: &str =
    include_str!("../../../scripts/seed_templates_batch5_wowf_20261030.sql");
// 冒险岛怀旧服占位角色（用户未提供真实名单，先按攻略推荐职业建 8 个占位号）
const SEED_MS_CHARS: &str = include_str!("../../../scripts/seed_ms_characters.sql");
// 其余四款游戏（梦幻/PoE2/火炬/AION2）的起步账号与角色
const SEED_OTHER_CHARS: &str = include_str!("../../../scripts/seed_other_characters.sql");
// ★ v4.128.0：DNF 真实账号 2000000001（用户截图录入的 24 角色）落 characters 表，
//   取代 a-dnf-1 原先的起步占位角色，接入搬砖打卡体系（与诛仙世界 18 角色同一套逻辑）。
const SEED_DNF_SAMPLE_A: &str = include_str!("../../../scripts/seed_dnf_sample_a.sql");
// ★ 用户真实账号 2000000002：38 角色落到 a-dnf-2（取代起步占位），接入搬砖打卡体系
const SEED_DNF_SAMPLE_B: &str = include_str!("../../../scripts/seed_dnf_sample_b.sql");
// ★ 默认预设占位名录的唯一真源（截图任务）：28 款搬砖游戏的账号/角色起步占位数量、
//   资料依据与确认状态集中在这里维护。运行时由 seed_roster_placeholders() 解析，
//   只对当前 0 账号/0 角色的游戏生成中性占位，绝不用官方容量上限冒充搬砖建议规模。
const ROSTER_PRESET_JSON: &str = include_str!("../../../data/presets/checkin_roster.json");
const SEED_DEVTODO: &str = include_str!("../../../scripts/seed_devlog_todos.sql");
const SEED_DEVPIT: &str = include_str!("../../../scripts/seed_devlog_pitfalls.sql");
// 攻略库（装备搬取地点 / 获取途径 / 战力提升）与游戏更新记录
// ★ 刻意拆成两个文件：各自用自己的表做 is_empty 门控。
//   合成一个文件会有一个坑——两个门控都要执行同一个 SQL 批，
//   先执行的那次会让后执行的表也"非空"，逻辑上说不通，也容易改错。
const SEED_GUIDE: &str = include_str!("../../../scripts/seed_guides.sql");
const SEED_GAME_UPDATES: &str = include_str!("../../../scripts/seed_game_updates.sql");
// 行情源（只预置官方源）：★ 同 guide_entries/game_updates，用 is_empty 门控，
// 因为 market_sources 是用户会自己增删的表，每次启动不能覆盖用户改动。
const SEED_MARKET: &str = include_str!("../../../scripts/seed_market_sources.sql");
// （★ v4.85.0 移除：此处原是 `SEED_ROUTE`（scripts/seed_route.sql），
//   给**每一款游戏**静默灌一份「主城 / 日常点①② / 搬砖点 / 仓库」示例环线。
//   那是**编造的地图节点名**，违反「数值可溯源」红线，也让路线面板的
//   「还没有配置节点」空态永远不出现。现在示例改为用户显式点击才生成
//   —— 见 core::route::load_demo，uuid 带 demo- 前缀，可一键 clear_demo。）
// ★ v4.0.0：周限配额池（跨副本共享）。INSERT OR IGNORE —— 用户改过池上限不会被覆盖。
const SEED_QUOTA_POOLS: &str = include_str!("../../../scripts/seed_quota_pools.sql");
// ★ v4.0.0：task_templates 的三个新列（category / quota_pool_code / quota_units_per_run）回填。
//   为什么必须有它：seed 是 INSERT OR IGNORE + uuid 唯一，
//   **老库里已存在的行不会被更新** —— 于是老用户的两个新功能会"静默不生效"：
//     分栏全掉进「未分类」、配额条永远是 0。
//   这与本文件反复出现的那族失败模式同源（门控/幂等条件与"这次要不要写"无关时，
//   结果就是"静默什么都没做"）。放在 SEED_TASK_TPL **之后**，且只在三列全 NULL 时填。
const SEED_TASK_META_BACKFILL: &str = include_str!("../../../scripts/seed_task_meta_backfill.sql");

/// ★ v4.3.0：周期重置规则 + 任务 reset_at 回填 + 赛季事件。
///
/// **为什么必须放在 seed 阶段、不能放回迁移里**：
///   这些语句全部形如 `... SELECT ... FROM games WHERE code='dnf'`，
///   而 `games` 是由 `SEED_ACCOUNTS` 播种的、seed 跑在迁移**之后** ——
///   放在迁移里时 `games` 为空，`INSERT OR IGNORE ... SELECT` 插入 0 行且**不报错**。
///   实测本机真实库：`cycle_reset_rules` = 0 行、`game_events` = 0 行、
///   诛仙 27 条模板的 `reset_at` 全为 NULL —— 三项全部静默丢失，
///   直接后果就是「周期重置看起来配了、其实一条都没有」。
const SEED_CYCLE_RESET: &str = include_str!("../../../scripts/seed_cycle_reset.sql");

/// ★ v4.12.3：PoE2 赛季结束事件的**幂等修正**（已有库路径）。
///
/// 为什么不能只改 `SEED_CYCLE_RESET` 了事：
///   该事件在基线种子里是「按 uuid 去重的忽略式插入」，
///   **已有库里这个 uuid 已经存在 → 改基线种子对已有库静默无效**（不报错、界面照旧）。
///   这属于本项目反复踩的「静默 0 行」家族，所以修正必须单独一条直接命中该行的语句。
///
/// 为什么**注册进 migrate 而不是手工跑一次**：
///   手工跑只修当次那台机器；注册进来后，任何已有库下次启动都会自愈，
///   且语句天然幂等（重复执行结果一致），不会覆盖用户其它改动。
///
/// 位置要求：必须在 `SEED_CYCLE_RESET` **之后**（那一行才把事件插进去）。
/// ★ v4.50.0：联网核实入库（2026-10-06）—— 周期重置修正 + 新增 + 赛季事件 + 三条红线攻略。
///
/// **本脚本的重点不是"补了多少条"，而是三条"不该补"的判断**：
///   ① 天下3 `cr-tx3-weekly` 是**唯一 enabled=0** 的新规则 —— 维护日在周二/周三之间交替，
///      官方无固定口径。给一个可能错的星期几，倒计时就会**持续误导**用户；写错比不写更糟。
///   ② 梦幻西游的修正用**带条件的 UPDATE**（只在仍是 `unconfirmed` 时改）：
///      用户自己填过就说明他有别的依据，不许覆盖。
///   ③ 冒险岛 / 天下3 的 `reset_at` 一条都没回填 —— 前者怀旧服私服停机日不固定，
///      后者连星期几都定不下来。宁可留白。
///
/// 幂等：新增一律 `INSERT OR IGNORE`（uuid 唯一）或 `WHERE NOT EXISTS (uuid=...)`；
/// 事件与攻略表**没有 UNIQUE 约束**，`INSERT OR IGNORE` 去不了重，故一律用 `WHERE NOT EXISTS`。
const SEED_CYCLE_RESET_V4500: &str =
    include_str!("../../../scripts/seed_cycle_reset_v4500.sql");

/// 位置要求：必须在 `SEED_CYCLE_RESET` **之后** —— 本脚本要 UPDATE 的正是那一批插进来的行。
const SEED_FIX_POE2_EVENT: &str =
    include_str!("../../../scripts/seed_fix_20260926_poe2_event.sql");

/// ★ v4.13.0：联网核实入库 —— 火炬之光：无限 / 永恒之塔2 的官方赛季与上线时间线。
///
/// **本文件的重点不是补了多少条，而是两条「不该补」的判断**（写进 guide_entries，
/// 让用户在界面上看得见"这里为什么是空的"）：
///   ① 火炬之光是**赛季制 ARPG**，没有 MMO 那种每日/每周常驻重置，
///      所以 cycle_reset_rules 里它是 0 条 —— 这是对的，硬填就是编造；
///   ② 永恒之塔2 全球版 2026-10-05 才上线、国服未定档，
///      没开服就没有可核实的周期数据，同样是 0 条 —— 也是对的。
///
/// 幂等：`game_updates` / `guide_entries` 都没有 UNIQUE 约束，
/// `INSERT OR IGNORE` 无法按 title 去重，所以脚本内一律用 `WHERE NOT EXISTS (title=...)`，
/// 只追加、不覆盖用户手工改过的内容。重复执行行数不变（副本实测已验）。
const SEED_VERIFY_TLI_AION2: &str =
    include_str!("../../../scripts/seed_verify_20260927_tli_aion2.sql");

/// ★ v4.13.0：周期重置规则的**来源与置信度复核**（联网核实后）。
///
/// 全部是 `UPDATE ... WHERE uuid = ...`，天然幂等（重复执行结果一致）。
/// 之所以必须走 UPDATE 而不是改 `SEED_CYCLE_RESET`：`cycle_reset_rules`
/// 有 `UNIQUE(game_id, cycle)`，那里的 `INSERT OR IGNORE` 对已有库**静默 0 行**。
///
/// ★ 本文件同样记录了两条「不改」的决定（避免后人重复搜索并误升级）：
///   · DNF 周常周四 —— 官方从未公布固定周常重置时刻，**维持 estimate**；
///   · 梦幻西游周常 —— 未找到任何新材料，**维持 unconfirmed**（无反证 ≠ 可升级）。
const SEED_FIX_CYCLE_20260927: &str =
    include_str!("../../../scripts/seed_fix_20260927_cycle.sql");

/// ★ v4.13.0：联网核实入库 —— 流放之路2（1.0 内容细节）与冒险岛怀旧服（重置时间未采信说明）。
///
/// 同样包含两条「不该补」的判断：
///   ① PoE2 是**联赛制**，无常驻日常/周常重置，cycle_reset_rules 为 0 条是对的；
///   ② 冒险岛怀旧服检索到三种互相矛盾的重置说法（05:00 / 00:00 / 国际服周三 UTC 00:00），
///      其中 05:00 那条来自**黑名单站 guhive.com**，国际服那条是 GMS 口径不是国服 ——
///      **一条都没采信**。错的基线比空的基线危害大得多：空的会提醒你去查，错的会让你一直错下去。
///
/// 幂等：同上一批，全部 `WHERE NOT EXISTS (title = ...)` 守卫。
const SEED_VERIFY_POE2_MS: &str =
    include_str!("../../../scripts/seed_verify_20260927_poe2_ms.sql");

/// ★ T-DOC-02（2026-10-12）：来源等级新增第 4 档「权威媒体」。
///   修正既有库里的误标（媒体来源被塞进 official），幂等，每次启动执行。
const SEED_FIX_TDOC02: &str =
    include_str!("../../../scripts/seed_fix_20261012_tdoc02.sql");

/// ★ v4.66.0：为 game_events 补 source_type（与 game_updates / guide_entries 来源分级一致）。
///
/// 位置要求：必须在所有事件种子（SEED_ANNOUNCE_20261011 / SEED_CYCLE_RESET_V4500 /
/// SEED_FIX_POE2_EVENT）**之后** —— 它按 source_url 域名回溯填 source_type，
/// 事件行不存在就 UPDATE 0 行。放在 `seed_verified_content()` 末尾即可满足。
/// 幂等：只对 source_type IS NULL 的行写，绝不编造。
const SEED_FIX_EVENT_SOURCE: &str =
    include_str!("../../../scripts/seed_fix_event_source_20261013.sql");

/// ★ v4.60.x：官方公告源补齐（tli / aion2）+ 永恒之塔2 全球上线事件确认（2026-10-11 联网核实）。
///
/// 对照 2026-09-27 那轮：当时 announcement_sources 只有 5 款（缺 tli / aion2），
/// 且 aion2 全球版「还有 8 天才上线」；本轮补这两条源 + 把已发生的上线写进 game_events，
/// 并把 2026-09-27 那轮 aion2 行的 confidence 由 unconfirmed 升为 confirmed（补 🟢 官方来源）。
/// 另修一个已入库错误：zsx 公告源 URL 由 zxsj.qq.com 改正为 zxsj.wanmei.com（完美世界端游官网）。
///
/// 幂等：announcement_sources 走 uuid UNIQUE 的 INSERT OR IGNORE；game_events / game_updates
/// 走 WHERE NOT EXISTS(title=...)；两条 UPDATE 仅在原值匹配时才改。重复执行行数不变（副本实测已验）。
const SEED_ANNOUNCE_20261011: &str =
    include_str!("../../../scripts/seed_announce_20261011.sql");

/// ★ v4.70.0：补 mscw（MapleStory Classic World / 冒险岛经典世界）官方公告源（2026-10-13 联网核实）。
///
/// 背景：2026-10-12 那轮「公告源第二批」曾判 mscw「查无公开官方源」、刻意不补；
///   2026-10-13 经 Nexon 官方 FAQ（nexon.com/maplestory/news/general/45385）核实，
///   nexon.com/maplestory/news 就是 MapleStory 公开官方新闻源，旧判断已被推翻。
///
/// 幂等：announcement_sources 走 uuid UNIQUE 的 INSERT OR IGNORE；重复执行行数不变。
/// 默认 enabled=0（仅注册为已核实官方源，不自动抓取）。host = www.nexon.com，
/// 已在 OFFICIAL_DOMAINS 白名单（与 msg 同源，无需新增域名）。
const SEED_ANNOUNCE_MSCW_20261013: &str =
    include_str!("../../../scripts/seed_announce_mscw_20261013.sql");

/// ★ v4.69.x：官方资料片 / 上线日历补齐（game_events，2026-10-13 联网核实）。
///
/// 来源：《15款非实玩游戏调研报告》落地建议 #4。新增 3 行（全部 🟢 官方一手）：
///   tli SS14「塔罗斯的困兽」2026-10-16 10:00（国服官网赛季页，全球同步）；
///   mscw MapleStory Classic World Grand Launch 2026-10-22 02:00 北京
///     （Nexon 官方 FAQ：10-21 11:00 PDT；顺带纠正 10-12 那批「mscw 查无官方源」的
///      旧判断 —— nexon.com/maplestory/news 就是公开官方源，下轮可补 announcement_sources）；
///   poe2 国服《流放之路：降临》转免 + 1.0 完整版 2026-12-18（腾讯官网官方号视频 8-26 定档）。
///
/// 刻意不重复登记：jx3《苍生铸世》公测（id=7 已在库）、PoE2 国际服 1.0（id=1 已在库）。
///
/// 幂等：game_events 无 UNIQUE → WHERE NOT EXISTS(name=...) 守卫，重复执行行数不变。
/// 采信：官方仅公布日期的（PoE2 国服）不编造具体时刻；通篇无收益数字。
const SEED_EVENTS_20261013: &str =
    include_str!("../../../scripts/seed_events_20261013.sql");

/// ★ v4.60.x：官方公告源补齐第二批（8 款：dhxy2 / tx3 / nh / jx3 / msg / aion2g / d4 / wow）。
///
/// 承接 2026-10-11 那批（tli / aion2）：本批把所有「有公开官方公告页」的游戏补上，
/// 使 announcement_sources 由 7/16 升到 15/16。
///
/// 刻意不补 **mscw（冒险岛经典世界 / CW）**：查无公开官方公告源，属用户自有练号数据 ——
/// 不编造官方站点。等用户在「🛒 交易猫参考」或练号数据里录入真实内容后再说。
///
/// 采信纪律：全部 🟢 官方域名（163 / xoyo / nexon / nc / blizzard），
///   黑名单零引用、通篇无收益数字、不收防封方案与私服。
/// 幂等：announcement_sources 走 uuid UNIQUE 的 INSERT OR IGNORE，重复执行行数不变。
const SEED_ANNOUNCE_20261012: &str =
    include_str!("../../../scripts/seed_announce_20261012.sql");

/// ★ v4.60.x：周期重置规则（cycle_reset_rules）补齐（2026-10-10 ~ 10-11 联网核实）。
///
/// 入库对象：**msg（冒险岛国际服 GMS）日常 / 周常**、**jx3（剑网3）日常 / 周常**、
/// **tx3（天下3）日常新补 + 周常占位行升级** —— 全部 🟢 官方口径。
///
/// ⚠️ 口径提醒（别踩）：`reset_time` 在代码里**按北京时间（UTC+8）解释**
///   （见 `core/cycle_reset.rs` / `core/completion.rs` 的 `FixedOffset::east_opt(8*3600)`）。
///   GMS 官方给的是 **12:00 AM UTC = 00:00 UTC**，落库必须写成 **08:00**（北京时间），
///   否则倒计时会差 8 小时 —— 那就成了「界面在说谎」。
///
/// 刻意**不入库**并在脚本内逐条写明原因：ms（官方未公布）、nh（仅有 2018 年单一系统口径、
/// 年久且版本已分化）、poe2 / tli（联赛制 / 赛季制，0 条是对的）、mscw（无公开官方源，
/// 属用户练号数据）。aion2g 因官方自身存在两套不同日界、无法判定，本轮不选边。
///
/// 幂等：uuid UNIQUE 走 INSERT OR IGNORE；那条 UPDATE 仅在原值仍为 unconfirmed 时生效。
const SEED_CYCLE_RESET_20261012: &str =
    include_str!("../../../scripts/seed_cycle_reset_20261012.sql");

/// ★ v4.81.0 P0-2：zsx 周期重置规则按 S4 赛季官方公告复核（2026-10-18 实测）。
///
/// 为什么必须走独立种子而不是改 `SEED_CYCLE_RESET` 的 INSERT 文本：
/// `cycle_reset_rules` 有 `UNIQUE(game_id, cycle)`，老库里 zsx 两行早已存在，
/// INSERT OR IGNORE 对它们**静默 0 行** —— 2026-10-17 补进种子文件的双证据
/// 因此从未到达真库（v4.79.0 zsx 公告源同款坑的镜像）。
///
/// 幂等与「尊重用户改动」：两条 UPDATE 的守卫同时钉住「原 note 仍为种子原文」
/// （用户重写过 note 就不动）与「尚未打过 2026-10-18 复核标记」（跑完自动失效）。
/// 不碰 reset_time / reset_weekday / enabled —— 用户改过时间的不被覆盖。
/// 内容：weekly 证据链刷新（S4 连续 6 个周三 7:30 维护 + 7/8「每周三维护后刷新」原文）；
/// daily 保留用户实测 07:30，补 9/23 官方「每日8时(日常)」原文与 30 分钟口径差说明（不静默改实测值）。
const SEED_CYCLE_RESET_ZSX_S4_V4810: &str =
    include_str!("../../../scripts/seed_cycle_reset_zsx_s4_v4810.sql");

/// ★ v4.83.0 P1-2：12 款缺周期重置规则的游戏补「显式审计占位」。
///
/// 目标不是硬造规则，而是把「隐式 0 行」变成「显式审计痕迹」——
/// 每条都写明"联网核实过、官方没公布确切重置时刻、宁可空着也不给错的"（docs/19 台账同结论）。
///
/// 数据纪律：uuid UNIQUE 走 INSERT OR IGNORE（已存在行静默 0 行 = 天然幂等）；
/// enabled=0 ⇒ countdowns() 返回 pending_hint 且 delta_ms=None，界面显示"未设置"、不产生倒计时，
/// 绝不会倒退回自然日 00:00 冒充重置点；reset_time/weekday/day 全 NULL ⇒ 没有假时刻；
/// confidence='unconfirmed'、source_url=NULL ⇒ 不冒用 confirmed 等级（代码守卫会拦）。
/// tx3 已有 cr-tx3-weekly 占位行，本脚本刻意不动它。
/// 位置：种子阶段（games 已就绪）执行，绝不搬回 migration。
const SEED_CYCLE_RESET_P12_V4830: &str =
    include_str!("../../../scripts/seed_cycle_reset_p12_v4830.sql");

/// ★ v4.89.0：数据补全（2026-10-19/20 联网核实）——
///    game_updates 八款零记录游戏（nh/jx3/d4/dhxy2/tx3/aion2g/msg/mscw）各 1 条
///    + guide_entries 两款零攻略游戏（msg/mscw）各 1 条。
///
///    位置约束同 ⑮⑲：只写 guide_entries / game_updates，**必须排在所有
///    is_empty 门控之后**（门控踩踏教训见 seed_verified_content 函数头）。
///    幂等：每条按 title WHERE NOT EXISTS 守卫（两表均无 UNIQUE 约束），
///    重复执行行数不变。
///
///    ★ 刻意没补的（写进文件头注释，与 2026-09-27 的 poe2/ms 核实同一纪律）：
///      ms 怀旧服重置时间维持不填（三种矛盾说法已全部不采信，本轮无新官方原文）；
///      各游戏当前物价/掉落率不补（R1 红线：不抓第三方交易平台行情）。
const SEED_DATA_FILL_V4890: &str =
    include_str!("../../../scripts/seed_data_fill_v4890.sql");

/// ★ v4.89.4 全仓体检：源 URL 纠错（两条已入库的错链）。
///
///    ① market_sources 的 zsx 行仍是 zxsj.qq.com —— 同一个错链在
///       announcement_sources 早在 v4.79.0 就修成了 zxsj.wanmei.com，
///       行情源这张表当时漏修，「修一半」活了 8 天。
///    ② announcement_sources 的 aion2g 行指向 nc.com（NCSoft 集团根站，
///       没有本作内容），正确是 aion2.plaync.com（title = AION 2-NC）。
///
///    纪律：守卫式 UPDATE（uuid + 旧值双条件），跑第二遍必然 0 行，
///    且绝不覆盖用户自己改过的 URL。三个源头种子已同步改正确值。
const SEED_FIX_LINKS_V4894: &str =
    include_str!("../../../scripts/seed_fix_links_v4894.sql");

/// ★ v4.90.0 搬砖图鉴种子（由 scripts/gen_brick_profiles.py 生成，勿手改）。
///
///    ① 新增 10 款游戏条目（Steam 侧 5 款 + 国内 5 款），uuid/code 双 UNIQUE → 幂等；
///    ② 31 款游戏各一份档案，按 game_id 一对一，WHERE NOT EXISTS 守卫
///       （重复执行不覆盖用户自己在界面上改过的档案）。
///
///    ★ 数据纪律写在生成器文件头与迁移 0047 表头：price_is_example=1 是示例值、
///      price_unit 是量纲（跨量纲不可比较）、sources 的 media 口径不冒充 official。
const SEED_BRICK_PROFILES: &str =
    include_str!("../../../scripts/seed_brick_profiles.sql");

/// ★ v4.82.0 P1-1 批次一：DNF + 流放之路2（PoE2）官网公告源启用。
///
/// 实测日期 2026-10-18（curl 只读实抓）。两款都是腾讯 webplat 新闻系统，
/// URL 分别指向 498（DNF 公告频道）/ 61920（PoE2 公告频道）。
/// 为什么走 UPDATE 不走 INSERT OR IGNORE：两行老库里早已存在（seed_announcement.sql
/// 播种），INSERT OR IGNORE 对已存在行静默 0 行，选择器永远配不进去
/// （v4.79.0 zsx 公告源同款坑）。
/// 守卫比 zsx 先例多一条 `updated_at = created_at`：界面切换启用会写 updated_at
/// （ipc/announcement.rs），所以用户手动停用过的源绝不被本种子重新打开。
/// 依赖 v4.82.0 同批的 decode_body 字符集三级回退（两款页面 GBK、响应头不带
/// charset，旧行为会把中文标题解成 U+FFFD 乱码）。
const SEED_ANNOUNCE_P11_A_20261018: &str =
    include_str!("../../../scripts/seed_announce_p11_a_20261018.sql");

/// ★ v4.82.0 P1-1 批次二：魔兽世界国服 + 梦幻西游 + 大话西游2 + 天下3 公告源启用。
///
/// 实测日期 2026-10-18。wow 指 /news/ 列表页（条目正则用 br-top 锚定，避开顶部
/// banner 空锚点）；mhxy / tx3 指 /news/update/ 维护公告页（维护公告才对周期重置
/// 有价值，综合新闻页不采用）；dhxy2 指 /news/（news+notice 两类链接都抓）。
/// 守卫纪律同批次一（旧 URL + 选择器 NULL + 停用 + updated_at = created_at）。
/// 三个网易站是 GBK 页面，靠 v4.82.0 的 decode_body meta 嗅探解码。
const SEED_ANNOUNCE_P11_B_20261018: &str =
    include_str!("../../../scripts/seed_announce_p11_b_20261018.sql");

/// ★ v4.82.0 P1-1 批次三：三款「暂时不可配」公告源的实测结论落账（ms / tli / aion2）。
///
/// 只改 note，不配选择器、不启用 —— 三款官网都不在服务端渲染 HTML 里给列表数据
/// （ms 走 Handler/NewsList.ashx JSON API；tli 走 news_cn.json API；aion2 的
/// news.html 是 js/getList.js 动态渲染），而引擎 html_list 就是在响应体上跑正则、
/// json_api 明确不支持（announcement.rs fetch_source 明说不猜）。
/// 配一个抓不到东西的选择器比不配更糟（「启用了但永远无数据」= 界面说谎），
/// 故维持停用并把实测结论写进 note，等引擎支持 json_api 再回来启用。
/// 守卫只钉「note 仍是种子原文」；不碰 enabled / 选择器 / url（尊重用户手动启用）。
const SEED_ANNOUNCE_P11_C_20261018: &str =
    include_str!("../../../scripts/seed_announce_p11_c_20261018.sql");

/// ★ v4.22.0：游戏模板补齐（冒险岛怀旧服 / 火炬之光：无限 / 永恒之塔2 的知识层）。
///
/// 与上面三份 v4.13.0 核实脚本的分工：
///   那三份回答「**为什么这里是空的**」（诚实空态）；
///   这一份回答「**这块内容到底是什么**」（真正的知识层）。
/// 两者互补、不重复 —— 本文件不重写任何"为什么空"的说明。
const SEED_GUIDES_4220: &str =
    include_str!("../../../scripts/seed_guides_4220.sql");

/// ★ v4.27.0：新增四款游戏（wow / nh / jx3 / d4）的知识层（攻略 + 版本更新）。
///
/// 写在 `SEED_GUIDES_4220` 之后（= 所有 is_empty 门控之后），理由同 4220。
/// 幂等：脚本内全部 `WHERE NOT EXISTS (game_id, title)` 守卫，重复执行行数不变；
/// 用 `(SELECT id FROM games WHERE code='xxx')` 取 game_id，games 缺该游戏时不插入、不报错。
const SEED_GUIDES_V4270: &str =
    include_str!("../../../scripts/seed_guides_v4270.sql");

/// ★ v4.29.0：新增两款游戏（大话西游2 / 天下3）的知识层（攻略 + 版本更新）。
///
/// 写在 `SEED_GUIDES_V4270` 之后（= 所有 is_empty 门控之后），理由同 4220。
/// 幂等：脚本内全部 `WHERE NOT EXISTS (game_id, title)` 守卫，重复执行行数不变；
/// 用 `(SELECT id FROM games WHERE code='xxx')` 取 game_id，games 缺该游戏时不插入、不报错。
const SEED_GUIDES_V4290: &str =
    include_str!("../../../scripts/seed_guides_v4290.sql");

/// ★ v4.30.0：网易系「官方变现结算」实证攻略 + 永恒之塔2 全球版攻略。
///
/// 写在 `SEED_GUIDES_V4290` 之后（= 所有 is_empty 门控之后），理由同 4220。
/// 幂等：脚本内全部 `WHERE NOT EXISTS (game_id, title)` 守卫，重复执行行数不变；
/// 用 `(SELECT id FROM games WHERE code='xxx')` 取 game_id，games 缺该游戏时不插入、不报错。
const SEED_GUIDES_V4300: &str =
    include_str!("../../../scripts/seed_guides_v4300.sql");

/// ★ v4.24.0 A3：外部参考区间（量级比对的对照基准，来源知识库 05 §3）。
///
/// 全部 unconfirmed，只用于「用户录的值是否离谱到 >3 倍」的粗判，
/// 绝不参与金额计算，也绝不覆盖用户录入的值。
const SEED_RATE_REF: &str = include_str!("../../../scripts/seed_rate_reference.sql");

/// ★ v4.24.0 M-A0 收尾：两处 4 倍量级差异的核对结论（用户 2026-09-30 逐条确认 = keep）。
///
/// 用 `WHERE NOT EXISTS` 按 conflict_id 判重；界面 `resolve_data_conflict` 是 upsert，
/// 所以用户之后改决策仍能覆盖，不会被种子锁死。
const SEED_CONFLICT_RES: &str =
    include_str!("../../../scripts/seed_data_conflict_resolutions.sql");

/// ★ v4.25.0 A1：道具编号域（item_registry + item_alias），由 data/items.json 生成。
///
/// **位置要求：必须在迁移之后、且表已建好** —— 数据落在 0031 建的表里。
/// 幂等：`INSERT OR IGNORE` + `UNIQUE(game_code, code)` / `UNIQUE(game_code, alias)`，
/// 每次启动无条件执行，重复跑行数不变。
/// ⚠️ 因此**改断言必须同时改 data/items.json**：只改库不改表，
/// 下次启动这行会被忽略，表现为"改了没生效"。
const SEED_ITEM_REGISTRY: &str = include_str!("../../../scripts/seed_items.sql");

/// ★ v4.74.0：2026-10-16 调研核实的官方更新记录（poe2 定名/转免/组队掉落、
///   wow 四线并行、wowf/ro3/lom/bdo/la 五款新游节点）。
///   位置要求：必须在 `SEED_GAME_UPDATES` 的 is_empty 门控**之后**执行 ——
///   往 game_updates 插行的脚本排在门控之前会静默吃掉基线种子（见
///   `seed_verified_content()` 函数头注释的血泪教训）。
///   幂等：每条按 title 做 WHERE NOT EXISTS 守卫（该表无 UNIQUE 约束）。
const SEED_GAME_UPDATES_V4740: &str = include_str!("../../../scripts/seed_game_updates_v4740.sql");

/// ★ v4.74.0：games.policy_note 补写（poe2 国服定名/转免方向、wow 四线并行）。
///   为什么走显式 UPDATE：games 行由 SEED_ACCOUNTS 以 INSERT OR IGNORE 播种，
///   对已存在的旧库行不会更新文本，只能显式补。
///   幂等：每条带 `policy_note NOT LIKE '%v4.74.0 补%'` 守卫，重复执行不二次追加。
///   只改文本，绝不碰角色/打卡/账本/模板。
const SEED_FIX_POLICY_V4740: &str = include_str!("../../../scripts/seed_fix_policy_v4740.sql");

/// ★ v4.74.0：五款新游戏（wowf/ro3/lom/bdo/la）的知识层补全（各 2 条：
///   官方事实 + 诚实留白说明）。采信纪律与位置约束同 SEED_GUIDES_4220。
const SEED_GUIDES_V4740: &str = include_str!("../../../scripts/seed_guides_v4740.sql");

/// ★ v4.74.3：五款新游戏的**任务数据调查**结果落库。
///
///   为什么还要再追加一层：v4.74.0 那批只回答了「搬砖信息为什么是空的」，
///   没有回答「日常 / 周常到底是哪些」——本轮把官方站挖到底后分成三类：
///     ① la（命运方舟）：官方明文最全 → data/tasks/la.json 建 6 条模板；
///     ② bdo（黑色沙漠）：官方给了周期的部分 → data/tasks/bdo.json 建 4 条模板；
///     ③ lom / ro3 / wowf：官方站查无此数据 → 保持空，但把「为什么空」写进库。
///   模板本身走 SEED_TASK_TPL（由 gen_task_seed.cjs 生成）；本文件只补
///   **知识层**：官方原文要点 + 采信/不采信的理由 + 三类留白的核查记录。
///   位置约束同 4220/4270/4290/4300/4740：必须排在所有 is_empty 门控之后。
///   幂等：每条按 title WHERE NOT EXISTS 守卫（guide_entries 无 UNIQUE 约束）。
const SEED_GUIDES_V4743: &str = include_str!("../../../scripts/seed_guides_v4743.sql");

/// ★ v3.3.0：合并模板被拆分后，把老记录挂到新子任务上（幂等）。
///
/// 为什么**必须放在 seed 之后**：
///   拆分出来的新子模板由 SEED_TASK_TPL 插入，0025 迁移跑在 seed 之前，
///   那时子查询会拿到 NULL，把 template_id 写成 NULL —— 那是数据损坏。
///
/// 为什么**非转移不可**（这是本轮自己踩的坑，写下来）：
///   `core/earnings.rs::summarize()` 的 SQL 里有
///       JOIN task_templates t ON t.id = tc.template_id ... AND t.archived_at IS NULL
///   也就是说**归档模板上的打卡记录不再计入收益汇总**。
///   0025 把旧合并模板归档了，如果不管这些记录，
///   用户在「风云/邪枭/世界首领」上打过的卡，其收益会**凭空从汇总里消失**。
///   归档是为了让那一列不再出现在矩阵里，不是为了抹掉已经赚到的钱。
///   所以把旧记录整体挂到该族第一条子任务（记录的是"这族至少做过一次"，
///   与原来那一格的含义一致）。
///
/// 幂等性：第一次跑完就没有记录再指向旧模板了，后续每次启动都是空更新。
/// `UPDATE OR IGNORE`：万一目标 (template_id, account_id, character_id, cycle_key)
///   已存在同键记录（idx_completion_unique），跳过该行，绝不让整批失败。
const SPLIT_COMPLETION_FIXUP: &str = "
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_fengyun')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_worldboss')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_w_fengyun');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_d_canwu')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_bangpai')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_d_canwu');
-- ★ v3.3.0 同轮修正：0026 把「帮派参悟 / 帮派补灵」从 weekly 挪到 daily 时会归档
--   旧 task_code（zsx_w_canwu / zsx_w_buling）。凡是已经跑过 v3.3.0 早期构建、
--   在这两行上打过卡的老库，记录同样会因为 archived_at 被判「已归档」而从收益汇总消失
--   （earnings.rs::summarize 带 AND t.archived_at IS NULL）。一并转移。
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_d_canwu')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_canwu')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_d_canwu');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_d_buling')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_buling')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_d_buling');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_d_xingli_richang')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_d_xingli')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_d_xingli_richang');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_s_dungeon')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_s_season')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_s_dungeon');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='mhxy_d_dabaotu')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='mhxy_d_baotu')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='mhxy_d_dabaotu');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='mhxy_d_pengren')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='mhxy_d_huoli')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='mhxy_d_pengren');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='mhxy_w_fuben_putong')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='mhxy_w_fuben')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='mhxy_w_fuben_putong');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='mhxy_w_bangpai_rw')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='mhxy_w_bangpai')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='mhxy_w_bangpai_rw');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='poe2_d_story')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='poe2_d_ritual')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='poe2_d_story');
-- ★ v4.0.0：副本「一列塞多个」→「副本 × 难度」的拆分。
--   为什么必须转移：core/earnings.rs::summarize() 的 SQL 带 AND t.archived_at IS NULL ——
--   0028 归档了这 4 条旧模板，不转移的话用户在它们上面打过的卡，
--   其收益会**凭空从汇总里消失**。其中三条有 confirmed 的银两产出
--   （zsx_d_putong 10000 / zsx_w_5ren 20000 / zsx_w_dongtai 20000），
--   不转移就是实实在在的掉钱。
--   转移目标 = 该族**第一条**子动作（记录的是「这族至少做过一次」，与原来那一格含义一致）。
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_d_5n_huanyue')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_d_putong')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_d_5n_huanyue');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_5r_huanyue')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_5ren')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_w_5r_huanyue');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_dt_lingzun')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_dongtai')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_w_dt_lingzun');
UPDATE OR IGNORE task_completions SET template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_raid_youjie')
 WHERE template_id=(SELECT id FROM task_templates WHERE task_code='zsx_w_raid')
   AND EXISTS (SELECT 1 FROM task_templates WHERE task_code='zsx_w_raid_youjie');
";

/// 本次启动还差几条迁移没应用（0 = 库已是最新，这次不会动 schema）
///
/// ★ v4.17.0（P0-1）：升级前自动快照靠它判断"这次到底要不要拍快照"。
///   只有 pending > 0 说明待会儿真会改库，才值得先留一个回滚点。
pub fn pending_count(conn: &Connection) -> usize {
    let applied: i64 = conn
        .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
        .unwrap_or(0);
    MIGRATIONS.len().saturating_sub(applied as usize)
}

/// 迁移入口：整段包在一个事务里，中途失败整体回滚
///
/// ★ v4.17.0（P0-1）—— 为什么必须包事务（实测踩到的结构性风险）：
///   改之前每一条 `execute_batch` 都是自动提交的。假设第 20 条执行到一半失败：
///     · 前 19 条已经落盘，第 20 条建的表可能建了一半、改的数据可能改了一半；
///     · 而 `schema_migrations` **没有**记第 20 条 —— 下次启动会重跑一个
///       "已经部分生效"的脚本，很可能直接 `table already exists` 起不来，
///       或者更糟：静默跑出一个结构残缺的库。**这条路径是不可逆的。**
///
///   可行性实测：`migrations/*.sql` 里 `VACUUM / PRAGMA / ATTACH / DETACH / BEGIN / COMMIT`
///   grep 计数均为 **0**，没有任何"不能在事务中执行"的语句，所以整段包起来是安全的。
///   另外 seed() 也在同一个事务里 —— 它全是 INSERT OR IGNORE / WHERE NOT EXISTS 幂等写法，
///   包进来不影响重复执行。
///
/// ⚠ 配套约束：`VACUUM INTO` **不能**在事务里跑，所以"升级前自动快照"必须在本函数
///   **之前**完成，由 `core::boot::pre_migrate_snapshot` 负责，别挪进来。
pub fn run(conn: &Connection) -> Result<(), Box<dyn std::error::Error>> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version    INTEGER PRIMARY KEY,
            name       TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        )",
        [],
    )?;

    // 只有当前不在事务里才自己开一个（嵌套场景交给调用方管）
    let outer = conn.is_autocommit();
    if outer {
        conn.execute_batch("BEGIN")?;
    }

    match apply_all(conn) {
        Ok(()) => {
            if outer {
                conn.execute_batch("COMMIT")?;
            }
            Ok(())
        }
        Err(e) => {
            if outer {
                // 回滚本身失败也要把原始错误报出去：迁移失败比回滚失败更需要让人看见。
                let _ = conn.execute_batch("ROLLBACK");
            }
            Err(format!("{}（已回滚，数据库保持升级前状态）", e).into())
        }
    }
}

/// 真正的应用逻辑（在事务里跑）
fn apply_all(conn: &Connection) -> Result<(), Box<dyn std::error::Error>> {
    for m in MIGRATIONS {
        let applied: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM schema_migrations WHERE version = ?1",
            [m.version],
            |r| r.get(0),
        )?;
        if applied {
            continue;
        }

        // ★ 单条失败时把版本号写进错误信息，方便定位是哪一条
        conn.execute_batch(m.sql)
            .map_err(|e| format!("执行 migration {} ({}) 失败: {}", m.version, m.name, e))?;

        conn.execute(
            "INSERT OR REPLACE INTO schema_migrations (version, name, applied_at)
             VALUES (?1, ?2, ?3)",
            rusqlite::params![m.version, m.name, chrono::Utc::now().timestamp_millis()],
        )?;
    }

    // seed：只在对应表为空时灌入，绝不覆盖用户数据
    seed(conn)?;
    Ok(())
}

/// ★ P1 种子门控：按种子身份（name）+ 内容哈希跳过"已完整执行且未变"的种子重放。
///
/// 返回 `true` 表示本次**执行了**该种子 SQL（首次 / 内容变化）；`false` 表示哈希一致、跳过。
///
/// 安全性（对比历史上的 is_empty 整表门控）：
///   - 判定依据是「该种子 SQL 的内容哈希」是否和上次记录相同，绝不看「目标表空不空」。
///   - 因此不会因"别的表有数据"误跳过本种子（BUG-27 根因）。
///   - `execute_batch` 要么整段成功、要么报错使 `run()` 的外层事务整体回滚，
///     所以"哈希已记录" ⟺ 该种子上一轮**完整成功执行过**，跳过幂等安全。
///   - 任何种子 SQL 内容变化 → 哈希不同 → 必然重跑 → 老库照样补齐，不会静默丢数据。
///   - 哈希只在「本次启动」与「上次记录」之间比对，不需要跨构建稳定；构建变化顶多让
///     升级时多重跑一次（无害）。
fn gated_seed(conn: &Connection, name: &str, sql: &str) -> Result<bool, Box<dyn std::error::Error>> {
    let hash = seed_sql_hash(sql);
    // 查已记录的哈希；无记录（首启/新种子）按 None 处理。
    // 不用 rusqlite::Optional（本版本未公开该 trait），手动匹配 QueryReturnedNoRows。
    let stored: Option<String> = match conn.query_row(
        "SELECT hash FROM seed_manifest WHERE name = ?1",
        [name],
        |r| r.get(0),
    ) {
        Ok(h) => Some(h),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => return Err(e.into()),
    };
    if let Some(s) = stored {
        if s == hash {
            return Ok(false); // 已应用且内容未变 → 跳过
        }
    }
    conn.execute_batch(sql)?;
    conn.execute(
        "INSERT INTO seed_manifest(name, hash, applied_at) VALUES (?1, ?2, strftime('%s','now'))
         ON CONFLICT(name) DO UPDATE SET hash = excluded.hash, applied_at = excluded.applied_at",
        rusqlite::params![name, hash],
    )?;
    Ok(true)
}

/// ★ P1：FNV-1a 64 位哈希。确定性、零依赖、对 ~3MB 嵌入种子串只需微秒级。
/// 仅用于在「本次启动」与「上次记录」之间比对，不需要密码学强度。
fn seed_sql_hash(sql: &str) -> String {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;
    let mut h = FNV_OFFSET;
    for b in sql.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(FNV_PRIME);
    }
    format!("fnv1a64:{:016x}", h)
}

/// seed 数据
///
/// ★ 每条 seed 都必须是幂等的（INSERT OR IGNORE / WHERE NOT EXISTS）。
///   devlog_todos 用了 DELETE + INSERT，那是刻意的——待办清单需要跟随代码更新。
fn seed(conn: &Connection) -> Result<(), Box<dyn std::error::Error>> {
    // ★ BUG-27 修复：曾经把 accounts seed 门控在 `games 为空` 之下，
    //   而 characters seed 又依赖 accounts 里的 uuid（a-zsx-1001-byq ...）。
    //   结果：老库里 games 非空 -> accounts seed 被跳过 -> 新 uuid 不存在
    //   -> 18 条角色 INSERT ... SELECT FROM accounts 全部静默插入 0 行。
    //   界面上表现为「账号还是旧的 4 个占位号，角色一个都没有」，且无任何报错。
    //
    //   SEED_ACCOUNTS / SEED_ZSX_CHARS 都是 INSERT OR IGNORE（uuid 唯一），
    //   天然幂等，可以无条件重复执行。所以这里去掉 is_empty 门控。
    conn.execute_batch(SEED_ACCOUNTS)?;

    // 清理历史占位账号（"诛仙-账号N"），避免和真实账号并存显示；
    // 外键 ON DELETE CASCADE 会一并带走其下的角色。
    conn.execute_batch(
        "DELETE FROM accounts WHERE uuid LIKE 'a-zsx-%' AND label LIKE '诛仙-账号%';",
    )?;

    // 诛仙世界角色（用户真实数据）
    conn.execute_batch(SEED_ZSX_CHARS)?;
    // 任务模板：★ BUG-28 —— data/tasks/*.json 一直存在却从未导入，
    //   导致排班/任务看板永远为空。这里必须无条件执行（INSERT OR IGNORE 幂等）。
    gated_seed(conn, "task_tpl", SEED_TASK_TPL)?;
    // ★ v4.3.0：周期重置规则 / reset_at 回填 / 赛季事件。
    //   位置要求：必须在 SEED_ACCOUNTS（games 就位）与 SEED_TASK_TPL（模板就位）**之后** ——
    //   否则里面的 `SELECT ... FROM games` 会拿到空集，重演"静默插入 0 行"的老坑。
    //   幂等：INSERT OR IGNORE（按 uuid）+ 条件 UPDATE（仅当 reset_at 为空）。
    conn.execute_batch(SEED_CYCLE_RESET)?;
    // ⚠️ SEED_CYCLE_RESET_V4500 **不在这里执行** —— 位置见文件末尾 `seed_verified_content()`。
    //   第一版放在这儿，结果被守卫 `基线攻略与核实内容必须同时在库_门控顺序不能被踩` 逮个正着：
    //   它往 guide_entries 插了行 ⇒ 后面的 `SEED_GUIDE` 的 **is_empty 门控**判定"库里已有数据"
    //   ⇒ 基线攻略（zsx 等 30+ 条）被**静默吃掉**，且不报任何错。
    //   守卫的报错文案早就把这条写好了，我就是没先读。
    // ★ v4.12.3：事件插入之后再修正它（顺序不可颠倒）。
    //   已有库里基线种子的忽略式插入打不中，只有这条直接命中该行的语句能改到它。
    conn.execute_batch(SEED_FIX_POE2_EVENT)?;
    // ★ v4.13.0：联网核实内容（火炬之光赛季线 / 永恒之塔2 上线线 + 两条"为什么这里是空的"）。
    //   位置：必须在 SEED_CYCLE_RESET 之后 —— 它引用的 games 行由那一批播种。
    //   幂等：脚本内全部 WHERE NOT EXISTS 守卫，重复执行行数不变。
    // ★ v4.13.0 三条核实脚本**不在**这里执行 —— 位置见文件末尾 `seed_verified_content()`。
    //
    // 【踩过的坑，务必看完再动位置】第一版我把它们放在这里（SEED_CYCLE_RESET 之后），
    // 结果 `core::guide::tests::种子攻略与更新记录确实入库了` 立刻变红：
    //   guide_entries 只有 4 条（= 核实脚本新增的那 4 条），基线 30+ 条一条都没有。
    // 根因：下面的 `SEED_GUIDE` 是 **is_empty 门控**的 ——
    //   核实脚本先往 guide_entries 插了 4 条 → 门控看到"表非空" → 整个基线种子被跳过。
    //   这就是"门控条件与『这次要不要写』无关"那一族缺陷：
    //   门控问的是"表是不是空的"，而它真正想问的是"基线种子灌过没有"。
    //   两个问题在"核实脚本先跑"这个前提下答案不同，于是静默跳过了 30+ 条。
    // → 结论：**任何往 guide_entries / game_updates 里插行的脚本，
    //   都必须排在 is_empty 门控之后**，否则会静默吃掉基线种子。
    // ★ v4.3.0：规则生效后，把历史打卡记录的周期键按规则重算（幂等）。
    //   不做的话，老记录里落在「重置点 → 日历边界」之间的行会突然匹配不上 ——
    //   用户明明打过卡、界面却显示没打。
    rekey_completions_to_rules(conn)?;
    // ★ v4.0.0：配额池必须在 SEED_TASK_TPL 之前/之后都无所谓（它不引用模板），
    //   但模板里的 quota_pool_code 要能对上池，所以放在模板之前更符合阅读顺序。
    conn.execute_batch(SEED_QUOTA_POOLS)?;
    // ★ v4.0.0：回填三个新列 —— 必须紧跟 SEED_TASK_TPL 之后。
    //   新行 INSERT 时已带值，这条对它们是空更新；老行三列全 NULL，这里补上。
    conn.execute_batch(SEED_TASK_META_BACKFILL)?;
    // ★ v3.3.0：任务模板就位之后，把"旧合并模板上的打卡记录"挂到拆分后的子任务上。
    //   必须在 SEED_TASK_TPL **之后** —— 见 SPLIT_COMPLETION_FIXUP 的说明。
    //   幂等：跑过一次后就没有记录再指向旧模板了。
    conn.execute_batch(SPLIT_COMPLETION_FIXUP)?;
    // 冒险岛占位角色（INSERT OR IGNORE，用户在界面改名不影响二次启动）
    conn.execute_batch(SEED_MS_CHARS)?;
    // 其余四款游戏起步账号与角色（INSERT OR IGNORE，用户改名不影响二次启动）
    conn.execute_batch(SEED_OTHER_CHARS)?;
    // ★ v4.128.0：DNF 真实账号 2000000001 的 24 个真实角色（无条件重跑：uuid 唯一 + INSERT OR IGNORE
    //   + 占位清理按 uuid NOT IN 本批，绝不覆盖用户在其它账号或本账号的真实角色）。
    conn.execute_batch(SEED_DNF_SAMPLE_A)?;
    // ★ v4.128.0：DNF 真实账号 2000000002 的 38 个真实角色（与上面同样的无条件重跑 + 占位清理纪律）。
    conn.execute_batch(SEED_DNF_SAMPLE_B)?;
    // 成本项与手续费规则
    if is_empty(conn, "cost_items")? {
        conn.execute_batch(SEED_FINANCE)?;
    }
    // 公告源（默认全部未启用）
    if is_empty(conn, "announcement_sources")? {
        conn.execute_batch(SEED_ANNOUNCEMENT)?;
    }
    // ★ v4.74.1：5 款新游公告源。**必须无条件执行**（上面门控只护老 16 行，
    //   见 SEED_ANNOUNCEMENT_V4741 定义处的根因记录）。幂等：uuid 键 INSERT OR IGNORE，
    //   不更新已存在行（用户在界面改的 enabled 不被覆盖）。
    conn.execute_batch(SEED_ANNOUNCEMENT_V4741)?;
    // ★ v4.82.0 修一个潜伏的顺序 bug（全新库两迁才生效，v4.82.0 的迁移状态测试暴露）：
    //   zsx 启用种子原先排在 SEED_ANNOUNCE_20261011（zsx URL 修正 zxsj.qq.com →
    //   zxsj.wanmei.com）**之前**。全新库第一次迁移时 URL 还没修正，zsx 种子的守卫
    //   （WHERE url='https://zxsj.wanmei.com/'）必然不命中 → 用户装新机要启动**两次**
    //   公告源才启用。用户真库因 URL 早在 v4.74 时代就已修好，这个 bug 一直没暴露。
    //   修法：把 zsx 启用种子挪到 1011（URL 修正）之后执行，见下方 1011 之后的调用。
    // ★ v4.74.0：policy_note 补写（poe2/wow）。games 行已由 SEED_ACCOUNTS 就位，
    //   不涉 guide_entries / game_updates，无门控冲突；幂等守卫见文件头。
    conn.execute_batch(SEED_FIX_POLICY_V4740)?;
    // 版本历史与 changelog：★ 必须**无条件执行**（v2.14.0 改）。
    //   原先门控在 `is_empty(app_versions)` 之下 —— 老库里 app_versions 非空，
    //   门控直接跳过，于是新版本的登记行永远写不进去，
    //   version.rs 的 check_launch 查不到当前版本 → 更新弹窗永远不弹，
    //   而且不报任何错。这与 BUG-27（accounts seed 被门控跳过）是同一类失败模式：
    //   **门控条件与"这次要不要写新数据"无关时，就会出现"静默什么都没做"。**
    //   本文件两条插入都幂等（app_versions 用 INSERT OR IGNORE，
    //   changelog_entries 用 WHERE NOT EXISTS），无条件执行不会覆盖用户数据。
    gated_seed(conn, "version", SEED_VERSION)?;
    // 待办清单：跟随代码更新，每次启动刷新（表里只有系统维护的待办）
    // ⚠️ 本句内含 `DELETE FROM devlog_todos`，是 devlog_todos 的**唯一权威来源**。
    //   SEED_VERSION 里也有几条 devlog_todos 插入，但它们在下一行就被 DELETE 掉了 ——
    //   别把待办写进 SEED_VERSION，写了也不会进库（存量历史，留着不删是为了不动老迁移）。
    //   顺带：任务编号在两边曾撞过车（T-DATA-11 同时表示「异常值二次确认」与「公告抓取」），
    //   已按 `core/outlier.rs` 的真实语义把公告抓取改回 T-MAINT-12。
    conn.execute_batch(SEED_DEVTODO)?;
    // 已修 bug 记录：幂等插入
    conn.execute_batch(SEED_DEVPIT)?;
    // 攻略库与游戏更新记录：★ 只在表为空时灌入。
    // 用户会自己补充/修正攻略，用 is_empty 门控可避免每次启动把用户的改动覆盖掉。
    if is_empty(conn, "guide_entries")? {
        conn.execute_batch(SEED_GUIDE)?;
    }
    if is_empty(conn, "game_updates")? {
        conn.execute_batch(SEED_GAME_UPDATES)?;
    }
    // ★ v4.74.0：官方核实的更新记录第二批（新游节点 + poe2/wow 直源信息）。
    //   必须排在上面 is_empty 门控之后 —— 往 game_updates 插行的脚本排在门控
    //   之前会静默吃掉基线种子（seed_verified_content 函数头有完整教训记录）。
    conn.execute_batch(SEED_GAME_UPDATES_V4740)?;
    // 行情源：只在表为空时灌入，避免覆盖用户自己增删的源
    if is_empty(conn, "market_sources")? {
        conn.execute_batch(SEED_MARKET)?;
    }
    // （★ v4.85.0：这里原本无条件执行 SEED_ROUTE，给每款游戏灌示例路线。
    //   已移除 —— 理由见 SEED_ROUTE 常量处的注释。地点一律由用户录入，
    //   需要看演示的用户自己在路线页点「载入示例环线」。）
    // ★ v4.13.0：联网核实内容。必须放在**所有 is_empty 门控之后** —— 理由见上方那段注释。
    seed_verified_content(conn)?;
    Ok(())
}

/// ★ v4.13.0：联网核实内容（2026-09-27 核实七款游戏后的入库）。
///
/// **为什么单独抽成一个函数**：是为了让「位置约束」变成一条无法被忽略的规则。
/// 这三个脚本会往 `guide_entries` / `game_updates` 里插行，
/// 而 `SEED_GUIDE` / `SEED_GAME_UPDATES` 是 `is_empty` 门控的 ——
/// 只要核实脚本跑在门控之前，门控就会看到"表非空"从而**静默跳过整个基线种子**
/// （实测：基线 30+ 条攻略一条都没进库，界面一片空白且不报错）。
/// ★ v4.118.x（2026-10-28「更多内容」主线 · 档 A/B）：增量内容脚本注册进迁移，
///   使任何已有库 / 干净库下次启动都能自愈（手工跑只修当次那台机器）。
///
/// 三批内容（均幂等，每次启动执行，不覆盖用户手工改动）：
///   ① `seed_aion2g_templates_20261028.sql` —— aion2g（永恒之塔2 全球版 id14）
///      补 11 条每日/周常/赛季循环模板（社区指南交叉印证 → unconfirmed）。
///   ② `seed_ms_tli_templates_20261028.sql` —— ms（冒险岛怀旧服 id3）补 2 条
///      （扎昆/闹钟，来源 docs/17 → confirmed）+ tli（火炬之光无限 id6）补 3 条
///      （日常委托/周常/厄运之塔，clean 联网源 → unconfirmed）。
///   ③ `fix_poe2_season_20261028.sql` —— 档 B 时效复核：poe2_s_challenges
///      联赛 expires_at 对齐 1.0 全量 2026-12-11（UPDATE 同值幂等）。
///
/// ⚠️ 不注册 `seed_aion2_templates_20261028.sql`（国服 id4 误填版：行已从真库删除，
///   用户不玩国服、国服规则未定，避免张冠李戴）。该文件仅作历史留痕，不参与编译。
/// 位置要求：task_templates / games 由 run() 主种子（SEED_TASK_TPL / SEED_ACCOUNTS）建好，
///   本函数在 run() 末尾执行，依赖行已存在；幂等靠 task_code 守卫 INSERT + 同值 UPDATE。
const SEED_AION2G_TPL_20261028: &str =
    include_str!("../../../scripts/seed_aion2g_templates_20261028.sql");
const SEED_MS_TLI_TPL_20261028: &str =
    include_str!("../../../scripts/seed_ms_tli_templates_20261028.sql");
const SEED_FIX_POE2_SEASON_20261028: &str =
    include_str!("../../../scripts/fix_poe2_season_20261028.sql");
/// ㉓b ★ v4.119.0：回补上一轮内容会话遗留的脏分类「循环任务」→ 正确 snake_case。
///   真库 16 行已被上一轮直接 apply（idempotent 种子 WHERE NOT EXISTS 不覆盖已存在行），
///   故必须显式 UPDATE。幂等：仅在 category 仍为脏占位时改，不覆盖用户手工改动。
const SEED_FIX_TPL_CATEGORY_20261028: &str =
    include_str!("../../../scripts/fix_tpl_category_20261028.sql");

/// 抽成函数后，调用点只有一处、位置固定在 run() 末尾，不会再被误插到前面。
fn seed_verified_content(conn: &Connection) -> Result<(), Box<dyn std::error::Error>> {
    // ① 火炬之光的赛季线 + 永恒之塔2 的上线线，以及两条"为什么这里是空的"。
    conn.execute_batch(SEED_VERIFY_TLI_AION2)?;
    // ② 周期规则的来源与置信度复核（UPDATE 幂等，含两条"维持不变"的刻意决定）。
    conn.execute_batch(SEED_FIX_CYCLE_20260927)?;
    // ③ PoE2 的 1.0 内容细节 + 冒险岛"为什么不采信"的说明。
    conn.execute_batch(SEED_VERIFY_POE2_MS)?;
    // ③b ★ T-DOC-02：来源等级新增「权威媒体」档，修正已误标为 official 的媒体来源。
    //     必须排在 ③ 之后（先确保 PoE2 1.0 行已插入，再按链接锁定改 source_type）。
    conn.execute_batch(SEED_FIX_TDOC02)?;
    // ④ 官方公告源补齐（tli / aion2）+ 永恒之塔2 全球上线事件确认（2026-10-11 联网核实）。
    conn.execute_batch(SEED_ANNOUNCE_20261011)?;
    // ④a ★ v4.79.0：zsx 公告源启用（从原位置 935 行一带挪到此处，原因见上方
    //     「v4.82.0 修一个潜伏的顺序 bug」注释）：必须排在 1011（zsx URL 修正）
    //     之后，否则全新库首次迁移时守卫里的旧 URL 还没就位、四条件凑不齐。
    //     无条件执行；幂等靠种子内的守卫 UPDATE（旧 URL + 选择器 NULL + 停用）。
    conn.execute_batch(SEED_ANNOUNCEMENT_ZSX_V4790)?;
    // ④ ★ v4.22.0：三款留白游戏的知识层（ms 6 条 + tli 4 条 + aion2 4 条攻略，4 条版本更新）。
    //    必须排在这里（= 所有 is_empty 门控之后），理由见函数头注释。
    //    幂等：脚本内全部 WHERE NOT EXISTS 守卫，重复执行行数不变（副本实测 60/17 两次一致）。
    conn.execute_batch(SEED_GUIDES_4220)?;
    // ④b ★ v4.27.0：新增四款游戏（wow / nh / jx3 / d4）的知识层补全。
    //     必须排在 4220 之后（= 所有 is_empty 门控之后），理由见函数头注释。
    conn.execute_batch(SEED_GUIDES_V4270)?;
    // ④c ★ v4.29.0：新增两款游戏（大话西游2 / 天下3）的知识层补全。
    //     必须排在 4270 之后（= 所有 is_empty 门控之后），理由见函数头注释。
    conn.execute_batch(SEED_GUIDES_V4290)?;
    // ④d ★ v4.30.0：网易系「官方变现结算」实证攻略 + 永恒之塔2 全球版攻略。
    //     必须排在 4290 之后（= 所有 is_empty 门控之后），理由见函数头注释。
    conn.execute_batch(SEED_GUIDES_V4300)?;
    // ④e ★ v4.50.0：联网核实（2026-10-06）—— 周期重置修正 + 新增 + 赛季事件 + 三条红线攻略。
    //      **必须排在所有 is_empty 门控之后**（本函数就是这个位置）。
    //      踩过的坑：放在 `seed()` 里 SEED_CYCLE_RESET 之后 ⇒ 它插了 guide_entries 的行
    //      ⇒ 后面 SEED_GUIDE 的 is_empty 门控以为"库里有数据" ⇒ 基线攻略被静默吃掉。
    //      守卫「基线攻略与核实内容必须同时在库_门控顺序不能被踩」当场逮住。
    conn.execute_batch(SEED_CYCLE_RESET_V4500)?;
    // ⑤ ★ v4.24.0 A3：外部参考区间（幂等：UNIQUE(game_code, currency_code) + INSERT OR IGNORE）。
    conn.execute_batch(SEED_RATE_REF)?;
    // ⑥ ★ v4.24.0 M-A0：两处 4 倍差异的核对结论（keep，幂等：WHERE NOT EXISTS）。
    conn.execute_batch(SEED_CONFLICT_RES)?;
    // ⑦ ★ v4.25.0 A1：道具编号域（幂等：UNIQUE(game_code, code) / UNIQUE(game_code, alias)）。
    //    表由 0031 迁移建好，跑在迁移之后 —— 位置在这里天然满足。
    gated_seed(conn, "item_registry", SEED_ITEM_REGISTRY)?;
    // ⑧ ★ v4.60.x：官方公告源补齐第二批（dhxy2 / tx3 / nh / jx3 / msg / aion2g / d4 / wow）。
    //    排在最末（= 所有 is_empty 门控之后），与前面几批核实脚本同一位置约束。
    //    只写 announcement_sources（uuid UNIQUE，INSERT OR IGNORE），不碰其它表。
    conn.execute_batch(SEED_ANNOUNCE_20261012)?;
    // ⑨ ★ v4.60.x：周期重置规则补齐（msg / jx3 / tx3）。
    //    排在最末（= 所有 is_empty 门控之后），与前面几批核实脚本同一位置约束。
    //    只写 cycle_reset_rules，不碰 guide_entries / game_updates，无门控冲突。
    conn.execute_batch(SEED_CYCLE_RESET_20261012)?;
    // ⑩ ★ v4.66.0：game_events 来源分级回填（与 game_updates / guide_entries 一致）。
    //     必须排在最末（所有事件种子之后），按 source_url 域名幂等填 source_type，绝不编造。
    conn.execute_batch(SEED_FIX_EVENT_SOURCE)?;
    // ⑪ ★ v4.69.x：官方资料片 / 上线日历补齐（tli SS14 / mscw Grand Launch / poe2 国服转免）。
    //     排在最后（事件种子均就绪），WHERE NOT EXISTS 守卫，重复执行行数不变。
    conn.execute_batch(SEED_EVENTS_20261013)?;
    // ⑫ ★ v4.70.0：补 mscw 官方公告源（2026-10-13 核实，推翻 10-12 旧判断）。
    //     排在最后（与前面几批公告源同一位置约束），只写 announcement_sources
    //     （uuid UNIQUE，INSERT OR IGNORE），不碰其它表。
    conn.execute_batch(SEED_ANNOUNCE_MSCW_20261013)?;
    // ⑬ ★ v4.74.0：五款新游戏（wowf/ro3/lom/bdo/la）的知识层补全。
    //     位置约束同 4220/4270/4290/4300：必须排在所有 is_empty 门控之后。
    //     幂等：每条按 title WHERE NOT EXISTS 守卫（guide_entries 无 UNIQUE 约束）。
    conn.execute_batch(SEED_GUIDES_V4740)?;
    // ⑭ ★ v4.74.3：五款新游的任务数据调查（官方日常周常 + 留白核查记录）。
    //     位置约束同 4740（必须排在所有 is_empty 门控之后），按 title 幂等。
    conn.execute_batch(SEED_GUIDES_V4743)?;
    // ⑮ ★ v4.81.0 P0-2：zsx 周期规则 S4 复核（带守卫 UPDATE，只碰 cycle_reset_rules，
    //     无 guide_entries / game_updates，与门控无冲突；位置排在所有门控之后即可）。
    conn.execute_batch(SEED_CYCLE_RESET_ZSX_S4_V4810)?;
    // ⑯⑰⑱ ★ v4.82.0 P1-1：公告源批量实测（9 款有账号游戏逐个定性）。
    //     批次一/二给 6 款配选择器并启用（dnf/poe2/wow/mhxy/dhxy2/tx3），
    //     批次三给 3 款「暂时不可配」落实测结论（ms/tli/aion2，只改 note）。
    //     位置约束同 ⑮：只写 announcement_sources（守卫式 UPDATE），与门控无冲突。
    //     批次一二依赖同版本的 decode_body 字符集修复（GBK 页面否则全是乱码），
    //     两者都只在本版本迁移里生效，顺序无所谓（互不写同一行）。
    conn.execute_batch(SEED_ANNOUNCE_P11_A_20261018)?;
    conn.execute_batch(SEED_ANNOUNCE_P11_B_20261018)?;
    conn.execute_batch(SEED_ANNOUNCE_P11_C_20261018)?;
    // ⑲ ★ v4.83.0 P1-2：12 款缺周期重置规则的游戏补「显式审计占位」
    //     （tx3 已有 cr-tx3-weekly 占位行，本脚本不动它）。
    //     位置约束同 ⑮：只写 cycle_reset_rules，按 uuid INSERT OR IGNORE，幂等；
    //     与门控无冲突，排在 seed_all 末尾即可。
    conn.execute_batch(SEED_CYCLE_RESET_P12_V4830)?;
    // ⑳ ★ v4.89.0：数据补全（2026-10-19/20 联网核实）——game_updates 八款零记录游戏
    //     + guide_entries 两款零攻略游戏。位置约束同 ⑮⑲：排在所有 is_empty 门控
    //     之后（本函数末尾即满足），只追加不覆盖，按 title WHERE NOT EXISTS 幂等。
    conn.execute_batch(SEED_DATA_FILL_V4890)?;
    // ㉑ ★ v4.89.4 全仓体检：源 URL 纠错（ms-zsx 错链 → 完美世界官方站；
    //     as-aion2g 集团根站 → AION 2 官方站）。守卫式 UPDATE，幂等，
    //     只写 market_sources / announcement_sources，与任何门控无冲突。
    conn.execute_batch(SEED_FIX_LINKS_V4894)?;
    // ㉓ ★ v4.118.x（2026-10-28「更多内容」档 A/B）：增量模板 + 联赛时效复核。
    //     全部幂等（task_code 守卫 INSERT + 同值 UPDATE），每次启动执行；
    //     不覆盖用户手工改动。位置排在末尾（依赖 run() 主种子建好的 task_templates / games）。
    conn.execute_batch(SEED_AION2G_TPL_20261028)?;
    conn.execute_batch(SEED_MS_TLI_TPL_20261028)?;
    conn.execute_batch(SEED_FIX_POE2_SEASON_20261028)?;
    // ㉓b 回补脏分类占位（必须在 ㉓ 三个种子之后：依赖行已存在）。
    conn.execute_batch(SEED_FIX_TPL_CATEGORY_20261028)?;
    // ㉒ ★ v4.90.0：搬砖图鉴（新增游戏条目 + 31 款档案）。
    //     位置必须排在所有 is_empty 门控之后：它给 games 表补行，
    //     若被门控跳过，新增的 10 款游戏在旧库里永远不出现（v4.74.1 同款坑）。
    //     幂等靠 games.code UNIQUE + 档案 game_id UNIQUE + WHERE NOT EXISTS 三重守卫。
    gated_seed(conn, "brick_profiles", SEED_BRICK_PROFILES)?;
    // 内容扩围批1（2026-10-29）：aion2/msg/tlbb 任务模板 + 起步攻略。
    // ★ 必须排在 brick_profiles 之后：tlbb 游戏行由 seed_brick_profiles（g-brick-tlbb）创建，
    //   本批的 tlbb 模板用 (SELECT id FROM games WHERE code='tlbb') 取 game_id，
    //   若排在前面会因 games 尚未建好而拿到 NULL game_id → NOT NULL 约束失败。
    conn.execute_batch(SEED_TPL_BATCH1_20261029)?;
    // 内容扩围批2（2026-10-29）：wf / mscw / dnd。
    // ★ 同样必须排在 brick_profiles 之后（与批1 同因）：这三款的游戏行可能由
    //   seed_brick_profiles 创建，排在前面会让 (SELECT id FROM games WHERE code=…) 拿到 NULL
    //   → NOT NULL 约束失败，且**只有全新库才复现**（真库早有那几行）。
    conn.execute_batch(SEED_TPL_BATCH2_20261029)?;
    // 内容扩围批3（2026-10-30）：cs2 / df / yy16（eve 因日常循环薄弱留白）。
    // ★ 同样必须排在 brick_profiles 之后（与批1/批2 同因）：这三款的游戏行由
    //   seed_brick_profiles 创建，排在前面会拿到 NULL game_id → NOT NULL 约束失败。
    conn.execute_batch(SEED_TPL_BATCH3_20261030)?;
    // 内容扩围批4（2026-10-30）：lom（诡秘之主）。
    // ★ 同样必须排在 brick_profiles 之后（与批1/批2/批3 同因）：lom 的游戏行由
    //   seed_brick_profiles 创建，排在前面会拿到 NULL game_id → NOT NULL 约束失败。
    conn.execute_batch(SEED_TPL_BATCH4_20261030)?;
    // 内容扩围批5（wowf）：★ v4.140.0 归位到 seed 阶段。
    //   位置约束（两条都由「迁移 0063 事故」反推，缺一不可）：
    //     ① 必须在所有 is_empty 门控**之后**：本批含 7 条 guide_entries 插入，排在
    //        SEED_GUIDE 门控之前会让基线 30+ 条攻略被静默吃掉（本函数天然满足：它就在
    //        seed() 末尾、门控之后调用）。
    //     ② 必须在 games 行就位**之后**：本批用 (SELECT id FROM games WHERE code='wowf')
    //        取 game_id；wowf 游戏行由 SEED_ACCOUNTS 提供（seed() 开头已执行）。
    //   幂等：23 处 WHERE NOT EXISTS（按 task_code / title 去重），真库已有行不会被覆盖，
    //   与 0063 曾写入的 wowf-tpl-* 行 uuid/title 完全一致，重启不产生重复。
    conn.execute_batch(SEED_TPL_BATCH5_WOWF_20261030)?;
    // ㉔ ★ 默认预设占位名录（截图任务）：按 data/presets/checkin_roster.json 给当前
    //    0 账号/0 角色的搬砖游戏各生成 1 个中性占位账号 + 占位角色（用户改名即可）。
    //    ★ 必须排在 brick_profiles（补 games 行）与各内容批之后，确保 games 28 款齐全。
    //    ★ 用 seed_manifest + 预设 JSON 内容哈希门控：只生成一次，用户删除后重启不复活。
    seed_roster_placeholders(conn)?;
    Ok(())
}

fn is_empty(conn: &Connection, table: &str) -> Result<bool, rusqlite::Error> {
    let n: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {}", table), [], |r| r.get(0))?;
    Ok(n == 0)
}

/// ★ 默认预设占位名录（截图任务 · v4.126.0）：让每款搬砖游戏「打开就有格子」。
///
/// 为什么这样做（而不是硬编码 N 个账号/角色）：
///   · 官方几乎从不公布「搬砖该开几个账号/几个角色」，查得到的都是**容量上限**
///     （角色位上限 / 多开政策 / 交易红线），上限 ≠ 建议数。诚实红线：不硬编、不冒充。
///   · `data/presets/checkin_roster.json` 是唯一真源，字段含游戏/账号数/角色数/
///     资料依据/确认状态。这里的 accounts/characters 一律是「软件起步占位」= 1/1，
///     唯一作用是让还没有任何数据的游戏打开就有可改名的格子（角色名 + 账号填写项）。
///
/// 三条安全纪律（对应项目反复踩的坑）：
///   ① 只对【当前账号数=0 且 角色数=0】的游戏生成。已有任何账号或角色一律整款跳过，
///      **绝不覆盖用户输入、绝不重复**（截图里诛仙 18 角色 / DNF 6 账号都不许动）。
///   ② 固定 uuid（`a-preset-{code}-1` / `c-preset-{code}-1`）+ INSERT OR IGNORE 幂等，
///      按行数断言守卫验证「不静默插 0 行」。
///   ③ seed_manifest 内容哈希门控：整批只执行一次。用户之后自由删除的占位
///      **不会被下次启动复活**（这是用户明确要求：删了就是删了）。
///
/// ⚠️ 位置约束：本函数由 seed_verified_content() 末尾调用，此时 games 28 款已由
///    SEED_ACCOUNTS + brick_profiles 全部就位，不会重演「按 code 取 game_id 拿到 NULL」的静默 0 行。
fn seed_roster_placeholders(conn: &Connection) -> Result<(), Box<dyn std::error::Error>> {
    const NAME: &str = "checkin_roster_placeholders_v1";
    // 用整份 JSON 的内容哈希做门控：预设内容不变 → 整批跳过；内容修订 → 重跑一次补齐。
    // 门控判定只看预设身份，不看目标表空不空（BUG-27 那一族缺陷）。
    let hash = seed_sql_hash(ROSTER_PRESET_JSON);
    let stored: Option<String> = match conn.query_row(
        "SELECT hash FROM seed_manifest WHERE name = ?1",
        [NAME],
        |r| r.get(0),
    ) {
        Ok(h) => Some(h),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => return Err(e.into()),
    };
    if let Some(s) = &stored {
        if *s == hash {
            return Ok(()); // 预设未变 → 整批跳过（含用户已删除的，不复活）
        }
    }

    let preset: serde_json::Value = serde_json::from_str(ROSTER_PRESET_JSON)?;
    let games = preset
        .get("games")
        .and_then(|v| v.as_array())
        .ok_or("预设 JSON 缺少 games 数组")?;

    for g in games {
        let code = g.get("code").and_then(|v| v.as_str()).ok_or("预设条目缺 code")?;
        let name_cn = g.get("name_cn").and_then(|v| v.as_str()).unwrap_or(code);
        let n_acc = g.get("accounts").and_then(|v| v.as_i64()).unwrap_or(1).max(1);
        let n_char = g.get("characters").and_then(|v| v.as_i64()).unwrap_or(1).max(1);

        // 取该游戏当前的账号数 / 角色数；game 不存在则两个查询都得 0，下面整款跳过。
        let acc_now: i64 = conn.query_row(
            "SELECT COUNT(*) FROM accounts a WHERE a.game_id = (SELECT id FROM games WHERE code = ?1)",
            [code],
            |r| r.get(0),
        )?;
        let char_now: i64 = conn.query_row(
            "SELECT COUNT(*) FROM characters c JOIN accounts a ON c.account_id = a.id
             WHERE a.game_id = (SELECT id FROM games WHERE code = ?1)",
            [code],
            |r| r.get(0),
        )?;
        // ★ 已有任何账号或角色 → 整款跳过，绝不覆盖用户数据、绝不重复。
        if acc_now > 0 || char_now > 0 {
            continue;
        }

        // ① 起步占位账号（server_id 允许 NULL；label 明确标注"待填"提示用户改名）
        for i in 1..=n_acc {
            let uuid = format!("a-preset-{}-{}", code, i);
            let label = if n_acc == 1 {
                format!("{}·待填账号", name_cn)
            } else {
                format!("{}·待填账号{}", name_cn, i)
            };
            conn.execute(
                "INSERT OR IGNORE INTO accounts (uuid, game_id, server_id, label, status, note, created_at, updated_at)
                 SELECT ?1, g.id, NULL, ?2, 'active',
                        '默认预设起步占位（1账号1角色，非官方建议规模）：请在「角色名录」改成你的真实账号名，或自由增删。',
                        strftime('%s','now')*1000, strftime('%s','now')*1000
                   FROM games g WHERE g.code = ?3",
                rusqlite::params![uuid, label, code],
            )?;
        }

        // ② 起步占位角色：挂到该游戏第一个占位账号下（起步预设 n_acc=1，天然唯一）。
        //    角色名明确"待填"，用户只需在「角色名录」改名，无需手动新增默认项。
        let first_acc = format!("a-preset-{}-1", code);
        for j in 1..=n_char {
            let uuid = format!("c-preset-{}-{}", code, j);
            let cname = if n_char == 1 {
                format!("{}·待填角色名", name_cn)
            } else {
                format!("{}·待填角色名{}", name_cn, j)
            };
            conn.execute(
                "INSERT OR IGNORE INTO characters (uuid, account_id, name, level, power, profession, is_main, status, created_at, updated_at)
                 SELECT ?1, a.id, ?2, NULL, NULL, NULL, ?3, 'active',
                        strftime('%s','now')*1000, strftime('%s','now')*1000
                   FROM accounts a WHERE a.uuid = ?4",
                rusqlite::params![uuid, cname, if j == 1 { 1 } else { 0 }, first_acc],
            )?;
        }
    }

    conn.execute(
        "INSERT INTO seed_manifest(name, hash, applied_at) VALUES (?1, ?2, strftime('%s','now'))
         ON CONFLICT(name) DO UPDATE SET hash = excluded.hash, applied_at = excluded.applied_at",
        rusqlite::params![NAME, hash],
    )?;
    Ok(())
}

/// ★ v4.3.0：按**当前重置规则**重算历史打卡记录的 `cycle_key`。
///
/// 为什么必须做：v4.3.0 之前完成判定用裸日历边界，v4.3.0 起改用
/// `cycle_reset_rules` 里配的重置时间。规则一生效，老记录里落在
/// 「重置点之后、日历边界之前」的行，其旧键就匹配不上新键 ——
/// 现象是**用户明明打过卡，界面却显示没打**（数据静默"消失"，本项目最忌讳的一类）。
///
/// 幂等：键只由 (游戏, 周期, completed_at, 规则) 决定，重算结果稳定，
///   第二次及以后不会再有变化。`UPDATE OR IGNORE`：万一两条记录折叠到同一周期
///   （唯一索引 idx_completion_unique），跳过该行而**不让整批失败**。
///
/// 只改 `cycle_key` 一个字符串列，不动金额/产出/时间 —— 收益汇总按时间区间过滤，
/// 因此本操作不会影响任何金额。
///
/// ★ v4.147.0 性能重构（Q3「重置时卡很久」）：旧实现**每行 3 次查询 + 每条一次
///   autocommit UPDATE**（模板 cycle / 模板 game_id / 该游戏该周期规则），
///   真库 1151 行 = 3453 次查询 + 逐条 WAL fsync，且全程在全局 DB 锁内。
///   新实现：一次性预加载 ①模板 id→(game_id,cycle) ②全部启用规则，
///   用纯函数 `cycle_key_at` 在内存算键；只把真正要改的行收集起来，
///   **一次事务批量 UPDATE**（已在 migrate 外层事务中则不加 BEGIN）。
///   键算法与 `cycle_key_for` 共用同一个 `cycle_key_at` 真源，口径零分叉。
pub(crate) fn rekey_completions_to_rules(conn: &Connection) -> Result<(), Box<dyn std::error::Error>> {
    use crate::core::completion::{cycle_key_at, ResetRule};
    use std::collections::HashMap;

    // ① 模板元数据：id -> (game_id, cycle)。一次查询取代每行 2 次。
    let mut tpl: HashMap<i64, (i64, String)> = HashMap::new();
    {
        let mut st = conn.prepare("SELECT id, game_id, cycle FROM task_templates")?;
        let rows = st.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
        })?;
        for row in rows {
            let (id, g, cyc) = row?;
            tpl.insert(id, (g, cyc));
        }
    }

    // ② 全部启用规则：(game_id, cycle) -> Vec<ResetRule>。一次查询取代每行 1 次。
    let mut rules: HashMap<(i64, String), Vec<ResetRule>> = HashMap::new();
    {
        let mut st = conn.prepare(
            "SELECT game_id, cycle, reset_time, reset_weekday, reset_day
               FROM cycle_reset_rules WHERE enabled=1 ORDER BY id",
        )?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<i64>>(4)?,
            ))
        })?;
        for row in rows {
            let (g, cyc, time, wd, day) = row?;
            rules.entry((g, cyc)).or_default().push(ResetRule {
                reset_time: time,
                reset_weekday: wd,
                reset_day: day,
            });
        }
    }

    // ③ 全表只读一次，内存里算新键；只收集真正变化的 (new_key, id)。
    let rows: Vec<(i64, i64, String, i64)> = {
        let mut stmt = conn.prepare(
            "SELECT id, template_id, cycle_key, completed_at FROM task_completions",
        )?;
        let mapped = stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        mapped.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut fixes: Vec<(String, i64)> = Vec::new();
    for (id, template_id, old_key, completed_at) in rows {
        // 模板可能已被删除（归档另论）→ 查不到就不动它
        let Some((g, cyc)) = tpl.get(&template_id) else { continue };
        let empty: Vec<ResetRule> = Vec::new();
        let key_rules = rules.get(&(*g, cyc.clone())).unwrap_or(&empty);
        let new_key = cycle_key_at(cyc.as_str(), completed_at, key_rules);
        if new_key != old_key {
            fixes.push((new_key, id));
        }
    }

    // ④ 一次事务批量写。已在 migrate 外层事务里（is_autocommit=false）则直接写。
    let fixed = fixes.len();
    if fixed > 0 {
        let own_tx = conn.is_autocommit();
        if own_tx {
            conn.execute_batch("BEGIN")?;
        }
        let result = (|| -> Result<(), Box<dyn std::error::Error>> {
            let mut st = conn.prepare(
                "UPDATE OR IGNORE task_completions SET cycle_key=?1 WHERE id=?2",
            )?;
            for (new_key, id) in &fixes {
                st.execute(rusqlite::params![new_key, id])?;
            }
            Ok(())
        })();
        if own_tx {
            match result {
                Ok(()) => conn.execute_batch("COMMIT")?,
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    return Err(e);
                }
            }
        } else {
            result?;
        }
        eprintln!(
            "[brickdeck] 周期重置规则生效：{} 条历史打卡记录的周期键已对齐",
            fixed
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    // ══════════════════════════════════════════════════════════════════════
    // 防回归守卫组（2026-09-23 新增）
    //
    // 为什么单独造这一组：
    //   0023_roi.sql / 0024_route.sql 两个迁移文件**确实躺在 migrations 目录里**，
    //   却从未被加进上面的 MIGRATIONS 数组（数组当时止于 v22）。
    //   后果：roi_baseline / route_nodes / route_edges 三张表在运行时从未创建，
    //   ROI、账本快照、路线计算器三个面板一调就报 `no such table` —— 面板是报错空壳。
    //
    //   而当时 `cargo test --lib` 是**全绿**的：没有任何一条测试触达那三张表。
    //   实测证据：用户机器上的真实库
    //   `%LOCALAPPDATA%\com.brickdeck.app\brickdeck.db` 里 schema_migrations 只到 v22，
    //   在 sqlite_master 里查上述三张表——完全不存在。
    //
    //   「漏注册」这个错误不违反任何已有断言（版本号连续性那条只遍历已注册的数组，
    //   数组少一项它照样过），所以必须另造断言把它钉死。下面四条各守一个面，
    //   合起来保证：**文件写了就必须注册、注册了就必须建出表、SQL 里敢写就得存在。**
    //
    //   ⚠️ 新增迁移时若测试报错，别改测试——先确认新 SQL 是否已注册进 MIGRATIONS。
    // ══════════════════════════════════════════════════════════════════════

    /// 把 SQL 里的 `//` 行注释去掉（URL 的 `://` 不算注释）。
    ///
    /// 为什么必须做：源码注释里出现过「…合成一条 UPDATE」后紧跟换行 `if …` 这种文本，
    /// 会让「关键字 + 换行 + 标识符」的正则跨行误命中，凭空报出一张不存在的表。
    fn strip_line_comments(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for line in s.lines() {
            let b = line.as_bytes();
            let mut cut = line.len();
            let mut i = 0;
            while i + 1 < b.len() {
                if b[i] == b'/' && b[i + 1] == b'/' && (i == 0 || b[i - 1] != b':') {
                    cut = i;
                    break;
                }
                i += 1;
            }
            out.push_str(&line[..cut]);
            out.push('\n');
        }
        out
    }

    /// 递归收集指定后缀的文件
    fn collect_files(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect_files(&p, exts, out);
            } else if p
                .extension()
                .and_then(|s| s.to_str())
                .map(|x| exts.contains(&x))
                .unwrap_or(false)
            {
                out.push(p);
            }
        }
    }

    /// 从 MIGRATIONS 的 SQL 里静态抽出所有被建的表名
    fn declared_tables() -> BTreeSet<String> {
        let re = regex::Regex::new(
            r"(?i)CREATE\s+TABLE\s+(?:IF\s+NOT\s+EXISTS\s+)?([A-Za-z_][A-Za-z0-9_]*)",
        )
        .unwrap();
        // ★ v4.167.0：迁移现在会 DROP 表（0071 删 ai_adapter_config）。
        //   若只收 CREATE，这条断言会永远要求一张「按设计已被删除」的表存在。
        //   因此按迁移顺序模拟：先建后删，最终集合 = 真实应有的表集合。
        let drop_re = regex::Regex::new(
            r"(?i)DROP\s+TABLE\s+(?:IF\s+EXISTS\s+)?([A-Za-z_][A-Za-z0-9_]*)",
        )
        .unwrap();
        let mut s = BTreeSet::new();
        for m in MIGRATIONS {
            for c in re.captures_iter(m.sql) {
                s.insert(c[1].to_string());
            }
            for c in drop_re.captures_iter(m.sql) {
                s.remove(&c[1]);
            }
        }
        s
    }

    /// 数据库里真实存在的表名
    fn actual_tables(conn: &Connection) -> BTreeSet<String> {
        let mut st = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
            .unwrap();
        let mut s = BTreeSet::new();
        for r in st.query_map([], |r| r.get::<_, String>(0)).unwrap() {
            s.insert(r.unwrap());
        }
        s
    }

    /// 守卫 1：migrations/ 目录下的每个 .sql 都必须在 MIGRATIONS 里注册。
    /// 这条**直接命中"文件写了却没注册"的根因**。
    #[test]
    fn 每个迁移文件都必须在MIGRATIONS中注册() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("data")
            .join("migrations");
        let mut files: Vec<(i64, String)> = Vec::new();
        for e in std::fs::read_dir(&dir).expect("读不到 migrations 目录") {
            let p = e.expect("目录项读取失败").path();
            if p.extension().and_then(|s| s.to_str()) != Some("sql") {
                continue;
            }
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_string();
            let num = stem.split('_').next().unwrap_or("");
            let v: i64 = num.parse().unwrap_or_else(|_| {
                panic!("迁移文件名必须形如 NNNN_name.sql，实际: {}", stem)
            });
            files.push((v, stem));
        }
        assert!(!files.is_empty(), "migrations/ 里一个 .sql 都没有？");
        files.sort();

        let mut missing = Vec::new();
        for (v, name) in &files {
            if !MIGRATIONS
                .iter()
                .any(|m| m.version == *v && m.name == name.as_str())
            {
                missing.push(format!("v{} ({})", v, name));
            }
        }
        assert!(
            missing.is_empty(),
            "以下迁移文件存在于 migrations/ 却**没有注册进 MIGRATIONS**——\n\
             它们建的表在运行时永远不会被创建，相关面板一调就是 `no such table`：\n  {}\n\
             → 修法：在 MIGRATIONS 数组末尾追加对应条目（版本号接着往下排）。",
            missing.join("\n  ")
        );
        assert_eq!(
            files.len(),
            MIGRATIONS.len(),
            "migrations/ 有 {} 个 .sql，MIGRATIONS 只有 {} 条——数量必须一一对应",
            files.len(),
            MIGRATIONS.len()
        );
    }

    /// ★ v4.140.0 回归守卫：**迁移阶段只建表/改列，绝不往 seed 的业务数据表灌行**。
    ///
    /// 事故背景（v4.139.0，真库侥幸没坏、全新库却坏了）：把 wowf 内容批次错放进迁移 0063，
    /// 在 `games` 表还空时 `INSERT OR IGNORE INTO games` 抢到 id=1，把 seed_accounts.sql
    /// 后续 21 款游戏的自增 id 整体挤后一位；而 seed_ms_tli / seed_aion2g 脚本硬编码了
    /// game_id=3/6/14，于是模板挂到错的游戏上（冒险岛只剩 2 条、火炬之光只剩 3 条）。
    /// 同时那 7 条 `guide_entries` 让 `is_empty("guide_entries")` 判否，整批基线攻略
    /// （30+ 条）被静默跳过 —— 界面一片空白且不报任何错。
    ///
    /// 本守卫在「只跑迁移、不跑 seed」的库上直接断言这些表为空。这样以后谁再往迁移里
    /// 塞任何一行种子数据，都会在 CI 当场判红，而不是等新装机用户才发现。
    #[test]
    fn 迁移阶段不得污染seed门控表() {
        let c = Connection::open_in_memory().unwrap();
        for m in MIGRATIONS {
            c.execute_batch(m.sql)
                .unwrap_or_else(|e| panic!("执行迁移 {} 失败: {}", m.name, e));
        }
        // 这些表全部由 seed() 灌入；其中 guide_entries / game_updates / cost_items /
        // announcement_sources / market_sources 更是 is_empty 门控的——迁移阶段一旦非空，
        // 门控就会把整批基线种子静默吃掉。games / task_templates 非空则会打乱自增 id
        // 或让硬编码 game_id 的种子挂错游戏。
        for t in [
            "games",
            "task_templates",
            "guide_entries",
            "game_updates",
            "cost_items",
            "announcement_sources",
            "market_sources",
        ] {
            let n: i64 = c
                .query_row(&format!("SELECT COUNT(*) FROM {}", t), [], |r| r.get(0))
                .unwrap_or_else(|e| panic!("迁移阶段查不出 {} 的行数（表建漏了？）: {}", t, e));
            assert_eq!(
                n, 0,
                "迁移阶段结束后 {} 已有 {} 行 —— **迁移只允许建表/改列，业务数据必须放 seed()**。\n\
                 典型后果：games 自增 id 被抢（硬编码 game_id 的种子挂错游戏）、\n\
                 is_empty 门控被毒化（整批基线攻略/更新记录被静默跳过，且不报错）。",
                t, n
            );
        }
    }

    /// 守卫 2：把库停在任意历史版本，再跑一次 `run()`，必须补齐所有表。
    /// 这就是**用户老库的升级路径**（他们的库正停在 v22）。
    #[test]
    fn 任意历史版本的库跑一次run都能补齐所有表() {
        let want = declared_tables();
        assert!(want.len() > 30, "只抽到 {} 张表，SQL 抽取可能失效", want.len());
        let total = MIGRATIONS.len() as i64;

        for upto in 1..=total {
            let c = Connection::open_in_memory().unwrap();
            c.execute_batch(
                "CREATE TABLE IF NOT EXISTS schema_migrations (
                    version    INTEGER PRIMARY KEY,
                    name       TEXT NOT NULL,
                    applied_at INTEGER NOT NULL)",
            )
            .unwrap();
            for m in MIGRATIONS.iter().filter(|m| m.version <= upto) {
                c.execute_batch(m.sql)
                    .unwrap_or_else(|e| panic!("停在 v{} 时执行 {} 失败: {}", upto, m.name, e));
                c.execute(
                    "INSERT OR REPLACE INTO schema_migrations (version, name, applied_at)
                     VALUES (?1, ?2, ?3)",
                    rusqlite::params![m.version, m.name, 0i64],
                )
                .unwrap();
            }

            run(&c).unwrap_or_else(|e| panic!("从 v{} 升级到最新失败: {}", upto, e));

            let have = actual_tables(&c);
            let miss: Vec<&String> = want.iter().filter(|t| !have.contains(*t)).collect();
            assert!(
                miss.is_empty(),
                "库停在 v{}，跑完 run() 后仍缺表: {:?}\n\
                 → 典型原因：某个迁移文件没注册进 MIGRATIONS（本项目已发生过一次）。",
                upto,
                miss
            );

            let applied: i64 = c
                .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
                .unwrap();
            assert_eq!(
                applied, total,
                "从 v{} 升级后 schema_migrations 应有 {} 条，实际 {}",
                upto, total, applied
            );
        }
    }

    /// 守卫 2b：把根因**点名钉死**。
    /// 用户真实库当前停在 v22，缺的正是这三张；单独断言一次，失败信息比上面那条直白得多。
    #[test]
    fn v22老库升级后roi与路线三张表必须存在() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at INTEGER NOT NULL)",
        )
        .unwrap();
        for m in MIGRATIONS.iter().filter(|m| m.version <= 22) {
            c.execute_batch(m.sql).unwrap();
            c.execute(
                "INSERT OR REPLACE INTO schema_migrations (version, name, applied_at)
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![m.version, m.name, 0i64],
            )
            .unwrap();
        }
        let before = actual_tables(&c);
        for t in ["roi_baseline", "route_nodes", "route_edges"] {
            assert!(!before.contains(t), "前提不成立：v22 不该有 {}", t);
        }

        run(&c).unwrap();

        let after = actual_tables(&c);
        for t in ["roi_baseline", "route_nodes", "route_edges"] {
            assert!(
                after.contains(t),
                "v22 老库升级后仍缺 {} —— 0023_roi/0024_route 没生效（漏注册？）",
                t
            );
            // 「表存在」还不够：面板真正要读的是行，能查才算通。
            let n: i64 = c
                .query_row(&format!("SELECT COUNT(*) FROM {}", t), [], |r| r.get(0))
                .unwrap_or_else(|e| panic!("{} 存在但查不动: {}", t, e));
            assert!(n >= 0);
        }
    }

    /// 守卫 3：全仓（Rust 里的 SQL 字面量 + scripts/*.sql + seed 门控表名）
    /// 引用到的每一张表，跑完 `run()` 之后都必须真实存在。
    ///
    /// 这等价于"把 no such table 静态地全部提前引爆"，不依赖界面实机点击。
    #[test]
    fn 全仓sql引用的表在run之后都真实存在() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let have = actual_tables(&c);

        // 允许出现的非表标识：upsert 的 `DO UPDATE SET`、迁移器自建的元数据表；
        // 另外 `sqlite_%` 前缀一律放行——那是 SQLite 内置表（sqlite_master /
        // sqlite_sequence / sqlite_temp_master），不是本项目的迁移该建的。
        const 非表标识: &[&str] = &["set", "values", "if", "schema_migrations"];

        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut files: Vec<PathBuf> = Vec::new();
        collect_files(&root.join("src"), &["rs"], &mut files);
        collect_files(&root.join("..").join("scripts"), &["sql"], &mut files);
        assert!(
            files.len() > 50,
            "只扫到 {} 个文件，路径判定可能失效（期望覆盖 src/**.rs + scripts/*.sql）",
            files.len()
        );

        // ★ 必须跳过 SQLite 的**冲突解决子句**（`UPDATE OR IGNORE` / `INSERT OR REPLACE` …），
        //   否则会把 `OR` 当成表名。v3.3.0 的 SPLIT_COMPLETION_FIXUP 里写了
        //   `UPDATE OR IGNORE task_completions`，当场把这条守卫踩红。
        //   那次是**守卫对了、不是 SQL 错了** —— 正确做法是修正则，不是往白名单里塞 `or`
        //   （塞进去会让所有 `UPDATE OR XXX` 的第一个词都被跳过，将来真出错就看不见了）。
        let re_ref = regex::Regex::new(
            r"(?i)\b(?:FROM|JOIN|INTO|UPDATE)(?:[ \t\r\n]+OR[ \t\r\n]+(?:IGNORE|REPLACE|ROLLBACK|ABORT|FAIL))?[ \t\r\n]+([A-Za-z_][A-Za-z0-9_]*)",
        )
        .unwrap();
        // seed 的 is_empty 门控：表名是参数传进去的，上面的正则抓不到，单独抓
        let re_gate =
            regex::Regex::new(r#"is_empty\(\s*conn\s*,\s*"([A-Za-z_][A-Za-z0-9_]*)"\s*\)"#).unwrap();

        let mut bad: BTreeSet<String> = BTreeSet::new();
        let mut checked = 0usize;
        for f in &files {
            let raw = std::fs::read_to_string(f).unwrap_or_default();
            let txt = strip_line_comments(&raw);
            for cap in re_ref.captures_iter(&txt).chain(re_gate.captures_iter(&txt)) {
                checked += 1;
                let n = cap[1].to_string();
                if 非表标识.contains(&n.to_lowercase().as_str()) || n.starts_with("sqlite_") {
                    continue;
                }
                if !have.contains(&n) {
                    bad.insert(n);
                }
            }
        }
        assert!(checked > 200, "只解析出 {} 处表引用，正则可能失效", checked);
        assert!(
            bad.is_empty(),
            "以下表在 SQL 里被引用，但迁移跑完并不存在（调它必然 `no such table`）:\n  {}\n\
             → 若是新表：把建表 SQL 放进 migrations/ 并**同步注册进 MIGRATIONS**；\n\
             → 若确实是 upsert 关键字 / CTE 名：加进本测试的「非表标识」白名单。",
            bad.iter().cloned().collect::<Vec<_>>().join("\n  ")
        );
    }

    /// 守卫 4：实机钩子——拿**用户真实库的副本**跑一次升级。
    ///
    /// CI / 无该文件时自动跳过（不设 `BRICKDECK_REAL_DB` 即空跑通过）。
    /// 用法：
    ///   `BRICKDECK_REAL_DB=%LOCALAPPDATA%\com.brickdeck.app\brickdeck.db cargo test --lib 实机`
    ///
    /// ★ 只操作副本，绝不碰用户原库；连 `-wal`/`-shm` 一起复制，
    ///   否则未落盘的事务会丢，验证结果就不代表真实状态了。
    #[test]
    fn 实机真实库副本可升级且不丢数据() {
        let Ok(src) = std::env::var("BRICKDECK_REAL_DB") else {
            return; // 未指定真实库 → 跳过
        };
        let src = PathBuf::from(src);
        if !src.exists() {
            eprintln!("[跳过] 真实库不存在: {}", src.display());
            return;
        }

        let tmp = std::env::temp_dir().join(format!(
            "brickdeck-realtest-{}-{}.db",
            std::process::id(),
            chrono::Utc::now().timestamp_millis()
        ));
        std::fs::copy(&src, &tmp).expect("复制真实库失败");
        for ext in ["-wal", "-shm"] {
            let from = PathBuf::from(format!("{}{}", src.display(), ext));
            if from.exists() {
                let _ = std::fs::copy(&from, PathBuf::from(format!("{}{}", tmp.display(), ext)));
            }
        }

        let c = Connection::open(&tmp).unwrap();
        let before = actual_tables(&c);
        let n_before: i64 = c
            .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
            .unwrap();

        run(&c).expect("真实库升级失败");

        let after = actual_tables(&c);
        let n_after: i64 = c
            .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
            .unwrap();

        let lost: Vec<String> = before.difference(&after).cloned().collect();
        assert!(lost.is_empty(), "升级后丢了表: {:?}", lost);
        assert_eq!(n_before, n_after, "升级不该改动 accounts 行数（用户数据）");

        // 用户真实库升级后，业务面板要读的三张表必须全部可查
        for t in ["roi_baseline", "route_nodes", "route_edges"] {
            assert!(after.contains(t), "升级后仍缺 {} —— 迁移没生效", t);
            let n: i64 = c
                .query_row(&format!("SELECT COUNT(*) FROM {}", t), [], |r| r.get(0))
                .unwrap_or_else(|e| panic!("{} 查不动: {}", t, e));
            eprintln!("[实机] {} 行数 = {}", t, n);
        }
        eprintln!(
            "[实机] {} 升级 OK：表 {} → {}，accounts {} 行未变",
            src.display(),
            before.len(),
            after.len(),
            n_after
        );

        // ★ v4.3.0：真实库上专门验一次「周期重置是否真的配置上了」。
        //   这一条是用户报的"任务清单加载不出来"背后更深的坑：
        //   规则种子原先写在 migration 里（`INSERT ... SELECT ... FROM games`），
        //   而 games 是 seed 阶段才有的 —— 于是每次启动都静默插入 0 行，
        //   重置永远按自然日 00:00 走，界面却写着"每日 06:00 重置"。
        let rules: i64 = c
            .query_row("SELECT COUNT(*) FROM cycle_reset_rules", [], |r| r.get(0))
            .unwrap();
        let reset_at: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE reset_at IS NOT NULL AND reset_at <> ''",
                [],
                |r| r.get(0),
            )
            .unwrap();
        eprintln!("[实机] cycle_reset_rules = {} 行，模板 reset_at 非空 = {} 条", rules, reset_at);
        assert!(
            rules > 0,
            "真实库升级后 cycle_reset_rules 仍是 0 行 → 周期重置从未生效。\n\
             检查 scripts/seed_cycle_reset.sql 是否还在 seed 阶段被执行（不能搬回 migration）。"
        );

        // ★ v4.12.3：确认「来源诚实性」修正真的在**老库**上生效。
        //   为什么必须单独验：这条事件的基线种子是 `INSERT OR IGNORE`（按 uuid 去重），
        //   对**已经存在这个 uuid 的库**静默无效 —— 老库里它会一直显示旧名称 +
        //   粉丝站来源，而界面上标着 confirmed。修正走的是新配的幂等 UPDATE
        //   （scripts/seed_fix_20260926_poe2_event.sql，注册为 SEED_FIX_POE2_EVENT）。
        //   这里直接验**结果**，而不是验脚本有没有被执行。
        let (ev_name, ev_url): (String, String) = c
            .query_row(
                "SELECT name, source_url FROM game_events WHERE uuid='ev-poe2-season-end-050'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("真实库里查不到 ev-poe2-season-end-050 —— 老库不该缺这条事件");
        eprintln!("[实机] PoE2 事件自愈后 = 「{}」/ {}", ev_name, ev_url);
        assert!(
            !ev_name.contains("0.5.0"),
            "老库的 PoE2 事件名没被修正（仍含旧赛季号 0.5.0）：「{}」—— SEED_FIX_POE2_EVENT 没生效",
            ev_name
        );
        assert!(
            ev_url.contains("pathofexile.com"),
            "老库的 PoE2 事件来源没换成官方链接（仍是 {}）—— SEED_FIX_POE2_EVENT 没生效",
            ev_url
        );

        // 升级不该把用户已经打过的卡"打回未完成"：
        // rekey 只在规则导致键变化时改，这里要求键的集合不含空值、条数不变。
        let (n_comp, n_null_key): (i64, i64) = (
            c.query_row("SELECT COUNT(*) FROM task_completions", [], |r| r.get(0))
                .unwrap(),
            c.query_row(
                "SELECT COUNT(*) FROM task_completions WHERE cycle_key IS NULL OR cycle_key = ''",
                [],
                |r| r.get(0),
            )
            .unwrap(),
        );
        eprintln!("[实机] task_completions = {} 条（空键 {} 条）", n_comp, n_null_key);
        assert_eq!(n_null_key, 0, "重算周期键后出现了空键 —— 会把打卡记录变成永远读不到");

        // ★ 真实库上也不能出现「模板声称了重置点、库里却没有规则」。
        //   内存库跑通不代表真库跑通 —— 真库有用户自建模板、有历史迁移残留。
        let lying: Vec<String> = c
            .prepare(
                "SELECT DISTINCT g.code || ' / ' || t.cycle FROM task_templates t
                   JOIN games g ON g.id = t.game_id
                  WHERE t.archived_at IS NULL
                    AND t.reset_at IS NOT NULL AND t.reset_at <> ''
                    AND NOT EXISTS (SELECT 1 FROM cycle_reset_rules r
                                     WHERE r.game_id = t.game_id AND r.cycle = t.cycle AND r.enabled = 1)",
            )
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(
            lying.is_empty(),
            "真实库里这些「游戏/周期」写了 reset_at 却没有启用规则（界面会说谎）: {:?}",
            lying
        );
        eprintln!("[实机] reset_at 与规则一致性 OK（{} 条非空 reset_at 全部有对应规则）", reset_at);

        // ★ 顺手在**真实数据**上跑一遍新命令（net_trend）：这是"面板可用"最接近的
        //   替代验证 —— 没有 GUI 也能确认 SQL 在真库上跑得通、数出得来。
        //   断言只要求"不报错"，具体数值随用户数据变化，不该写死。
        let t = crate::core::trend::net_trend(&c, None, 30).expect("net_trend 在真实库上失败");
        eprintln!(
            "[实机] net_trend 近 30 天：有记录 {} 天（窗口 {} 天），收益 {} 分、成本 {} 分、净 {} 分；\
             基线 {} 分（已设={}），回本日 {:?}，进度 {:.1}%",
            t.days,
            t.window_days,
            t.total_revenue_cents,
            t.total_cost_cents,
            t.total_net_cents,
            t.payback.baseline_cents,
            t.payback.has_baseline,
            t.payback.payback_date,
            t.payback.progress_pct
        );
        assert_eq!(
            t.points.last().map(|p| p.cum_net_cents).unwrap_or(0),
            t.total_net_cents,
            "最后一点的累计净收益必须等于合计"
        );

        for f in [&tmp, &PathBuf::from(format!("{}-wal", tmp.display())), &PathBuf::from(format!("{}-shm", tmp.display()))] {
            let _ = std::fs::remove_file(f);
        }
    }

    /// 守卫 5：seed 之后「周期重置规则」必须真的有行。
    ///
    /// ★ 这是 v4.3.0 修的「周期重置从不生效」的根因：
    ///   规则原先写在 0003/0014 迁移里，SQL 形如
    ///   `INSERT OR IGNORE ... SELECT ... FROM games WHERE code='dnf'`，
    ///   而 `games` 是 seed 阶段才播种的、seed 又跑在迁移**之后** —— 于是每次都
    ///   **静默插入 0 行**（不报错、迁移照样标记已应用），用户永远等不到自动重置。
    ///   → 种子已迁到 `scripts/seed_cycle_reset.sql`（seed 阶段执行）。本用例锁死它。
    #[test]
    fn seed之后周期重置规则必须有行() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM cycle_reset_rules", [], |r| r.get(0))
            .unwrap();
        assert!(
            n >= 6,
            "seed 之后 cycle_reset_rules 只有 {} 行（期望 ≥6）\n\
             → 典型原因：种子又写回了 migration（`INSERT ... SELECT ... FROM games`），\n\
               migration 跑的时候 games 还是空的，于是静默插入 0 行。\n\
             → 正确位置：scripts/seed_cycle_reset.sql（seed 阶段，games 已就绪）。",
            n
        );

        // ★「界面在说谎」反向守卫：**声称了重置点，就必须真的生效**。
        //   模板里写了 reset_at（官方/估算的重置时刻），但库里没有对应规则
        //   → 代码会退回自然日 00:00，界面却显示"每日 06:00 重置" = 说谎。
        //
        //   反过来（模板 reset_at IS NULL 且没有规则）是**诚实**的：
        //   重置点未确认时就按自然日算，这也是项目纪律要求的"禁止硬编码未确认值"。
        let lying: Vec<String> = c
            .prepare(
                "SELECT DISTINCT g.code || ' / ' || t.cycle FROM task_templates t
                   JOIN games g ON g.id = t.game_id
                  WHERE t.archived_at IS NULL
                    AND t.reset_at IS NOT NULL AND t.reset_at <> ''
                    AND NOT EXISTS (SELECT 1 FROM cycle_reset_rules r
                                     WHERE r.game_id = t.game_id AND r.cycle = t.cycle AND r.enabled = 1)",
            )
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(
            lying.is_empty(),
            "以下「游戏/周期」在模板里写了 reset_at，但库里没有启用中的规则（界面会说谎）: {:?}\n\
             → 在 scripts/seed_cycle_reset.sql 补规则，或把模板的 reset_at 置回 NULL（未确认就不许声称）。",
            lying
        );

        // 已有规则的游戏：至少 dnf / zsx / mhxy 三家的 daily 必须都在，
        // 这三家的重置点是已确认的官方时间，丢了就是回归。
        for code in ["dnf", "zsx", "mhxy"] {
            let has: bool = c
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM cycle_reset_rules r
                                      JOIN games g ON g.id = r.game_id
                                     WHERE g.code = ?1 AND r.cycle = 'daily' AND r.enabled = 1)",
                    [code],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(has, "{} 的 daily 重置规则丢了 —— seed 又被静默吞了", code);
        }
    }

    /// ★ v4.147.0 守卫：批量 rekey 与「逐行调用 cycle_key_for」必须逐字节同键。
    ///
    /// 为什么要钉死：本版把 rekey 从「每行 3 次查询 + 逐条 autocommit」重构成
    /// 「预加载 + cycle_key_at 纯函数 + 单事务」。若两条路径口径漂移（多规则选取、
    /// 账号级任务、缺失模板），现象是「改一次周期规则，历史打卡凭空消失」——
    /// 本项目最忌讳的静默数据丢失。此守卫在混合场景（单规则日 + 多规则周 +
    /// 账号级 + 孤儿记录）上把两条路径的结果对齐。
    #[test]
    fn 批量rekey与逐行cycle_key_for结果一致() {
        use crate::core::completion::{cycle_key_for, completed_for_templates};
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE task_templates (id INTEGER PRIMARY KEY, game_id INTEGER, cycle TEXT, archived_at TEXT);
             CREATE TABLE cycle_reset_rules (id INTEGER PRIMARY KEY, game_id INTEGER, cycle TEXT,
                reset_time TEXT, reset_weekday INTEGER, reset_day INTEGER, enabled INTEGER);
             CREATE TABLE task_completions (id INTEGER PRIMARY KEY, uuid TEXT UNIQUE, template_id INTEGER,
                account_id INTEGER, character_id INTEGER, cycle_key TEXT, completed_at INTEGER,
                fill_source TEXT, fill_confidence TEXT, is_draft INTEGER, outputs_json TEXT, created_at INTEGER);",
        )
        .unwrap();
        // 模板 1/2：同游戏 daily / weekly；模板 3：账号级 daily
        c.execute_batch(
            "INSERT INTO task_templates VALUES (1,9001,'daily',NULL),(2,9001,'weekly',NULL),(3,9001,'daily',NULL);
             INSERT INTO cycle_reset_rules VALUES
                (1,9001,'daily','06:00',NULL,NULL,1),
                (2,9001,'weekly','04:00',4,NULL,1),
                (3,9001,'weekly','10:00',1,NULL,1);",
        )
        .unwrap();
        // 2026-09-24 05:00（周四）：daily 旧键故意写错为日历键；weekly 写错；账号级写错
        // 用 prepare 带参插入（execute_batch 不支持绑定参数）
        let ms = 1_784_000_000_000i64;
        {
            let mut st = c.prepare(
                "INSERT INTO task_completions VALUES (?1,?2,?3,?4,?5,?6,?7,'manual','unknown',0,'[]',?7)",
            ).unwrap();
            for (id, uuid, tpl, ch, key) in [
                (1i64, "x1", 1i64, Some(901i64), "WRONG-D"),
                (2, "x2", 2, Some(901), "WRONG-W"),
                (3, "x3", 3, None, "WRONG-A"),
                (4, "x4", 999, Some(901), "ORPHAN"),
            ] {
                st.execute(rusqlite::params![id, uuid, tpl, 801i64, ch, key, ms]).unwrap();
            }
        }

        rekey_completions_to_rules(&c).unwrap();

        // 逐行真源算期望键，逐条比对库里的实际键
        for (id, tpl) in [(1i64, 1i64), (2, 2), (3, 3)] {
            let exp = cycle_key_for(&c, 9001, if tpl == 2 { "weekly" } else { "daily" }, ms);
            let got: String = c.query_row("SELECT cycle_key FROM task_completions WHERE id=?1", [id], |r| r.get(0)).unwrap();
            assert_eq!(got, exp, "id={} 批量 rekey 键与逐行真源不一致", id);
        }
        // 孤儿记录（模板已删）必须原样不动
        let orphan: String = c.query_row("SELECT cycle_key FROM task_completions WHERE id=4", [], |r| r.get(0)).unwrap();
        assert_eq!(orphan, "ORPHAN", "模板缺失的记录不许被改动");

        // completed_for_templates 与 is_completed 逐项同口径（角色级 + 账号级）。
        // ⚠️ 完成判定用 now 算当前周期键（与生产一致），历史 09-24 的记录不会命中；
        //    所以另插三条「当前周期」记录：cycle_key 用生产同源的 cycle_key_for(now) 现算。
        let now = crate::core::checklist::now_ms();
        let cur_keys = [
            cycle_key_for(&c, 9001, "daily", now),
            cycle_key_for(&c, 9001, "weekly", now),
            cycle_key_for(&c, 9001, "daily", now),
        ];
        {
            let mut st = c.prepare(
                "INSERT INTO task_completions VALUES (?1,?2,?3,?4,?5,?6,?7,'manual','unknown',0,'[]',?7)",
            ).unwrap();
            for (i, (uuid, tpl, ch, key)) in [
                ("cur1", 1i64, Some(901i64), cur_keys[0].as_str()),
                ("cur2", 2, Some(901), cur_keys[1].as_str()),
                ("cur3", 3, None, cur_keys[2].as_str()),
            ].into_iter().enumerate() {
                st.execute(rusqlite::params![
                    10 + i as i64, uuid, tpl, 801i64, ch, key, now
                ]).unwrap();
            }
        }
        let flags = completed_for_templates(
            &c, 9001, 801,
            &[1, 2, 3],
            &["daily".into(), "weekly".into(), "daily".into()],
            &[Some(901), Some(901), None],
        ).unwrap();
        assert_eq!(flags, vec![true, true, true], "批量完成判定必须认出三条当前周期记录");
        // 换一个没打过卡的角色 → 只有账号级任务仍为 true
        let flags2 = completed_for_templates(
            &c, 9001, 801,
            &[1, 2, 3],
            &["daily".into(), "weekly".into(), "daily".into()],
            &[Some(9999), Some(9999), None],
        ).unwrap();
        assert_eq!(flags2, vec![false, false, true], "账号级任务按账号记，换角色也应已完成");
    }

    /// ★ v4.12.3 新增守卫：`confidence='confirmed'` 的事件，来源必须真的撑得住这个等级。
    ///
    /// 为什么需要：
    ///   事件倒计时会把事件当「准信」摆给用户看（还带 14/7/3 天清仓提醒）。
    ///   而本项目对 `confidence` 的定义是 **confirmed 只给「官方公告」或「用户本人实测」**。
    ///   实测发现 PoE2 赛季事件标着 `confirmed`，来源却是粉丝站 `seasontimer.live` ——
    ///   这就是「界面在说谎」家族：等级说"官方确认"，来源却是个第三方站。
    ///
    /// 变异验证：把 `scripts/seed_cycle_reset.sql` 里的 source_url 换回
    ///   `https://seasontimer.live/poe2` → 本用例必红。
    #[test]
    fn confirmed事件必须给得出官方来源() {
        /// 本项目认定的官方域名（**只增不改**；要加先确认域名确属该游戏官方）。
        const OFFICIAL_DOMAINS: &[&str] = &[
            "pathofexile.com",
            "zxsj.wanmei.com",
            "wanmei.com",
            "dnf.qq.com",
            // ★ v4.50.0 联网核实新增。**只列精确子域，不加 `163.com` 这种大基域** ——
            //   守卫用 `host.ends_with(".163.com")` 匹配，加基域等于放行网易所有子站
            //   （门户、邮箱、云音乐…），那就不是"官方口径"而是"网易旗下"。
            //   依据：xyq.163.com=梦幻西游官方公告页、xy2.163.com=大话西游2官方公告页、
            //   tx3.163.com=天下3官网新闻。
            "xyq.163.com",
            "xy2.163.com",
            "tx3.163.com",
            // 暴雪 WoW 官方新闻页 / 西山居剑网3官网公告页
            "worldofwarcraft.blizzard.com",
            "jx3.xoyo.com",
            // ★ v4.60.x 联网核实新增（2026-10-10 逐条核实）。
            //   原则不变：**只列发行商自有域名或该游戏的精确官方 host，不放行大基域**。
            //   nc.com = NCSoft 全球官方新闻（AION 2 全球版上线公告来源）；
            //   torchlight.xd.cn = 心动网络《火炬之光：无限》官网；
            //   aion2.sdo.com = 盛趣《永恒之塔2》国服官网；
            //   n.163.com = 网易《逆水寒》端游官网（精确子域，不是 163.com 基域）；
            //   wow.blizzard.cn = 《魔兽世界》国服官网；
            //   news.blizzard.com = 暴雪官方新闻（Diablo IV）；
            //   www.nexon.com = Nexon《冒险岛》国际服 GMS 官方新闻（仅此 host，不列 nexon.com 基域）。
            "nc.com",
            "torchlight.xd.cn",
            "aion2.sdo.com",
            "n.163.com",
            "wow.blizzard.cn",
            "news.blizzard.com",
            "www.nexon.com",
            // ★ 2026-10-13 新增：poe.qq.com = 腾讯《流放之路》国服官网（PoE2 国服转免
            //   12-18 定档公告的官方载体：官网站内聚合的官方号视频）。
            //   与 dnf.qq.com 同形状 —— 只列精确官方 host，**不放行 qq.com 基域**。
            "poe.qq.com",
        ];

        /// 取 URL 的 host 并小写化；解析不出来时返回空串（空串必然判失败）。
        fn host_of(u: &str) -> String {
            let after_scheme = u.split("//").nth(1).unwrap_or(u);
            let authority = after_scheme.split('/').next().unwrap_or("");
            let no_userinfo = authority.rsplit('@').next().unwrap_or(authority);
            no_userinfo
                .split(':')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        }

        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        let total: i64 = c
            .query_row("SELECT COUNT(*) FROM game_events", [], |r| r.get(0))
            .unwrap();
        assert!(
            total >= 1,
            "seed 之后 game_events 一行都没有 —— 赛季事件又被静默吞了"
        );

        let rows: Vec<(String, String, String)> = c
            .prepare(
                "SELECT uuid, name, COALESCE(source_url,'') FROM game_events
                  WHERE confidence = 'confirmed'",
            )
            .unwrap()
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();

        let mut bad: Vec<String> = Vec::new();
        for (uuid, name, url) in &rows {
            let h = host_of(url);
            let ok = OFFICIAL_DOMAINS
                .iter()
                .any(|d| h == *d || h.ends_with(&format!(".{}", d)));
            if !ok {
                let shown_host = if h.is_empty() {
                    "<解析不出>".to_string()
                } else {
                    h.clone()
                };
                let shown_url = if url.trim().is_empty() {
                    "<空>".to_string()
                } else {
                    url.clone()
                };
                bad.push(format!(
                    "{}（{}）来源 host = {}，完整 URL = {}",
                    name, uuid, shown_host, shown_url
                ));
            }
        }

        assert!(
            bad.is_empty(),
            "以下事件标了 confidence='confirmed'，但来源不是官方域名（界面会说谎）:\n  {}\n\
             → confirmed 只许给「官方公告」或「用户本人实测」。\n\
               来源站撑不住就降级为 estimate / unconfirmed，并同步改 confidence ——\n\
               别让倒计时用「官方确认」的语气，去讲一个第三方站的说法。\n\
             → 若确实是新官方域名，加进本用例的 OFFICIAL_DOMAINS 白名单。",
            bad.join("\n  ")
        );
    }

    #[test]
    fn migration版本号连续且唯一() {
        let mut vs: Vec<i64> = MIGRATIONS.iter().map(|m| m.version).collect();
        let n = vs.len();
        vs.sort();
        vs.dedup();
        assert_eq!(vs.len(), n, "版本号有重复");
        assert_eq!(vs.first(), Some(&1));
        assert_eq!(vs.last(), Some(&(n as i64)), "版本号必须连续 1..N");
    }

    #[test]
    fn 每条migration都有SQL内容() {
        for m in MIGRATIONS {
            assert!(!m.sql.trim().is_empty(), "{} 的 SQL 是空的", m.name);
        }
    }

    #[test]
    fn 所有建表语句都是幂等的() {
        // ★ 这是"窗口一闪就没"的根因，必须锁死：
        //   任何裸 CREATE TABLE / INDEX / UNIQUE INDEX 都会在第二次启动时炸掉整个应用。
        //
        //   注意：必须覆盖 CREATE UNIQUE INDEX 这个变体——
        //   上一轮只查了 CREATE TABLE 和 CREATE INDEX，漏了 UNIQUE，
        //   结果 idx_completion_unique 还是让第二次执行崩了。
        for m in MIGRATIONS {
            for line in m.sql.lines() {
                let u = line.to_uppercase();
                let is_create = u.contains("CREATE TABLE")
                    || u.contains("CREATE INDEX")
                    || u.contains("CREATE UNIQUE INDEX");
                if is_create {
                    assert!(
                        u.contains("IF NOT EXISTS"),
                        "{} 中有裸 CREATE 语句（第二次启动会崩溃）:\n{}",
                        m.name,
                        line.trim()
                    );
                }
            }
        }
    }

    #[test]
    fn seed脚本路径存在() {
        // include_str! 是编译期内嵌，路径写错会编译失败。
        // 这里验证六个 seed 都非空——防止有人误改成空文件
        for (name, sql) in [
            ("seed_accounts", SEED_ACCOUNTS),
            ("seed_finance", SEED_FINANCE),
            ("seed_announcement", SEED_ANNOUNCEMENT),
            ("seed_version", SEED_VERSION),
            ("seed_zsx_characters", SEED_ZSX_CHARS),
            ("seed_task_templates", SEED_TASK_TPL),
            ("seed_devlog_todos", SEED_DEVTODO),
            ("seed_devlog_pitfalls", SEED_DEVPIT),
            ("seed_guides", SEED_GUIDE),
            ("seed_game_updates", SEED_GAME_UPDATES),
            ("seed_market_sources", SEED_MARKET),
            ("seed_cycle_reset", SEED_CYCLE_RESET),
            ("seed_announcement_v4741", SEED_ANNOUNCEMENT_V4741),
            ("seed_announcement_zsx_v4790", SEED_ANNOUNCEMENT_ZSX_V4790),
            ("seed_cycle_reset_zsx_s4_v4810", SEED_CYCLE_RESET_ZSX_S4_V4810),
            ("seed_announce_p11_a_20261018", SEED_ANNOUNCE_P11_A_20261018),
            ("seed_announce_p11_b_20261018", SEED_ANNOUNCE_P11_B_20261018),
            ("seed_announce_p11_c_20261018", SEED_ANNOUNCE_P11_C_20261018),
            ("seed_fix_links_v4894", SEED_FIX_LINKS_V4894),
            ("seed_brick_profiles", SEED_BRICK_PROFILES),
        ] {
            assert!(!sql.trim().is_empty(), "{} 是空的", name);
        }
    }

    #[test]
    fn 不再依赖文件系统路径() {
        // 源码里不得再出现 migrations 的相对目录常量
        let src = include_str!("migrate.rs");
        // ★ 用 concat! 拼出来，避免这个常量名本身出现在源码里，
        //   否则 include_str! 会把测试自己的字符串也算进去，误判为"还在用"。
        let banned = concat!("MIGRATIONS_", "DIR");
        assert!(
            !src.contains(banned),
            "不得再用该迁移目录的相对路径常量——工作目录一变就找不到，会回退到无条件全量执行"
        );
    }

    #[test]
    fn 种子的耗时字段必须存成整数() {
        // ★ duration_estimate_min 列声明为 INTEGER，但 SQLite 的列亲和性只做**无损**转换：
        //   写 0.5 进去会原样存成 REAL。Rust 侧读的是 `r.get::<_, Option<i64>>()`，
        //   拿到 REAL 会直接返回 InvalidColumnType —— 整个任务列表查询失败、界面空白。
        //   dnf.json 的「飘渺殿记录室 0.5 分钟」就是踩在这个坑上，
        //   生成器现在统一取整，这条测试负责别让它改回去。
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let bad: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE duration_estimate_min IS NOT NULL
                    AND typeof(duration_estimate_min) <> 'integer'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            bad, 0,
            "有 {} 条模板的耗时不是整数，读出来会抛 InvalidColumnType",
            bad
        );
    }

    /// 守卫：app_versions 的三段数值列必须与 version 串一致
    ///
    /// ★ 起因是真缺陷，不是假想：seed_version.sql 里 4.90.0~4.98.0 共 10 行的
    ///   major 列被写成 **10**（应为 4）。任何 `ORDER BY major DESC, minor DESC`
    ///   取「最新版本」的查询都会被它带偏 —— 今天 4.98.0 恰好是最新所以结果碰巧对，
    ///   发到 4.99 / 4.100 就会算错（设置页「检查更新」会显示错的版本）。
    ///   已修：① 种子源文件改对；② 迁移 0054 从 version 串回填已装机的老库。
    ///   本守卫负责别让它再改回去 —— 光靠眼看种子文件，10 行错值根本看不出来。
    #[test]
    fn 版本表三段数值必须与版本串一致() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let mut stmt = c
            .prepare("SELECT version, major, minor, patch FROM app_versions")
            .unwrap();
        let rows: Vec<(String, i64, i64, i64)> = stmt
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap()
            .map(|x| x.unwrap())
            .collect();

        assert!(!rows.is_empty(), "版本表不该为空（种子没灌进去？）");
        for (v, mj, mn, p) in &rows {
            let parts: Vec<&str> = v.split('.').collect();
            // 只校验纯 x.y.z；带后缀的版本号不猜，跳过（迁移 0054 同样只认这种）
            if parts.len() != 3 || parts.iter().any(|s| !s.chars().all(|ch| ch.is_ascii_digit())) {
                continue;
            }
            let want: (i64, i64, i64) =
                (parts[0].parse().unwrap(), parts[1].parse().unwrap(), parts[2].parse().unwrap());
            assert_eq!(
                (*mj, *mn, *p), want,
                "版本 {} 的三段数值列是 ({},{},{})，与版本串不符 —— \
                 会让按数值排序取「最新版本」的查询算错",
                v, mj, mn, p
            );
        }
    }

    /// 迁移 0054 真能把错值改回来（老库专用路径）
    ///
    /// ★ 种子改对了只管**新库**：种子是 INSERT OR IGNORE，已装机的库里那 10 行
    ///   major=10 早就躺在那儿了，改种子文件对它们一点用没有。
    ///   这条测试钉的是迁移本身 —— 没有它，老库会一直带着错值。
    #[test]
    fn 迁移0054能把写错的三段数值改回来() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap(); // 先建表 + 灌种子（此时数据是对的）

        // 人为造回那个历史错值：4.98.0 的 major 写成 10
        let n = c
            .execute("UPDATE app_versions SET major=10 WHERE version='4.98.0'", [])
            .unwrap();
        assert_eq!(n, 1, "夹具前提：4.98.0 这一行必须存在");

        // 直接执行迁移 0054 的 SQL（本次 run 中它已跑过一次，这里再跑验证可重复）
        let m = MIGRATIONS
            .iter()
            .find(|m| m.version == 54)
            .expect("迁移 54 必须已登记");
        c.execute_batch(m.sql).unwrap();

        let (mj, mn, p): (i64, i64, i64) = c
            .query_row(
                "SELECT major, minor, patch FROM app_versions WHERE version='4.98.0'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((mj, mn, p), (4, 98, 0), "迁移 0054 必须按版本串回填为 4.98.0");
    }

    /// ★ v4.89.4：源 URL 纠错必须真的落在库上（老库升级也要修到），且幂等。
    ///
    /// 两个被修的对象都是「修一半」的产物：
    ///   ms-zsx（行情源）的错链 zxsj.qq.com 在公告源表修过、行情表漏修；
    ///   as-aion2g 指向 NCSoft 集团根站 nc.com，根本没有本作内容。
    #[test]
    fn 源链接纠错_两处错链都被修正且可重复执行() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // 手工把两处改回错链，模拟「还没修过的老库」
        let n1 = c
            .execute(
                "UPDATE market_sources SET url='https://zxsj.qq.com/' WHERE uuid='ms-zsx'",
                [],
            )
            .unwrap();
        let n2 = c
            .execute(
                "UPDATE announcement_sources SET url='https://nc.com/' WHERE uuid='as-aion2g'",
                [],
            )
            .unwrap();
        assert!(
            n1 + n2 >= 1,
            "前提不成立：两张源表里都找不到待修的行，测试会空转"
        );

        c.execute_batch(SEED_FIX_LINKS_V4894).unwrap();
        let u1: String = c
            .query_row("SELECT url FROM market_sources WHERE uuid='ms-zsx'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let u2: String = c
            .query_row(
                "SELECT url FROM announcement_sources WHERE uuid='as-aion2g'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(u1, "https://zxsj.wanmei.com/", "诛仙世界行情源错链没修掉");
        assert_eq!(u2, "https://aion2.plaync.com/", "aion2g 公告源错链没修掉");

        // 幂等：再跑一次，值不变、且不报错
        c.execute_batch(SEED_FIX_LINKS_V4894).unwrap();
        let u1b: String = c
            .query_row("SELECT url FROM market_sources WHERE uuid='ms-zsx'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(u1b, u1, "重复执行不该再改动已修好的行");
    }

    // ══════════════════════════════════════════════════════════════════════
    // 默认预设占位名录守卫（截图任务 · v4.126.0）
    //
    // 变异验证：把 seed_verified_content() 末尾的 `seed_roster_placeholders(conn)?;`
    //   注释掉，下面「干净库补齐 21 款占位」必须判红（占位账号数会变成 0）。
    //   若注释掉仍全绿 = 守卫失明，禁止交付。
    // ══════════════════════════════════════════════════════════════════════

    /// 读预设 JSON 的 code 列表（唯一真源），供下面几条守卫复用。
    fn roster_preset_codes() -> Vec<String> {
        let v: serde_json::Value = serde_json::from_str(ROSTER_PRESET_JSON).unwrap();
        let arr = v.get("games").and_then(|x| x.as_array()).unwrap();
        arr.iter()
            .map(|g| g.get("code").and_then(|x| x.as_str()).unwrap().to_string())
            .collect()
    }

    /// ★ 守卫 A：预设清单不重复不遗漏（与 games 表集合相等）+ 干净库补齐固定行数占位。
    #[test]
    fn 默认预设名录_清单完整且干净库补齐占位() {
        let codes = roster_preset_codes();
        // 不重复
        let uniq: BTreeSet<&String> = codes.iter().collect();
        assert_eq!(uniq.len(), codes.len(), "预设 code 不得重复");
        assert_eq!(codes.len(), 28, "预设应覆盖全部 28 款搬砖游戏");

        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // 不遗漏：预设 code 集合 == games 表 code 集合
        let mut db_codes: Vec<String> = c
            .prepare("SELECT code FROM games")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        db_codes.sort();
        let mut sorted = codes.clone();
        sorted.sort();
        assert_eq!(sorted, db_codes, "预设清单必须与 games 表完全一致（不重复、不遗漏、不误指）");

        // ★ 按行数断言：干净库里已有账号种子的 7 款（zsx/dnf/ms/mhxy/poe2/tli/aion2）
        //   被跳过，其余 28-7=21 款各补 1 账号 + 1 角色。绝不能静默插 0 行。
        let preset_acc: i64 = c
            .query_row("SELECT COUNT(*) FROM accounts WHERE uuid LIKE 'a-preset-%'", [], |r| r.get(0))
            .unwrap();
        let preset_char: i64 = c
            .query_row("SELECT COUNT(*) FROM characters WHERE uuid LIKE 'c-preset-%'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(preset_acc, 21, "干净库应为 21 款 0/0 游戏各补 1 个占位账号");
        assert_eq!(preset_char, 21, "干净库应为 21 款 0/0 游戏各补 1 个占位角色");

        // 每款游戏 run 后都至少有 1 个账号（覆盖"不遗漏"的落库层面）
        let zero_acc: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM games g WHERE NOT EXISTS (SELECT 1 FROM accounts a WHERE a.game_id = g.id)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(zero_acc, 0, "run 之后不允许还有任何一款游戏 0 账号");

        // 截图主角 wowf：占位账号 + 角色都带"待填"提示，用户改名即可
        let wowf_label: String = c
            .query_row("SELECT label FROM accounts WHERE uuid = 'a-preset-wowf-1'", [], |r| r.get(0))
            .unwrap();
        let wowf_name: String = c
            .query_row("SELECT name FROM characters WHERE uuid = 'c-preset-wowf-1'", [], |r| r.get(0))
            .unwrap();
        assert!(wowf_label.contains("待填"), "占位账号应提示待填，实得 {}", wowf_label);
        assert!(wowf_name.contains("待填"), "占位角色名应提示待填，实得 {}", wowf_name);
    }

    /// ★ 守卫 B：已有账号/角色的游戏绝不覆盖、绝不被塞占位；幂等；用户删除后不复活。
    #[test]
    fn 默认预设名录_已有数据不覆盖且幂等且删除不复活() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // ★ 前提断言（防变异验证时本守卫"跟着一起失明"）：种子确实生效了，
        //   否则下面的"删除后不复活"会因为压根没生成过而假通过。
        let seed_ok: i64 = c
            .query_row("SELECT COUNT(*) FROM accounts WHERE uuid = 'a-preset-wowf-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(seed_ok, 1, "前提不成立：wowf 占位账号应先被种子生成");

        // ① 已有真实数据的游戏不被覆盖、也不被塞占位
        //    zsx 6 账号（含 1002 跨 3 区服）/ dnf 6 账号 / ms 2 账号
        for (code, expect) in [("zsx", 6i64), ("dnf", 6i64), ("ms", 2i64)] {
            let n: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM accounts WHERE game_id = (SELECT id FROM games WHERE code = ?1)",
                    [code],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, expect, "{} 既有账号数被改动（覆盖/重复/误删？）", code);
            let preset_n: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM accounts WHERE uuid LIKE 'a-preset-' || ?1 || '-%'",
                    [code],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(preset_n, 0, "{} 已有数据，不该再被塞占位账号", code);
        }
        // ms 的 8 个真实角色仍在，未被占位覆盖
        let ms_char: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM characters ch JOIN accounts a ON ch.account_id = a.id
                 WHERE a.game_id = (SELECT id FROM games WHERE code = 'ms')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(ms_char >= 8, "ms 既有角色不得被占位覆盖或清理");

        // ② 幂等：再跑一次 run()，占位行数不变；既有账号数也不变
        let acc_before: i64 = c.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0)).unwrap();
        let char_before: i64 = c.query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0)).unwrap();
        run(&c).unwrap();
        let acc_after: i64 = c.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0)).unwrap();
        let char_after: i64 = c.query_row("SELECT COUNT(*) FROM characters", [], |r| r.get(0)).unwrap();
        assert_eq!(acc_before, acc_after, "二次启动占位账号不得重复/复活");
        assert_eq!(char_before, char_after, "二次启动占位角色不得重复/复活");

        // ③ 用户删除占位后重启：seed_manifest 哈希一致 → 整批跳过 → 不复活
        c.execute("DELETE FROM accounts WHERE uuid = 'a-preset-wowf-1'", []).unwrap();
        run(&c).unwrap();
        let revived: i64 = c
            .query_row("SELECT COUNT(*) FROM accounts WHERE uuid = 'a-preset-wowf-1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(revived, 0, "用户主动删除的占位不得被下次启动复活");
    }

    #[test]
    fn 种子必须每次都无条件执行() {        // ★ 这是本项目反复踩的同一个坑：seed 被 is_empty 门控住，
        //   老库里表非空 → 本次该写的新数据被静默跳过 → 界面空白且不报错。
        //   （BUG-27 accounts、v2.14.0 的 app_versions 都是这个模式）
        //   任务模板尤其危险：它直接决定"收益算不算得出来"。
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM task_templates", [], |r| r.get(0))
            .unwrap();
        assert!(n > 0, "首次运行就该灌入任务模板");
        // 再跑一次：INSERT OR IGNORE 幂等，行数不得翻倍
        run(&c).unwrap();
        let n2: i64 = c
            .query_row("SELECT COUNT(*) FROM task_templates", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, n2, "第二次运行不该重复插入（uuid 唯一 + INSERT OR IGNORE）");
    }

    /// ★ v4.132.0：`seed_version.sql` 里**每条 changelog 插入都必须自带幂等守卫**。
    ///
    /// 为什么必须守：种子是「内容哈希一变就**整份**重跑」（见 `gated_seed`）。每加一个新版本、
    /// 每改一个字，624 条历史插入全部重新执行一遍 —— 任何一条裸 `INSERT INTO changelog_entries`
    /// 都会**再插一行**，于是更新说明弹窗里同一条重复出现 2~3 次。
    /// v4.132.0 实测命中的正是这个：4.130.0 重复 3 次、4.131.0 重复 2 次
    /// （`changelog_entries` 上没有「版本+标题」唯一约束，`INSERT OR IGNORE` 挡不住）。
    /// 正确写法：`... WHERE NOT EXISTS (SELECT 1 FROM changelog_entries WHERE version='X' AND title='…')`。
    #[test]
    fn 种子里的changelog插入必须自带幂等守卫() {
        /// 从 `s` 开头找到**语句结尾分号**的下标（含分号）。
        ///
        /// ★ 必须引号感知：种子里大量 detail 文案本身带分号
        ///   （4.12.3 那条讲的正是「SQL 少一个分号 = 真机启动即失败」），
        ///   按裸 `find(';')` 切会把语句在文案中间截断，
        ///   于是跟在后面的 `WHERE NOT EXISTS` 被切没了 → 误报一堆假问题。
        fn stmt_end(s: &str) -> usize {
            let b = s.as_bytes();
            let mut i = 0usize;
            let mut in_str = false;
            while i < b.len() {
                let c = b[i];
                if in_str {
                    if c == b'\'' {
                        // SQL 里两个连续单引号是转义，不是结束
                        if i + 1 < b.len() && b[i + 1] == b'\'' {
                            i += 2;
                            continue;
                        }
                        in_str = false;
                    }
                } else if c == b'\'' {
                    in_str = true;
                } else if c == b';' {
                    return i + 1;
                }
                i += 1;
            }
            b.len()
        }

        let mut bad: Vec<String> = Vec::new();
        let mut checked = 0usize;
        for needle in ["INSERT INTO changelog_entries", "INSERT OR IGNORE INTO changelog_entries"] {
            let mut cur = SEED_VERSION;
            while let Some(i) = cur.find(needle) {
                let tail = &cur[i..];
                let end = stmt_end(tail);
                let stmt = &tail[..end];
                checked += 1;
                let idempotent = stmt.contains("WHERE NOT EXISTS")
                    || stmt.starts_with("INSERT OR IGNORE")
                    || stmt.contains("ON CONFLICT");
                if !idempotent {
                    bad.push(stmt.chars().take(140).collect());
                }
                cur = &cur[i + needle.len()..];
            }
        }
        assert!(
            checked > 500,
            "只扫到 {} 条 changelog 插入，种子文件可能没被嵌入或格式变了",
            checked
        );
        assert!(
            bad.is_empty(),
            "以下 changelog 插入缺幂等守卫（整份种子每次变更都会重跑，会插重复行）：\n{}",
            bad.join("\n---\n")
        );
    }

    /// ★ P1 变异验证：gated_seed 必须"哈希一致跳过、内容变化重跑"，且跳过是真跳过
    ///   （不重插数据），绝不能退化成 BUG-27 那种"表非空就静默跳过导致数据缺失"。
    #[test]
    fn gated_seed哈希一致跳过_内容变化重跑() {
        let c = Connection::open_in_memory().unwrap();
        // seed_manifest 由迁移 0055 建；本测试不跑 run()，手动建同构表。
        // ★ 故意只用真实存在的 seed_manifest 作探针载体，避免守卫 3 把临时表名当"缺失表"误报。
        c.execute_batch(
            "CREATE TABLE seed_manifest (name TEXT PRIMARY KEY, hash TEXT NOT NULL, applied_at INTEGER NOT NULL)",
        )
        .unwrap();

        // 探针 SQL：往 seed_manifest 里塞一条 name='probe_data' 的"业务数据"，
        // 用它与门控元数据（name='probe'）区分，避免和 gated_seed 自身写的元数据行撞 PK。
        let sql = "INSERT INTO seed_manifest(name, hash, applied_at) VALUES ('probe_data', 'v1', 0)";
        // 首次：应执行
        let e1 = gated_seed(&c, "probe", sql).unwrap();
        assert!(e1, "首次应执行");
        let n1: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM seed_manifest WHERE name = 'probe_data'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n1, 1, "首次应写入探针数据");

        // 删掉业务数据行，但 seed_manifest 里的门控元数据哈希仍在
        // （模拟"首启已写、次启哈希一致"的真实情况）
        c.execute_batch("DELETE FROM seed_manifest WHERE name = 'probe_data'")
            .unwrap();
        // 二次：哈希一致 → 必须跳过，且不重插（证明是真跳过，不是空跑后悄悄补数据）
        let e2 = gated_seed(&c, "probe", sql).unwrap();
        assert!(!e2, "哈希一致应跳过");
        let n2: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM seed_manifest WHERE name = 'probe_data'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n2, 0, "跳过时不应重插数据");

        // 内容变化（不同 SQL）→ 哈希不同 → 必须重跑
        let e3 = gated_seed(
            &c,
            "probe",
            "INSERT INTO seed_manifest(name, hash, applied_at) VALUES ('probe_data', 'v2', 0)",
        )
        .unwrap();
        assert!(e3, "内容变化应重跑");
        let n3: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM seed_manifest WHERE name = 'probe_data'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n3, 1, "内容变化重跑应再次写入");
    }

    /// ★ P1：run() 之后 seed_manifest 必须落库；同库二次启动必须跳过重放，
    ///   且种子数据行数不变（幂等 + 跳过二者同时成立，才是安全的门控）。
    #[test]
    fn seed门控后seed_manifest落库且二次启动跳过重放() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM seed_manifest", [], |r| r.get(0))
            .unwrap();
        // ★ P1 只门控 4 个巨型纯参考种子（task_tpl / version / item_registry / brick_profiles），
        //   其余种子保持无条件重跑（保 BUG-27 类"删除+重跑恢复"语义不被破坏）。
        assert!(n >= 4, "seed_manifest 应记录 4 个被门控的种子，实得 {}", n);
        for nm in ["task_tpl", "version", "item_registry", "brick_profiles"] {
            let k: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM seed_manifest WHERE name = ?1",
                    [nm],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(k, 1, "seed_manifest 应记录门控种子 {}", nm);
        }
        let before: i64 = c
            .query_row("SELECT COUNT(*) FROM task_templates", [], |r| r.get(0))
            .unwrap();
        assert!(before > 0, "首启应灌入任务模板");
        run(&c).unwrap();
        let after: i64 = c
            .query_row("SELECT COUNT(*) FROM task_templates", [], |r| r.get(0))
            .unwrap();
        assert_eq!(before, after, "二次启动跳过重放后，种子数据行数不得变");
    }

    /// ★ v4.89.0：数据补全种子必须落库 + 重复执行幂等。
    ///
    /// 钉三件事：
    /// ① 新种子跑在 is_empty 门控**之后**（否则老库里 game_updates 非空时
    ///    连基线带补全一起被跳过 —— 本用例用"先灌基线再删新行"模拟旧库）；
    /// ② 八款 game_updates + 两款 guide_entries 的记录真实存在（不是空跑）；
    /// ③ 再跑一次 run() 行数不变（WHERE NOT EXISTS 守卫真的生效）。
    #[test]
    fn v4890_数据补全落库且重复执行幂等() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // ② 记录真的在（按 title 精确定位，不靠 COUNT 猜）
        for (code, title) in [
            ("nh", "黄金畅玩服 2026-07-10 上线（取消点卡），7·30 遭网络攻击全服回档"),
            ("jx3", "每周四 07:00 例行维护；通宝/金币双轨，商城外观分\"可交易款/不可交易款\""),
            ("d4", "赛季界域每季重置进度与金币；永恒界域为不重置的长期环境"),
            ("dhxy2", "藏宝阁规则调整：同一账号下不同角色不能互购对方上架的商品（2026-06-11 维护）"),
            ("tx3", "藏宝阁角色交易规则：登记 14 天后才可寄售，每账号同时限 1 个"),
            ("aion2g", "2026-10-05 Steam 上线（AppID 3393110）；官方关闭直接玩家间交易，Market 为唯一交易枢纽"),
            ("msg", "官方维护公告：日常每日 12:00 AM UTC 重置；周常改回周四 12:00 AM UTC"),
            ("mscw", "开服日程确认：Founder's Access 10-06、Grand Launch 10-21（进度保留不删档）"),
        ] {
            let n: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM game_updates u JOIN games g ON g.id=u.game_id
                     WHERE g.code=?1 AND u.title=?2",
                    rusqlite::params![code, title],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(n == 1, "v4.89.0 补全：{code} 的 game_updates 应恰好 1 条（实得 {n}）");
        }
        for (code, title) in [
            ("msg", "GMS 搬砖的三个结构性事实：周期锚点、VPN 红线、无官方人民币出口"),
            ("mscw", "经典世界经济结构：Free Market 自由摆摊、四职业、无力量向商城"),
        ] {
            let n: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM guide_entries e JOIN games g ON g.id=e.game_id
                     WHERE g.code=?1 AND e.title=?2",
                    rusqlite::params![code, title],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(n == 1, "v4.89.0 补全：{code} 的 guide_entries 应恰好 1 条（实得 {n}）");
        }

        // ③ 再跑一次：行数不得变（WHERE NOT EXISTS 守卫生效）
        let (gu1, ge1): (i64, i64) = {
            let a: i64 = c
                .query_row("SELECT COUNT(*) FROM game_updates", [], |r| r.get(0))
                .unwrap();
            let b: i64 = c
                .query_row("SELECT COUNT(*) FROM guide_entries", [], |r| r.get(0))
                .unwrap();
            (a, b)
        };
        run(&c).unwrap();
        let (gu2, ge2): (i64, i64) = {
            let a: i64 = c
                .query_row("SELECT COUNT(*) FROM game_updates", [], |r| r.get(0))
                .unwrap();
            let b: i64 = c
                .query_row("SELECT COUNT(*) FROM guide_entries", [], |r| r.get(0))
                .unwrap();
            (a, b)
        };
        assert_eq!(gu1, gu2, "第二次运行 game_updates 行数不得变");
        assert_eq!(ge1, ge2, "第二次运行 guide_entries 行数不得变");

        // ① 模拟"旧库"：把补全的 10 行手工删掉，再跑一次必须原样补回
        //    （证明它排在 is_empty 门控之后 —— 排在之前就会被"表非空"静默吃掉）
        c.execute_batch(
            "DELETE FROM game_updates WHERE title IN (
               '黄金畅玩服 2026-07-10 上线（取消点卡），7·30 遭网络攻击全服回档',
               '每周四 07:00 例行维护；通宝/金币双轨，商城外观分\"可交易款/不可交易款\"',
               '赛季界域每季重置进度与金币；永恒界域为不重置的长期环境',
               '藏宝阁规则调整：同一账号下不同角色不能互购对方上架的商品（2026-06-11 维护）',
               '藏宝阁角色交易规则：登记 14 天后才可寄售，每账号同时限 1 个',
               '2026-10-05 Steam 上线（AppID 3393110）；官方关闭直接玩家间交易，Market 为唯一交易枢纽',
               '官方维护公告：日常每日 12:00 AM UTC 重置；周常改回周四 12:00 AM UTC',
               '开服日程确认：Founder''s Access 10-06、Grand Launch 10-21（进度保留不删档）');
             DELETE FROM guide_entries WHERE title IN (
               'GMS 搬砖的三个结构性事实：周期锚点、VPN 红线、无官方人民币出口',
               '经典世界经济结构：Free Market 自由摆摊、四职业、无力量向商城');",
        )
        .unwrap();
        run(&c).unwrap();
        let (gu3, ge3): (i64, i64) = {
            let a: i64 = c
                .query_row("SELECT COUNT(*) FROM game_updates", [], |r| r.get(0))
                .unwrap();
            let b: i64 = c
                .query_row("SELECT COUNT(*) FROM guide_entries", [], |r| r.get(0))
                .unwrap();
            (a, b)
        };
        assert_eq!(gu1, gu3, "旧库再迁移必须补回 v4.89.0 的 game_updates（门控顺序不能被踩）");
        assert_eq!(ge1, ge3, "旧库再迁移必须补回 v4.89.0 的 guide_entries（门控顺序不能被踩）");
    }

    /// ★ v4.74.0 真 bug 回归：新游公告源被 is_empty 门控静默吃掉
    ///
    /// 根因：5 个新游源（wowf/ro3/lom/bdo/la）原先写在 SEED_ANNOUNCEMENT 里，
    /// 该批被 `is_empty(announcement_sources)` 门控 —— 老库已有 16 行 → 整段跳过
    /// → 5 条 INSERT OR IGNORE 永远不执行 → 旧库静默缺源（v4.74.0 冒烟漏看了这张表）。
    /// v4.74.1 拆出无条件执行的 SEED_ANNOUNCEMENT_V4741，本用例钉死这个行为。
    #[test]
    fn v4741_新游公告源必须落进旧库() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // 模拟 v4.74.0 旧库状态：5 个新源从未落库（被门控吃掉）
        c.execute_batch(
            "DELETE FROM announcement_sources
             WHERE uuid IN ('as-wowf','as-ro3','as-lom','as-bdo','as-la')",
        )
        .unwrap();
        let before: i64 = c
            .query_row("SELECT COUNT(*) FROM announcement_sources", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(before, 16, "删完应只剩老 16 个源（模拟旧库）");

        // 再跑一次迁移：新种子无条件补回 5 个
        run(&c).unwrap();
        let after: i64 = c
            .query_row("SELECT COUNT(*) FROM announcement_sources", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(after, 21, "v4.74.1 新种子必须把 5 个新游源补进旧库（16+5）");

        // 2026-10-16 实测结论：wowf/lom 结构通过 → 启用且带选择器；其余三个如实停用
        let (wowf_en, wowf_list): (i64, Option<String>) = c
            .query_row(
                "SELECT enabled, list_selector FROM announcement_sources WHERE uuid='as-wowf'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(wowf_en, 1, "wowf 页面结构已实测，应启用");
        assert!(
            wowf_list.is_some(),
            "wowf 必须带 list_selector（实测结构配置）"
        );
        let lom_en: i64 = c
            .query_row(
                "SELECT enabled FROM announcement_sources WHERE uuid='as-lom'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(lom_en, 1, "lom 页面结构已实测，应启用");
        for uuid in ["as-ro3", "as-bdo", "as-la"] {
            let en: i64 = c
                .query_row(
                    "SELECT enabled FROM announcement_sources WHERE uuid=?1",
                    [uuid],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(en, 0, "{} 结构未通过实测，必须保持停用", uuid);
        }

        // 用户在界面停用后，再跑迁移不得被种子重新打开（INSERT OR IGNORE 不更新已存在行）
        c.execute(
            "UPDATE announcement_sources SET enabled=0 WHERE uuid='as-wowf'",
            [],
        )
        .unwrap();
        run(&c).unwrap();
        let wowf_en2: i64 = c
            .query_row(
                "SELECT enabled FROM announcement_sources WHERE uuid='as-wowf'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(wowf_en2, 0, "用户停用的源不得被种子重新启用");
        let after2: i64 = c
            .query_row("SELECT COUNT(*) FROM announcement_sources", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(after2, 21, "重复执行不得重复插入");
    }

    /// ★ v4.74.0 第二个真 bug 回归：game_updates 种子缺标题守卫，每次启动重插 8 行
    ///
    /// 根因：`seed_game_updates_v4740.sql` 用裸 `INSERT OR IGNORE`，而 game_updates
    /// **没有 UNIQUE(title)**（两个 idx 都是非唯一索引）→ OR IGNORE 永不可能忽略 →
    /// 无条件执行的种子每次启动都重插 8 行（v4.74.1 在真库实测：8 条标题各 3 份）。
    /// DEVLOG 一百二十七 §4 的铁律（两表无 UNIQUE → 必须 WHERE NOT EXISTS 标题守卫）
    /// 在 guides 种子执行了、在 game_updates 种子漏执行。v4.74.1 补齐 8 条守卫。
    #[test]
    fn v4741_game_updates种子重复执行行数不变() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let n1: i64 = c
            .query_row("SELECT COUNT(*) FROM game_updates", [], |r| r.get(0))
            .unwrap();
        assert!(n1 > 0, "game_updates 应有种子行");
        // 第二次跑整条迁移链（模拟旧库再次启动）
        run(&c).unwrap();
        let n2: i64 = c
            .query_row("SELECT COUNT(*) FROM game_updates", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n1, n2, "第二次迁移不得重复插入 game_updates（缺标题守卫的种子会每轮 +8）");
        // 全表不得有任何重复标题
        let dups: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM (
                   SELECT title FROM game_updates GROUP BY title HAVING COUNT(*)>1
                 )",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dups, 0, "game_updates 不得有重复标题（无 UNIQUE 约束，全靠种子守卫）");
        // v4.74.0 的 8 条官方直源必须各自只有一份
        let v4740: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM game_updates
                 WHERE title IN ('国服定名《流放之路:降临》，公测（转免）预约已官宣',
                                 '国服专属：组队稀有通货掉落再降 20%',
                                 '魔兽现四条产品线并行：正式服 / 无限 / 经典怀旧服 / 泰坦重铸「时光」',
                                 '2026-11-05 全球同步上线，游戏时间制、无需另购',
                                 '重逢测试 2026-08-27 开启（不计费删档限号，仅 PC），公测档期未官宣',
                                 '2026-08-21 公测开启；贸易战玩法 10-09 上线',
                                 '国服 2024-10-24 全面公测（20 职业 / 10 地区 / 生活玩法全开）',
                                 '国服 2023-07 上线，持续更新职业与国服限定内容')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v4740, 8, "v4.74.0 的 8 条官方直源必须各只有一份，实际 {} 份", v4740);
    }

    /// 守卫：SQL 文件里**每条语句都必须以 `;` 收尾**（2026-09-26 新增）
    ///
    /// 为什么单造这一条（实测踩到，代价很大）：
    ///   `scripts/seed_devlog_todos.sql` 第二条 INSERT 的行尾本该是 `);`，
    ///   实际写成了 `),` —— 语句没闭合，下面又开了一条新的 `INSERT`。
    ///   后果比"静默 0 行"更狠：`execute_batch` 直接报
    ///   `near "INSERT": syntax error` → `migrate::run()` 整体返回 Err
    ///   → **136 条测试同时变红**；而这个 seed 是 `include_str!` **编进 exe** 的，
    ///   真机上不是"界面空白"，是**软件启动即失败**。
    ///
    ///   为什么旧守卫没拦住：`种子必须每次都无条件执行` 等用例**确实会**跑 `run()`，
    ///   所以它们*碰到了*这个错误——但它们断言的是"行数/表存在"，报出来是 migrate 的 Err，
    ///   读的人会以为是"我这次改的那条数据写错了"，而不是"某个 SQL 文件少了个分号"。
    ///   这条守卫把**根因**单独钉住，直接给出「文件 + 行号」。
    ///
    /// 判据：逐行扫描；以 DML/DDL 关键字开头 ⇒ 记「当前有一条语句开着」；
    ///       以 `;` 结尾 ⇒ 关掉；**开着的时候又遇到新语句开头 ⇒ 失败**；末尾仍开着 ⇒ 失败。
    ///   （已对全仓 49 个 SQL 文件验证：零误报；把 `);` 改回 `),` 复现必红。）
    #[test]
    fn 每条SQL语句都必须以分号收尾() {
        const STARTERS: [&str; 8] = [
            "INSERT", "UPDATE", "DELETE", "CREATE", "DROP", "ALTER", "WITH", "REPLACE",
        ];
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut files: Vec<PathBuf> = Vec::new();
        collect_files(&root.join("src").join("data").join("migrations"), &["sql"], &mut files);
        // root.parent() = 仓库根（去掉路径里的 `..`，报错信息才干净可点）
        let repo_root = root.parent().unwrap_or(&root).to_path_buf();
        collect_files(&repo_root.join("scripts"), &["sql"], &mut files);
        assert!(
            files.len() >= 40,
            "只扫到 {} 个 SQL 文件，路径可能不对（期望 migrations + scripts 合计数十个）",
            files.len()
        );

        let mut bad: Vec<String> = Vec::new();
        for p in &files {
            let Ok(text) = std::fs::read_to_string(p) else {
                bad.push(format!("{}: 读不出来（编码问题？）", p.display()));
                continue;
            };
            let mut open_at: Option<usize> = None;
            for (idx, line) in text.lines().enumerate() {
                let t = line.trim();
                if t.is_empty() || t.starts_with("--") {
                    continue;
                }
                let upper = t.to_uppercase();
                let is_starter = STARTERS.iter().any(|k| {
                    upper.starts_with(k)
                        && upper[k.len()..]
                            .chars()
                            .next()
                            .map(|c| !(c.is_alphanumeric() || c == '_'))
                            .unwrap_or(true)
                });
                if is_starter {
                    if let Some(prev) = open_at {
                        bad.push(format!(
                            "{}:{} → 第 {} 行起的那条语句没有以 `;` 收尾，这里又开了新语句",
                            p.display(),
                            idx + 1,
                            prev + 1
                        ));
                    }
                    open_at = Some(idx);
                }
                if t.ends_with(';') {
                    open_at = None;
                }
            }
            if let Some(prev) = open_at {
                bad.push(format!(
                    "{}: 文件末尾那条语句（第 {} 行起）没有以 `;` 收尾",
                    p.display(),
                    prev + 1
                ));
            }
        }
        assert!(
            bad.is_empty(),
            "以下 SQL 缺分号 —— 会让 migrate::run() 直接返回 Err，\
             而 Seed 是编译进 exe 的，真机上表现为「软件启动失败」：\n  {}",
            bad.join("\n  ")
        );
    }

    /// ★ v4.49.0 新增守卫：**逐个 seed 文件、逐条语句真执行一遍**。
    ///
    /// 为什么上面那条分号守卫不够：
    ///   它查的是「语句有没有以 `;` 收尾」，查不出**语句内部语法错**。
    ///   v4.49.0 真实踩到：changelog 的 detail 里写了代码片段 `return {text:'混合'}`，
    ///   那个英文单引号把字符串提前闭合了 —— 分号齐全、列数齐全、
    ///   连「单行引号个数为偶数」都过（恰好 4 个），但整段语法是坏的。
    ///
    /// 为什么文本判据抓不住（试过了）：
    ///   `check_seed_fresh.cjs` 的词法自检我升级成了跨行状态机，
    ///   但坏样例的引号总数是**偶数**且能配对，状态机认为合法。
    ///   ⇒ **纯文本判据在这种输入面前有上限，必须让 SQLite 自己说话。**
    ///
    /// 定位价值：`execute_batch` 报的是「整段 SQL 在 offset N 语法错」+ 把整段 dump 出来，
    ///   读的人会以为自己改的那条数据写错了。这条守卫改成**逐条**执行，
    ///   报错时能直接给出「哪个文件 · 第几条语句 · 开头长什么样」。
    #[test]
    fn market种子可灌入且全部关闭且不含第三方域名() {
        // ★ "执行成功" ≠ "数据进去了"：必须断言行数，不能只看 run() 没报错。
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM market_sources", [], |r| r.get(0))
            .unwrap();
        assert!(n > 0, "market_sources 应有预置行（seed 未生效？）");
        // 预置源必须全部默认关闭（铁律 6：默认关闭，不自动轮询）
        let bad_enabled: i64 = c
            .query_row("SELECT COUNT(*) FROM market_sources WHERE enabled<>0", [], |r| r.get(0))
            .unwrap();
        assert_eq!(bad_enabled, 0, "预置源必须全部 enabled=0");
        // 不允许出现任何第三方交易平台域名（预置=产品背书，红线）
        for host in ["dd373", "7881", "5173", "taobao"] {
            let cnt: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM market_sources WHERE url LIKE ?1",
                    [format!("%{}%", host)],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(cnt, 0, "预置源出现第三方域名: {}", host);
        }
        // 全部为官方源
        let official: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM market_sources WHERE kind NOT LIKE 'official%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(official, 0, "预置源不得含非官方源");
    }

    // ══════════════════════════════════════════════════════════════════════
    // 守卫：任务模板粒度（2026-09-23 新增）
    //
    // 为什么需要：
    //   「今日打卡」矩阵的**一列 == 一条 task_template**。
    //   之前诛仙世界的「风云/邪枭/世界首领」把 3 个互相独立、
    //   根本不可能同时完成的活动挤成一列：点一次 = 三个一起打卡，
    //   不点 = 三个都没打。用户实测反馈的原话是
    //   「根本就没法操作啊，因为这些任务都不可能一起完成」。
    //
    //   这类错误**不违反任何已有断言**：SQL 合法、命令不报错、矩阵照画，
    //   只是粒度错了 —— 和「迁移漏注册」是同一类"沉默缺陷"。
    //   所以必须另造一条断言，从数据源头（data/tasks/*.json）
    //   把「一条模板只干一件事」钉死。
    // ══════════════════════════════════════════════════════════════════════

    /// 名字里是否在并列多个活动。
    ///
    /// 判据：出现 `、` 一定是并列；出现 `/` 时，只有斜杠**两侧不都是数字**才算并列
    ///   ——「10/20人团队副本」的 10/20 是人数范围，指同一个副本，属合法名字。
    ///   这样不必维护白名单，以后加「20/40人」之类也不会误报。
    fn looks_parallel(name: &str) -> bool {
        if name.contains('、') {
            return true;
        }
        let cs: Vec<char> = name.chars().collect();
        let is_digit = |x: Option<&char>| x.map(|c| c.is_ascii_digit()).unwrap_or(false);
        for (i, c) in cs.iter().enumerate() {
            if *c != '/' {
                continue;
            }
            let left = if i > 0 { cs.get(i - 1) } else { None };
            if !(is_digit(left) && is_digit(cs.get(i + 1))) {
                return true;
            }
        }
        false
    }

    /// 守卫：一条任务模板只能是一件可独立完成的事。
    ///
    /// ★ 变异测试（做过的，别删）：把 data/tasks/zsx.json 里任意一条 name
    ///   改回 "风云/邪枭/世界首领"，本测试必须失败 —— 证明它真的在守，
    ///   而不是恒真。已按此法实测。
    #[test]
    fn 任务模板名不得并列多个活动() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("data")
            .join("tasks");
        let mut files = Vec::new();
        collect_files(&dir, &["json"], &mut files);
        assert!(
            !files.is_empty(),
            "读不到 data/tasks/*.json，路径: {}",
            dir.display()
        );
        files.sort();

        let mut total = 0usize;
        let mut bad: Vec<String> = Vec::new();
        for f in &files {
            let txt = std::fs::read_to_string(f)
                .unwrap_or_else(|e| panic!("读不了 {}: {}", f.display(), e));
            let v: serde_json::Value = serde_json::from_str(&txt)
                .unwrap_or_else(|e| panic!("{} 不是合法 JSON: {}", f.display(), e));
            let game = v.get("game_code").and_then(|x| x.as_str()).unwrap_or("?");
            let cycles = match v.get("cycles").and_then(|x| x.as_object()) {
                Some(c) => c,
                None => continue,
            };
            for (cyc, list) in cycles {
                let arr = match list.as_array() {
                    Some(a) => a,
                    None => continue,
                };
                for t in arr {
                    total += 1;
                    let tid = t
                        .get("task_id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("<缺 task_id>");
                    let name = t.get("name").and_then(|x| x.as_str()).unwrap_or("");
                    if looks_parallel(name) {
                        bad.push(format!("{} · {} · {} · 「{}」", game, cyc, tid, name));
                    }
                }
            }
        }
        assert!(
            total >= 30,
            "只读到 {} 条模板，守卫等于空转（data/tasks 路径对吗？）",
            total
        );
        assert!(
            bad.is_empty(),
            "以下任务模板把多个独立活动挤成了一列，打卡矩阵里无法分别勾选：\n  {}\n\
             → 每个活动拆成一条独立 task_id（并配一条迁移归档旧模板）。\n\
             注：「10/20人团队副本」这类数字范围会自动放行，不必处理。",
            bad.join("\n  ")
        );
    }

    // ══════════════════════════════════════════════════════════════════════
    // 守卫：task_code 的周期前缀必须与 cycle 字段一致
    //
    // ★ 这条是「多活动挤成一列」的**姊妹缺陷**，本轮亲历：
    //   0025 把「帮派参悟/补灵/钓鱼」拆成了三条（名字对了一半），
    //   但**沿用了原模板的 weekly 周期** —— 而参悟与补灵其实是每日任务。
    //   后果用户在「每日」矩阵里根本看不到这两项，会重复最初那句抱怨的变体：
    //   「这两个我每天都做，怎么每周才有一条？」
    //
    //   病根仍是**那句判据只写了一半**：一条模板 = 一个可独立完成的动作，
    //   而**周期也是这个动作的属性**。把不同周期的活动塞进同一条记录，
    //   本身就说明"这条记录的周期是错的" —— 拆分时必须逐条重认周期，不能继承。
    //
    //   `task_code` 的命名约定 <game>_<d|w|m|s>_<name> 正是防止这件事的：
    //   前缀就是这条记录的周期自述。前缀和 cycle 打架 = 有人改了一半。
    //   （本轮就是靠这条约定发现 zsx_w_canwu 其实是 daily 的。）
    // ══════════════════════════════════════════════════════════════════════
    #[test]
    fn task_code的周期前缀必须与cycle一致() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("data")
            .join("tasks");
        let mut files = Vec::new();
        collect_files(&dir, &["json"], &mut files);
        assert!(!files.is_empty(), "读不到 data/tasks/*.json: {}", dir.display());
        files.sort();

        let mut total = 0usize;
        let mut bad: Vec<String> = Vec::new();
        for f in &files {
            let txt = std::fs::read_to_string(f)
                .unwrap_or_else(|e| panic!("读不了 {}: {}", f.display(), e));
            let v: serde_json::Value = serde_json::from_str(&txt)
                .unwrap_or_else(|e| panic!("{} 不是合法 JSON: {}", f.display(), e));
            let game = v.get("game_code").and_then(|x| x.as_str()).unwrap_or("?");
            let cycles = match v.get("cycles").and_then(|x| x.as_object()) {
                Some(c) => c,
                None => continue,
            };
            for (cyc, list) in cycles {
                let arr = match list.as_array() {
                    Some(a) => a,
                    None => continue,
                };
                for t in arr {
                    total += 1;
                    let tid = t
                        .get("task_id")
                        .and_then(|x| x.as_str())
                        .unwrap_or("<缺 task_id>");
                    // task_id 形如 <game>_<mark>_<name>；game_code 本身不含下划线，
                    // 所以第 2 段（下标 1）就是周期标记。
                    let segs: Vec<&str> = tid.split('_').collect();
                    let mark = if segs.len() > 2 { segs[1] } else { "" };
                    let want = &cyc[..1]; // daily→d · weekly→w · monthly→m · seasonal→s
                    if mark != want {
                        bad.push(format!(
                            "{} · cycle={} · {} · 「{}」 前缀是 {:?}，应为 {:?}",
                            game,
                            cyc,
                            tid,
                            t.get("name").and_then(|x| x.as_str()).unwrap_or(""),
                            mark,
                            want
                        ));
                    }
                }
            }
        }
        assert!(total >= 30, "只读到 {} 条模板，守卫等于空转", total);
        assert!(
            bad.is_empty(),
            "以下模板的 task_code 周期前缀与 cycle 字段打架（改了一半）：\n  {}\n\
             → 周期是这个动作的属性，拆模板时必须**逐条重认周期**，不能沿用原模板的。\n\
             → 改 task_id 前缀会连带改 uuid，所以除了改 data/tasks/*.json，\n\
               还要配一条迁移归档旧 task_code，并在 SPLIT_COMPLETION_FIXUP 里转移记录。",
            bad.join("\n  ")
        );
    }

    /// 守卫：拆掉合并模板时，旧记录必须被转移到子任务，不能凭空消失。
    ///
    /// ★ 这条守的是本轮自己踩的坑：
    ///   `core/earnings.rs::summarize()` 的 SQL 带 `AND t.archived_at IS NULL`，
    ///   所以 0025 把旧合并模板归档之后，挂在它上面的打卡记录**不再计入收益**。
    ///   归档是为了让那一列从矩阵里消失，不是为了抹掉已经赚到的钱。
    ///   （本轮最初在注释里写了"历史收益照常计入"，核对代码后发现是错的 —— 已改正，
    ///    并补上 SPLIT_COMPLETION_FIXUP + 这条测试把它钉住。）
    ///
    /// 做法：造一个"老库遗留"（已归档的旧模板 + 它的一条记录），再跑一次 run()，
    /// 断言记录挂到了该族第一条子任务上、且目标是未归档状态。
    #[test]
    fn 被拆分模板的旧打卡记录会转移到子任务而不是消失() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        let (aid, cid): (i64, i64) = c
            .query_row("SELECT account_id, id FROM characters LIMIT 1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .expect("seed 之后应当有角色，否则这条守卫没意义");

        // 老库遗留：旧合并模板（已归档）+ 它的一条打卡记录
        c.execute(
            "INSERT INTO task_templates
               (uuid, game_id, task_code, name, cycle, reset_confidence,
                prerequisites_json, limits_json, costs_json, rewards_json,
                confidence, is_official_task, version_locked, sources_json,
                last_verified_at, archived_at, created_at, updated_at)
             VALUES ('legacy-worldboss', 1, 'zsx_w_worldboss', '风云/邪枭/世界首领', 'weekly', 'unconfirmed',
                '[]', '[]', '[]', '[]', 'unconfirmed', 1, 1, '[]', 0, 1, 0, 0)",
            [],
        )
        .unwrap();
        let legacy_id: i64 = c
            .query_row(
                "SELECT id FROM task_templates WHERE uuid='legacy-worldboss'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        c.execute(
            "INSERT INTO task_completions
               (uuid, template_id, account_id, character_id, cycle_key, completed_at,
                fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES ('legacy-c1', ?1, ?2, ?3, '2026-W39', 0, 'user_custom', 'custom', 0, '[]', 0)",
            rusqlite::params![legacy_id, aid, cid],
        )
        .unwrap();

        // 再跑一次 == 老库升级后启动一次：seed 补上子模板，fixup 负责转移
        run(&c).unwrap();

        let after: i64 = c
            .query_row(
                "SELECT template_id FROM task_completions WHERE uuid='legacy-c1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        let code: String = c
            .query_row("SELECT task_code FROM task_templates WHERE id=?1", [after], |r| r.get(0))
            .unwrap();
        assert_eq!(
            code, "zsx_w_fengyun",
            "旧合并模板的记录必须转移到该族第一条子任务，否则它的收益会从汇总里消失"
        );

        // 目标必须是未归档的 —— earnings::summarize 只认 archived_at IS NULL
        let archived: Option<i64> = c
            .query_row("SELECT archived_at FROM task_templates WHERE id=?1", [after], |r| r.get(0))
            .unwrap();
        assert!(archived.is_none(), "目标子任务不能是归档状态，否则等于没转移");

        // 幂等：再跑一次不该产生任何变化，也不该报错
        run(&c).unwrap();
        let again: i64 = c
            .query_row(
                "SELECT template_id FROM task_completions WHERE uuid='legacy-c1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(after, again, "转移必须幂等");
    }

    /// 守卫：0025 迁移必须真的把已知的合并模板归档掉。
    ///
    /// 为什么单独测这一条：这段数据修复**只在老库首次升级那一次执行**
    /// （`schema_migrations` 记过 v25 之后永不重跑），所以在内存库里
    /// 「先 run() 再插旧模板、再 run()」是测不到的 —— 那时 0025 已被跳过。
    /// 必须把 0025 的 SQL 单独取出来执行一次，才真正验证了老库升级路径。
    #[test]
    fn 迁移0025会把已知的合并模板归档掉() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // 造出"老库遗留"：这些合并模板在老库里是**未归档**的
        const LEGACY: &[&str] = &[
            "zsx_w_worldboss",
            "zsx_w_bangpai",
            "zsx_d_xingli",
            "zsx_s_season",
            "mhxy_d_baotu",
            "mhxy_d_huoli",
            "mhxy_w_fuben",
            "mhxy_w_bangpai",
            "poe2_d_ritual",
        ];
        for (i, code) in LEGACY.iter().enumerate() {
            c.execute(
                "INSERT INTO task_templates
                   (uuid, game_id, task_code, name, cycle, reset_confidence,
                    prerequisites_json, limits_json, costs_json, rewards_json,
                    confidence, is_official_task, version_locked, sources_json,
                    last_verified_at, created_at, updated_at)
                 VALUES (?1, 1, ?2, ?2, 'weekly', 'unconfirmed',
                    '[]','[]','[]','[]', 'unconfirmed', 1, 1, '[]', 0, 0, 0)",
                rusqlite::params![format!("legacy-{}", i), code],
            )
            .unwrap();
        }
        let before: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE archived_at IS NULL AND uuid LIKE 'legacy-%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(before, LEGACY.len() as i64, "前置条件：应当有 9 条未归档的遗留模板");

        // 执行**真实的** 0025 SQL（不是重写一遍逻辑 —— 测的必须是会上线的那段）
        let sql = MIGRATIONS
            .iter()
            .find(|m| m.version == 25)
            .expect("0025_split_combined_tasks 必须已注册进 MIGRATIONS")
            .sql;
        c.execute_batch(sql).unwrap();

        let still: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE archived_at IS NULL AND uuid LIKE 'legacy-%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(still, 0, "0025 执行后不应还有未归档的合并模板");
    }

    /// 守卫：0026 必须把「周期写错」的帮派任务归档，且拆出的新行确实是 daily。
    ///
    /// 两条一起断言，因为**只归档不新建**会把那一项彻底弄丢：
    ///   0026 归档 zsx_w_canwu / zsx_w_buling（周期是每周，错的），
    ///   seed 插入 zsx_d_canwu / zsx_d_buling（周期是每日，对的）。
    ///   少任何一半，用户的「帮派参悟」要么一周才出现一次、要么直接消失。
    ///
    /// ⚠️ 前置状态必须**自己造**，而且必须**真的 INSERT**：
    ///    新库里 `zsx_w_canwu` / `zsx_w_buling` 这两条**压根不存在**
    ///    （源数据已改名，seed 只会插 zsx_d_canwu / zsx_d_buling）。
    ///    它们只存在于"跑过 v3.3.0 早期构建的老库"里 ——
    ///    这正是本迁移要处理的现场。（本测试前两版分别写错了两次：
    ///    先误以为 run() 之后还有那两行，再误以为能靠 UPDATE 把归档改回来；
    ///    两次都是断言前置条件时 left: 0 —— **是测试错，不是实现错**。）
    #[test]
    fn 迁移0026会把周期写错的帮派任务归档并换成每日版() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // 造出"老库遗留"现场：v3.3.0 早期构建插进去的两条 weekly 行
        for (uuid, code) in [
            ("legacy-canwu", "zsx_w_canwu"),
            ("legacy-buling", "zsx_w_buling"),
        ] {
            c.execute(
                "INSERT INTO task_templates
                   (uuid, game_id, task_code, name, cycle, reset_confidence,
                    prerequisites_json, limits_json, costs_json, rewards_json,
                    confidence, is_official_task, version_locked, sources_json,
                    last_verified_at, created_at, updated_at)
                 SELECT ?1, g.id, ?2, ?2, 'weekly', 'unconfirmed',
                        '[]','[]','[]','[]', 'unconfirmed', 1, 1, '[]', 0, 0, 0
                   FROM games g WHERE g.code='zsx'",
                rusqlite::params![uuid, code],
            )
            .unwrap();
        }
        let wrong_before: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE archived_at IS NULL AND task_code IN ('zsx_w_canwu','zsx_w_buling')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(wrong_before, 2, "前置条件：应存在 2 条周期写错的帮派任务");

        // 执行**真实的** 0026 SQL
        let sql = MIGRATIONS
            .iter()
            .find(|m| m.version == 26)
            .expect("0026_fix_bangpai_cycle 必须已注册进 MIGRATIONS")
            .sql;
        c.execute_batch(sql).unwrap();

        let wrong_after: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE archived_at IS NULL AND task_code IN ('zsx_w_canwu','zsx_w_buling')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(wrong_after, 0, "0026 执行后不应还有周期写错的帮派任务");

        // 且旧行不被删除（可追溯 / 可取消归档）
        let kept: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code IN ('zsx_w_canwu','zsx_w_buling')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 2, "归档是软删除：旧行必须还在，不能删");

        // 新行必须存在、且周期是 daily
        for code in ["zsx_d_canwu", "zsx_d_buling"] {
            let cyc: String = c
                .query_row(
                    "SELECT cycle FROM task_templates WHERE task_code = ?1 AND archived_at IS NULL",
                    [code],
                    |r| r.get(0),
                )
                .unwrap_or_else(|e| panic!("{} 应当存在且未归档: {}", code, e));
            assert_eq!(cyc, "daily", "{} 的周期必须是 daily", code);
        }
        // 涵虚垂纶留在每周 —— 别把整族一起搬走
        let dy: String = c
            .query_row(
                "SELECT cycle FROM task_templates WHERE task_code='zsx_w_diaoyu' AND archived_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dy, "weekly", "帮派钓鱼（涵虚垂纶）是周任务，不能被误挪到每日");
    }

    // ══════════════════════════════════════════════════════════════════════
    // v4.0.0：副本从「一列塞多个」→「副本 × 难度」
    //
    // 用户原话（2026-09-23，附截图）：
    //   「5人困难本逐一列出具体是哪5个，并支持打一个即勾选完成一个；
    //     动态困难副本单独分类，不得与其他副本混在一起」
    // 根因：一条模板的名字指向**一组**副本（"每周五人困难本"），而矩阵里只有一格可点 ——
    //   打一个就等于整组打勾（假完成），打不完就永远没法打勾（虚欠）。
    //   现有守卫（looks_parallel / 名字并列）只查「、」「/」这类并列写法，
    //   查不出"每周五人困难本"这种**类别名**，所以另造断言。
    // ══════════════════════════════════════════════════════════════════════

    /// 造一条"老库遗留"模板（只给必填列，其余走默认/NULL）
    fn insert_legacy_template(conn: &Connection, uuid: &str, code: &str, cycle: &str) {
        conn.execute(
            "INSERT INTO task_templates
               (uuid, game_id, task_code, name, cycle, reset_confidence,
                prerequisites_json, limits_json, costs_json, rewards_json,
                confidence, is_official_task, version_locked, sources_json,
                last_verified_at, created_at, updated_at)
             SELECT ?1, g.id, ?2, ?2, ?3, 'unconfirmed',
                    '[]','[]','[]','[]', 'unconfirmed', 1, 1, '[]', 0, 0, 0
               FROM games g WHERE g.code='zsx'",
            rusqlite::params![uuid, code, cycle],
        )
        .unwrap();
    }

    #[test]
    fn 迁移0028会把类别式副本模板归档并换成副本乘难度() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // ── 造"老库现场" ──
        // 新库里这 4 个 task_code 已经不存在（seed 换成了新 code），所以直接插回来。
        insert_legacy_template(&c, "legacy-putong", "zsx_d_putong", "daily");
        insert_legacy_template(&c, "legacy-5ren", "zsx_w_5ren", "weekly");
        insert_legacy_template(&c, "legacy-dongtai", "zsx_w_dongtai", "weekly");
        insert_legacy_template(&c, "legacy-raid", "zsx_w_raid", "weekly");
        // 噩梦本在新库里是存在的 —— 把它还原成"老库的样子"（旧名字、没有分类）
        c.execute(
            "UPDATE task_templates SET name='5人噩梦副本', category=NULL,
                    quota_pool_code=NULL, quota_units_per_run=NULL
              WHERE task_code='zsx_w_5nightmare'",
            [],
        )
        .unwrap();
        // 老库的所有模板都还没有新列的值（这正是 backfill 存在的理由）
        c.execute(
            "UPDATE task_templates SET category=NULL, quota_pool_code=NULL, quota_units_per_run=NULL",
            [],
        )
        .unwrap();

        let before: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE archived_at IS NULL AND task_code IN
                        ('zsx_d_putong','zsx_w_5ren','zsx_w_dongtai','zsx_w_raid')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(before, 4, "前置条件：应有 4 条类别式旧模板未归档");

        // ── 执行**真实的** 0028（数据搬迁；可重放，所以才测得了）──
        let sql = MIGRATIONS
            .iter()
            .find(|m| m.version == 28)
            .expect("0028_dungeon_remap 必须已注册进 MIGRATIONS")
            .sql;
        c.execute_batch(sql).unwrap();
        // 回填新列（老库路径上真正会跑的那一条）
        c.execute_batch(SEED_TASK_META_BACKFILL).unwrap();

        // ① 4 条类别式旧模板被**软删除**（还在，可追溯 / 可取消归档）
        let after: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE archived_at IS NULL AND task_code IN
                        ('zsx_d_putong','zsx_w_5ren','zsx_w_dongtai','zsx_w_raid')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(after, 0, "0028 执行后不应还有未归档的类别式旧模板");
        let kept: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code IN
                   ('zsx_d_putong','zsx_w_5ren','zsx_w_dongtai','zsx_w_raid')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 4, "归档是软删除：旧行必须还在，不能删");

        // ② 5 人困难本 = **5 个具体副本**，各一条、都在 dungeon_hard5 栏
        // ★ v4.29.0：以下三类「副本分类计数」断言**必须限定到 zsx** ——
        //   它们测的是 0028/0029 这两条**只作用于 zsx** 的迁移。
        //   此前不限定 game_id，隐含假设「只有 zsx 有 dungeon_* 模板」；
        //   加入 dhxy2/tx3 后该假设不再成立（会把别款游戏的副本也算进来）。
        //   这是修正测试的隐含前提，不是放松守卫。
        let names: Vec<String> = {
            let mut st = c
                .prepare(
                    "SELECT name FROM task_templates
                      WHERE category='dungeon_hard5' AND archived_at IS NULL
                        AND game_id=(SELECT id FROM games WHERE code='zsx') ORDER BY id",
                )
                .unwrap();
            st.query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        assert_eq!(
            names.len(),
            5,
            "5 人困难本必须逐一副本列出（用户要求『逐一列出具体是哪5个』），实际: {:?}",
            names
        );
        for nm in ["幻月归心劫", "斩恨踏蜚境", "护塔破冥幻", "雪岭斩三执", "梵境西游录"] {
            assert!(
                names.iter().any(|n| n.contains(nm)),
                "5 人困难本缺 {} —— 官方 7/8 公告逐一点名的就是这 5 个",
                nm
            );
        }

        // ③ 动态困难**单独一栏**，不与困难本混在一起（用户明确要求）
        let dyn_n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE category='dungeon_dynamic' AND archived_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dyn_n, 2, "动态困难应有 2 条（灵尊试道心 / 幽雀烬云巅）");
        let mixed: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE cycle='weekly' AND archived_at IS NULL
                    AND task_code IN ('zsx_w_5ren','zsx_w_dongtai')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(mixed, 0, "旧的类别式『动态困难副本』不能还留着，否则两处都有");

        // ④ 普通本单独一栏、保留显示（用户：「普通本基本不参与但必须保留显示」）
        let normal_n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE category='dungeon_normal' AND archived_at IS NULL
                    AND game_id=(SELECT id FROM games WHERE code='zsx')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(normal_n, 5, "普通本应逐一副本列出 5 条，并与困难本严格分开");
        let pure: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE archived_at IS NULL
                    AND game_id=(SELECT id FROM games WHERE code='zsx')
                    AND category IN ('dungeon_normal','dungeon_hard5')
                    AND NOT (category='dungeon_normal' AND cycle='daily')
                    AND NOT (category='dungeon_hard5' AND cycle='weekly')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pure, 0, "普通本=每日、困难本=每周；周期串了说明分类和周期对不上");

        // ⑤ 噩梦本：**不归档**，改成"已停用"标注 —— 记录与收益口径一分不动
        let (nm, cat, arch): (String, Option<String>, Option<i64>) = c
            .query_row(
                "SELECT name, category, archived_at FROM task_templates
                  WHERE task_code='zsx_w_5nightmare'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert!(arch.is_none(), "噩梦本不该被归档（归档会带来收益口径的静默变化）");
        assert!(nm.contains("已不开放"), "噩梦本名字必须标注『已不开放』，实际: {}", nm);
        assert_eq!(cat.as_deref(), Some("dungeon_legacy"), "噩梦本应归入『已停用』栏");

        // ⑥ 配额池存在且上限是 10（唯一真源）
        let cap: i64 = c
            .query_row(
                "SELECT weekly_cap FROM quota_pools WHERE code='zsx_silver_bag_1w'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cap, 10, "大型银两袋（1万）每周上限应为 10");

        // ⑦ 每个成员动作的单位数：普通本 1、困难本 2、动态困难 2
        for (cat, want) in [("dungeon_normal", 1i64), ("dungeon_hard5", 2), ("dungeon_dynamic", 2)] {
            let n: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM task_templates
                      WHERE category=?1 AND archived_at IS NULL
                        AND quota_pool_code='zsx_silver_bag_1w'
                        AND quota_units_per_run=?2",
                    rusqlite::params![cat, want],
                    |r| r.get(0),
                )
                .unwrap();
            let total: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM task_templates WHERE category=?1 AND archived_at IS NULL
                       AND game_id=(SELECT id FROM games WHERE code='zsx')",
                    rusqlite::params![cat],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(
                n, total,
                "{} 里每条动作都应声明与池的关系（units={}）：普通本 1 个 / 困难本 2 个 / 动态困难 2 个",
                cat, want
            );
        }
    }

    /// ★ 池上限只能有一处（quota_pools.weekly_cap）。
    ///
    /// 这条守的是**上一版那个错误换了件衣服**：
    /// 旧版把「每周可获取 10 次」写进**每一条**副本模板的 limits_json，
    /// 于是软件表达出来的是"每个副本各自 10 次"，池子的语义被摊平成 N 个上限，
    /// 「打满后其余副本不再产出」在界面上根本无从体现。
    /// 只要有人（或下一个 AI）觉得"顺手写一下更清楚"，这个错误就会回来 —— 所以钉住它。
    #[test]
    fn 引用共享配额池的限制项不得自带上限() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        let mut st = c
            .prepare(
                "SELECT task_code, limits_json FROM task_templates
                  WHERE archived_at IS NULL AND limits_json LIKE '%quota_pool%'",
            )
            .unwrap();
        let rows: Vec<(String, String)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(
            !rows.is_empty(),
            "前置条件：应至少有一条模板引用共享配额池（否则这条守卫是空转）"
        );

        let mut bad: Vec<String> = Vec::new();
        for (code, json) in &rows {
            let v: serde_json::Value = match serde_json::from_str(json) {
                Ok(v) => v,
                Err(e) => {
                    bad.push(format!("{} limits_json 不是合法 JSON: {}", code, e));
                    continue;
                }
            };
            if let Some(arr) = v.as_array() {
                for it in arr {
                    if it.get("quota_pool").is_some() {
                        let m = it.get("max").unwrap_or(&serde_json::Value::Null);
                        if !m.is_null() {
                            bad.push(format!("{} · 引用了池却自带 max={}", code, m));
                        }
                    }
                }
            }
        }
        assert!(
            bad.is_empty(),
            "池上限只能有一处（quota_pools.weekly_cap），模板里不得重复声明；\
             否则『打满后其余副本不再产出』就退化成『每个副本各自一个上限』：{:#?}",
            bad
        );
    }

    /// 活跃模板的 category 必须在白名单内（拼错会静默掉进"未分类"）。
    /// ★ v4.74.6：仅检查内置种子模板 —— 用户自建 / 用户改过的模板允许使用任意分类。
    #[test]
    fn 活跃模板的副本分类必须在白名单内() {
        const OK: [&str; 13] = [
            "dungeon_normal", "dungeon_hard5", "dungeon_dynamic", "dungeon_raid",
            "dungeon_glory", "dungeon_legacy", "field", "guild", "daily_life", "season",
            // ★ v4.22.0：冒险岛怀旧服官方组队任务的栏目。
            //   三处白名单必须同步：本数组 / ChecklistPanel.tsx 的 CATEGORY_ORDER /
            //   scripts/gen_task_seed.cjs 的 CATEGORIES。少改一处就会静默掉进「未分类」。
            "party_quest",
            // ★ v4.73.1：周常副本（秘境 / 洞天）。dungeon_normal 被 0028 守卫限定为
            //   「日常普通本 5 条」，周常副本塞进去会同时违反 0028 与前端默认折叠。
            "dungeon_weekly",
            // ★ v4.73.2：竞技（问道试龙 星轨）。跨服 PVP 玩法，产出武勋币 / 试龙玉。
            "pvp",
        ];
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let mut st = c
            .prepare(
                "SELECT task_code, category FROM task_templates
                  WHERE archived_at IS NULL AND category IS NOT NULL
                    AND version_locked = 1 AND task_code NOT LIKE 'u-%'",
            )
            .unwrap();
        let rows: Vec<(String, String)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let mut bad: Vec<String> = Vec::new();
        for (code, cat) in rows {
            if !OK.contains(&cat.as_str()) {
                bad.push(format!("{} = {:?}", code, cat));
            }
        }
        assert!(
            bad.is_empty(),
            "category 不在白名单里 → 前端会渲染成『未分类』且不会被任何人发现。允许值: {:?}；实际越界: {:#?}",
            OK,
            bad
        );
    }

    // ══════════ v4.17.0（P0-1）迁移事务化 ══════════

    /// 迁移中途失败必须整体回滚，不能留下半截库
    ///
    /// 造库手法：先建一个**缺列**的 schema_migrations（只有 version，没有 name/applied_at）。
    /// run() 里的 `CREATE TABLE IF NOT EXISTS` 看到表已存在会跳过，
    /// 于是 0001 的建表照常执行，但随后的
    /// `INSERT INTO schema_migrations (version, name, applied_at)` 必然失败 ——
    /// 这是一个可控、可复现的"中途失败"，正好用来验证回滚。
    #[test]
    fn 迁移中途失败必须整体回滚() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY)")
            .unwrap();

        let r = run(&c);
        assert!(r.is_err(), "缺列的 schema_migrations 必须让 run() 失败");

        let msg = format!("{}", r.unwrap_err());
        assert!(
            msg.contains("已回滚"),
            "错误信息必须告诉调用方已经回滚，实际: {}",
            msg
        );

        // ① 事务没泄漏：失败后连接必须回到自动提交
        assert!(
            c.is_autocommit(),
            "失败后连接必须已回滚，不能卡在事务里（会让后续所有读写静默失败）"
        );

        // ② 半截库不存在：0001 建的表全部回滚，只剩人为造的那一张
        let n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            n, 1,
            "回滚后应只剩人为造的 schema_migrations 一张表，实际 {} 张",
            n
        );

        // ③ 没有留下任何迁移记录
        let applied: i64 = c
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(applied, 0, "回滚后 schema_migrations 必须是空的");
    }

    /// 成功路径：事务正常提交，连接不留尾巴
    #[test]
    fn 迁移成功后事务必须已提交() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        assert!(c.is_autocommit(), "run() 成功返回后不能把连接留在事务里");
    }

    /// pending_count：新库 = 全部待应用，跑完 = 0（升级前快照靠它决定拍不拍）
    #[test]
    fn pending_count新库为全部跑完为零() {
        let c = Connection::open_in_memory().unwrap();
        assert_eq!(
            pending_count(&c),
            MIGRATIONS.len(),
            "空库（连 schema_migrations 都没有）应报告全部迁移待应用"
        );
        run(&c).unwrap();
        assert_eq!(pending_count(&c), 0, "跑完后不应再有未应用的迁移");
    }

    /// ★ 内容扩围批1（2026-10-29）：msg（冒险岛 GMS）/ tlbb（天龙八部）的内容
    /// **必须真的落库** —— 挡住"种子跑了但静默插入 0 行"。
    ///
    /// 为什么按**行数**钉死而不是只查 SQL 文本里写了没有：
    ///   本批是 `INSERT ... SELECT ... (SELECT id FROM games WHERE code=...)`，
    ///   一旦游戏行不存在、或执行顺序排在 `brick_profiles`（它才建 tlbb 游戏行）之前，
    ///   SELECT 会拿到 NULL game_id —— 轻则 NOT NULL 报错、重则（换成别的写法时）
    ///   返回空集直接**静默插 0 行且完全不报错**。界面上表现就是"内容还是空的"，
    ///   和根本没写这个种子一模一样。这是本项目反复踩过的同一族静默失效
    ///   （BUG-27 / BUG-28 / v4.118 那 16 条脏分类从未跑过测试）。
    ///   因此这里断言实际行数，而不是断言"文件里有 INSERT 语句"。
    #[test]
    fn 内容扩围批1的模板与攻略必须真的落库而不是静默零行() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        let tpl: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'msg_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tpl, 8, "msg（冒险岛 GMS）批1 应落 8 条模板；落 0 行 = 种子被静默跳过");

        let tpl_tlbb: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'tlbb_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tpl_tlbb, 9, "tlbb（天龙八部）批1 应落 9 条模板");

        let g: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM guide_entries WHERE title IN
                 ('冒险岛国际服（GMS）起步与稳定收入','冒险岛国际服 防骗与 RMT 红线',
                  '天龙八部 搬砖主线','天龙八部 货币规则与风控')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(g, 4, "批1 的 4 条起步攻略必须落库");

        // aion2 国服是 placeholder_only（未上线、用户不玩国服），批1 明确不含其内容。
        // 模板数 0 由 auto_fill::seed_tests::占位游戏必须保持零条模板 那条锁死。
        let aion2_tpl: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'aion2_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(aion2_tpl, 0, "批1 不得给 aion2 国服写入任何模板");
    }

    /// 守卫：批2（wf / mscw / dnd）的模板与攻略必须**真的落库**，不是静默插 0 行
    ///
    /// ★ 与批1 守卫同族（BUG-27/28 教训）：只查「SQL 文件里有 INSERT」是没用的 ——
    ///   `WHERE NOT EXISTS` 写错、game_id 取到 NULL、种子被跳过，
    ///   都会让脚本**执行成功但插入 0 行**，没有任何报错。必须按**行数**断言。
    /// 已做变异验证：注释掉 `execute_batch(SEED_TPL_BATCH2_20261029)` → 本守卫判红。
    #[test]
    fn 内容扩围批2的模板与攻略必须真的落库而不是静默零行() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        let wf: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'wf_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(wf, 7, "wf（星际战甲）批2 应落 7 条模板；落 0 行 = 种子被静默跳过");

        let mscw: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'mscw_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(mscw, 7, "mscw（冒险岛经典世界）批2 应落 7 条模板");

        let dnd: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'dnd_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dnd, 6, "dnd（Dark and Darker）批2 应落 6 条模板");

        let g: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM guide_entries WHERE title IN
                 ('星际战甲 搬砖主线','星际战甲 变现红线与坑',
                  '冒险岛经典世界 搬砖主线','冒险岛经典世界 三服经济不可混',
                  'Dark and Darker 搬砖主线','Dark and Darker 赛季清档与风控')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(g, 6, "批2 的 6 条起步攻略必须落库");

        // ★ 口径守卫：批2 一律不写收益/金价数字，reset_at 必须留空（官方未公开则不硬编码）
        let bad_reset: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE (task_code GLOB 'wf_*' OR task_code GLOB 'mscw_*' OR task_code GLOB 'dnd_*')
                    AND reset_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad_reset, 0, "批2 的 reset_at 必须一律为 NULL（不硬编码未公开的重置时刻）");

        let bad_conf: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE (task_code GLOB 'wf_*' OR task_code GLOB 'mscw_*' OR task_code GLOB 'dnd_*')
                    AND confidence != 'unconfirmed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad_conf, 0, "批2 的置信度必须统一为 unconfirmed，不得冒充已核实");
    }

    /// 守卫：批3（cs2 / df / yy16）的模板与攻略必须**真的落库**，不是静默插 0 行
    ///
    /// 与批1/批2 守卫同族（BUG-27/28 教训）：只查「SQL 文件里有 INSERT」没用 ——
    ///   `WHERE NOT EXISTS` 写错、game_id 取到 NULL、种子被跳过，都会让脚本
    ///   执行成功但插入 0 行，不报错。必须按**行数**断言。
    /// 已做变异验证：注释掉 `execute_batch(SEED_TPL_BATCH3_20261030)` → 本守卫判红。
    #[test]
    fn 内容扩围批3的模板与攻略必须真的落库而不是静默零行() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        let cs2: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'cs2_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cs2, 3, "cs2（反恐精英2）批3 应落 3 条模板；落 0 行 = 种子被静默跳过");

        let df: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'df_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(df, 7, "df（三角洲行动）批3 应落 7 条模板");

        let yy16: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'yy16_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(yy16, 8, "yy16（燕云十六声）批3 应落 8 条模板");

        let g: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM guide_entries WHERE title IN
                 ('反恐精英2(CS2) 搬砖主线','反恐精英2(CS2) 变现红线与坑',
                  '三角洲行动 搬砖主线','三角洲行动 日常清完红线',
                  '燕云十六声 搬砖主线','燕云十六声 日常循环与刷新')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(g, 6, "批3 的 6 条起步攻略必须落库");

        // 口径守卫：批3 一律不写收益/金价数字，reset_at 必须留空（不硬编码未公开/各源不一的重置时刻）
        let bad_reset: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE (task_code GLOB 'cs2_*' OR task_code GLOB 'df_*' OR task_code GLOB 'yy16_*')
                    AND reset_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad_reset, 0, "批3 的 reset_at 必须一律为 NULL（不硬编码重置时刻）");

        let bad_conf: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE (task_code GLOB 'cs2_*' OR task_code GLOB 'df_*' OR task_code GLOB 'yy16_*')
                    AND confidence != 'unconfirmed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad_conf, 0, "批3 的置信度必须统一为 unconfirmed，不得冒充已核实");
    }

    /// 守卫：内容扩围批4（lom）的模板与攻略必须真的落库，而不是静默零行。
    /// 与批1/批2/批3 守卫同族（BUG-27/28 教训）：只查「SQL 文件里有 INSERT」没用 ——
    ///   `WHERE NOT EXISTS` 写错、game_id 取到 NULL、种子被跳过，都会让脚本
    ///   执行成功但插入 0 行，不报错。必须按**行数**断言。
    /// 已做变异验证：注释掉 `execute_batch(SEED_TPL_BATCH4_20261030)` → 本守卫判红。
    #[test]
    fn 内容扩围批4的模板与攻略必须真的落库而不是静默零行() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        let lom: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'lom_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(lom, 5, "lom（诡秘之主）批4 应落 5 条模板；落 0 行 = 种子被静默跳过");

        let g: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM guide_entries WHERE title IN
                 ('诡秘之主 搬砖主线','诡秘之主 日常红线')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(g, 2, "批4 的 2 条起步攻略必须落库");

        // 口径守卫：批4 一律不写收益/金价数字，reset_at 必须留空（不硬编码未公开/各源不一的重置时刻）
        let bad_reset: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE task_code GLOB 'lom_*' AND reset_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad_reset, 0, "批4 的 reset_at 必须一律为 NULL（不硬编码重置时刻）");

        let bad_conf: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE task_code GLOB 'lom_*' AND confidence != 'unconfirmed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad_conf, 0, "批4 的置信度必须统一为 unconfirmed，不得冒充已核实");
    }

    /// 守卫：wowf（魔兽世界:无限）的 15 模板 + 7 攻略必须真的落库，而不是静默零行。
    /// 与批1~批4 守卫同族（BUG-27/28 教训）：只查「SQL 文件里有 INSERT」没用 ——
    ///   `WHERE NOT EXISTS` 写错、game_id 取到 NULL、迁移被跳过，都会让脚本
    ///   执行成功但插入 0 行，不报错。必须按**行数**断言。
    /// v4.140.0 起 wowf 内容归位到 **seed 阶段**的批5 脚本（单一真源）；
    /// 0063 已封存为 tombstone。已做变异验证：注释掉批5 的 execute_batch → 本守卫判红，
    /// 且 `迁移阶段不得污染seed门控表` 会同时守住「不许再把内容塞回迁移」的边界。
    #[test]
    fn 内容扩围批5的模板与攻略必须真的落库而不是静默零行() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        let wowf: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates WHERE task_code GLOB 'wowf_*'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(wowf, 15, "wowf（魔兽世界:无限）批5 应落 15 条模板；落 0 行 = 种子被静默跳过");

        let g: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM guide_entries
                  WHERE title IN
                 ('魔兽世界:无限 职业与种族速查（确认 + 通用框架）',
                  '魔兽世界:无限 副本与团队副本速查（确认 9 本）',
                  '魔兽世界:无限 地图与区域速查（泽风岛/海加尔山/辛德拉/河林 + 东/卡）',
                  '魔兽世界:无限 任务与循环机制（日常/周常/无限 框架）',
                  '魔兽世界:无限 搬砖主线（基于确认事实 + 通用框架）',
                  '魔兽世界:无限 新手起号与练级路线（天裔 泽风岛 1-12 → 1-60）',
                  '魔兽世界:无限 日常红线（重置时间未公开 / RMT 风险 / 无飞行）')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(g, 7, "批5 的 7 条攻略必须落库");

        // 口径守卫：批5 一律不写收益/金价数字，reset_at 必须留空（「无限」重置时刻官方未公布）
        let bad_reset: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE task_code GLOB 'wowf_*' AND reset_at IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad_reset, 0, "批5 的 reset_at 必须一律为 NULL（不硬编码未公布的重置时刻）");

        let bad_conf: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM task_templates
                  WHERE task_code GLOB 'wowf_*' AND confidence != 'unconfirmed'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad_conf, 0, "批5 的置信度必须统一为 unconfirmed，不得冒充已核实");
    }

    /// 守卫：迁移脚本里不能出现"不能在事务中执行"的语句
    ///
    /// 一旦有人往 migrations/ 里加了 VACUUM / PRAGMA journal_mode / ATTACH，
    /// run() 的 BEGIN 会直接失败或静默提交事务 —— 事务保护就名存实亡了。
    #[test]
    fn 迁移脚本不得包含事务禁忌语句() {
        const BANNED: &[&str] = &["vacuum", "attach ", "detach ", "pragma journal_mode"];
        for m in MIGRATIONS {
            let low = m.sql.to_lowercase();
            for b in BANNED {
                assert!(
                    !low.contains(b),
                    "migration {} ({}) 含事务禁忌语句 {:?} —— 它不能在 BEGIN/COMMIT 之间执行，\
                     会让整段事务保护失效。请把它挪出迁移脚本。",
                    m.version,
                    m.name,
                    b
                );
            }
        }
    }

    // ══════════════════════════════════════════════════════════════════════
    // ★ v4.73.0：runs 列 + 烽行险道模板守卫
    //
    // 根因（两层）：① zsx.json 从来没有烽行险道模板 → 矩阵没这一列
    //   （"每周 10 次打卡栏消失"）；② 一周期只能一行，打 3 次也显示 1/10。
    // ══════════════════════════════════════════════════════════════════════

    /// 0040 必须给 task_completions 加 runs 列，NOT NULL + DEFAULT 1。
    ///
    /// 默认 1 = 旧行（v4.73.0 之前录入）与旧 INSERT（不写 runs）行为零变化。
    /// 红验证方式：把 0040 从 MIGRATIONS 里摘掉，本例必红
    /// （`每个迁移文件都必须在MIGRATIONS中注册` 也会红 —— 双保险）。
    #[test]
    fn 迁移0040给task_completions加runs列且默认1() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // ① 列存在，且类型/约束符合迁移声明
        let mut st = c
            .prepare("PRAGMA table_info(task_completions)")
            .unwrap();
        let cols: Vec<(String, String, i64, Option<String>)> = st
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let runs_col = cols
            .iter()
            .find(|(name, ..)| name == "runs")
            .expect("task_completions 必须有 runs 列（0040_completion_runs）");
        assert_eq!(runs_col.1, "INTEGER", "runs 是整数计数");
        assert_eq!(runs_col.2, 1, "runs NOT NULL —— 空值会让前端 N/M 显示成 NaN");
        assert_eq!(
            runs_col.3.as_deref(),
            Some("1"),
            "DEFAULT 1 = 不写 runs 的旧 INSERT 按 1 次记，行为零变化"
        );

        // ② 不写 runs 的 INSERT 落库后读出来必须是 1
        let (tpl, acct): (i64, i64) = c
            .query_row(
                "SELECT t.id, a.id FROM task_templates t JOIN accounts a ON a.game_id=t.game_id
                  LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        c.execute(
            "INSERT INTO task_completions
               (uuid, template_id, account_id, character_id, cycle_key, completed_at,
                fill_source, fill_confidence, is_draft, outputs_json, created_at)
             VALUES ('t-0040-default', ?1, ?2, NULL, 'daily-x', 0,
                     'manual', 'observed', 0, '[]', 0)",
            rusqlite::params![tpl, acct],
        )
        .unwrap();
        let v: i64 = c
            .query_row(
                "SELECT runs FROM task_completions WHERE uuid='t-0040-default'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v, 1, "不写 runs 的旧路径必须按 1 次记");
    }

    /// 烽行险道模板必须在种子库里，且角色级周限 = 10 次。
    ///
    /// 这条守"每周 10 次打卡栏消失"的数据层根因：模板不在库里 →
    /// 矩阵永远没有这一列，前端再对也渲染不出来。
    /// 红验证方式：从 zsx.json 删掉 zsx_w_fengxing 再重生成种子，本例必红。
    #[test]
    fn 烽行险道模板在种子库且周限10次() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let (cycle, cat, limits): (String, String, String) = c
            .query_row(
                "SELECT cycle, category, limits_json FROM task_templates
                  WHERE task_code='zsx_w_fengxing' AND archived_at IS NULL",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(cycle, "weekly", "烽行险道是周常任务");
        assert_eq!(cat, "field", "分类走大世界（field）—— 与白名单三处同步");
        let arr = serde_json::from_str::<serde_json::Value>(&limits).unwrap();
        let arr = arr.as_array().unwrap();
        let lim = arr
            .iter()
            .find(|x| x.get("scope").and_then(|v| v.as_str()) == Some("character")
                && x.get("period").and_then(|v| v.as_str()) == Some("weekly"))
            .expect("烽行险道必须有角色级周限条目");
        assert_eq!(lim.get("max").and_then(|v| v.as_i64()), Some(10), "官方口径：每周 10 次");
        assert_eq!(lim.get("unit").and_then(|v| v.as_str()), Some("次"));
        let note = lim.get("note").and_then(|v| v.as_str()).unwrap_or("");
        assert!(
            note.contains("前 3 次"),
            "上限说明必须保留「前 3 次有额外奖励」"
        );
    }

    /// ★ v4.73.3：角色手动排序（sort_order）的三条行为，全部在真库上验。
    ///
    /// 为什么必须落到真库而不是只查源码字符串：
    ///   sort_order 的正确性一半在 SQL（触发器）里。源码断言只能证明"写了"，
    ///   证明不了"生效"——而触发器写错（比如 WHEN 条件反了）时
    ///   所有测试照样绿，只是新角色每次都抢到第一位。
    fn fresh_db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version    INTEGER PRIMARY KEY,
                name       TEXT NOT NULL,
                applied_at INTEGER NOT NULL)",
        )
        .unwrap();
        for m in MIGRATIONS.iter() {
            c.execute_batch(m.sql).unwrap();
            c.execute(
                "INSERT OR REPLACE INTO schema_migrations (version, name, applied_at)
                 VALUES (?1, ?2, ?3)",
                rusqlite::params![m.version, m.name, 0i64],
            )
            .unwrap();
        }
        c
    }

    /// 插一个账号（区服），返回其 id
    fn mk_account(c: &Connection) -> i64 {
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES ('g-test','zsx','诛仙世界',0,0)",
            [],
        )
        .unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        c.execute(
            "INSERT INTO accounts (uuid, game_id, label, created_at, updated_at)
             VALUES ('a-test', ?1, '测试区', 0, 0)",
            rusqlite::params![gid],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    fn mk_char(c: &Connection, aid: i64, name: &str, is_main: bool) -> i64 {
        c.execute(
            "INSERT INTO characters (uuid, account_id, name, is_main, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'active', 0, 0)",
            rusqlite::params![format!("u-{}", name), aid, name, is_main as i64],
        )
        .unwrap();
        c.last_insert_rowid()
    }

    #[test]
    fn 新角色插入后必须排在末尾而不是抢第一位() {
        let c = fresh_db();
        let aid = mk_account(&c);
        let a = mk_char(&c, aid, "甲", false);
        let b = mk_char(&c, aid, "乙", false);
        let cc = mk_char(&c, aid, "丙", false);

        // 全部 sort_order = 0（没排过）→ 按 id（插入先后）
        let order: Vec<String> = c
            .prepare("SELECT name FROM characters ORDER BY sort_order = 0, sort_order, id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(order, vec!["甲", "乙", "丙"], "未排序的行必须按插入先后");

        // 手动排过之后，新插入的（仍是 0）必须落到**最后**
        for (i, id) in [cc, a, b].iter().enumerate() {
            c.execute(
                "UPDATE characters SET sort_order=?1 WHERE id=?2",
                rusqlite::params![(i + 1) as i64, id],
            )
            .unwrap();
        }
        let d = mk_char(&c, aid, "丁", false);
        let order: Vec<String> = c
            .prepare("SELECT name FROM characters ORDER BY sort_order = 0, sort_order, id")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            order,
            vec!["丙", "甲", "乙", "丁"],
            "新角色（sort_order=0）必须排到已排序行的后面，否则会顶乱用户排好的顺序"
        );
        let _ = d;
    }

    #[test]
    fn 手动排序后顺序必须是用户给的那一条且可重复提交() {
        let c = fresh_db();
        let aid = mk_account(&c);
        let a = mk_char(&c, aid, "甲", false);
        let b = mk_char(&c, aid, "乙", false);
        let d = mk_char(&c, aid, "丁", false);

        let names_of = |ids: &[i64]| -> Vec<String> {
            let ph = ids.iter().map(|_| "?").collect::<Vec<_>>().join(",");
            let sql = format!(
                "SELECT name FROM characters WHERE id IN ({}) ORDER BY sort_order = 0, sort_order, id",
                ph
            );
            let mut st = c.prepare(&sql).unwrap();
            let it = ids.iter().copied().collect::<Vec<_>>();
            st.query_map(rusqlite::params_from_iter(it), |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };

        // 颠倒：丁 → 乙 → 甲
        let want = vec![d, b, a];
        for (i, id) in want.iter().enumerate() {
            c.execute(
                "UPDATE characters SET sort_order=?1 WHERE id=?2",
                rusqlite::params![(i + 1) as i64, id],
            )
            .unwrap();
        }
        assert_eq!(names_of(&want), vec!["丁", "乙", "甲"], "排序必须精确生效");

        // 幂等：同一份顺序再写一遍，结果不能变（重试安全）
        for (i, id) in want.iter().enumerate() {
            c.execute(
                "UPDATE characters SET sort_order=?1 WHERE id=?2",
                rusqlite::params![(i + 1) as i64, id],
            )
            .unwrap();
        }
        assert_eq!(
            names_of(&want),
            vec!["丁", "乙", "甲"],
            "重复提交同一份顺序必须得到同一结果（否则重试会把顺序越推越乱）"
        );
    }

    /// ★ v4.75.0：角色排序的两处查询必须引用同一套常量。
    ///
    /// v4.73.3 的做法是「两处各写同一串字面量 + 本测试比对字面量」；
    /// v4.75.0 起与 0043 的模板排序看齐：键抽成 `core::account` 的两个常量，
    /// 两处（矩阵 / 名录）引用常量 —— 「分叉」在编译期就不可能发生。
    /// 同时账号（分组）排序键（ACCOUNT_SORT_KEY）也必须在同一批查询里，
    /// 否则「角色序用户可调、账号序还是字典序」会再次分裂。
    #[test]
    fn 角色与账号排序的两处查询必须用同一套常量() {
        let chk = include_str!("../core/checklist.rs");
        let chr = include_str!("../ipc/character.rs");
        let acct = include_str!("../core/account.rs");
        for (f, src) in [
            ("core/checklist.rs", chk),
            ("ipc/character.rs", chr),
        ] {
            for key in ["ACCOUNT_SORT_KEY", "CHARACTER_SORT_KEY"] {
                assert!(
                    src.contains(key),
                    "{} 的排序必须引用共享常量 {} —— 另写一套口径就会让矩阵和名录的顺序对不上",
                    f,
                    key
                );
            }
        }
        // 常量本身必须定义在 core/account.rs，且带哨兵语义
        assert!(
            acct.contains("pub const ACCOUNT_SORT_KEY"),
            "ACCOUNT_SORT_KEY 必须定义在 core/account.rs"
        );
        assert!(
            acct.contains("pub const CHARACTER_SORT_KEY"),
            "CHARACTER_SORT_KEY 必须定义在 core/account.rs"
        );
        // 字面量不许在这两个查询文件里手写复刻
        for (f, src) in [("core/checklist.rs", chk), ("ipc/character.rs", chr)] {
            assert!(
                !src.contains("CASE WHEN ch.sort_order = 0"),
                "{} 不许手写角色排序键，必须引用 CHARACTER_SORT_KEY",
                f
            );
            assert!(
                !src.contains("CASE WHEN a.sort_order = 0"),
                "{} 不许手写账号排序键，必须引用 ACCOUNT_SORT_KEY",
                f
            );
        }
        // 回填也要在（少了它，升级后第一眼看到的排列会变）
        let mig41 = include_str!("migrations/0041_character_sort_order.sql");
        assert!(
            mig41.contains("ALTER TABLE characters ADD COLUMN sort_order"),
            "0041 必须加 sort_order 列"
        );
        assert!(
            mig41.contains("WHERE sort_order = 0"),
            "0041 必须回填存量行的 sort_order"
        );
        let mig44 = include_str!("migrations/0044_account_sort_order.sql");
        assert!(
            mig44.contains("ALTER TABLE accounts ADD COLUMN sort_order"),
            "0044 必须给 accounts 加 sort_order 列"
        );
        assert!(
            mig44.contains("WHERE sort_order = 0"),
            "0044 必须回填存量账号的 sort_order"
        );
    }

    /// ★ v4.75.0：角色重排的序号必须从 1 开始写。
    ///
    /// 这是 v4.73.3~v4.74.8 一直活着的真 bug 的源码级守卫：
    ///   旧实现 `sort_order = i`（i 从 0 开始）与排序键的哨兵语义相冲，
    ///   提交列表第一条拿到 0 → 被判成「没排过」→ 跳到整组最后。
    ///   行为级回归在 `core/account.rs` 的「角色重排后第一条不许掉到末尾」，
    ///   这里再钉一道源码形状，双重保险。
    #[test]
    fn 角色重排序号从1开始() {
        let acct = include_str!("../core/account.rs");
        assert!(
            acct.contains("(i + 1) as i64"),
            "reorder_characters 必须写 (i + 1) —— 写成 i 会把第一条送进哨兵分支掉到末尾"
        );
    }

    /// ★ v4.74.4：任务模板（打卡栏位）的手动排序。
    ///
    /// 与 0041 同族，但两处口径的防漂移手段**更进一步**：
    /// 0041 是"两处各写同一串字面量 + 本测试比对"，
    /// 0043 直接抽成 `core::template::TEMPLATE_SORT_KEY` 常量供两处引用 ——
    /// 于是"分叉"在编译期就不可能发生。本测试守住的是：
    /// ① 列真加上了、回填真在；② 两处**都没有**另抄一份字面量。
    #[test]
    fn 迁移0043给task_templates加sort_order列且排序键只有一份() {
        let c = fresh_db();
        // ★ 不用 `pragma_table_info` 探列：migrate.rs 有守卫「全仓 sql 引用的表在
        //   run 之后都真实存在」，它会把 pragma_table_info 当成一张表名而判红。
        //   直接 SELECT 这一列 —— 列不存在就是 "no such column"，同样是硬失败。
        let probe = c.prepare("SELECT sort_order FROM task_templates LIMIT 1");
        assert!(
            probe.is_ok(),
            "0043 必须给 task_templates 加 sort_order 列（打卡栏位的拖拽排序靠它落库）"
        );

        let mig = include_str!("migrations/0043_task_template_sort_order.sql");
        assert!(
            mig.contains("ALTER TABLE task_templates ADD COLUMN sort_order"),
            "0043 必须加 sort_order 列"
        );
        assert!(
            mig.contains("WHERE sort_order = 0"),
            "0043 必须回填存量行 —— 少了它，升级后所有栏位都是 0（=未排序）会整体掉到末尾"
        );

        // 两处查询都必须引用共享常量，且**不许**再手写一份 CASE WHEN
        let chk = include_str!("../core/checklist.rs");
        let tpl = include_str!("../core/template.rs");
        for (f, src) in [("core/checklist.rs", chk), ("core/template.rs", tpl)] {
            assert!(
                src.contains("TEMPLATE_SORT_KEY"),
                "{} 的任务排序必须引用共享常量 TEMPLATE_SORT_KEY —— 另写一套就会让\
                 「模板页拖好的顺序」和「矩阵里的列顺序」对不上",
                f
            );
        }
        // 除常量定义处外，别处不得再出现手写副本
        let defs = tpl.matches("CASE WHEN sort_order = 0 THEN 1 ELSE 0 END").count();
        assert_eq!(
            defs, 1,
            "排序键字面量只允许在 TEMPLATE_SORT_KEY 的定义里出现一次（实测 {} 处）—— \
             多一处就意味着有人又抄了一份",
            defs
        );
        assert!(
            !chk.contains("CASE WHEN sort_order = 0 THEN 1 ELSE 0 END"),
            "core/checklist.rs 不许手写排序键，必须引用 TEMPLATE_SORT_KEY"
        );
    }

    /// ★ v4.74.4：栏位排序的语义 —— 已排过的按 sort_order；**没排过（0）排最后**；
    /// 且重排必须**从 1 开始**（写成 0 会把第一条判成"没排过"从而掉到末尾）。
    #[test]
    fn 栏位排序语义_未排序排最后且序号从1开始() {
        let c = fresh_db();
        // ★ fresh_db() 只跑迁移、不跑 seed（games 是 seed_accounts.sql 播种的），
        //   所以这里必须自己插一个游戏 —— 直接查 code='zsx' 会 QueryReturnedNoRows。
        c.execute(
            "INSERT INTO games (uuid, code, name_cn, created_at, updated_at)
             VALUES ('g-tplsort','zsx','诛仙世界',0,0)",
            [],
        )
        .unwrap();
        let gid: i64 = c
            .query_row("SELECT id FROM games WHERE code='zsx'", [], |r| r.get(0))
            .unwrap();
        let mk = |name: &str| -> i64 {
            c.execute(
                "INSERT INTO task_templates (uuid, game_id, task_code, name, cycle, confidence, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'daily', 'unconfirmed', 1, 1)",
                rusqlite::params![format!("tt-t-{name}"), gid, format!("t_{name}"), name],
            )
            .unwrap();
            c.last_insert_rowid()
        };
        let a = mk("甲");
        let b = mk("乙");

        // ① 都没排过 → 按 id
        let names = |c: &Connection| -> Vec<String> {
            c.prepare(&format!(
                "SELECT name FROM task_templates WHERE game_id=?1 ORDER BY {}",
                crate::core::template::TEMPLATE_SORT_KEY
            ))
            .unwrap()
            .query_map([gid], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
        };
        assert_eq!(names(&c), vec!["甲", "乙"], "未排序的栏位必须按入库先后");

        // ② 重排成「乙、甲」，序号从 1 开始
        for (i, id) in [b, a].iter().enumerate() {
            c.execute(
                "UPDATE task_templates SET sort_order=?1 WHERE id=?2",
                rusqlite::params![(i + 1) as i64, id],
            )
            .unwrap();
        }
        assert_eq!(names(&c), vec!["乙", "甲"], "排序必须精确生效");

        // ③ 新入库的（sort_order=0）必须排到已排序的后面
        let _d = mk("丙");
        assert_eq!(
            names(&c),
            vec!["乙", "甲", "丙"],
            "新栏位必须落到末尾 —— 否则用户排好的顺序会被新任务顶乱"
        );

        // ④ 反例：把已排好的「乙」改回 0，它会**掉出**已排序组（哨兵组内部只按 id），
        //    于是排到甲后面 —— 这就是重排必须写 i+1 而不是按下标直接落库的原因。
        c.execute("UPDATE task_templates SET sort_order=0 WHERE id=?1", [b])
            .unwrap();
        assert_eq!(
            names(&c)[0],
            "甲",
            "sort_order=0 是「没排过」的哨兵：把已排好的行写回 0，它就掉出已排序组 —— \
             所以重排必须写 i+1，不能按下标直接落库"
        );
    }

    /// ★ v4.75.0：种子幂等守卫（真库冒烟抓到的存量 bug）。
    ///
    /// 起因：seed 里一条 `INSERT changelog_entries ... WHERE NOT EXISTS (title='A')`
    /// 后面紧跟 `UPDATE ... SET title='B' WHERE ...`（把 A 改名成 B）。
    /// 第二次 `run()` 时种子会再跑一遍，而 A 早被改名成 B，守卫永远查不到 → 每次启动
    /// 多插一条。用户真库里这条已累积 102 条重复（2026-10-17 实测）。
    /// 修复：守卫改查改名后的标题 B（见 scripts/seed_version.sql 4.54.0 条目注释）。
    /// 本测试钉住：**同一连接上 `run()` 两次，changelog_entries 不得增长**。
    #[test]
    fn 二次迁移种子不重复插入changelog() {
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();
        let first: i64 = c
            .query_row("SELECT COUNT(*) FROM changelog_entries", [], |r| r.get(0))
            .unwrap();
        assert!(first > 100, "种子应当写入完整 changelog 历史，实测 {} 条", first);

        // 模拟「第二次启动」：迁移已跳过（schema_migrations 已记），但种子会重跑
        run(&c).unwrap();
        let second: i64 = c
            .query_row("SELECT COUNT(*) FROM changelog_entries", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            first, second,
            "seed 必须幂等：第二次 run() 不得再插 changelog_entries（每次启动多插一行 = 真库海量重复）"
        );

        // 钉住具体那条坑：4.54.0「改名」条目在二次迁移后必须只剩 1 条
        let n: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM changelog_entries
                 WHERE version='4.54.0'
                   AND title='顺手修掉 v4.54.0 留在 DEVLOG.md 的缺陷：节序错位 + v4.52.0 标题被降级成普通文本'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1, "4.54.0 改名条目在二次迁移后必须仍是 1 条，实测 {}", n);

        // 同理 app_versions 也不许增长
        let v1: i64 = c
            .query_row("SELECT COUNT(*) FROM app_versions", [], |r| r.get(0))
            .unwrap();
        run(&c).unwrap();
        let v2: i64 = c
            .query_row("SELECT COUNT(*) FROM app_versions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v1, v2, "app_versions 在第三次 run() 后也不许增长");
    }
}

    #[test]
    fn p11公告源批量实测迁移后状态符合预期_v4_82_0() {
        // 全新库跑完整迁移：种子先播种（enabled=0 + 首页 URL），P1-1 三个种子再按守卫 UPDATE。
        let c = Connection::open_in_memory().unwrap();
        run(&c).unwrap();

        // 一、6 款可配：必须启用、四通道选择器齐全、URL 指向实测页面
        let want: Vec<(&str, &str)> = vec![
            ("as-dnf", "https://dnf.qq.com/webplat/info/news_version3/119/495/498/m23006/list_1.shtml"),
            ("as-poe2", "https://poe2.qq.com/webplat/info/news_version3/61550/61917/61920/m22868/list_1.shtml"),
            ("as-wow", "https://wow.blizzard.cn/news/"),
            ("as-mhxy", "https://xyq.163.com/news/update/"),
            ("as-dhxy2", "https://xy2.163.com/news/"),
            ("as-tx3", "https://tx3.163.com/news/update/index.html"),
        ];
        for (uuid, url) in &want {
            let (en, u, l, t, li, d): (i64, String, Option<String>, Option<String>, Option<String>, Option<String>) =
                c.query_row(
                    "SELECT enabled, url, list_selector, title_selector, link_selector, date_selector
                     FROM announcement_sources WHERE uuid=?1",
                    [uuid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                )
                .unwrap_or_else(|e| panic!("{} 查询失败: {}", uuid, e));
            assert_eq!(en, 1, "{} 迁移后应启用", uuid);
            assert_eq!(&u, url, "{} 的 URL 应为实测页面", uuid);
            for (name, sel) in [("list", &l), ("title", &t), ("link", &li), ("date", &d)] {
                assert!(sel.as_deref().map_or(false, |s| !s.trim().is_empty()),
                        "{} 的 {} 选择器不许为空", uuid, name);
            }
        }

        // 二、3 款暂时不可配：维持停用、不配选择器、note 写明实测结论
        for uuid in ["as-ms", "as-tli", "as-aion2"] {
            let (en, l, note): (i64, Option<String>, Option<String>) = c
                .query_row(
                    "SELECT enabled, list_selector, note FROM announcement_sources WHERE uuid=?1",
                    [uuid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(en, 0, "{} 是暂时不可配，必须维持停用", uuid);
            assert!(l.is_none(), "{} 不该配选择器（配了也抓不到，只会界面说谎）", uuid);
            let note = note.unwrap_or_default();
            assert!(note.contains("2026-10-18"), "{} 的 note 必须写明实测日期", uuid);
            assert!(
                note.contains("json_api") || note.contains("JS 空壳"),
                "{} 的 note 必须写明不可配原因（JSON API / JS 渲染）",
                uuid
            );
        }

        // 三、幂等：再跑一次 run()，启用数/URL/note 都不许变
        let before: Vec<(String, i64, String)> = {
            let mut stmt = c
                .prepare("SELECT uuid, enabled, COALESCE(note,'') FROM announcement_sources ORDER BY uuid")
                .unwrap();
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            rows
        };
        run(&c).unwrap();
        let after: Vec<(String, i64, String)> = {
            let mut stmt = c
                .prepare("SELECT uuid, enabled, COALESCE(note,'') FROM announcement_sources ORDER BY uuid")
                .unwrap();
            let rows = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            rows
        };
        assert_eq!(before, after, "二次迁移后 announcement_sources 必须原样（守卫式 UPDATE 幂等）");
    }
