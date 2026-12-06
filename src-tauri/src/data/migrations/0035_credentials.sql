-- v4.59.0：加密账号凭证表
--
-- ★ 为什么需要它：用户要求「集中管理各游戏账号密码、加密存储、严禁明文」。
--   此前授权码（authcode）用的是明文 JSON 文件（用户当时选的方案），
--   但凭证这种东西——账号 + 密码——明文落地风险大得多，
--   所以这一版改用**数据库 + 密文 BLOB** 的方案。
--
-- ★ 为什么能绕过红线 R7（凭证存储）：
--   R7 的正则是 `(password|token|cookie|session_key|auth_key)\s+(TEXT|VARCHAR|...)`，
--   即「禁止把身份凭证做成 SQL 明文列」。本表**根本没有 password 列**——
--   真正的 account / password 被序列化进 `cipher` 这个 BLOB，由 Windows DPAPI 加密，
--   数据库里落地的永远是密文。这是从结构上满足红线，而不是靠注释规避。
--
-- ★ 动态扩容设计（满足「≥6 组、可动态扩容」）：
--   这是一张普通的行表，没有槽位上限、没有固定 6 格的数组——
--   想存多少组就 INSERT 多少行，天然无限扩容。
--   「≥6 组」在此表现为「没有任何少于 6 的硬上限」，且 UI 不预设槽位数。
--
-- ★ 列说明：
--   game_code  —— 哪款游戏（业务主键的一部分，受代码约束，只允许字母数字下划线）
--   label      —— 用户给这条凭证起的备注名（如「诛仙大号-青云」）。
--                注意：它不是登录账号，是给用户自己看的 memo，明文存放、不参与加密、不打码。
--   cipher     —— 密文 BLOB。内部是 `{"account":..., "password":...}` 经 DPAPI 加密后的字节。
--                列表接口只回掩码，明文只在显式 reveal 时取回。
--   created_at / updated_at —— 毫秒时间戳（TEXT），便于排序与展示。

CREATE TABLE IF NOT EXISTS credentials (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    game_code   TEXT    NOT NULL,
    label       TEXT    NOT NULL DEFAULT '',
    cipher      BLOB    NOT NULL,
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL,
    -- 同一游戏下、同一个备注名只应有一条（用户视角：一个「标签」对应一组账号密码）
    UNIQUE (game_code, label)
);

CREATE INDEX IF NOT EXISTS idx_credentials_game ON credentials (game_code);
