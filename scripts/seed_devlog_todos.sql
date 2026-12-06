-- ★ 下一步待办：交给下一个 AI 的接力清单
-- 打开 BrickDeck → 「开发日志」页签即可看到本表内容。
--
-- 说明：P0 = 不做就用不了；P1 = 影响体验；P2 = 锦上添花。
-- needs 字段标明所需环境——标 Windows 实机 的在本环境做不了。

DELETE FROM devlog_todos;

INSERT INTO devlog_todos (task_id, title, priority, depends_on, estimate, rationale, needs, status, sort_order, created_at) VALUES

-- ══════════ P0：不做就用不了 ══════════
('T-WIN-01', 'Windows 实机跑通：npm install && npm run tauri dev', 'P0', NULL, '2h',
 '★ 已于 2026-09 实机跑通：应用窗口成功启动，32 个页签可切换，诛仙 18 个真实角色、冒险岛 8 个占位角色均已显示，打卡与排程可用。过程中排掉 14 个环境类坑（MSVC 14.44 钉版本、bat 编码与换行符、node_modules 缺失、tauri 脚本缺失、vite watch EBUSY 等），全部记录在 BUG-01~14/25/26。',
 'Windows 实机 + Rust 工具链 + Node 20+', 'done', 10, strftime('%s','now')*1000),

('T-WIN-02', 'cargo test 跑通全部 Rust 单测', 'P0', 'T-WIN-01', '1h',
 '★ 已完成：本机 cargo test --release 全量跑通，v2.27.0 时点为 284 passed / 0 failed（含数据层断链回归、币种/汇率、公告抓取、桌面浮窗边界等用例）。命令：Set-Location src-tauri; cargo test --release（约 7 分钟，建议后台跑）。',
 'Windows 实机 + cargo', 'done', 20, strftime('%s','now')*1000),

('T-INFRA-03', '全局热键接入 tauri-plugin-global-shortcut', 'P0', 'T-WIN-01', '3h',
 '★ 已完成：tauri-plugin-global-shortcut 已在 lib.rs 注册，src/design/hotkeys.ts 注册/取消并分发动作（quick_log / toggle_overlay / emergency_stop），「设置」页展示热键与最近触发日志。插件只做监听，绝不回放按键（红线 R1/R2）。',
 'Windows 实机', 'done', 30, strftime('%s','now')*1000),

('T-INFRA-04', '只读浮窗：独立透明穿透窗口（transparent + click-through）', 'P0', 'T-WIN-01', '4h',
 '★ 已完成 v2.27.0：新增 src-tauri/src/ipc/hud.rs 用 WebviewWindowBuilder 建独立窗口（无边框 / 透明 / 置顶 / 不进任务栏 / resizable(false) / focused(false)），并 set_ignore_cursor_events(true) 实现鼠标穿透 —— 这就是「只读」的物理保证，不是只设个标志位。前端 src/features/overlay/HudWindow.tsx 挂在 index.html#/hud（主判据是建窗时注入的 window.__BRICKDECK_HUD__=1）；提醒条目渲染抽到 ReminderFeed.tsx 与窗口内面板共用。入口在主窗口「提醒 · 只读浮窗」→「弹出到桌面」；因穿透收不到点击，关闭只能从主窗口收回。窗口只在点击时创建、关掉即销毁，不常驻不轮询。无头自检：brickdeck.exe --selfcheck=hud（命令行参数；环境变量 BRICKDECK_SELFCHECK 作备选，但本机实测传不进子进程）。结果写 %LOCALAPPDATA%\BrickDeck\startup.log，成功退出码 0 / 失败 3。★ 两条硬约束：① 建窗必须在后台线程（setup 或同步命令里建窗会挂死，所以命令写 async、自检由界面起来后触发 + 3 秒兜底线程）；② 建完窗不许再动窗口 —— primary_monitor() 会挂死整个进程（含主线程），位置只能在建窗那一刻用 .position() 定，屏幕宽度由前端 window.screen.availWidth 传入。另外 AppHandle::exit() 不会真的退出，自检用 std::process::exit。',
 'Windows 实机', 'done', 40, strftime('%s','now')*1000),

('T-MAINT-12', '公告源接入真实抓取（Rust 侧发 HTTP）', 'P0', 'T-WIN-01', '4h',
 '★ 已于 v2.27.0 完成。原描述「当前 HTTP 由前端注入」本身就是错的：CSP 为 default-src ''self'' 且未声明 connect-src，前端 fetch 会被直接拦死 —— 这条链路从第一天起就不可能工作。现改为 Rust 侧统一走 core::market::do_fetch（只 GET / 20 秒超时 / 512K 截断 / 进程内 3 秒闸），并硬性只允许 kind LIKE ''official%'' 的源；解析结果只进 announcement_raw + 候选表，必须用户点「确认」才写 game_events。',
 'Windows 实机 + reqwest', 'done', 50, strftime('%s','now')*1000),

-- ══════════ P1：影响体验 ══════════
('T-UI-13', 'DNF 额度状态展示（dnf_quota_status 无入口）', 'P1', 'T-WIN-01', '2h',
 '用户有 6 个 DNF 账号 80 个角色，额度是按【账号最高名望】分档的，不是按角色数。这个状态页是刚需，但目前后端有、前端没有入口。',
 'Windows 实机', 'done', 60, strftime('%s','now')*1000),

('T-UI-14', '赛季清仓提醒接入（clearance_alerts 无入口）', 'P1', 'T-WIN-01', '2h',
 '赛季末前 14/7/3 天该处理什么，后端已实现但没展示。赛季结束前不清仓，存货会归零。',
 'Windows 实机', 'done', 70, strftime('%s','now')*1000),

('T-UI-15', '倒计时用 upcoming_countdowns 替代 list_events', 'P1', 'T-WIN-01', '1h',
 'EventCountdown 目前调 list_events，没有按时间排序和临近筛选。upcoming_countdowns 才是为倒计时设计的接口。',
 'Windows 实机', 'done', 80, strftime('%s','now')*1000),

('T-UI-16', '热键触发日志展示（recent_hotkey_log 无入口）', 'P1', 'T-WIN-01', '1h',
 '排查"按了没反应"时必须有日志。注意日志只记动作名与时间，不记按键内容。',
 'Windows 实机', 'done', 90, strftime('%s','now')*1000),

('T-DATA-12', '迁移导入接入 import_calibrations_cmd', 'P1', 'T-WIN-01', '2h',
 '换机器时要把旧机器的实测数据带过来。后端已实现，前端没有导入入口。',
 'Windows 实机', 'done', 100, strftime('%s','now')*1000),

-- ══════════ P2：锦上添花 ══════════
('T-UI-17', '账号健康快照更新入口（update_health 无入口）', 'P2', 'T-WIN-01', '2h',
 '目前健康快照靠后端计算，没有手动刷新/修正入口。',
 'Windows 实机', 'done', 110, strftime('%s','now')*1000),

('T-DATA-13', '角色批量导入（106 个角色手填太累）', 'P2', 'T-WIN-01', '3h',
 '用户有诛仙 18 角色 + DNF 80 角色 + 冒险岛 8 角色 = 106 个。一个个手填会劝退。建议支持 CSV 批量导入。',
 'Windows 实机', 'done', 120, strftime('%s','now')*1000),

('T-UI-18', '实机界面调优（50 个页签逐个核对）', 'P2', 'T-WIN-01', '4h',
 '所有界面目前只做过 tsc 类型检查与样式推演，没有真实渲染过。布局错乱、字号、滚动、深色对比度等需要肉眼调。★ 2026-10-11 更新：① 页签数已由 25 变为 **50**（v4.61.0 板块合并后）；② "深色对比度"这一半已按 WCAG 相对亮度公式**算出并改完**（v4.61.0：辅助小字在卡片底上 3.29:1 → 5.79:1），不需要再靠肉眼猜；③ 剩下的「布局错乱 / 字号 / 滚动」确实仍须在真机上逐页看，无法靠公式代替。',
 'Windows 实机', 'todo', 130, strftime('%s','now')*1000);

-- ══════════ 本轮新增已完成项 ══════════
INSERT INTO devlog_todos (task_id, title, priority, depends_on, estimate, rationale, needs, status, sort_order, created_at) VALUES
('T-UI-19', '异常值复核面板', 'P1', NULL, '1h',
 'check_outlier / list_outliers / resolve_outlier / record_outlier 四个命令此前无入口。新增 features/data/OutlierPanel.tsx 展示待复核离群记录，可判定「值没问题 / 手误剔除」；同时完成对话框输入时实时调用 check_outlier 预警。',
 '无', 'done', 190, strftime('%s','now')*1000),

-- ══════════ 曾以为本环境做不了，实际已解决（留档）══════════
('T-WIN-03', 'cargo test 在本开发环境曾不可用', 'P0', 'T-WIN-01', '1h',
 '★ 已解决：当年 rustup 下载被 403 拦截导致没有 cargo，现在本机已有完整 Rust 工具链，cargo test --release 全量可跑（见 T-WIN-02）。另注意本机 shell 用 PowerShell（bash shim 的命令全缺），且 PowerShell 直管 stdout 会损坏中文 —— 结果先 Out-File -Encoding utf8 再 Read。',
 '已具备', 'done', 25, strftime('%s','now')*1000),
-- ══════════ P0：需用户本人确认 ══════════
('T-USER-01', '【已确认】诛仙挂机=游戏内置长按普攻（合规）；DNF官方支持双开', 'P0', NULL, '5min',
 '用户已说明两台电脑分工（一台挂机跑不用打的任务、一台手动打副本）+ UU远程仅观察画面，行为不同步这一点已明确。唯一决定性变量是「挂机」的实现方式：A=游戏内置功能（官方许可，合规）；B=第三方脚本/外挂（ACE反外挂明确打击对象，官方特别点名邪枭、北荒战云、生活采集场景）。此项只有用户知道，产品不得替其判断，也不得据此提供任何自动操作能力（R1红线，无例外）。确认后回填 docs/05 第2.3节并调整风险等级。',
 '无（已确认）', 'done', 991, strftime('%s','now')*1000),
-- ══════════ P0：需用户提供 ══════════
('T-USER-02', '【用户决定：边搬边填】DNF 角色名单（100+ 个，不预先导入）', 'P2', NULL, '随时',
 'DNF 6 个账号已建好但 0 角色。用户称可能 100+ 个，手填不现实。方案：用户发角色选择界面截图 → AI 识别 → 生成导入文件。已明确不做「软件自动扫描游戏窗口」——持续监控游戏画面会让软件性质变为附着在游戏上的工具，且被反外挂列为可疑进程的风险不对称（省一次性录入时间 vs 赌上 6~7 年账号）。详见 docs/16。',
 '无（用户边搬边填）', 'todo', 992, strftime('%s','now')*1000),
('T-USER-03', '【已确认】名望 8 万~10 万 = 最高档 20 亿/月（非 80 万）', 'P0', NULL, '5min',
 '用户自述「名望大部分在 80 多万和 10 万左右」。但 DNF 官方额度分档表最高档为 >=80000（8 万）= 20 亿/月。若实际为 8 万多则一切正常；若真是 80 万，说明版本已更新、分档表过期，须核实最新规则。此项直接影响额度计算正确性。',
 '无（已确认）', 'done', 993, strftime('%s','now')*1000),
('T-DOC-01', '攻略文档时效性：赛季/版本更新后需复核（常驻项）', 'P1', NULL, '2h',
 '✅ 2026-09-26 已落地「标注」这半件事：docs/14、15、17、19 四份都加上了「最后核实日期 + 复核触发条件」；顺带按 🟢 官方原文更正了 docs/19 的 PoE2 赛季名（旧写「0.5.0 Return of the Ancients 赛季结束」不完整 → 现为「0.5.5 Forbidden Rites / Runes of Aldur 均随 1.0 于 12-11 结束」，来源 GGG 官方论坛 view-thread/4000430）。⚠️ 本条**保留为常驻复核项**，不要删：复核触发 = 赛季制游戏（PoE2 / 火炬之光）新赛季开始时、其余游戏大版本更新后。本轮同时发现文档自 09-18 起未随 v4.12.0/4.12.1 的核实结论更新 —— 以后改内容务必**同时回写 docs/，别只改库**。',
 '联网检索', 'todo', 994, strftime('%s','now')*1000);

-- ══════════════════ v3.2.0 追加：按代码核实后的真实接力清单 ══════════════════
-- ★ 说明：上一版交接文件里的 P1-6（跨区比价/告警 UI）、P1-7（趋势图）、P1-8（周报/月报导出）
--   经本轮核查**均已存在**（PriceAnalysisPanel / TrendPanel / ReportPanel），故不在这里登记为待办。
--   下面只列「经核实确实还没做」或「必须由用户本人做」的项。
INSERT INTO devlog_todos (task_id, title, priority, depends_on, estimate, rationale, needs, status, sort_order, created_at) VALUES

('T-REAL-01', '【需你本人】启动一次、逐页签点一遍，确认是「空态」而不是「报错」', 'P0', NULL, '20min',
 '0023_roi/0024_route 漏注册的问题已修、且已用你真实库的**副本**跑通升级（表 50→53、accounts 25 行未变），但**界面交互在本环境验不了**（没有可点击的显示环境）。重点确认 ROI / 盈亏平衡 / 账本快照 / 跨区比价 / 涨跌告警 / 路线 六个面板不再出现 no such table。★ 注意：因为你还没录过收益，正确表现是**空态**（「还没有收益记录」）而不是报错 —— 这两者要分清。启动后可看 %LOCALAPPDATA%\BrickDeck\startup.log 里的 [PAGE] 行。',
 'Windows 实机 + 人工点击', 'todo', 1000, strftime('%s','now')*1000),

('T-REAL-02', '【需你本人】录几天收益 + 在 ROI 页填「初始投入」，让新曲线真正出数', 'P0', NULL, '10min',
 'v3.2.0 新做了「净收益曲线」与「回本曲线」，但你的库里 account_health_daily 是 **0 行**、roi_baseline 也是 0 行 → 两条曲线现在只会显示空态。本项目坚持**缺数据不补 0、不画假线**（补 0 会被误读成「那天白干了」），所以必须真录数据。做法：先在「账号健康」录几天收益，再到「ROI / 盈亏平衡」给账号填「初始投入（游戏本体/点卡等）」。',
 '你在游戏里的真实数据', 'todo', 1001, strftime('%s','now')*1000),

('T-D04', '养成 / BD 成本计算器（v4.62.0 已交付：scope 维度成本核算）', 'P1', NULL, '4h',
 '成本中心（CostPanel）只做通用成本项与按小时分摊，没有「某套 BD / 养成路线的成本核算」。⚠️ 需更正一处记录：DEVLOG.md 与 CHANGELOG.md 的 v3.1.0 段把 T-D02~04 一并记为「路线计算器已交付」，属**登记过宽** —— 按代码核实拆开重记：T-D02（单位时间期望）实际由真实时薪 + 效率排行覆盖、T-D03（路线排序）由 route.rs 的 Dijkstra 覆盖，只有 T-D04 真的没有对应实现。★ v4.62.0 已实现：cost_items 表本就有 scope（global/game/account/character）+ scope_ref 列，但旧 allocate() 完全忽略 scope（AllocationRequest.game_id 收了不用）；本轮新增 cost_by_target（core/cost.rs + ipc/finance.rs + lib.rs 注册），按 scope 把启用成本项聚到具体目标（游戏/账号/角色），全局项始终并入，输出累计一次性投入 / 月度运行成本 / 按类型拆分 / 明细。前端 CostPanel 给成本项编辑框加「专属范围」打标，并新增「养成目标成本透视」区（级联选目标后调 cost_by_target）。★ 诚实红线：不编路线模板、不估练级耗时；某目标没专属成本项时如实说「只并入全局成本」，绝不凭空给养成费用。加了 3 条守卫测试（聚合全局+专属 / 不计入未命中专属项 / 一次性按寿命折旧进月度）。',
 'cargo + 前端', 'done', 1002, strftime('%s','now')*1000),

('T-CAL-02', '统一「停用账号」的统计口径 —— v4.61.1 已收口（金额/时长/任务数类一律不过滤）', 'P1', NULL, '2h',
 '★ v4.61.1 已完成收口。本轮真去查了代码，发现的比原记录**更严重**：不是"两页不一致"，而是「账本快照」**页内自相矛盾** —— 同一函数里 `total_income`/`total_minutes`/`day_count` 三条查询不过滤 status，而"按账号"明细那条带着 `AND a.status=''active''`，于是把明细那一列加起来 ≠ 顶部那个数（不报错、不崩、不留日志，用户只会以为数据坏了）。已去掉明细的过滤，并沿用 roi.rs 的披露纪律补 `non_active_accounts`/`non_active_income`/`non_active_minutes`，前端加"状态"列与披露条。定稿口径（继承 roi.rs v4.2.0）：**金额 / 时长 / 任务数 / 回本类一律不过滤 status** —— 停用账号花掉的投入是真实花掉的钱、历史收益是真实拿到手的钱，排除它们会让"把亏钱的号停掉"看起来像回本变快，属自欺。★ 守卫方式：新增跨模块回归测试 `账本快照_与ROI和日报三条链口径一致`，同时比对 `ledger_snapshot` / `roi_report` / `health::revenue_by_date` 三个数，任何一处再按 status 过滤就当场红（**刻意不用正则扫 SQL**：`SELECT a.status` 是取列、`WHERE a.status=''active''` 才是过滤，字面几乎一样，正则读不懂）。⚠️ 仍保留过滤、且**刻意保留**的两处（面向未来而非对账，已在代码注释写明）：`schedule.rs`（排班只排在用号）、`health::scan_all`（健康打分只给在用号）。',
 '无需外部依赖', 'done', 1003, strftime('%s','now')*1000),

-- ══════════ v4.61.1 追加：本轮自查发现 ══════════

('T-UI-20', 'v4.63.0 已交付：更新弹窗未知 category 走中性兜底，145/446 条不再被静默丢弃', 'P1', NULL, '1h',
 'v4.61.1 发版时发现：`UpdateDialog.tsx` 的 `ORDER` 只认 7 类（breaking/security/feature/improve/perf/fix/docs），而 `grouped` 是 `ORDER.map(...).filter(...)` —— **不在词表里的 category 会被静默丢弃**。实测 `seed_version.sql` 里 439 条 changelog 中，category 落在七类词表之外的共 **145 条（≈33%）**（honest 43 / ui 27 / test 22 / release 16 / data 15 / infra 4 / ai 4 / qa 3 / tool 2 / system 2 / plugin 2 / refactor 1 / packaging 1 / decision 1 / core 1 / content 1），这些条目在更新弹窗里永远不会显示。★ 勘误：本项 v4.61.1 初稿曾写「约 349 条（≈80%）」并列出 data(72)/system(85)/ui(112)/honest(43)/test(36) 等数字 —— 那是把 **module** 的分布（ui 76 / system 74 / core 48 / data 45 …）误当成了 category，按 seed 文件重数不可复现，已改为实测值。同一个「数字没实测就写进文档」的毛病本轮自己又犯了一次（见 DEVLOG「一百零七」§十）。根因是「词表」与「实际写入的数据」各活各的，没有守卫把两边钉在一起。建议修法二选一：① 前端给未知 category 一个中性兜底（`CAT_META[cat] ?? 默认标签`）并把未列出的类别按字典序排在已知类别之后 —— **保留全部信息**（倾向此方案）；② 或把历史 category 统一重映射进 7 类词表（口径统一但会丢失 `honest` 这类本项目的自有分类语义）。★ 本轮**刻意未改**：改渲染会一次性放出大量历史条目，属于"改变现有功能"，超出当次授权范围。★ 另记一次自身疏漏：本条初次登记时误用了已被占用的编号 T-UI-19（「异常值复核面板」那条已占用，且状态为 done），导致开发日志页出现两条同号任务 —— 待办表**没有编号唯一性守卫**，编号全靠人工避让；新增待办前应先核对已用编号（本轮正是靠内存库实跑 COUNT 查重才发现）。★ v4.63.0 已按**方案①（保留全部信息）**修完，本条关闭：分组逻辑抽成纯函数 `src/features/system/updateGrouping.ts::groupEntries`（可被单测直接调用），已知七类保持中文语义与固定顺序在前，词表外分类**各成一组**、label 用原始 category 字符串、中性灰样式排在后面 —— 既没合并成「其他」（会丢掉 honest / release 这类区分度），也没编造中文语义（诚实红线）。`UpdateDialog.tsx` 同步删掉本地 Entry / CAT_META / ORDER 三份定义改为 import，杜绝「同一件事两个版本」。守卫：新增 9 条契约单测，已做变异验证（把「词表外」那段循环删掉立刻红 6 条）；另加 1 条静态断言禁止 UpdateDialog 再自建分类表。★ 顺手补了一个更大的洞：**vitest 此前根本不在 gate.sh 里**，27 条契约测试写了却从不被门禁执行，等于守卫没人守 —— 本轮在「TypeScript 类型」之后新增一道 `npm test`，门禁 18 → 19 道。',
 '前端 + 产品决策', 'done', 1005, strftime('%s','now')*1000),

-- ══════════ v4.12.3 追加：来源等级缺第 4 档 ══════════

('T-DOC-02', '【需产品决策】来源等级缺「权威媒体」这一档，导致媒体来源被塞进 official', 'P2', NULL, '1h',
 '2026-09-26 复核时实测发现：`game_updates` 里 PoE2 1.0 那条（2026-12-11 上线）的来源是**巴哈姆特 GNN**（属🔵权威媒体），source_type 却标成了 `official`；`guide_entries` 里也有一行 source_url 为空却标 `confirmed`。根因是**本项目来源分级只有三档**（official / community / ai_unverified）—— 权威媒体无处安放，只能被塞进最靠近的 `official`，于是界面显示的等级比真实来源高一级。★ 建议补第 4 档（如 `media` = 权威媒体），并在前端 `sourceColor()` / 后端 source_label 映射里各加一处；同时把现有被误标的行改回正确档位。**要不要加这一档需要产品决策**：加了等级更诚实，但会让「官方」这个绿色标签变少。⚠️ 已知受影响的独立来源分级体系有三处：`game_updates` / `guide_entries` / `game_events`，动手时三处一起改，别只改一处。另有 docs/19 §五 已登记同一问题。',
 '产品决策', 'done', 1004, strftime('%s','now')*1000);
