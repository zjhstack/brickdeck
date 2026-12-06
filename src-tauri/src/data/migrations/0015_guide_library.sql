-- ══════════ 攻略库 与 游戏更新记录（0015）══════════
-- ★ 为什么需要：
--   搬砖亏在"不知道去哪儿拿、不知道怎么提战力"。
--   此前只有 task_templates（要做什么），没有"怎么做、在哪做"的知识层。
--   另外游戏一更新，副本入口/掉落/战力上限就会变，
--   需要一个地方按版本记下"这次更新改了什么、对搬砖有什么影响"。
--
-- ★ 两条刻意的设计决定（别"优化"掉）：
--   1. source_type / confidence / as_of 三件套是**必填**。
--      本项目铁律：每个数值都要能溯源。攻略尤其如此 ——
--      社群口口相传的"某地图掉率高"和官方公告的可信度完全不同，
--      不标来源的话，半年后没人知道这条还能不能信。
--   2. source_type 里专门留了 'ai_unverified' 一档。
--      AI 整理的攻略**必须先落成这一档**，用户联网核对后手工改成
--      official / wiki / community。绝不允许 AI 产出的内容冒充已核实。
--
-- ★ 与红线的距离：
--   这两张表全是"文字知识"，不参与任何自动化。
--   它们不会让程序去操作游戏，只是把用户自己查到的信息记下来。

CREATE TABLE IF NOT EXISTS guide_entries (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  game_id     INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  -- equip_spot=装备搬取地点 / acquire=获取途径 / power=战力提升
  -- method=搬砖方法 / pitfall=避坑与规则
  category    TEXT NOT NULL,
  title       TEXT NOT NULL,
  -- 一句话结论，列表页只显示它
  summary     TEXT,
  -- 详情（Markdown 纯文本，前端按行渲染，不引第三方 md 库）
  body        TEXT,
  -- 具体地点：地图/副本/层数/坐标 等
  location    TEXT,
  source_url  TEXT,
  -- official=官方公告 / wiki=资料站 / community=社区经验 / ai_unverified=AI整理未核实
  source_type TEXT NOT NULL,
  -- confirmed=已核实 / unconfirmed=待核实
  confidence  TEXT NOT NULL,
  -- 逗号分隔，便于筛选
  tags        TEXT,
  -- 该条资料对应的游戏版本（可空），配合 game_updates 判断是否过期
  game_version TEXT,
  sort_order  INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_guide_game_cat ON guide_entries(game_id, category);
CREATE INDEX IF NOT EXISTS idx_guide_confidence ON guide_entries(confidence);

CREATE TABLE IF NOT EXISTS game_updates (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  game_id      INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  -- 版本号/资料片名，可空（很多更新没有正式版本号）
  version      TEXT,
  title        TEXT NOT NULL,
  summary      TEXT,
  body         TEXT,
  -- ★ 本表存在的意义：把"官方说了什么"翻译成"对我搬砖有什么影响"
  impact       TEXT,
  source_url   TEXT,
  source_type  TEXT NOT NULL,
  confidence   TEXT NOT NULL,
  -- 官方公布/生效时间（可空 —— 未确认就留空，不编造）
  announced_at INTEGER,
  recorded_at  INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_gupd_game ON game_updates(game_id, announced_at);
CREATE INDEX IF NOT EXISTS idx_gupd_recorded ON game_updates(recorded_at);
