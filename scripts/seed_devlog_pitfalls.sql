-- ★ 已修复的 bug 清单：写进开发日志，防止后人重蹈覆辙
-- 打开 BrickDeck → 「开发日志」页签可见。
--
-- 这些 bug 的共同点：都跑一遍看不出来，只在特定路径才炸。
-- 这正是用户抱怨「改了几十次还有错」的根因——不是没改，是测试姿势不对。

-- ★ BUG-47 修复：本 seed 每次启动都会执行，而 devlog_entries 没有唯一约束，
--   原文件又缺少 DELETE，导致**每重启一次就多 46 条重复记录**（实测 46→138）。
--   与 seed_devlog_todos.sql 的做法对齐：先清掉由本文件维护的 BUG-* 记录再插入。
--   只删 BUG-% 前缀，不动其他来源的开发日志条目。
DELETE FROM devlog_entries WHERE task_id LIKE 'BUG-%';

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-01', 'core', '离群检测用均值+标准差失效（离群掩盖效应）', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/auto_fill.rs"]',
 '改用中位数+MAD。样本不足 3 条时不启用滚动均值，也不降级到估算。',
 '均值+标准差的 z-score 会被离群点自己拉高的标准差掩盖：样本 [100,105,95,110,100000] 中 100000 的 z=2.00 < 3，判为正常，均值被污染成 20082。中位数+MAD 的修正 z=13476，正确剔除。必须实测才看得出来。',
 10, strftime('%s','now')*1000),

('BUG-02', 'data', 'task_templates UPDATE 字段整体错位', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/import_tasks.py"]',
 '改为按位显式取值。已连续导入 3 次验证幂等。',
 'UPDATE 用了 params[2:18] 这种切片，expires_at 写进 updated_at。首次导入走 INSERT 分支完全正常，第二次才暴露。',
 20, strftime('%s','now')*1000),

('BUG-03', 'data', 'game_events UPDATE 字段整体错位', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/import_tasks.py"]',
 '同上，改为按位显式取值。',
 'vals[1:9] 导致 name 写进 start_at、client_version 写进 confidence。同一个坑踩了两次，说明 UPDATE 分支必须和 INSERT 一样逐字段核对。',
 30, strftime('%s','now')*1000),

('BUG-04', 'data', 'as_of 未转 as_of_ms，过期检测形同虚设', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/import_tasks.py","src-tauri/src/core/staleness.rs"]',
 '导入时补 as_of_ms = as_of_to_ms(as_of)。验证后 42 个产出项中 17 个接上时间戳。',
 '数据文件里只有 "as_of": "2026-09" 字符串，而过期扫描读的是 as_of_ms 毫秒时间戳，导入时没转换 → 42 个产出项全部判为 unknown。数据看起来齐全但没接上，只有真正写消费方时才暴露。新模块消费既有数据前必须先核对字段命名。',
 40, strftime('%s','now')*1000),

('BUG-05', 'core', 'ISO 日期范围结束时间解析为 None', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/announcement.rs"]',
 'date_part_of 同时支持中文与 ISO 日期。',
 'date_part_of 只处理中文日期（2026年9月10日），漏了 ISO（2026-09-10），导致 "2026-09-10 07:00-14:00" 的结束时间解析失败。常用中文格式全对，ISO 才炸。',
 50, strftime('%s','now')*1000),

('BUG-06', 'core', '纯日期范围不匹配（短日期半段）', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/announcement.rs"]',
 'pattern 后半段允许短日期 M-D。',
 '"2026-09-10 至 09-22" 不匹配：pattern 要求后半段是完整 YYYY-MM-DD，实际可能是 09-22。同 BUG-05，ISO 系列格式是盲区。',
 60, strftime('%s','now')*1000),

('BUG-07', 'core', '备份文件头校验长度写错，导致所有备份无法恢复', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/backup.rs"]',
 '改为 b"SQLite format 3"（同为 15 字节）。单测加长度断言 assert_eq!(b"SQLite format 3".len(), 15) 防复发。',
 '★致命级。buf[..15] 是 15 字节，却和 14 字节的 b"SQLite format "（尾部空格）比较，长度不等导致永远判否 → 备份能建但恢复永远失败，还报一句错误的话。备份路径与校验路径分开测各自都过，只有完整闭环才暴露。Rust 不报编译错误，长度不同的 &[u8] 比较静默返回 false。教训：字节切片比较先确认两边长度一致。',
 70, strftime('%s','now')*1000),

('BUG-08', 'ui', 'calc_net_proceeds 调用签名完全不匹配', 'done', '元宝', strftime('%s','now')*1000,
 '["src/features/finance/RateLedger.tsx"]',
 '改为平铺参数：gameId / platform / qty / ratio。ratio 是偏离度（报价÷基准价）。',
 '前端用 req 包装传 {game_id, qty, cents}，而 Rust 签名是 (game_id, platform, qty, ratio) 四个平铺参数，cents 字段根本不存在。这是本轮全量自检发现的——说明 IPC 签名必须做自动化一致性检查，不能靠人眼。',
 80, strftime('%s','now')*1000);

-- BUG-09：启动崩溃（P0 致命，用户实际遇到）
INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES
('BUG-09', 'infra', '第二次启动必崩：窗口弹出后立刻消失', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/data/migrate.rs","src-tauri/src/core/boot.rs","src-tauri/src/main.rs"]',
 '三层修复：① 全部 SQL 幂等化 ② 改用 include_str! 内嵌，不依赖文件系统 ③ 新增 boot.rs 启动日志 + 降级到内存库 + 界面红条。',
 '★用户实际遇到的现象：弹出窗口然后消失，什么反应都没有。三个问题叠加：migrate.rs 用相对路径找 migrations 目录，工作目录一变就找不到，回退到 apply_builtin 无条件执行全量 SQL；而 30 张表的 CREATE TABLE 都没写 IF NOT EXISTS，第二次必撞 table already exists，setup 返回 Err 导致窗口销毁；且没有日志也没有降级。教训：幂等性必须是硬约束——开发者通常只跑一次，"第二次启动"这条路径没人测，而这正是用户每次都会走的路径。排查时注意 CREATE UNIQUE INDEX 这个变体，第一轮只查了 CREATE TABLE 和 CREATE INDEX，漏了它。',
 90, strftime('%s','now')*1000);

-- BUG-10：入口接错，程序启动即退出（P0 致命，用户第二次反馈）
INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES
('BUG-10', 'infra', '入口接错：main 调用空的 lib::run，程序启动即退出', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/main.rs","src-tauri/src/lib.rs"]',
 '把完整启动逻辑移到 lib.rs，main.rs 只剩一行 brickdeck_lib::run()。加三项回归单测锁死接线关系。顺带发现 main.rs 漏注册 7 个命令（60 vs 53），一并修正。',
 '★用户第二次反馈"弹出窗口闪一下什么都没有"。真正的根因比 BUG-09 更基础：Tauri 2 要求启动逻辑放 lib.rs，但当时完整逻辑写在 main.rs 的 pub fn run()，而 main() 调用的是 brickdeck_lib::run()——lib.rs 里那个 run() 只有一行注释，是空的。于是程序启动后立刻退出，根本没跑到数据库那一步。这也解释了为什么修完 BUG-09 还是一样。教训：① 框架模板的结构约定不能想当然，main/lib 职责要核对；② "程序静默退出"类问题要先确认【入口函数是否真的被调用】，而不是一头扎进业务逻辑；③ 同一个现象可能有两个独立根因，修完一个要重新验证而不是假设已解决。',
 100, strftime('%s','now')*1000);

-- BUG-11：bat 脚本 UTF-8 编码在 cmd 下乱码，导致脚本自身崩溃
INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES
('BUG-11', 'infra', 'bat 脚本含中文/制表符导致 cmd 乱码，脚本自身崩溃', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/diag.bat","scripts/dev.bat","scripts/diag.ps1","scripts/dev.ps1"]',
 '所有 .bat/.ps1 改为纯 ASCII 英文提示。删除含中文的 diagnose.bat 与 0-先看这个.bat。新增 ASCII 校验步骤。',
 '★用户反馈脚本运行时满屏乱码错误：「BrickDeck 不是内部或外部命令」「rorlevel 不是...」「cho. 不是...」「曚笌鏃ュ織 不是...」，还弹出「输入新时间:」。根因：cmd.exe 读取 .bat 时按 GBK/ANSI 解析，而文件保存为 UTF-8（含 682~2046 个非 ASCII 字节）。chcp 65001 是运行时执行的，太晚了——cmd 已经用 GBK 把整个文件读进来了。中文和 ═ 这类 box-drawing 字符被打乱后，把 echo/REM/变量名破坏成无意义命令（errorlevel→rorlevel，echo.→cho.），甚至让 %time% 相关行被解析成 time 命令而卡住等待输入。教训：① Windows 批处理脚本必须纯 ASCII，提示语用英文，绝不能图省事写中文；② chcp 65001 救不了 UTF-8 的 bat 文件本身；③ 交付前应对所有 .bat/.ps1 做非 ASCII 字节扫描（当前已有该检查）。',
 110, strftime('%s','now')*1000);

-- BUG-15~24：首次真实编译暴露的 10 个 Rust 错误
INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES
('BUG-15', 'core', 'schedule.rs 文件存在但 mod.rs 未声明', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/mod.rs"]',
 'mod.rs 加 pub mod schedule;。已加自动化检查：模块声明与目录文件比对。',
 'E0432 unresolved import。文件建了但忘了在 mod.rs 声明——新增文件后必须同步声明，否则只有编译才暴露。现已加入模块一致性自动检查。',
 150, strftime('%s','now')*1000),

('BUG-16', 'core', 'auto_fill: 变量 median 遮蔽同名函数', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/auto_fill.rs"]',
 '局部变量改名 med。',
 'E0618 expected function found i64。写 let median = median(values) 后，变量名遮蔽了函数，下面 median(&devs) 变成调用一个 i64。Rust 允许这种遮蔽，编译期才炸。写法习惯：变量名不要和同作用域函数同名。',
 160, strftime('%s','now')*1000),

('BUG-17', 'core', 'auto_fill: match 两个 arm 各写闭包，类型不兼容', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/auto_fill.rs"]',
 '提取 fn row_to_obs(row: &Row) -> Result<Observation>，两个 arm 都传这个 fn 指针。',
 'E0308 match arms have incompatible types。Rust 里每个闭包都有唯一匿名类型，即使代码完全相同也不兼容。解决：用函数指针（fn 类型统一）或 Box<dyn Fn>。',
 170, strftime('%s','now')*1000),

('BUG-18', 'core', 'completion: 同 BUG-17 的闭包类型问题', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/completion.rs"]',
 '同上，提取 fn row_to_obs。',
 '同一个坑在一个项目里出现两次。query_map 的 match 分支写法要统一模板，不要各写各的。',
 180, strftime('%s','now')*1000),

('BUG-19', 'core', 'staleness: usize 除以 i64 未实现', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/staleness.rs"]',
 'penalty 显式转 i64：let penalty: i64 = (... ) as i64。',
 'E0277 no implementation for usize / i64。Rust 不做算术隐式转换。计数变量（usize）与数据库字段（i64）混算时必须先统一类型，建议用显式类型标注 let x: i64 = ... 让编译期立刻暴露。',
 190, strftime('%s','now')*1000),

('BUG-20', 'core', 'staleness: health_score usize 赋给 i64 字段', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/staleness.rs"]',
 'health_score 显式标注 i64。',
 'E0308 mismatched types。BUG-19 的连带错误——源头统一类型后自然消失。修复类型错误要看第一个报错，后面的常是连锁反应。',
 200, strftime('%s','now')*1000),

('BUG-21', 'core', 'staleness: item_key unwrap_or_default 后又被借用', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/staleness.rs"]',
 '改用 r.item_key.as_deref().unwrap_or_default()，只借用不移动。',
 'E0382 use of moved value。unwrap()/unwrap_or_default() 会消耗 Option。同一字段要用两次时，用 as_ref()/as_deref() 借用，或先 clone。',
 210, strftime('%s','now')*1000),

('BUG-22', 'core', 'cycle_reset: time.unwrap() 消耗后再次使用', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/cycle_reset.rs"]',
 'let time_str = time.as_deref().unwrap_or("") 一次借用，两处共用。',
 'E0382 borrow of moved value。同 BUG-21。模式：一个 Option<T> 在函数体内要传给多个函数时，先 as_ref()/as_deref() 取出借用。',
 220, strftime('%s','now')*1000),

('BUG-23', 'core', 'backup: column_name 返回 Result 却直接 to_string', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/backup.rs"]',
 'stmt.column_name(i).unwrap_or_default().to_string()。',
 'E0599 method cannot be called on Result。rusqlite 的 column_name() 返回 Result<&str, Error>，不像其他语言直接给字符串。凡是 Result 必须先 ? 或 unwrap 再调方法。',
 230, strftime('%s','now')*1000),

('BUG-24', 'core', 'schedule: now_ms 变量遮蔽同名函数（预防性修复）', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/schedule.rs"]',
 '改为 let now = now_ms()，并同步修正函数体内所有引用。',
 'E0618（与 BUG-16 同类）。这次是在修完 10 个编译错误后主动全量扫描发现的——还没触发编译就已经修掉。说明「修完一个要全量扫一遍同类模式」，而不是等下一个报错。',
 240, strftime('%s','now')*1000);

-- BUG-27：角色数据入库但界面看不到（seed 依赖顺序 + 缺展示入口）
INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES
('BUG-27', 'data', '角色已入库但界面看不到：seed 依赖顺序错误 + 无展示入口', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/data/migrate.rs","src-tauri/src/ipc/character.rs","src/features/account/CharacterPanel.tsx","src/App.tsx","src/index.css"]',
 '① seed() 里把 accounts seed 门控在 games 为空之下，而 characters seed 依赖 accounts 的新 uuid；老库 games 非空导致 accounts seed 被跳过，18 条角色 INSERT...SELECT 全部静默插入 0 行。改为两者都无条件执行（INSERT OR IGNORE 天然幂等），并清理历史占位账号。② 新增 ipc/character.rs（4 个命令）+ CharacterPanel 页面 + 导航入口 + 样式。',
 '★用户提供 18 个诛仙角色名单并入库，界面上却一个都看不到，且无任何报错。两个独立原因叠加：(1) seed 依赖顺序——characters 依赖 accounts 的 uuid，但 accounts 被 is_empty(games) 门控，老库 games 非空就整条链断掉，INSERT OR IGNORE + SELECT FROM accounts 匹配不到行时**静默成功、插入 0 行**，这是最阴的一类失败；(2) 前端压根没有展示角色的页面，characters 表只被 BackupPanel 顺带提到。教训：① 有外键/依赖关系的 seed 不能各自独立门控，要么统一门控要么都做成幂等可重入；② **INSERT ... SELECT 匹配不到行不会报错**，验证时必须查行数而不是只看有没有异常；③ 「数据入库」不等于「用户能看见」，每类入库数据都要有对应展示入口，否则等于没做。',
 270, strftime('%s','now')*1000);

-- BUG-28：任务模板从未导入数据库，排班/看板永远为空
INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES
('BUG-28', 'data', 'data/tasks/*.json 存在但从未导入 task_templates，排班与看板永远为空', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/seed_task_templates.sql","src-tauri/src/data/migrate.rs","src-tauri/src/core/schedule.rs","src/features/schedule/ScheduleBoard.tsx"]',
 '新增 seed_task_templates.sql（由 7 个 JSON 生成 28 条模板）并挂进 migrate.rs 的 seed()（无条件执行，INSERT OR IGNORE 幂等）。同时修 schedule.rs：account_ids 空=全账号；profiles 空时自动从 characters 表加载角色。前端加「全部账号/当前账号」范围切换。',
 '★最严重的「假成功」：7 个 JSON 数据文件写得很完整（28 条任务、带置信度与来源），task_templates 表结构也建好了，但**没有任何导入器**——两者从未连接。界面因此永远显示「今日排班已清空 / 共 0 项」，而用户以为是自己没配好。教训：① **数据文件写了 ≠ 进了数据库**，必须有导入器并在启动流程里验证行数；② 建表成功和灌数据成功是两件事，验收要查行数不是查有没有报错；③ 生成 SQL 时用正则打补丁修浮点会误伤 JSON 内容（本次把 0.5 改 1 的正则污染了字段），正确做法是在生成源头就转换类型。④ 顺带修了 parse_max_times：带 unit 的 limit（如「活跃度 2000 点」）是数值不是次数，拿它和完成次数比较会导致该任务永远排入且清不掉。',
 280, strftime('%s','now')*1000);

-- BUG-29~31（本轮新增）
INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES
('BUG-29', 'core', 'upcoming_countdowns 不按游戏过滤，且只返回未来事件', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/events.rs","src-tauri/src/ipc/event.rs","src/features/schedule/EventCountdown.tsx"]',
 '给 events::upcoming 加 game_id:Option<i64> 与 include_passed:bool 两个参数；IPC 同步；前端传 gameId（<=0 视为全部）。',
 '选了 DNF 却看到 PoE2 的事件——七款游戏事件混排。根源是函数签名设计时就漏了 game_id，而前端组件明明有 gameId prop 却没传下去（传了也没用）。教训：**组件有 prop 但后端不接，等于这个 prop 是装饰**；加过滤时要同步检查前端是否已正确传递。另外 upcoming 只返回 start_at > now 的事件，前端若要做「显示已过期」开关必须新增参数，不能靠前端过滤。',
 290, strftime('%s','now')*1000),

('BUG-30', 'core', 'import_calibrations 插入的列在表里根本不存在', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/backup.rs","src-tauri/src/ipc/backup.rs","src/features/system/BackupPanel.tsx"]',
 '按 user_calibrations 真实列（template_id/item_code/custom_min/custom_max/default_qty/scope/scope_ref/updated_at）重写导入；新增 export_calibrations_text 用于导出可复制 JSON。',
 '★ 原实现 INSERT 的列（uuid/game_id/item_key/value）**一个都不存在于表中**，实测报 "no such column: uuid"，即每次导入必然失败。因为该函数从未被界面调用（孤儿命令），错误一直没暴露。教训：① **孤儿命令不是「暂时没接上」，而是「从未被执行过的未验证代码」**——把孤儿命令接进界面时，必须先验证其 SQL/字段是否与当前表结构一致；② 表结构变更后要回头检查所有写入方。③ 导入应当「找不到模板就跳过该条」而不是整批失败。',
 300, strftime('%s','now')*1000),

('BUG-31', 'core', 'ON CONFLICT 对含 NULL 的唯一键失效，重复导入产生重复行', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/backup.rs"]',
 '改用 DELETE + INSERT，比较用 `IS` 而不是 `=`（IS 能正确处理 NULL）。实测导入三次仍为 2 条，且值可更新。',
 '★ SQLite 唯一约束里 NULL 与 NULL **不相等**，因此 UNIQUE(template_id,item_code,scope,scope_ref) 在 scope_ref 为 NULL 时冲突检测失效，ON CONFLICT DO UPDATE 不会命中，重复导入不断 INSERT 出新行（实测 2→4 条）。教训：① **唯一键里不要放可空列**，若必须可空，写入时用 0 等哨兵值替代 NULL；② 幂等写入不能只依赖 ON CONFLICT，要用 `IS` 比较的 DELETE+INSERT 或先查后写；③ 幂等性必须实测「跑三次看行数」，不能只看第一次成功。已全局排查其余 ON CONFLICT：game_id/cycle、account_id/date、game_id/version、uuid 等列均 NOT NULL，不受影响。',
 310, strftime('%s','now')*1000),

-- ══════════ 补录：环境类坑（此前只在对话里提过，未写进软件日志）══════════

('BUG-12', 'infra', 'VS 2026 默认 MSVC 14.51 没有 link.exe，必须钉 14.44', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/run.bat","scripts/fix_linker.bat","scripts/dev.bat"]',
 'vcvarsall.bat 必须带 `-vcvars_ver=14.44` 参数钉死工具集版本；脚本内先 where link.exe 自检再继续。',
 '★ 直接跑 `vcvarsall.bat x64` 会解析到 14.51 工具集，而该版本的 bin\HostX64\x64 下**没有 link.exe**，cargo 链接阶段必然报 "link.exe not found"。症状极具迷惑性：vcvarsall 明明打印 Environment initialized，LIB 也指向 14.51，看起来完全成功，只有链接时才炸。教训：① **MSVC 装了 ≠ 能用**，必须实际 where/link.exe 验证；② 同一台机器可并存多个工具集版本，默认选中的不一定是完整的那个；③ 启动脚本应先自检工具链再跑 cargo，而不是等 cargo 报错。',
 320, strftime('%s','now')*1000),

('BUG-13', 'infra', 'PowerShell 里 call 不是命令，且 .bat 的环境变量不会回写', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/run.bat","scripts/dev.ps1"]',
 '一律在 cmd 中操作（双击 .bat 即用 cmd 执行，脚本内 set 的环境变量在后续命令持续有效）；若必须用 PowerShell，需手动设置 PATH/LIB/INCLUDE 三个变量。',
 '★ 两个坑叠在一起：① `call` 是 cmd 内建命令，在 PowerShell 中报 CommandNotFoundException；② 即便绕过（如用 & 或 cmd /c），vcvarsall.bat 设置的 PATH/LIB/INCLUDE **只存在于子进程**，进程结束即消失，不会写回 PowerShell 会话——于是出现"vcvarsall 明明成功、link.exe 却依然找不到"的怪象。教训：**跨 shell 传递环境变量必然失效**，环境类操作必须锁定单一 shell，本项目统一用 cmd。',
 330, strftime('%s','now')*1000),

('BUG-14', 'infra', '新解压目录缺 node_modules，npm run tauri 报命令不存在', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/run.bat"]',
 'run.bat 开头自动检测 node_modules\tauri 是否存在，缺失则先 npm install 再启动。',
 '★ zip 契约包不含 node_modules（体积大且平台相关），用户解压覆盖后直接双击 run.bat 会报 "「tauri」 不是内部或外部命令"。教训：**交付包里没有的东西，启动脚本必须自己补**，不能假设用户会记得先装依赖。同理 esbuild 的 postinstall 被 npm 新版 allow-scripts 策略拦截，需要提示而非静默。',
 340, strftime('%s','now')*1000),

('BUG-25', 'infra', 'package.json 缺 "tauri" 脚本：装了 CLI ≠ 脚本存在', 'done', '元宝', strftime('%s','now')*1000,
 '["package.json"]',
 '在 scripts 段补 `"tauri": "tauri"`。',
 '★ `npm run tauri dev` 报 "Missing script: tauri"，而 @tauri-apps/cli **确实已安装**、node_modules/.bin/tauri.cmd 也在。因为"依赖装了"和"scripts 段里写了"是两件完全独立的事，npm 只查后者。同时 npx tauri 也失败（could not determine executable）。教训：**命令能否运行取决于调用链上的每一环**，排查时要分清是依赖缺失、脚本缺失还是 PATH 问题，三者症状相似但修法完全不同。',
 350, strftime('%s','now')*1000),

('BUG-26', 'infra', 'vite watch 用 glob 字符串排不掉 Windows 反斜杠路径 → EBUSY 崩 dev server', 'done', '元宝', strftime('%s','now')*1000,
 '["vite.config.ts"]',
 'server.watch.ignored 改为**函数形式**：先把路径 \\ 统一成 / 再判断是否含 /src-tauri/ 或 /target/；同时补 build.rollupOptions.input 消除入口探测警告。',
 '★ 原写法 `ignored: ["**/src-tauri/**"]` 在 Windows 上**完全不生效**——chokidar 拿到的是反斜杠路径，glob 里的正斜杠匹配不到，等于没排除。于是 Vite 持续监视 src-tauri\target，而 cargo 正在写入并**锁定**其中的 .exe，触发 `EBUSY: resource busy or locked`，dev server 崩溃 → beforeDevCommand 非零退出 → tauri dev 整体终止。教训：① **路径分隔符必须先归一化再匹配**；② 构建工具监听目录时，任何会被别的进程写入的目录都必须显式排除，否则两个进程抢同一批文件必炸。',
 360, strftime('%s','now')*1000);

-- ══════════ 补录：BUG-32 ~ BUG-37（CHANGELOG 已编号，但未写进软件日志）══════════

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-32', 'ui', '命令面板按无参调用 list_characters，导致搜不到任何角色', 'done', '元宝', strftime('%s','now')*1000,
 '["src/design/CommandPalette.tsx","src-tauri/src/ipc/character.rs"]',
 '改为 `invoke("list_characters", { accountId: 0 })`，并批量核对全部 95 个 IPC 命令签名与前端调用点。',
 '★ `list_characters(account_id)` 的 account_id 是**必填**（传 0 表示取全部），命令面板里却按无参调用，结果什么都搜不到。这是**第 2 次栽在"凭印象写 IPC 签名"**（BUG-30 是表列不存在）。教训：**调用任何命令前必须查它真实的签名**，尤其是"可选参数""传 0 表示全部"这类约定——它们看起来像可以省略，实际不能。',
 370, strftime('%s','now')*1000),

('BUG-33', 'ui', '打卡页按 req 对象调用 record_completion，实际是扁平参数', 'done', '元宝', strftime('%s','now')*1000,
 '["src/features/task/ChecklistPanel.tsx","src-tauri/src/ipc/task.rs"]',
 '改为展开的扁平参数，并补齐必填的 prefilled 字段。',
 '★ 前端写成 `invoke("record_completion", { req: {...} })`，而后端签名是**扁平参数**且 `prefilled` 必填。与 BUG-32 完全同类——凭印象写调用，不看真实签名。这是**第 3 次**。教训升级为一条硬规则：**新增 IPC 调用时，必须打开 ipc/*.rs 核对参数名与必填性，不允许凭记忆或照抄邻近代码**（因为邻近代码本身可能就是错的）。',
 380, strftime('%s','now')*1000),

('BUG-34', 'core', '自建模板 uuid 由时间戳派生，同毫秒建两条即撞 UNIQUE', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/template.rs"]',
 '改用 `Uuid::new_v4()` 生成；全局扫描其余 46 个 .rs 文件确认无同类时间戳派生唯一码。',
 '★ 原写法 `format!("u-{ts}-{ts*31%0xffff}")` 从**毫秒时间戳**派生，同一毫秒内连续建两条必然撞 UNIQUE 约束——而用户批量建模板时这就是 100% 触发的场景。教训：① **唯一码一律用随机 UUID，不要用时间戳派生**（时间戳不保证唯一，只保证单调）；② 边界不是"很少发生"，而是"批量操作时必然发生"；③ 修完要全局扫同类模式，不能只改发现的那一个。这是**第 4 次栽在"凭印象写代码、不查实际定义、不做边界验证"**。',
 390, strftime('%s','now')*1000),

('BUG-35', 'ui', '物价台账渲染写了但页签列表漏了，功能永远进不去', 'done', '元宝', strftime('%s','now')*1000,
 '["src/App.tsx"]',
 '在 TAB_GROUPS 补上 price 项。',
 '★ App.tsx 里有 `{tab === "price" && <PricePanel />}` 渲染分支，但页签列表 TAB_GROUPS **漏了 price**，用户永远点不到。这是「做了功能没接入口」的**第 4 次**（前三次：BUG-28 任务模板未导入、孤儿命令未接界面、主题页签）。教训：**功能完成的定义 = 渲染 + 入口 + 数据三者都在**；缺入口等于没做。已把"页签入口 ↔ 渲染分支双向核对"加为发布前必查项。',
 400, strftime('%s','now')*1000),

('BUG-36', 'ui', '主题系统声称交付但文件根本不存在', 'done', '元宝', strftime('%s','now')*1000,
 '["src/design/theme.ts","src/features/system/ThemePanel.tsx","src/App.tsx"]',
 '真正写出 theme.ts 与 ThemePanel.tsx 并接入 App.tsx 的 theme 页签。',
 '★ 上一轮在回复里列出了 theme.ts、ThemePanel.tsx 的路径，**但文件从未被创建**——App.tsx 里只有一行 import。是靠 grep 发现"只有 import 没有源文件"才暴露的。教训（本项目最重要的一条）：**声称交付 ≠ 真的交付。给文件清单前必须 ls 逐个确认存在**，尤其当上一轮是整个对话里"顺手做"的部分。这次之后，"列文件清单前先 ls"写入了交接规范。',
 410, strftime('%s','now')*1000),

('BUG-37', 'ui', '主题面板的列表写死，与配置里的主题对不上', 'done', '元宝', strftime('%s','now')*1000,
 '["src/features/system/ThemePanel.tsx","wallpapers/themes.json"]',
 '改为从 themes.json 动态读取主题列表，不再硬编码。',
 '★ 面板里硬编码 `["neon","xian","dark","faerie","mixed"]`，而 themes.json 实际只有 `byuse` 一套——点任何一套都取不到图，界面显示空白却不知为何。与 BUG-30（列不存在）、BUG-32/33（签名凭印象）同类：**前端写死了后端真实数据的形状，两边各改一次就对不上**。教训：**凡是读配置/读表的地方，一律动态读，不允许硬编码枚举值**。',
 420, strftime('%s','now')*1000);

-- ══════════ 补录：BUG-38 ~ BUG-46（v2.11.0 逐行审查挖出的 9 个真实缺陷）══════════
-- 这 9 个当初只写在 CHANGELOG 里、未分配编号，也未进软件日志，导致计数对不上。
-- 现统一编号，与 CHANGELOG 的 v2.11.0 条目一一对应。

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-38', 'core', 'cycle_key 用 UTC 算日期，早上 0-8 点打卡显示到昨天', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/completion.rs"]',
 '改用 UTC+8 计算周期键，与 announcement.rs 的口径统一。',
 '★ 症状：北京时间 00:00-08:00 完成的任务被归到**前一天**——晚上打卡正常、早上不正常，时好时坏最难自查。根因是 `DateTime::<Utc>` 格式化日期，而用户在 UTC+8。讽刺的是同项目 announcement.rs 早已用 UTC+8，两套口径并存。教训：**涉及"今天/本周"的一切计算必须先确定时区口径，且全项目统一**；跨时区 bug 的特征就是"某些时段正常"。',
 430, strftime('%s','now')*1000),

('BUG-39', 'ui', '前端 today 用 toISOString()，与后端 UTC+8 口径对不上', 'done', '元宝', strftime('%s','now')*1000,
 '["src/features/health/HealthBoard.tsx"]',
 '新增 fmtLocalDate() 工具函数并替换全部 toISOString().slice(0,10)。',
 '★ `new Date().toISOString().slice(0,10)` 取的是 **UTC 日期**。后端已改 UTC+8 后，前端仍是 UTC，会造成"打卡显示已完成、健康页显示今日无活动"的自相矛盾。教训：**时区 bug 必须端到端一起改**，只改后端不改前端，两份正确的数据反而会互相矛盾，比都错更难排查。',
 440, strftime('%s','now')*1000),

('BUG-40', 'core', 'next_day_boundary 算的是 UTC 午夜，倒计时差 8 小时', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/cycle_reset.rs"]',
 '先加 +8 偏移再取日界，与 cycle_key 口径一致。',
 '★ 症状：北京 20:00 看软件，被告知"距重置还有 12 小时"，实际只剩 4 小时。`((now/day)+1)*day` 对 UTC+8 用户等于次日 08:00。教训：**"乘以 86400000 取整除"这类写法隐含 UTC 假设**，任何日界计算都要显式带上时区偏移，不能靠"看起来对"。',
 450, strftime('%s','now')*1000),

('BUG-41', 'core', '「今日即将重置」加分条件恒真，形同虚设', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/schedule.rs"]',
 '改为「距重置不足 6 小时 且 还没做」才加分（触发率从 23/24 降到 5/24）。',
 '★ 原条件 `day_end - now < 24h`，而 day_end 本身就是下一个日界，**差值必然小于 24 小时**——所以一天里 23/24 的时间都成立，+40 分变成常量，排序完全看不出差异。教训：**写"距离某时刻还有多久"时，分母/阈值必须相对于实际可能的取值范围**，用"全长"当阈值等于没判断。这类 bug 不报错、不崩溃，只是功能静默失效。',
 460, strftime('%s','now')*1000),

('BUG-42', 'core', '排程对每个角色×模板各查一次 → 1060 次 SQL', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/schedule.rs"]',
 '把模板查询移出角色循环；used_count 改为一条 GROUP BY 预聚合后内存查表（1060 次 → 1 次）。',
 '★ 106 个角色 × 10 个模板，每个组合查一次 used_count，加上角色循环内重复 prepare 同一条 SQL。教训：**"单次查询很快"的直觉在循环里会放大成灾难**——N×M 次查询不是"稍慢"，是量级变化。已把"循环内禁止出现 SQL 查询"写入交接规范。',
 470, strftime('%s','now')*1000),

('BUG-43', 'ui', '热力图循环 4500 次调用 scan_health（每次内部扫 25 个账号）', 'done', '元宝', strftime('%s','now')*1000,
 '["src/features/data/CalendarHeat.tsx","src-tauri/src/core/health.rs"]',
 '改为一次批量查询取回全部历史，前端按日期索引。',
 '★ 日历 30 天每天调一次 scan_health，而它内部要扫 25 个账号 → 实际 4500 次查询，秒级卡顿。更值得记的是：当初实现时注释写"30 次本地 IPC 只要几百毫秒"——**这个估算是拍脑袋的，没算函数内部成本**。教训：**性能不能靠估算，要么实测要么读被调用方的实现**；对"看起来很轻"的封装函数尤其要警惕。',
 480, strftime('%s','now')*1000),

('BUG-44', 'core', '删角色后其历史记录混进"账号级"统计，污染滚动均值', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/ipc/character.rs"]',
 '删除角色时显式清理三张关联表的 character_id 引用。',
 '★ 三张表的 character_id 是 `ON DELETE SET NULL`，而"账号级"记录的判定条件**正是** `character_id IS NULL`。删掉角色后，它的历史打卡与产出记录会**伪装成账号级数据**冒出来，滚动均值的样本被污染。教训：**`IS NULL` 在某些表里不是"没填"，而是有业务语义的值**（本项目=账号级）。写 SET NULL 外键时必须先确认消费方如何解读 NULL。',
 490, strftime('%s','now')*1000),

('BUG-45', 'core', '已归档的任务模板仍出现在打卡矩阵', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/checklist.rs"]',
 '补上 archived_at IS NULL 过滤，与 schedule.rs、template.rs 保持一致。',
 '★ schedule.rs 和 template.rs 都过滤了 archived_at，**唯独 checklist.rs 漏了**——同一个"归档"语义，三个消费方里两个对、一个错。教训：**同一个过滤条件在多个查询里重复出现时，漏掉某一个不会报错，只会静默给出错误结果**。要么抽成公共 SQL 片段，要么把"归档过滤"列为新增查询的必查项。',
 500, strftime('%s','now')*1000),

('BUG-46', 'ui', '快速切换账号时旧请求的后发响应覆盖新数据', 'done', '元宝', strftime('%s','now')*1000,
 '["src/design/useLatestAsync.ts","src/features/**"]',
 '新增 useLatestAsync（请求序号 + 卸载检测），改造 7 个数据面板。',
 '★ 症状：快速点几个账号，界面显示的却是上一个账号的数据，刷新才对。根因是异步请求返回顺序不确定，先发的请求后到就覆盖了新结果。教训：**任何"参数变化就重新拉数据"的面板都必须处理竞态**，用自增序号丢弃过期响应是最省事的做法；只在慢请求上显现，所以本地测试很容易漏。',
 510, strftime('%s','now')*1000);

-- ══════════ BUG-47（v2.13.0 审查发现）══════════

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-47', 'data', '坑记录 seed 无幂等守卫，每次启动重复插入 46 条', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/seed_devlog_pitfalls.sql","src-tauri/src/data/migrate.rs"]',
 '在文件顶部加 `DELETE FROM devlog_entries WHERE task_id LIKE 「BUG-%」` 再插入；只删 BUG- 前缀，不影响其他来源条目。实测连续执行 4 次恒为 46 条。',
 '★ migrate.rs 的 seed() 在**每次启动**都执行 SEED_DEVPIT，而 devlog_entries 表**没有 task_id 唯一约束**，种子文件里又没有 DELETE——结果每重启一次就多 46 条重复记录（实测 46→92→138）。同目录的 seed_devlog_todos.sql 有 DELETE 所以没事，唯独这个文件漏了。教训：① **「每次启动都跑的 seed」必须自带清理或用 INSERT OR IGNORE + 唯一约束**，不能只靠"看起来只该跑一次"；② 幂等性要用"连续执行 N 次看行数"实测，这是本项目第 6 次靠实测才发现的问题；③ 同目录下两个用途相同的文件，一个对一个错时，要立刻检查另一个——不一致本身就是信号。',
 520, strftime('%s','now')*1000);

-- ══════════ v2.25.0 实测新增的三个坑 ══════════

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-48', 'tooling', '备份包条目名用反斜杠且丢前缀，"完整备份"其实无法还原', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/zipx.cjs","scripts/make_backup.cjs","scripts/rollback.cjs","docs/20_版本备份与回退.md"]',
 '改为自写 ZIP 写入器（scripts/zipx.cjs）：条目名一律正斜杠 + UTF-8 标志位；还原路径固定为项目相对路径。并给打包脚本加两道自检——① 回读 zip 与磁盘源文件逐条比 SHA256；② 每个条目路径必须在本项目结构里真实存在，否则抛错中止。',
 '★ 本项目没有 .git，备份是唯一的回退依据，而这份备份曾经是坏的：Compress-Archive 把 Windows 路径分隔符原样写进条目名，同时丢掉了 src-tauri 前缀，结果 Rust 的 src 与前端 src 被压到同一层。用 Expand-Archive 解压还能"看起来成功"（Windows 把 \ 当分隔符），所以只看"命令有没有报错"完全发现不了。教训：① **压缩后的回读自检必须做两条**——内容一致性只证明"装进去的和拿出来的字节一样"，证明不了"装到了对的路径上"，落位必须用独立判据（拿活体项目结构当白名单）再验一遍；② 自检若拿"自己刚打包的东西"当参照物，就是自己验自己，形同虚设；③ 备份的唯一验收标准是**真解压一次并核对关键路径**，不是"打包成功"。',
 530, strftime('%s','now')*1000);

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-49', 'core', '字符串切分把字符下标当字节下标，中文输入必崩', 'done', '元宝', strftime('%s','now')*1000,
 '["src-tauri/src/core/import_parser.rs"]',
 '改用 char_indices() 找到分隔符的字节偏移，再用 sep.len_utf8() 跳过该字符本身。修复后 cargo test --release 251 passed / 0 failed。',
 '★ split_char_task 用 raw.chars().enumerate() 拿到的是**字符下标**，却拿它去切片 &str（要**字节下标**）。纯 ASCII 时两者恰好相等，看着完全正常；一旦输入中文（UTF-8 下 3 字节/字符）立刻 panic：byte index 2 is not a char boundary。这不是测试环境的特例——导入的文本本来就是中文，**上线必崩**。教训：① Rust 里凡是要按位置切 &str，一律 char_indices() / char_boundary 思考，看见 chars().enumerate() 配 &s[..i] 就要警觉；② 单元测试必须含**非 ASCII 输入**，否则这类 bug 会一路通过测试、CI、构建，最后在用户手上炸；③ cargo test 的退出码要看日志里写的 CARGO_EXIT，PowerShell 包装层会把它吞成 0。',
 540, strftime('%s','now')*1000);

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-50', 'ui', '页签入场动画挂在常驻节点上，切换时从不重放（等于死代码）', 'done', '元宝', strftime('%s','now')*1000,
 '["src/index.css"]',
 '把动画从 .app-main 改挂到 .app-main > *（直接子元素）。子元素随页签切换重新挂载，动画才会重新播放；同时显式写 .app-main { animation: none } 关掉挂在常驻节点上的那份。',
 '★ 原写法是 .app-main { animation: tabIn .2s ease }。main 是**常驻节点**——只有首次进入应用时挂载一次，之后切页签只是换子面板，CSS 动画不会重放。于是这段代码写在样式表里、看起来生效，实际从上线那天起就没动过。这类"看着有、其实没跑"的样式最难发现，因为它既不报错也不影响其它元素。教训：① 想给"每次切换都播一次"的动画，必须挂在**每次都会重新挂载的元素**上（列表项 / 面板根节点）；② 排查"动画好像没生效"时，先问"触发动画的节点是被重建了还是被复用了"；③ 独立 scale 属性（不是 transform: scale()）才能与元素已有的 translateY(-50%) 等居中变换叠加而不互相覆盖。',
 550, strftime('%s','now')*1000);

-- ══════════ v2.25.0 验证阶段新增的三个坑 ══════════

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-51', 'tooling', '还原脚本没校验 zip 条目名，能把文件写到项目外（Zip-Slip）', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/zipx.cjs","scripts/rollback.cjs","scripts/test_backup_tools.cjs"]',
 '在 zipx.cjs 的 norm 之后加 isSafeName 校验：拒绝含 .. 的路径段、拒绝绝对路径与盘符、拒绝 NUL；readZip 与 writeZip 两侧都拦（读侧拦一道，任何调用方都拿不到逃逸路径）。并写测试 T2：造一个恶意包（正常写一个同名长度的条目，再把名字原地改写成 ..\\evil.txt），断言 readZip 抛错而不是放行。',
 '★ 回退脚本用 zip 里的条目名去 path.join(项目根, 条目名)，而条目名是**不可信输入**：一条 ../../evil.txt 就能把文件写到项目外面，或者覆盖掉不该动的文件。ZIP 规范里没有「目录」概念，a/../b 和 b 是两条不同条目，所以**必须显式拒绝，不能「规范化后就放行」**。实测确认可写出项目外。教训：① 凡是「用外部数据拼本地路径」，都要先过一遍 .. / 绝对路径 / NUL 三道校验，这在解压类代码里是必须项不是加分项；② 造测试用例时，「绕过自己的写入器去伪造恶意包」才算真测到（用自己的 writeZip 造会被它自己拦下，测不到读侧）；③ 工具链类代码平时不会跑到，必须配回归测试，否则等真要用它的那天才发现是坏的。',
 560, strftime('%s','now')*1000);

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-52', 'ui', '给所有加载态一刀切加转圈，把「失败」也转起来了', 'done', '元宝', strftime('%s','now')*1000,
 '["src/index.css","src/features/data/DataConflictBoard.tsx","src/features/data/StalenessBoard.tsx"]',
 '加 .tb-nospin 变体：.tb-loading.tb-nospin::before { content: none } 去掉转圈，并给这两处加 role="alert" 让读屏主动播报失败；顺带补上两处缺失的重试按钮。改完逐条列出全部 19 处 tb-loading 的文案确认归类（17 加载 / 2 失败）。\n注意变体名：第一版叫 .tb-err，但项目里早就存在 .tb-err（错误提示盒子）—— .tb-loading.tb-err 的特异性从 (0,1,0) 抬到 (0,2,0)，会悄悄改掉既有错误提示的颜色，还会继承那套小号红框的 padding 顶掉 32px。新增变体前先搜一遍类名有没有被占用。',
 '★ 统一某个视觉元素时按「类名」一刀切，很容易把语义完全相反的文案也覆盖进去：.tb-loading 这个类名被 19 处复用，其中 2 处装的是「加载失败」「扫描失败」。转圈 + 失败两个字，等于告诉用户「还在干活，等着吧」，而它永远不会好 —— 比没有转圈更糟。教训：① 改「全局统一」类样式前，先把该类名的**所有使用点的文案列出来**再分类，不要只看类名像什么；② 类名相同的元素语义可能相反，该拆变体就拆；③ 顺带把语义补上：加载用 role="status"，失败用 role="alert"，两者读屏行为不同。',
 570, strftime('%s','now')*1000);

INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-53', 'tooling', '自己的回归测试写出假阳性：拿二进制当文本扫反斜杠', 'done', '元宝', strftime('%s','now')*1000,
 '["scripts/test_backup_tools.cjs"]',
 '改成解析中央目录逐条取条目名再断言，并顺带断言 UTF-8 标志位 0x0800 已置。',
 '★ 为了验「ZIP 条目名有没有用反斜杠」，第一版测试是「把整个 zip 字节串当文本，看有没有出现反斜杠后跟单词字符」—— 压缩后的数据本来就是二进制，随机字节里出现 0x5C 完全正常，于是测试自己报了 FAIL。这跟之前踩过的「查中文假阴性」是同一类问题：**判据本身不可靠时，测试结果毫无参考价值**。教训：① 断言要盯着「结构」（这里就是条目名本身），不要拿「整块字节里有没有某个字符」当代理；② 测试报 FAIL 时先确认「是产物错了还是断言错了」；③ 写反查/断言脚本时，先想清楚「这个判据会不会被无关数据污染」。',
 580, strftime('%s','now')*1000);

-- ===== v3.2.0 追加：本轮挖出的两个「跑一遍看不出来」的真缺陷 =====
INSERT INTO devlog_entries (task_id, module, title, status, owner, done_at, files_json, notes, pitfalls, sort_order, created_at) VALUES

('BUG-54', 'data', '建表迁移文件写了却从未注册 —— 三张表运行时从未创建，而 291 项单测全绿', 'done', 'WorkBuddy', strftime('%s','now')*1000,
 '["src-tauri/src/data/migrate.rs","src-tauri/src/core/trend.rs"]',
 '已把 0023_roi/0024_route 注册进 MIGRATIONS（v23/v24），并新增 6 条守卫：① 每个 migrations/*.sql 必须注册（直接命中根因）；② 库停在 v1..v24 每个断点各升一次都必须表全齐；③ v22 停点点名断言三张表存在且能查；④ 全仓 SQL（含 seed 门控表名）引用的表在迁移后必须真实存在；⑤ 前端每个 invoke 的命令名必须已注册；⑥ env-gated 实机钩子（BRICKDECK_REAL_DB）用真实库副本验升级。',
 '★ 最贵的教训：0023_roi.sql 与 0024_route.sql **内容全对、SQL 全合法**，但从未加进 migrate.rs 的 MIGRATIONS 数组（数组止于 v22）→ roi_baseline / route_nodes / route_edges 三张表**运行时根本没被创建**，ROI / 账本快照 / 路线计算器面板一调就 no such table，而 cargo test --lib **291 项全绿**。为什么全绿？因为**没有任何一条测试触达那三张表**，那条「版本号必须连续 1..N」的测试又是遍历已注册数组的 —— 数组少一项它照样过。★ 自洽的测试守不住它自己的输入。★ 第二个教训：「改了迁移代码」≠「老库已升级」：实测用户真实库当时 schema_migrations 只到 v22、三张表在 sqlite_master 里压根不存在，所以「修好了」这句话在实机验证之前不成立。★ 第三个教训（最重要）：**新增守卫必须做变异测试证明它真的会红** —— 把这两条注册回退掉后重跑，套件从 291 全绿变成 70 条失败，恢复后仍全绿。不做变异测试的守卫只是「看起来有守卫」。',
 581, strftime('%s','now')*1000),

('BUG-55', 'ui', '4 个类名用了却没在 CSS 里定义 —— 元素渲染成裸样式', 'done', 'WorkBuddy', strftime('%s','now')*1000,
 '["src/index.css","src/features/finance/RoiPanel.tsx","src/features/finance/LedgerSnapshotPanel.tsx"]',
 '已在 index.css 补齐 .roi-be-cell / .roi-be-wrap / .roi-be-legend / .ls-win，并把 scripts/check_classes.cjs 纳入例行发版检查（此前没跑过）。',
 '★ 由 node scripts/check_classes.cjs 以 HIGH 级报出：.roi-be-cell / .roi-be-wrap / .roi-be-legend（ROI 页「盈亏平衡线」区）与 .ls-win（账本快照页同比/环比窗口选择器）被组件引用，但 CSS 里从未定义 → 那两处没有间距、对齐错乱，select 还是浏览器原生白底。★ 关键点：**tsc 与构建都查不出「类名没定义」**，只有这个脚本会报。测一下不到 1 秒，却专门抓「能编译、能构建、能跑，但界面是坏的」这一类 —— 性价比最高的守卫，发版前别省。',
 582, strftime('%s','now')*1000);
