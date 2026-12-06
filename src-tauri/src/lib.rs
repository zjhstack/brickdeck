// BrickDeck 库入口
//
// ⚠️ 本产品为网游决策支持工具：只读感知、账本核算、日程提醒。
//    绝不向游戏发送任何输入，绝不读取游戏内存，绝不做注入。
//    详见 AGENTS.md 六条红线。
//
// ★ 架构（踩过坑，别改回去）：
//    Tauri 2 官方模板要求【启动逻辑放 lib.rs】，main.rs 只做一行调用。
//    曾把完整逻辑写在 main.rs 的 pub fn run()，而 main() 却调用 brickdeck_lib::run()
//    ——那个函数是空的，于是程序启动后立刻退出，窗口一闪就没，且无任何报错。
//    现在逻辑全在这里，main.rs 只剩 `brickdeck_lib::run()`。

pub mod core;
pub mod data;
pub mod ipc;

// ★ v4.8.0 真实性审计守卫（仅测试期编译，release 不进二进制）
#[cfg(test)]
mod audit;
#[cfg(test)]
mod audit_db;

use std::sync::Mutex;

use tauri::Manager;

pub fn run() {
    core::boot::init_metrics(); // ★ P0 首屏埋点：最早记录基准点（零开销）
    core::boot::log("=== BrickDeck 启动 ===");

    tauri::Builder::default()
        // ★ T-UI-13 全局热键：游戏在前台时 F1/F2/F3 也能呼起本应用的动作。
        //   插件只做"监听"，本应用注册后不向任何窗口发送按键（红线 R1/R2）。
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        // ★ v4.97.0（B3 本地 MV）：系统文件选择框。
        //   为什么必须用它：Tauri v2 的 invoke 载荷整体 JSON.stringify，
        //   <input type=file> 读到的 Uint8Array 会被展开成数字数组 ——
        //   几百 MB 的视频会把 IPC 通道撑爆。改用插件拿**路径**，
        //   Rust 侧 fs::copy 流式拷贝，字节不过 IPC（见 ipc/video.rs）。
        .plugin(tauri_plugin_dialog::init())
        // ★ 页面加载留痕：主窗口/浮窗的页面到底有没有加载起来，只看日志。
        //   排查"界面像没反应"时分两种：页面压根没加载（没有 PAGE 行）
        //   vs 页面加载了但前端 JS 没跑通（有 PAGE 行、没有前端调用的痕迹）。
        .on_page_load(|webview, payload| {
            let ev = match payload.event() {
                tauri::webview::PageLoadEvent::Started => "开始",
                tauri::webview::PageLoadEvent::Finished => "完成",
            };
            core::boot::log(&format!(
                "[PAGE] {} {} 加载{}",
                webview.label(),
                payload.url(),
                ev
            ));
            // ★ P0 首屏埋点：页面加载完成（WebView 这一侧），只记首屏第一次。
            if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
                core::boot::mark_page_finished_once();
            }
        })
        .setup(|app| {
            // ★ v4.17.0（P0-2）：单实例锁必须在**开库之前**抢。
            //   原因：boot.rs 里那次"多开 → 抢不到 SQLite 锁 → 误判库坏 → 降级内存库"
            //   的事故，根因就是两个实例同时开同一个库。先判身份，
            //   后面开库失败时才能把"可能是多开"和"库真的坏了"区分开。
            core::instance::acquire();
            if core::instance::is_secondary() {
                core::boot::log("⚠ 检测到另一个 BrickDeck 正在运行，本次为副实例");
            }

            // ★ 启动全过程记日志；数据库失败降级到内存库，绝不闪退
            let conn = core::boot::open_or_degrade(app.handle());
            app.manage(Mutex::new(conn));
            core::boot::mark("db_ready"); // ★ P0 首屏埋点：库就绪
            core::boot::log("✓ 数据库就绪，启动完成");
            // ★ v4.144.0：启动即在后台预热外部/可播榜快照（独立连接、全局去重、
            //   不占主 DB 锁）。用户打开音乐板块时通常已拉好，首开秒开；拉完 emit
            //   `charts-updated` 通知前端刷新。失败也只是不发成功态，旧快照原样保留。
            core::chart_prefetch::kickoff(app.handle(), false);
            // ★ Phase 0：启动提醒调度器（后台线程，每 ~300s 评估 DB 条件并推送 Tauri 事件）。
            //   纯信息层：只读 SQLite、只 emit 事件，绝不触碰游戏进程。
            let scheduler = core::scheduler::Scheduler::new();
            app.manage(scheduler.clone());
            core::scheduler::start_scheduler(app.handle().clone(), scheduler);

            // ★ 无头自检入口（只在显式要求时走，正常启动完全不受影响）。
            //   为什么需要它：桌面浮窗（T-INFRA-04）必须真起一个窗口才验得出来，
            //   单测里做不了、也不该在 CI 上弹窗。触发方式：
            //     brickdeck.exe --selfcheck=hud          ← 首选（命令行参数）
            //     BRICKDECK_SELFCHECK=hud brickdeck.exe  ← 备选（环境变量）
            //
            //   ⚠️ **这里只登记待办，不直接建窗** —— 两条实测教训：
            //     ① 环境变量可能传不进子进程：同一个 shell 命令里设好再起 exe，
            //        子进程 `var()` 拿到 Err，自检会**静默不执行**（程序照常起界面）；
            //        所以参数是首选通道。
            //     ② 在 `setup` 里直接 `WebviewWindowBuilder::build()` 会**死锁** ——
            //        建窗动作要投回主线程，而事件循环这时还没跑起来。现象是日志停在
            //        "数据库就绪"、连自检那行都不打、进程既不退出也不报错。
            //        → 改为置一个标记，等界面起来后由前端 IPC 触发，
            //          走的正是用户点「弹出到桌面」的同一条路径。
            //   自检结果写进 `%LOCALAPPDATA%\BrickDeck\startup.log`（release 版没有控制台）。
            let selfcheck = std::env::args()
                .skip(1)
                .find_map(|a| a.strip_prefix("--selfcheck=").map(|s| s.to_string()))
                .or_else(|| std::env::var("BRICKDECK_SELFCHECK").ok());
            if let Some(what) = selfcheck {
                if what == "hud" {
                    ipc::hud::mark_selfcheck_pending();
                    core::boot::log("[SELFCHECK] 已登记 hud 自检请求，等界面启动后执行");

                    // ★ 兜底线程：正常路径是前端起来后走 IPC 触发（= 用户点「弹出到桌面」
                    //   的同一条路径）。但"前端顶层调用"这条链本身也可能断（本轮就撞上了：
                    //   日志里连一行痕迹都没有，分不清是前端没调到、还是建窗挂住）。
                    //   于是这里等 3 秒；如果那时待办还挂在原地（说明前端没来取），
                    //   就由本线程接手建窗 —— 并把"前端没来"这件事实写进日志。
                    let handle = app.handle().clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                        if !ipc::hud::take_selfcheck() {
                            return; // 前端已经接手了，这里不插手
                        }
                        core::boot::log("[SELFCHECK] 前端未触发 → 改由后台线程自检");
                        // ★ 用 catch_unwind 把"panic"和"挂住"分开：
                        //   两者都不写日志，但含义完全不同（一个线程已死、一个还在等回执）。
                        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            ipc::hud::open(&handle, Some(ipc::hud::selfcheck_anchor()))
                        }));
                        let code = match &r {
                            Ok(Ok(_)) => {
                                core::boot::log("[SELFCHECK] hud 建窗成功");
                                0
                            }
                            Ok(Err(e)) => {
                                core::boot::log(&format!("[SELFCHECK] 失败: {}", e));
                                3
                            }
                            Err(_) => {
                                core::boot::log("[SELFCHECK] 建窗 panic（线程已终止，不是死锁）");
                                4
                            }
                        };
                        ipc::hud::finish(code);
                    });
                } else {
                    core::boot::log(&format!("[SELFCHECK] 失败: 未知自检项: {}", what));
                    // 用 finish 而不是 `app.exit()`：后者在这里不会真的退出（见 hud.rs）
                    ipc::hud::finish(3);
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // ── 任务看板与自校准 ──
            ipc::task::list_tasks,
            ipc::task::preview_fill,
            ipc::task::record_completion,
            ipc::task::confirm_completion,
            // ★ v4.75.0：账号（分组）顺序手动调整（与 reorder_characters 同宗）
            ipc::task::reorder_accounts,
            // ★ v4.76.1 (P1-2)：账号分组「恢复默认」全量复位（与 reorder_accounts 互补）
            ipc::task::restore_account_order,
            // ★ v4.76.2 (A)：分账号周期完成率聚合（周报/月报导出用）
            ipc::task::account_completion_period,
            // ★ v4.89.0：账号（分组）显式增删改（此前只能随角色导入被创建，无法手动增删）
            ipc::task::save_account,
            ipc::task::delete_account,
            // ── 阶段四 T-TASK-09：记账自动化 ──
            ipc::task::record_completion_batch,
            ipc::task::undo_completion_batch,
            // ── Phase 2：导入式自动打卡（解析预览，落库仍走 record_completion_batch）──
            ipc::task::import_checkin_preview,
            ipc::task::earnings_summary,
            // ── Phase 3：收益逐项溯源 ──
            ipc::evidence::earning_evidence,
            ipc::suggestion::get_today_suggestion,
            ipc::selfcheck::selfcheck,
            ipc::roi::roi_report,
            ipc::roi::set_roi_baseline,
            ipc::ledger::ledger_snapshot,
            ipc::ledger::ledger_compare,
            // ★ v4.67.0：收益「按数量 × 单价」录入（第四路通道，与手工/场次/打卡并列）
            ipc::ledger::post_qty_earning,
            ipc::ledger::preview_qty_earning,
            ipc::ledger::clear_qty_earning,
            ipc::ledger::get_qty_earning,
            // ★ v4.72.0：按物品统计 / 当日明细（读 0039 明细表，回答「一共挖到几个」）
            ipc::ledger::qty_item_stats,
            ipc::ledger::list_qty_earning_lines,
            ipc::price_analysis::cross_region_prices,
            ipc::price_analysis::price_alerts,
            // ★ v4.45.0：告警能不能算的判据（空数组时分不清"没得比"还是"没波动"）
            ipc::price_analysis::price_alert_basis,
            ipc::route::route_graph,
            ipc::route::add_route_node,
            ipc::route::add_route_edge,
            ipc::route::del_route_node,
            ipc::route::del_route_edge,
            // ★ v4.89.0：地点 / 连接的就地修改（重命名、改代价）
            ipc::route::update_route_node,
            ipc::route::update_route_edge,
            ipc::route::shortest_route,
            // ★ v4.85.0 P1-4 地图节点：按名字整批导入 + 示例环线显式载入/清除（程序不代填地图名）
            ipc::route::route_import,
            ipc::route::route_load_demo,
            ipc::route::route_clear_demo,
            // ★ v4.85.0 补齐：导出（导入的另一半）+ 图自检（孤立点 / 连通分量）
            ipc::route::route_export,
            ipc::route::route_stats,
            // ── v3.2.0：净收益曲线 / 回本曲线（纯只读）──
            ipc::trend::net_trend,
            ipc::trend::completion_trend,
            ipc::trend::period_compare,
            ipc::task::calibration_progress,
            ipc::task::dnf_quota_status,
            ipc::task::list_games,
            ipc::task::list_accounts,
            // ── v4.94.0 副本运行策略 ──
            ipc::task::set_task_run_policy,
            ipc::task::set_task_override,
            // ── 角色名录 ──
            ipc::character::list_characters,
            ipc::character::upsert_character,
            ipc::character::delete_character,
            ipc::character::character_stats,
            ipc::character::preview_character_import,
            ipc::character::commit_character_import,
            ipc::character::bulk_update_characters,
            // ★ v4.73.3：角色手动排序（拖拽/上移下移，结果落库持久化）
            ipc::character::reorder_characters,
            // ── T-DETECT-01 只读截屏 + 本软件内自动勾选（绝不碰游戏）──
            ipc::capture::list_capture_windows,
            ipc::capture::capture_preview,
            ipc::capture::save_detect_region,
            ipc::capture::list_detect_regions,
            ipc::capture::delete_detect_region,
            ipc::capture::detect_region,
            ipc::capture::auto_complete_game,
            ipc::capture::ocr_available,
            ipc::capture::list_detection_logs,
            // ── 角色冷却 / 次数追踪 ──
            ipc::cooldown::list_cooldowns,
            ipc::cooldown::upsert_cooldown,
            ipc::cooldown::bump_cooldown,
            ipc::cooldown::delete_cooldown,
            ipc::cooldown::reset_cooldowns,
            // ── 今日打卡 ──
            ipc::checklist::today_checklist,
            // ★ v4.2.0 删除：`today_cycle_key` —— 注册了但前端从没调用过（孤儿命令）。
            //   它只是把 `checklist::today_key()` 包了一层，而周期键本来就由
            //   `today_checklist` 的返回值带出来，前端没必要单独问一次。
            ipc::checklist::delete_today_completion,
            ipc::checklist::quota_status,
            // ── ★ v4.124.0：统一可配置「打卡栏」（全局默认 + 板块覆盖；提交带 game_id 归属）──
            ipc::checkin::get_checkin_board,
            ipc::checkin::save_checkin_field,
            ipc::checkin::delete_checkin_field,
            ipc::checkin::reorder_checkin_fields,
            ipc::checkin::save_checkin_task,
            ipc::checkin::delete_checkin_task,
            ipc::checkin::reorder_checkin_tasks,
            ipc::checkin::submit_checkin,
            ipc::checkin::list_checkin_submissions,
            // ── 物价台账 ──
            ipc::price::list_price_items,
            // ★ v4.26.0 A2：候选道具清单（A1 编号表 → 录入下拉，杜绝自由文本碎片化）
            ipc::price::list_price_catalog,
            ipc::price::list_prices,
            ipc::price::add_price,
            ipc::price::delete_price,
            // ★ v4.89.0：就地改正某条物价（录错时不用再录一条把错的顶下去）
            ipc::price::update_price,
            // ── 任务模板自建 ──
            ipc::template::list_templates,
            ipc::template::save_template,
            ipc::template::archive_template,
            // ★ v4.89.0：模板硬删除（区别于归档；历史完成记录仍保留，只是失去模板归属）
            ipc::template::delete_template,
            ipc::template::reorder_templates,
            ipc::skill::list_skills,
            ipc::skill::run_skills,
            ipc::skill::upsert_skill,
            ipc::skill::import_skills_cmd,
            ipc::skill::export_skills_cmd,
            ipc::skill::set_skill_enabled,
            ipc::skill::delete_skill,
            // ── v4.7.0：建议闭环（规则产出 → 用户拍板，绝不自动执行）──
            ipc::skill::sync_suggestions,
            ipc::skill::list_suggestions,
            ipc::skill::resolve_suggestion,
            // ── 事件倒计时 ──
            ipc::event::list_events,
            ipc::event::upcoming_countdowns,
            ipc::event::clearance_alerts,
            // ── 多角色日程排程 ──
            ipc::schedule::build_schedule,
            // ── 周期重置倒计时 ──
            ipc::cycle::cycle_countdowns,
            ipc::cycle::save_cycle_rule,
            ipc::cycle::delete_cycle_rule,
            // ── Phase 0：提醒调度器状态 ──
            ipc::scheduler::scheduler_status,
            // ── v4.36.0（M-E2 系统级提醒）：开关读写 + 通道自检 ──
            ipc::notifier::notifier_get,
            ipc::notifier::notifier_set,
            ipc::notifier::notifier_test,
            // ── 成本反摊与汇率 ──
            ipc::finance::list_costs,
            ipc::finance::save_cost,
            // ★ v4.89.0：删除成本项
            ipc::finance::delete_cost,
            ipc::finance::allocate_cost,
            ipc::finance::cost_by_target,
            ipc::finance::calc_net_proceeds,
            ipc::finance::record_exchange,
            ipc::finance::suggest_rate,
            ipc::finance::parse_rate_preview,
            ipc::finance::record_rates_bulk,
            ipc::finance::list_rates,
            // ★ v4.86.0：汇率台账导出（导入通道的另一半；不带 limit，币种留空 = 全部币种）
            ipc::finance::export_rates,
            // ★ v4.89.0：汇率台账就地改 / 删（改删后按该游戏重算先前缺汇率的天）
            ipc::finance::update_rate,
            ipc::finance::delete_rate,
            ipc::finance::list_rate_currencies,
            // ── M-B1：变现路径提示卡片（只提示官方渠道+风险，不承诺收益）──
            ipc::finance::payout_guide,
            // ★ v4.31.0 金价行情采集（只读公开网页 GET）
            ipc::gold::gold_quotes,
            // ★ v4.34.0 金价快照 + 自动刷新配置（涨跌幅要拿两期快照才比得出来）
            ipc::gold::gold_refresh,
            ipc::gold::gold_snapshot_movements,
            ipc::gold::gold_snapshot_stats,
            ipc::gold::gold_refresh_cfg_get,
            ipc::gold::gold_refresh_cfg_set,
            ipc::gold::gold_lineup_coverage,
            ipc::gold::gold_price_entry_points,
            ipc::gold::gold_platform_audit,
            // ★ v4.77.0 金价日线走势（读本地已落盘的快照，不联网；没采的日子不补点）
            ipc::gold::gold_price_trend,
            // ★ v4.84.0 行情可插拔源：手动 / 文件成交价（manual + file 两态，零合规风险）
            ipc::gold::gold_manual_record,
            ipc::gold::gold_manual_record_batch,
            // ★ v4.117.0 金价 → 汇率：把采到的公开挂牌价接进收益折算链
            //   （真库 exchange_rates 长期 0 条 → 打卡收益折不出钱）
            ipc::gold::gold_rate_bridge_preview,
            ipc::gold::gold_rate_bridge_apply,
            ipc::search::web_search,
            ipc::search::web_verify,
            ipc::todo::todo_list,
            ipc::todo::todo_add,
            ipc::todo::todo_set_done,
            ipc::todo::todo_remove,
            ipc::todo::todo_clear_done,
            ipc::todo::todo_due_soon,
            // ── M-C 风险总览（只评估不操作）──
            ipc::finance::risk_assessment,
            // ── M-A 数据完整性复核 + 模板近空引导（只查询不改数据）──
            ipc::finance::data_integrity,
            ipc::finance::template_gaps,
            // ── 账号健康度 ──
            ipc::health::scan_health,
            ipc::health::update_health,
            ipc::health::revenue_history,
            ipc::health::reconcile_revenue,
            ipc::health::checkin_calendar,
            ipc::health::reconcile_audit,
            ipc::health::reconcile_fix,
            // ── 数据过期扫描与版本绑定 ──
            ipc::staleness::scan_staleness,
            ipc::staleness::verify_data,
            ipc::staleness::record_game_version,
            ipc::staleness::list_game_versions,
            // ── 上手进度（★ v4.42.0：首页引导卡，每步都查真数据）──
            ipc::onboarding::onboarding_status,
            ipc::capability::capability_report,
            ipc::quickstart::quickstart_plan,
            ipc::quickstart::quickstart_record,
            // ── 开工就绪度（★ v4.49.4：启动时挑一款真能打卡的游戏）──
            ipc::readiness::pick_startup_game,
            // ── 公告流抓取 ──
            ipc::announcement::ingest_announcement,
            ipc::announcement::preview_parse,
            ipc::announcement::list_candidates,
            ipc::announcement::accept_candidate,
            ipc::announcement::reject_candidate,
            ipc::announcement::list_sources,
            ipc::announcement::set_source_enabled,
            ipc::announcement::fetch_announcement_now,
            ipc::announcement::fetch_announcement_due,
            // ── 行情采集引擎 ──
            ipc::market::market_list_sources,
            ipc::market::market_add_source,
            ipc::market::market_set_source_enabled,
            ipc::market::market_delete_source,
            ipc::market::market_fetch_now,
            ipc::market::market_fetch_due,
            ipc::market::market_list_quotes,
            ipc::market::market_latest_quotes,
            ipc::market::market_fetch_log,
            // ── 导出/备份 ──
            ipc::backup::create_backup_cmd,
            ipc::backup::list_backups_cmd,
            ipc::backup::restore_backup_cmd,
            ipc::backup::prune_backups_cmd,
            ipc::backup::export_data_cmd,
            ipc::backup::import_calibrations_cmd,
            ipc::backup::export_calibrations_text_cmd,
            ipc::backup::data_stats_cmd,
            // ── 整机迁移包（v4.135.0 · A5）──
            ipc::backup::bundle_estimate_cmd,
            ipc::backup::export_bundle_cmd,
            ipc::backup::inspect_bundle_cmd,
            ipc::backup::import_bundle_cmd,
            // ── 搬砖图鉴（v4.90.0）──
            ipc::brick::list_brick_profiles,
            ipc::brick::get_brick_profile,
            ipc::brick::upsert_brick_profile,
            ipc::brick::delete_brick_profile,
            ipc::brick::brick_profile_stats,
            // ── 快捷键与只读浮窗 ──
            ipc::ui::list_hotkeys,
            ipc::ui::update_hotkey,
            ipc::ui::validate_hotkey,
            ipc::ui::emergency_stop_cmd,
            ipc::ui::recent_hotkey_log,
            ipc::ui::get_overlay_config,
            ipc::ui::update_overlay_config,
            ipc::ui::get_hud_data,
            ipc::ui::overview_cmd,
            // ── v4.29.0：全局总览（跨游戏横向汇总，只读）──
            ipc::ui::global_overview_cmd,
            // ── T-INFRA-04：桌面浮窗（独立透明穿透窗口）──
            ipc::hud::hud_open,
            ipc::hud::hud_close,
            ipc::hud::hud_is_open,
            // 无头自检（只在本进程启动时带了 --selfcheck 才有反应，否则立即返回 null）
            ipc::hud::hud_selfcheck,
            ipc::hud::hud_selfcheck_done,
            // ── 诊断：前端把关键节点写进启动日志（release 版没有控制台）──
            ipc::diag::ui_log,
            // ── 版本 / 更新弹窗 / 开发日志 ──
            ipc::version::check_update_notice,
            ipc::version::mark_update_seen,
            ipc::version::get_version_history,
            ipc::version::get_devlog,
            ipc::version::get_devlog_summary,
            ipc::version::get_devlog_todos,
            ipc::version::current_version,
            // ★ v4.2.0 删除：`register_version_cmd` —— 注册了但**没有任何调用方**。
            //   它的注释写着"发版脚本用"，但 `scripts/` 下并没有这样的脚本；
            //   发版实际走四条文件线：`VERSION` / `core::version::CURRENT_VERSION` /
            //   `CHANGELOG.md` / `scripts/seed_version.sql`（六道门里的
            //   `verify_release.cjs` 校验的就是这四条）。
            //   留着一个"给想象中的脚本用"的入口，就是留了一条会漂移的影子路径。
            //   `core::version::register_version` 本身保留（有 SemVer 校验与 upsert 逻辑），
            //   将来真要做"手动登记版本"的界面时再包一次命令即可。
            ipc::version::boot_status,
            // ── 异常值二次确认 ──
            ipc::outlier::check_outlier,
            ipc::outlier::record_outlier,
            ipc::outlier::list_outliers,
            ipc::outlier::resolve_outlier,
            // ── 场次计时器 ──
            ipc::session::start_session,
            ipc::session::stop_session,
            ipc::session::get_current_session,
            ipc::session::list_sessions,
            ipc::session::update_session,
            // ★ v4.89.0：删除一场时段（删后按那天重算收益真源）
            ipc::session::delete_session,
            // ── 诛仙世界授权码保管（仅本游戏，明文文件，不入库）──
            ipc::authcode::authcode_slots,
            ipc::authcode::authcode_set,
            ipc::authcode::authcode_clear,
            ipc::authcode::authcode_set_label,
            ipc::authcode::authcode_clear_all,
            ipc::authcode::authcode_reveal,
            // ── v4.59.0 加密账号凭证（集中管理各游戏账号密码，DPAPI 密文存储）──
            ipc::credential::credential_list,
            ipc::credential::credential_save,
            ipc::credential::credential_delete,
            ipc::credential::credential_reveal,
            // ── 攻略与搬砖方法库 + 游戏更新记录 ──
            ipc::guide::guide_categories,
            ipc::guide::list_guides,
            ipc::guide::save_guide,
            ipc::guide::delete_guide,
            ipc::guide::guide_stats,
            ipc::guide::list_game_updates,
            ipc::guide::save_game_update,
            ipc::guide::delete_game_update,
            // ★ v4.10.2 建、v4.11.0 升级：本地知识检索
            //   （语义召回优先 → 失败/无命中自动退回关键词召回，`mode` 如实告诉界面走的哪条路）
            ipc::kb::kb_search,
            // ★ v4.21.0 联网 RAG：抓取来源页正文（只读 GET + SSRF 防护）
            ipc::web::web_fetch,
            // ── M-A0 数据冲突复核（只查询与记录决策，绝不改用户数据）──
            ipc::data_conflict::list_data_conflicts,
            ipc::data_conflict::resolve_data_conflict,
            // ── v4.15.0：插件（本地文档生成 + 数据源连接器）──
            ipc::plugins::export_weekly_report_xlsx,
            ipc::plugins::list_connectors,
            ipc::plugins::add_connector,
            // ★ v4.89.0：更新连接器名称 / 地址 / 类型
            ipc::plugins::update_connector,
            ipc::plugins::delete_connector,
            ipc::plugins::fetch_connector_now,
            ipc::plugins::connector_content,
            // ── v4.60.0 交易猫只读市场参考（只读行情查询 + 本地映射；绝不参与到账 / 绝不编价 / 绝不 RMT）──
            ipc::jym::jym_market_reference,
            ipc::jym::jym_config_status,
            ipc::jym::jym_coverage,
            ipc::jym::jym_set_game_map,
            // ── v4.76.0 星元趋势（P1-1）──
            ipc::xingyuan::upsert_xingyuan,
            // ★ v4.89.0：删除某账号某天的星元记录
            ipc::xingyuan::delete_xingyuan,
            ipc::xingyuan::xingyuan_trend,
            ipc::xingyuan::preview_xingyuan_import,
            ipc::xingyuan::commit_xingyuan_import,
            // ★ v4.86.0：星元台账导出（导入通道的另一半，导出的文件能原样再导回去）
            ipc::xingyuan::xingyuan_export,

            // ★ v4.92.0 阶段 A（P0）：画廊存储迁移到 SQLite + 文件系统（C1/G1）
            ipc::gallery::list_gallery_images,
            ipc::gallery::add_gallery_image,
            ipc::gallery::update_gallery_image,
            ipc::gallery::remove_gallery_image,
            ipc::gallery::get_gallery_images_data,
            ipc::gallery::get_gallery_image_data,
            ipc::gallery::list_gallery_trash,
            ipc::gallery::restore_gallery_image,
            ipc::gallery::purge_gallery_image,
            ipc::gallery::empty_gallery_trash,
            ipc::gallery::fetch_remote_image_data,
            ipc::gallery::set_gallery_remote_thumb,
            ipc::gallery::list_remote_thumb_targets,
            // ★ v4.92.0 阶段 A（P0）：音乐歌单存储迁移到 SQLite（C1/M1）
            ipc::music::list_music_tracks,
            ipc::music::add_music_track,
            ipc::music::update_music_track,
            ipc::music::remove_music_track,
            ipc::music::get_music_track_data,
            ipc::music::get_music_track_path,
            ipc::music::reorder_music_tracks,
            // ★ v4.93.0（M4）：电台 ICY 当前曲名（必须后端做，前端过不了 CORS）
            ipc::radio::get_radio_now_playing,
            // ★ v4.95.0（B4）：Radio Browser 在线电台目录（多镜像轮询 + SSRF + 不靠探活）
            ipc::radio::radio_directory,
            // ★ v4.96.0（B1 榜单引擎）：播放记账 + 五榜（本机热播/新入/飙升 + 电台 + CC）
            ipc::music::record_music_play,
            ipc::music::list_music_charts,
            // ★ v4.141.0：手动刷新外部公开榜（Apple RSS v2 仅元数据，跳过 6 小时新鲜期）
            ipc::music::refresh_music_charts,
            // ★ v4.141.0：内容榜与来源台账（独立页签）
            ipc::content::list_content_board,
            ipc::content::list_cc0_artworks,
            ipc::content::save_cc0_artwork,
            ipc::content::import_curated_chart,
            ipc::content::list_curated_chart,
            ipc::content::clear_curated_chart,
            ipc::content::curated_chart_counts,
            ipc::music::set_chart_client_id,
            ipc::music::set_chart_radio_region,
            // ── ★ v4.146.0 中文可播曲库（酷我/酷狗官方公开接口）──
            ipc::music::search_online_music,
            ipc::music::resolve_online_music_url,
            ipc::music::list_chinese_rank,
            // ── ★ v4.149.0 在线 MV（酷狗官方公开接口，只在线播放不落盘）──
            ipc::music::search_online_mv,
            ipc::music::list_hot_mv,
            ipc::music::resolve_online_mv_url,
            // ★ v4.97.0（B3 本地 MV）：本地视频库（路径导入 / 播放路径 / 续播位置）
            //   ⚠️ 导入是 import_video_path（dialog 取路径 + fs::copy），不是 add_video：
            //   Tauri v2 invoke 载荷 JSON.stringify 会把 Uint8Array 展开成数字数组，
            //   几百 MB 视频走字节 IPC 必炸（见 core/video.rs 文件头）。
            ipc::video::list_videos,
            ipc::video::import_video_path,
            ipc::video::remove_video,
            ipc::video::update_video,
            ipc::video::get_video_path,
            ipc::video::set_video_progress,
            // ── ★ v4.150.0：视频 / 直播 / 短视频（NASA 官方源 + 分辨率档位 + 探测 + 外部播放器）──
            ipc::media::search_nasa_videos,
            ipc::media::list_featured_videos,
            ipc::media::resolve_nasa_video,
            ipc::media::list_live_channels,
            ipc::media::probe_media_url,
            ipc::media::list_external_players,
            ipc::media::open_in_external_player,
            // ── ★ v4.150.0：统一播放记录（所有播放板块的列表式历史）──
            ipc::media::record_media_play,
            ipc::media::list_media_plays,
            ipc::media::media_play_counts,
            ipc::media::clear_media_plays,
            // ── ★ v4.150.0：图片下载源（多源检索 + 源配置 + 存入画廊 + 体检）──
            ipc::media::list_image_sources,
            ipc::media::set_image_source,
            ipc::media::search_image_source,
            ipc::media::resolve_image_source_full,
            ipc::media::save_image_source_to_gallery,
            ipc::media::check_image_source,
            // ── ★ v4.128.0：本地有声书库（文件夹导入 + LibriVox 目录增强 + 续播）──
            ipc::audiobook::list_audiobooks,
            ipc::audiobook::get_audiobook_chapters,
            ipc::audiobook::import_audiobook_folder,
            ipc::audiobook::remove_audiobook,
            ipc::audiobook::rename_audiobook,
            ipc::audiobook::set_chapter_position,
            ipc::audiobook::audiobook_chapter_path,
            ipc::audiobook::librivox_search,
            ipc::audiobook::librivox_import,
            // ── ★ v4.145.0：有声书播放流水 + 收听统计 ──
            ipc::audiobook::record_audiobook_play,
            ipc::audiobook::audiobook_play_stats,
            // ── ★ v4.98.0 设置：持久化 / 存储位置 / 开机自启 / 版本比对 ──
            //   设置统一落 settings 表（此前各模块各写一份私有 helper，口径容易漂）
            ipc::settings::settings_get,
            ipc::settings::settings_set,
            ipc::settings::settings_list,
            ipc::settings::settings_reset,
            //   路径展示：把历史上分裂的两个数据根（com.brickdeck.app / BrickDeck）一次给全
            ipc::settings::app_paths,
            //   开机自启：只写 HKCU Run（core::autostart 里有守卫，绝不靠近 Winlogon）
            ipc::settings::autostart_get,
            ipc::settings::autostart_set,
            //   ★ 只做本地版本比对，不联网（本项目没配更新服务器）
            ipc::settings::update_check,
            // ── ★ v4.98.0 缓存：先扫描给用户看，再由用户勾选后清理 ──
            ipc::cache::cache_scan,
            ipc::cache::cache_clear,
            ipc::cache::cache_autoclean_get,
            ipc::cache::cache_autoclean_set,
            // ── ★ v4.99.0（P0 首屏埋点）：前端首屏渲染上报（仅观测，无副作用）──
            ipc::boot::report_frontend_render,
            // ── ★ v4.158.0：通用任务打卡栏（增删改排序 + 按天打卡状态）──
            ipc::taskcheck::task_check_board,
            ipc::taskcheck::task_check_save,
            ipc::taskcheck::task_check_delete,
            ipc::taskcheck::task_check_reorder,
            ipc::taskcheck::task_check_toggle,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            // ★ 即便启动失败也要留下证据，绝不静默消失
            core::boot::log(&format!("✗ Tauri 启动失败: {}", e));
            eprintln!("启动失败: {}", e);
        });

    // ★ v4.17.0（P0-2）：事件循环结束后释放单实例锁。
    //   放在 run() 之后是因为它会一直阻塞到窗口关闭才返回。
    //   就算这行没执行到（崩溃 / 强杀）也没关系：句柄随进程消失，
    //   下次启动的"陈旧锁清理"分支会接手（core/instance.rs 里有说明）。
    core::instance::release();
}

#[cfg(test)]
mod tests {
    /// ★ BUG-10 回归测试
    ///
    /// 曾经：启动逻辑写在 main.rs 的 pub fn run()，而 main() 调用的是
    /// lib.rs 里【空的】run() → 程序启动后立刻退出，窗口一闪就没，无任何报错。
    ///
    /// 以下测试锁死这个接线关系，任何人再拆坏都会编译/测试失败。
    #[test]
    fn lib承载启动逻辑() {
        let src = include_str!("lib.rs");
        assert!(
            src.contains("tauri::Builder::default()"),
            "lib.rs 必须有 Tauri 启动入口"
        );
        assert!(src.contains("invoke_handler"), "lib.rs 必须注册 IPC");
        // run() 不能是空的
        let body = src
            .split("pub fn run()")
            .nth(1)
            .expect("lib.rs 必须有 pub fn run()");
        let code_lines: Vec<&str> = body
            .lines()
            .filter(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with("//")
            })
            .collect();
        assert!(
            code_lines.len() > 3,
            "run() 不能是空函数——那会导致启动即退出"
        );
    }

    #[test]
    fn main只做一行调用() {
        let src = include_str!("main.rs");
        assert!(
            src.contains("brickdeck_lib::run()"),
            "main.rs 必须调用 brickdeck_lib::run()"
        );
        assert!(
            !src.contains("tauri::Builder"),
            "main.rs 不得再有第二套 Tauri 逻辑——否则实际执行的仍是空的 lib::run()"
        );
    }

    /// ★ 守卫（2026-09-23 新增）：前端 invoke 用到的每个命令名，都必须出现在上面的注册清单里。
    ///
    /// 为什么需要：注册清单（lib.rs 的手写列表）和前端调用点（166 处 invoke）
    /// 是两份**平行清单**，两边对不上时 tsc 一声不响——因为调用名是普通字符串，
    /// `invoke('typo_name')` 类型完全合法。错误只会在用户点到那个按钮时以
    /// 「command typo_name not found」的形式炸在运行时。
    /// 这与页签注册「5 处清单必须一致」是同一类风险，那处已有 check_tabs.cjs 守门，
    /// 这一处到本轮为止没有任何东西守。
    #[test]
    fn 前端调用的命令都在后端注册了() {
        fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    collect(&p, out);
                } else if p
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|x| x == "ts" || x == "tsx")
                    .unwrap_or(false)
                {
                    out.push(p);
                }
            }
        }

        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        collect(&root.join("..").join("src"), &mut files);
        assert!(files.len() > 30, "前端源码只扫到 {} 个文件，路径判定可能失效", files.len());

        // 后端注册清单：只从 invoke_handler! 列表里取，避免把注释里的名字也算进去
        let registered: std::collections::BTreeSet<String> = {
            let re = regex::Regex::new(r"ipc::[a-z_]+::([a-z_][a-z0-9_]*)\s*,").unwrap();
            re.captures_iter(src_lib())
                .map(|c| c[1].to_string())
                .collect()
        };
        assert!(registered.len() > 100, "只解析出 {} 个后端命令", registered.len());

        // 前端调用点：invoke<T>('name' …) / invoke("name" …)，泛型部分允许含空格与符号
        let re_invoke =
            regex::Regex::new(r#"invoke\s*(?:<[^<>()]*>)?\s*\(\s*['"]([a-z_][a-z0-9_]*)['"]"#)
                .unwrap();

        let mut missing: std::collections::BTreeMap<String, Vec<String>> =
            std::collections::BTreeMap::new();
        let mut calls = 0usize;
        for f in &files {
            let txt = std::fs::read_to_string(f).unwrap_or_default();
            for cap in re_invoke.captures_iter(&txt) {
                calls += 1;
                let n = cap[1].to_string();
                if !registered.contains(&n) {
                    missing
                        .entry(n)
                        .or_default()
                        .push(f.file_name().unwrap_or_default().to_string_lossy().to_string());
                }
            }
        }
        assert!(calls > 100, "只解析出 {} 处前端 invoke 调用，正则可能失效", calls);
        assert!(
            missing.is_empty(),
            "以下命令前端在调用，但后端 invoke_handler! 里**没有注册**——\
             用户点到那个按钮会报 `command not found`：\n{}",
            missing
                .iter()
                .map(|(k, v)| {
                    let mut v = v.clone();
                    v.dedup();
                    format!("  {} ← {}", k, v.join(", "))
                })
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    /// 取 lib.rs 自身的源码文本（供上面的守卫解析注册清单）
    fn src_lib() -> &'static str {
        include_str!("lib.rs")
    }

    /// 去掉 JS/TS 注释。
    ///
    /// ★ 必须**识别字符串字面量**：`'https://example.com'` 里的 `//` 不是注释，
    ///   简单正则会把这一行后半段一起削掉，于是一个真在用的命令名被误判成孤儿。
    fn strip_js_comments(s: &str) -> String {
        let b: Vec<char> = s.chars().collect();
        let mut out = String::with_capacity(s.len());
        let mut i = 0usize;
        let mut quote: Option<char> = None;
        while i < b.len() {
            let c = b[i];
            if let Some(q) = quote {
                out.push(c);
                if c == '\\' && i + 1 < b.len() {
                    out.push(b[i + 1]);
                    i += 2;
                    continue;
                }
                if c == q {
                    quote = None;
                }
                i += 1;
                continue;
            }
            if c == '\'' || c == '"' || c == '`' {
                quote = Some(c);
                out.push(c);
                i += 1;
            } else if c == '/' && i + 1 < b.len() && b[i + 1] == '/' {
                while i < b.len() && b[i] != '\n' {
                    i += 1;
                }
            } else if c == '/' && i + 1 < b.len() && b[i + 1] == '*' {
                i += 2;
                while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(b.len());
            } else {
                out.push(c);
                i += 1;
            }
        }
        out
    }

    /// ★ 守卫（v4.2.0 新增）：后端注册的每个命令，前端都必须**真的用到**（反向的孤儿检查）。
    ///
    /// 为什么两个方向都要守：
    ///   上面那条管「前端调了但后端没注册」→ 运行时 `command not found`，会炸。
    ///   本条管「后端注册了但前端从没调」→ **什么都不炸**，命令就那样躺着。
    ///   后者才是本项目最难发现的一类缺陷：后端算得对、测试全绿、界面一切正常，
    ///   只是那个功能**永远不会发生**。v4.1.0 修掉 1 个、v4.2.0 又删掉 2 个
    ///   （`today_cycle_key` / `register_version_cmd`），全靠人手盘点，太容易漏。
    ///
    /// 处置方式二选一，不许"留着不管"：
    ///   ① 接上线（给它一个入口）；② 删掉（连同 core 里无人调用的包装）。
    #[test]
    fn 后端注册的每个命令都被前端用到了() {
        fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    collect(&p, out);
                } else if p
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|x| x == "ts" || x == "tsx")
                    .unwrap_or(false)
                {
                    out.push(p);
                }
            }
        }

        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        collect(&root.join("..").join("src"), &mut files);
        assert!(files.len() > 30, "前端源码只扫到 {} 个文件，路径判定可能失效", files.len());

        let registered: std::collections::BTreeSet<String> = {
            let re = regex::Regex::new(r"ipc::[a-z_]+::([a-z_][a-z0-9_]*)\s*,").unwrap();
            re.captures_iter(src_lib())
                .map(|c| c[1].to_string())
                .collect()
        };
        assert!(registered.len() > 100, "只解析出 {} 个后端命令", registered.len());

        // 前端全部**字符串字面量**（单引号 / 双引号 / 模板串），不是只有 invoke( 里的 ——
        // 有的命令名被包在 helper 或常量表里传进去，只搜 invoke( 一定会漏。
        let re_lit = regex::Regex::new(r#"['"`]([A-Za-z_][A-Za-z0-9_]*)['"`]"#).unwrap();
        let mut lits: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for f in &files {
            let raw = std::fs::read_to_string(f).unwrap_or_default();
            for cap in re_lit.captures_iter(&strip_js_comments(&raw)) {
                lits.insert(cap[1].to_string());
            }
        }
        assert!(lits.len() > 500, "只解析出 {} 个字面量，注释剥离或正则可能失效", lits.len());

        let orphans: Vec<&String> = registered.iter().filter(|n| !lits.contains(*n)).collect();
        assert!(
            orphans.is_empty(),
            "以下命令后端已注册，但前端源码里**从没出现过**（孤儿命令）——\
             它不会报错、不会崩、测试也不会红，功能只是永远不发生。\
             请二选一：① 给它一个入口；② 连同 core 里的包装一起删掉。\n{}",
            orphans
                .iter()
                .map(|n| format!("  {}", n))
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    #[test]
    fn 所有ipc命令都已注册() {
        let lib = include_str!("lib.rs");
        let registered: Vec<&str> = {
            let mut v = Vec::new();
            for line in lib.lines() {
                let t = line.trim();
                if let Some(rest) = t.strip_prefix("ipc::") {
                    if let Some(name) = rest.split("::").nth(1) {
                        v.push(name.trim_end_matches(',').trim());
                    }
                }
            }
            v
        };
        assert!(!registered.is_empty(), "lib.rs 里没找到任何 IPC 注册");
        // 抽查几个关键命令，防止漏注册
        for must in [
            "list_tasks",
            "boot_status",
            "check_update_notice",
            "list_games",
            "list_accounts",
        ] {
            assert!(
                registered.contains(&must),
                "关键命令 {} 未注册，界面会调用失败",
                must
            );
        }
    }

    /// 把 JS 注释替换成空格（**保留换行与长度**）—— 这样字符偏移与行号都不变。
    fn strip_js_comments_keep_len(js: &str) -> Vec<u8> {
        #[derive(PartialEq)]
        enum S { Code, Sq, Dq, Tpl, Line, Block }
        let b = js.as_bytes();
        let n = b.len();
        let mut out = b.to_vec();
        let mut i = 0usize;
        let mut st = S::Code;
        while i < n {
            let c = b[i];
            let nx = if i + 1 < n { b[i + 1] } else { 0 };
            match st {
                S::Code => {
                    if c == b'/' && nx == b'/' {
                        out[i] = b' '; if i + 1 < n { out[i + 1] = b' '; }
                        st = S::Line; i += 2;
                    } else if c == b'/' && nx == b'*' {
                        out[i] = b' '; if i + 1 < n { out[i + 1] = b' '; }
                        st = S::Block; i += 2;
                    } else if c == b'\'' { st = S::Sq; i += 1; }
                    else if c == b'"' { st = S::Dq; i += 1; }
                    else if c == b'`' { st = S::Tpl; i += 1; }
                    else { i += 1; }
                }
                S::Sq | S::Dq | S::Tpl => {
                    if c == b'\\' { i += 2; }
                    else {
                        if (st == S::Sq && c == b'\'')
                            || (st == S::Dq && c == b'"')
                            || (st == S::Tpl && c == b'`')
                        { st = S::Code; }
                        i += 1;
                    }
                }
                S::Line => { if c == b'\n' { st = S::Code; } else { out[i] = b' '; } i += 1; }
                S::Block => {
                    if c == b'*' && nx == b'/' {
                        out[i] = b' '; if i + 1 < n { out[i + 1] = b' '; }
                        st = S::Code; i += 2;
                    } else { if c != b'\n' { out[i] = b' '; } i += 1; }
                }
            }
        }
        out
    }

    fn js_ident(s: &str) -> bool {
        let mut it = s.chars();
        match it.next() {
            Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$' => {}
            _ => return false,
        }
        s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
    }

    fn push_key(keys: &mut Vec<String>, buf: &str) {
        let s = buf.trim();
        if s.is_empty() { return; }
        if let Some(idx) = s.find(':') {
            let k = s[..idx].trim();
            if js_ident(k) { keys.push(k.to_string()); }
        } else if js_ident(s) {
            keys.push(s.to_string()); // 简写属性 `{ today }`
        }
    }

    /// 从 `from` 起（跳过空白）若为对象字面量，取 **depth==1** 的键；
    /// 第二个实参不是对象字面量（如传变量）返回 None —— 静态判不出，宁可跳过也不误报。
    fn top_keys(b: &[u8], from: usize) -> Option<Vec<String>> {
        let mut i = from;
        while i < b.len() && (b[i] as char).is_whitespace() { i += 1; }
        if i >= b.len() || b[i] != b'{' { return None; }
        let mut depth: i32 = 0;
        let mut keys: Vec<String> = Vec::new();
        let mut buf = String::new();
        let mut quote: u8 = 0;
        while i < b.len() {
            let c = b[i];
            if quote != 0 {
                if c == b'\\' { i += 2; continue; }
                if c == quote { quote = 0; }
                i += 1; continue;
            }
            match c {
                b'\'' | b'"' | b'`' => { quote = c; i += 1; continue; }
                b'{' | b'[' | b'(' => {
                    depth += 1;
                    if depth == 1 { buf.clear(); }
                    i += 1; continue;
                }
                b'}' | b']' | b')' => {
                    depth -= 1;
                    if depth == 0 { push_key(&mut keys, &buf); return Some(keys); }
                    i += 1; continue;
                }
                b',' if depth == 1 => { push_key(&mut keys, &buf); buf.clear(); i += 1; continue; }
                _ => {}
            }
            if depth == 1 { buf.push(c as char); }
            i += 1;
        }
        Some(keys)
    }

    fn camel(s: &str) -> String {
        let mut parts = s.split('_');
        let mut out = String::from(parts.next().unwrap_or(""));
        for p in parts {
            let mut cs = p.chars();
            if let Some(f) = cs.next() { out.push(f.to_ascii_uppercase()); }
            out.push_str(cs.as_str());
        }
        out
    }

    /// 把一个形参加入期望键集；注入型参数（State/AppHandle/Window…）不是 JS 侧入参，跳过。
    fn add_param(
        keys: &mut std::collections::BTreeSet<String>,
        chunk: &str,
        rename_snake: bool,
        inj_re: &regex::Regex,
    ) {
        let s = chunk.trim();
        if s.is_empty() { return; }
        let s = s.strip_prefix("mut ").unwrap_or(s);
        let Some((pname, typ)) = s.split_once(':') else { return; };
        let pname = pname.trim();
        if !js_ident(pname) { return; }
        if inj_re.is_match(typ) { return; }
        keys.insert(if rename_snake { pname.to_string() } else { camel(pname) });
    }

    /// ★ 守卫（v4.3.0 新增）：前端 `invoke` 的**顶层参数键**必须与后端命令签名一致。
    ///
    /// 为什么必须守：Tauri v2 默认按 **camelCase** 绑定命令参数
    /// （没有 `#[tauri::command(rename_all = "snake_case")]` 时）。
    /// 前端一旦写 `game_id` 而 Tauri 要 `gameId`，就会
    /// `invalid args 'gameId' for command 'list_tasks': missing required key gameId`
    /// —— 整个页面打不开。这是「界面在说谎」里最刺眼的一种：
    /// 后端没错、`tsc` 全绿、测试全过，只有用户点进去才发现白屏。
    ///
    /// v4.3.0 实测命中 5 处（驾驶舱 2、收益溯源 2、打卡页 1），
    /// 其中 2 处还被 `catch {}` 静默吞掉，界面显示成「没有数据」——
    /// 比报错更难查。这个守卫把整类缺陷一次钉死。
    #[test]
    fn 前端invoke的参数键必须与后端命令签名一致() {
        use std::collections::{BTreeMap, BTreeSet};

        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        // ── 1) 后端命令签名 ──
        let attr_re = regex::Regex::new(
            r"#\[tauri::command(?:\(([^)]*)\))?\]\s*pub\s+(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(",
        ).unwrap();
        let inj_re = regex::Regex::new(r"State<|AppHandle|Window|WebviewWindow|Manager<").unwrap();
        let mut backend: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let ipc_dir = root.join("src").join("ipc");
        for e in std::fs::read_dir(&ipc_dir).expect("读不到 ipc 目录").flatten() {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("rs") { continue; }
            let txt = std::fs::read_to_string(&p).unwrap_or_default();
            for cap in attr_re.captures_iter(&txt) {
                let attrs = cap.get(1).map(|m| m.as_str()).unwrap_or("");
                let name = cap[2].to_string();
                let rename_snake = attrs.contains("rename_all") && attrs.contains("snake_case");
                // 括号配平：从 fn name( 之后找到匹配的右括号
                let open = cap.get(0).unwrap().end() - 1;
                let bytes = txt.as_bytes();
                let mut depth = 0i32;
                let mut j = open;
                while j < bytes.len() {
                    match bytes[j] {
                        b'(' => depth += 1,
                        b')' => { depth -= 1; if depth == 0 { break; } }
                        _ => {}
                    }
                    j += 1;
                }
                let params = &txt[open + 1..j.min(txt.len())];
                // ★ 先剥掉参数区里的 `//` 行注释，再按逗号切分。
                //   为什么必须做：参数上写行注释时，注释和参数名落在同一个逗号块里，
                //   `split_once(':')` 会把注释吃进参数名 → js_ident 校验失败 →
                //   该参数从守卫期望集里消失（守卫对它失明，而不是报错）。
                //   实测 2026-10-14：record_completion 的 runs 参数就踩过这个坑，
                //   前端多传 runs 被当场抓到，但根因是注释让后端少了一个键。
                //   （本仓所有命令参数列表均无字符串字面量，按行切 // 是安全的；
                //     这里仍做一次引号感知，防止未来有人在参数里写字符串。）
                let params: String = {
                    let mut out = String::with_capacity(params.len());
                    let mut in_str = false;
                    let mut esc = false;
                    let mut it = params.chars().peekable();
                    while let Some(ch) = it.next() {
                        if in_str {
                            out.push(ch);
                            if esc {
                                esc = false;
                            } else if ch == '\\' {
                                esc = true;
                            } else if ch == '"' {
                                in_str = false;
                            }
                            continue;
                        }
                        match ch {
                            '"' => {
                                in_str = true;
                                out.push(ch);
                            }
                            '/' if it.peek() == Some(&'/') => {
                                // 行注释：吃到行尾为止（保留换行，逗号块边界不乱）
                                while let Some(&n) = it.peek() {
                                    if n == '\n' {
                                        break;
                                    }
                                    it.next();
                                }
                                out.push('\n');
                            }
                            _ => out.push(ch),
                        }
                    }
                    out
                };
                let params = params.as_str();
                // 按顶层逗号切分参数
                let mut keys = BTreeSet::new();
                let mut d = 0i32;
                let mut cur = String::new();
                for ch in params.chars() {
                    match ch {
                        '<' | '(' | '[' => { d += 1; cur.push(ch); }
                        '>' | ')' | ']' => { d -= 1; cur.push(ch); }
                        ',' if d == 0 => { add_param(&mut keys, &cur, rename_snake, &inj_re); cur.clear(); }
                        _ => cur.push(ch),
                    }
                }
                add_param(&mut keys, &cur, rename_snake, &inj_re);
                backend.insert(name, keys);
            }
        }
        assert!(backend.len() > 100, "只解析出 {} 个后端命令，正则可能失效", backend.len());

        // ── 2) 前端 invoke 调用点 ──
        fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return; };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() { collect(&p, out); }
                else if p.extension().and_then(|s| s.to_str()).map(|x| x == "ts" || x == "tsx").unwrap_or(false) {
                    // ★ v4.147.0：契约测试（*.test.ts / *.contract.test.ts）里的 invoke 是
                    //   `expect(PANEL).toContain("invoke('xxx'...")` 这样的**断言文本**，
                    //   不是运行时调用。旧版把它们当真调用 → v4.146 新增 3 个在线曲库命令后，
                    //   soundDeck.contract.test.ts 的 assert 字符串被当成"前端没传参数"而误报。
                    //   跳过测试文件；生产代码（hooks/features/pages）一个不漏。
                    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if name.contains(".test.ts") || name.contains(".test.tsx") {
                        continue;
                    }
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        collect(&root.join("..").join("src"), &mut files);
        assert!(files.len() > 30, "前端源码只扫到 {} 个文件", files.len());

        let inv_re = regex::Regex::new(
            r#"invoke\s*(?:<[^>]*>)?\s*\(\s*['"]([A-Za-z_][A-Za-z0-9_]*)['"]\s*(,?)"#,
        ).unwrap();

        let mut problems: Vec<String> = Vec::new();
        // ★ v4.60.3：守卫盲区补强。扫描时若 invoke 的实参是变量（非对象字面量），守卫无法
        //   静态解析参数键 → 此前静默 `continue` 跳过，会让「动态拼参导致参数键失配」逃过守卫、
        //   运行时才白屏。现在改为计数，并在结尾断言为 0（当前不允许）。
        let mut dynamic_skip = 0usize;
        let mut checked = 0usize;
        for f in &files {
            let raw = std::fs::read_to_string(f).unwrap_or_default();
            // ★ 必须在**剥离注释后**的文本上匹配：注释里也会写 `invoke('xxx')` 作说明，
            //   在原文上跑正则会把注释当成真调用（实测 HudWindow.tsx 的注释就被误报过）。
            let stripped = String::from_utf8(strip_js_comments_keep_len(&raw))
                .unwrap_or_else(|_| raw.clone());
            for cap in inv_re.captures_iter(&stripped) {
                let cmd = cap[1].to_string();
                let Some(exp) = backend.get(&cmd) else { continue };
                let whole = cap.get(0).unwrap();
                let has_comma = cap.get(2).map(|m| m.as_str()) == Some(",");
                let keys = if has_comma {
                    match top_keys(stripped.as_bytes(), whole.end()) {
                        Some(k) => k,
                        None => {
                            // ★ v4.60.3：不再静默跳过。动态拼参（实参是变量）让守卫对参数键完全失明，
                            //   后端改签名时不会被发现，运行时整个页面白屏。计数并在结尾拦截。
                            dynamic_skip += 1;
                            continue;
                        } // 第二个实参不是对象字面量 → 静态判不出
                    }
                } else {
                    Vec::new()
                };
                checked += 1;
                let got: BTreeSet<String> = keys.into_iter().collect();
                let missing: Vec<&String> = exp.difference(&got).collect();
                let extra: Vec<&String> = got.difference(exp).collect();
                if !missing.is_empty() || !extra.is_empty() {
                    let line = raw[..whole.start()].matches('\n').count() + 1;
                    problems.push(format!(
                        "  {}:{}  {}\n      后端要但前端没传: {:?}\n      前端多传/拼错:    {:?}",
                        f.file_name().and_then(|s| s.to_str()).unwrap_or("?"),
                        line,
                        cmd,
                        missing,
                        extra
                    ));
                }
            }
        }
        assert!(checked > 100, "只静态校验了 {} 个调用点", checked);
        // ★ v4.60.3：不允许任何 invoke 用变量作实参（非对象字面量），否则守卫对它的参数键
        //   完全失明，后端签名一旦改动不会被发现，运行时整个页面会白屏。
        assert_eq!(
            dynamic_skip, 0,
            "发现 {} 处 `invoke(cmd, 非对象字面量)`（动态拼参）。守卫无法静态校验其参数键，\
             后端签名一旦改动不会被发现，运行时整个页面会白屏。请把实参改为内联对象字面量。",
            dynamic_skip
        );
        assert!(
            problems.is_empty(),
            "前端 invoke 的顶层参数键与后端命令签名不一致（Tauri v2 按 camelCase 绑定）——\
             这会让整个页面加载失败、白屏。修法：顶层键改成 camelCase；\
             若后端形参是 `req: SomeStruct`，则改成 `req: {{ ... }}`（内部键按该结构体自身的\
             serde 命名，通常是 snake_case）。\n{}",
            problems.join("\n")
        );
    }
}
