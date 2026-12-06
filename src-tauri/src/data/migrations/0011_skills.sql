-- ══════════ AI 技能库（0010）══════════
-- ★ 红线 R5：AI 只能是插件，不能是地基。
--   本表只存"技能配置"，真正的判断逻辑在 core/skill.rs（本地规则，零 AI）。

-- 用户技能（从 skills/rules/*.json 导入，或界面新增）
CREATE TABLE IF NOT EXISTS skills (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid        TEXT NOT NULL UNIQUE,
  skill_id    TEXT NOT NULL UNIQUE,
  name        TEXT NOT NULL,
  description TEXT,
  kind        TEXT NOT NULL DEFAULT 'threshold',  -- threshold | ratio | compare
  metric      TEXT NOT NULL,
  op          TEXT NOT NULL DEFAULT 'lt',         -- lt|gt|lte|gte|eq
  value       INTEGER NOT NULL DEFAULT 0,
  severity    TEXT NOT NULL DEFAULT 'info',       -- info|warn|critical
  advice      TEXT,
  enabled     INTEGER NOT NULL DEFAULT 1,
  -- 来源：builtin = 内置；user = 自己写的；community = 社区导入
  origin      TEXT NOT NULL DEFAULT 'user',
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_skills_enabled ON skills(enabled);

-- AI 增强层配置（可选，关闭时全部功能走本地规则）
CREATE TABLE IF NOT EXISTS ai_adapter_config (
  id           INTEGER PRIMARY KEY CHECK (id = 1),
  enabled      INTEGER NOT NULL DEFAULT 0,
  -- openai_compatible | mcp | none
  provider     TEXT NOT NULL DEFAULT 'none',
  base_url     TEXT,
  model        TEXT,
  -- ★ 不存 API Key 明文。只标记"是否已配置"，实际 Key 由用户侧环境变量或界面临时输入。
  has_key      INTEGER NOT NULL DEFAULT 0,
  timeout_ms   INTEGER NOT NULL DEFAULT 20000,
  -- 离线或未配置时自动降级为本地规则
  auto_fallback INTEGER NOT NULL DEFAULT 1,
  updated_at   INTEGER NOT NULL
);

-- AI 建议草稿（AI 只产出建议，必须用户确认才生效）
CREATE TABLE IF NOT EXISTS ai_suggestions (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  source      TEXT NOT NULL,          -- ai | rule
  title       TEXT NOT NULL,
  detail      TEXT,
  -- pending | accepted | rejected
  status      TEXT NOT NULL DEFAULT 'pending',
  confidence  TEXT,                   -- 与数据置信度同一口径
  created_at  INTEGER NOT NULL,
  resolved_at INTEGER
);

CREATE INDEX IF NOT EXISTS idx_ai_sug_status ON ai_suggestions(status);

-- 默认：AI 增强层关闭（零 AI 优先）
INSERT OR IGNORE INTO ai_adapter_config (id, enabled, provider, has_key, timeout_ms, auto_fallback, updated_at)
VALUES (1, 0, 'none', 0, 20000, 1, 1784752000000);
