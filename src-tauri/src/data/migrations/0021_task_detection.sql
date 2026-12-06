-- T-DETECT-01 任务完成状态只读检测
-- 说明：本表只存储"用户框选的屏幕区域"与"识别结果"，绝不存储任何游戏进程数据。
--   截屏走 GDI BitBlt（微软公开 API），不读进程内存、不向任何窗口发输入。
--   识别结果仅用于在 BrickDeck 自己的打卡矩阵里勾选完成，绝不操作游戏。

-- 任务检测区域：用户在游戏任务面板里框选一个"已完成"特征区域
CREATE TABLE IF NOT EXISTS task_regions (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    uuid            TEXT NOT NULL UNIQUE,
    game_id         INTEGER NOT NULL,
    template_id     INTEGER NOT NULL,               -- 关联打卡模板（task_templates.id）
    cycle           TEXT NOT NULL DEFAULT 'daily',  -- daily|weekly|monthly|seasonal
    name            TEXT NOT NULL,                  -- 区域用途说明，如"雪山日常-已完成对勾"
    window_title    TEXT NOT NULL,                  -- 关联的游戏窗口标题（模糊匹配）
    -- 区域坐标（逻辑像素，相对主显示器左上角）
    x               INTEGER NOT NULL,
    y               INTEGER NOT NULL,
    w               INTEGER NOT NULL,
    h               INTEGER NOT NULL,
    -- 模板数据：区域灰度指纹（"已完成"状态的视觉指纹），逗号分隔 0-255
    template_gray    TEXT NOT NULL,
    template_w      INTEGER NOT NULL,
    template_h      INTEGER NOT NULL,
    threshold       REAL NOT NULL DEFAULT 0.82,    -- NCC 相似度阈值，>= 命中
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_task_regions_game ON task_regions(game_id, template_id);

-- 检测日志：每次识别留证，可溯源（置信度 / 方法 / 原图缩略图）
CREATE TABLE IF NOT EXISTS detection_logs (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    uuid            TEXT NOT NULL UNIQUE,
    region_id       INTEGER NOT NULL,
    detected_at     INTEGER NOT NULL,              -- UTC+8 毫秒
    matched         INTEGER NOT NULL DEFAULT 0,    -- 0/1：是否判定为已完成
    score           REAL NOT NULL DEFAULT 0.0,    -- NCC 相似度
    method          TEXT NOT NULL DEFAULT 'template', -- template | ocr(预留)
    -- 截屏缩略图：BMP 二进制（RGB）直接存入，界面用 <img> 回看复核
    thumb_w         INTEGER NOT NULL DEFAULT 0,
    thumb_h         INTEGER NOT NULL DEFAULT 0,
    thumb_bmp       TEXT,                          -- BMP base64（data:image/bmp;base64,...），用于界面回看复核
    note            TEXT
);

CREATE INDEX IF NOT EXISTS idx_detection_logs_region ON detection_logs(region_id, detected_at);
