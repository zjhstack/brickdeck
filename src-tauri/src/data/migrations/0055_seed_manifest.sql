-- ★ P1 种子门控（v4.100.0）：记录每个种子 SQL 的内容哈希，用于"内容未变则跳过重放"。
--
-- 背景：种子全是 INSERT OR IGNORE / WHERE NOT EXISTS 幂等写法，每次启动都
--   `conn.execute_batch` 解析 ~2-3MB 种子 SQL（仅 seed_version.sql 单文件就 903KB），
--   把"启动到库就绪"从 ~156ms 量级压到 <60ms 量级。本表让"已完整执行过且内容未变"
--   的种子在后续启动直接跳过解析+执行。
--
-- ★ 为什么按"种子身份(name) + 内容哈希"判定，而不是按"目标表是否为空"判定：
--   这是 BUG-27 的血泪教训。整表级 is_empty 门控曾让"别的表有数据 → 本种子被跳过
--   → 静默丢数据"（accounts / app_versions 都栽过）。本表只记哈希，哈希一致说明该
--   种子上一轮**完整成功执行过**（execute_batch 要么整段成功、要么报错使外层事务回滚，
--   见 run() 的事务包裹），跳过是幂等安全的；内容一旦变化，哈希不同 → 必然重跑 → 老库
--   照样补齐。绝不依赖任何表的空/非空状态。
CREATE TABLE IF NOT EXISTS seed_manifest (
    name       TEXT PRIMARY KEY,
    hash       TEXT NOT NULL,
    applied_at INTEGER NOT NULL
);
