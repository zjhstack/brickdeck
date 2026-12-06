-- ★ v4.99.0：修复 app_versions 三段数值列与 version 串不一致的历史数据
--
-- 起因（真 bug，代码写不出来只能靠数据比对发现）：
--   scripts/seed_version.sql 里 4.90.0 ~ 4.98.0 共 10 行的 major 列被填成了 **10**
--   （应为 4）。三列表是 INTEGER NOT NULL，不是类型亲和性问题。
--   后果：任何按 `ORDER BY major DESC, minor DESC, patch DESC` 取「最新版本」的查询，
--   都会把这几行当成 major=10 的大版本，永远赢过真正的 4.x 最新。
--   今天（4.98.0 恰好是最新的那个）碰巧结果正确，属**侥幸**；
--   一旦发到 4.99 / 4.100，「本地登记的最新版本」就会算错 —— 设置页会显示错的版本。
--
-- 为什么必须走迁移而不是只改种子文件：
--   种子是 `INSERT OR IGNORE`，只对空表生效。已装机的库里这 10 行早就写进去了，
--   改 scripts/seed_version.sql 治不了老库（这正是「改了没生效」那一类陷阱）。
--
-- 修法：三段数值是 version 串的**派生态**，直接从串里重新解析回填，不猜、不补 0。
--   - 只动 `x.y.z` 纯数字版本（GLOB 门控），带后缀的版本号一律不动（不认识就不改）；
--   - 只动确实不一致的行（WHERE 比对三列），一致的行不碰，可重复执行。
UPDATE app_versions
SET
    major = CAST(substr(version, 1, instr(version, '.') - 1) AS INTEGER),
    minor = CAST(
        substr(version, instr(version, '.') + 1,
               instr(substr(version, instr(version, '.') + 1), '.') - 1)
        AS INTEGER),
    patch = CAST(
        substr(version,
               instr(version, '.') + 1
                 + instr(substr(version, instr(version, '.') + 1), '.'))
        AS INTEGER)
WHERE version GLOB '[0-9]*.[0-9]*.[0-9]*'
  AND (
        major <> CAST(substr(version, 1, instr(version, '.') - 1) AS INTEGER)
     OR minor <> CAST(
            substr(version, instr(version, '.') + 1,
                   instr(substr(version, instr(version, '.') + 1), '.') - 1)
            AS INTEGER)
     OR patch <> CAST(
            substr(version,
                   instr(version, '.') + 1
                     + instr(substr(version, instr(version, '.') + 1), '.'))
            AS INTEGER)
      );
