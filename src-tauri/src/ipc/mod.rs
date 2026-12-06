// IPC 命令层
// ⚠️ 全部命令只做「查询、记录、提醒」。不得出现任何输入类命令。

pub mod announcement;
pub mod authcode;
pub mod backup;
// ★ v4.99.0（P0 首屏埋点）：前端首屏渲染上报
pub mod boot;
pub mod brick;
// ★ v4.98.0：缓存扫描与清理（只清缓存/日志/导出产物，孤儿文件必须用户勾选）
pub mod cache;
pub mod capture;
// ★ v4.124.0：统一可配置「打卡栏」IPC 入口
pub mod checkin;
pub mod character;
pub mod checklist;
pub mod cooldown;
// ★ v4.59.0：加密账号凭证（集中管理各游戏账号密码，DPAPI 密文存储）
pub mod credential;
pub mod cycle;
pub mod data_conflict;
pub mod diag;
pub mod event;
pub mod evidence;
pub mod finance;
pub mod guide;
pub mod health;
pub mod hud;
pub mod market;
pub mod outlier;
pub mod price;
pub mod schedule;
pub mod scheduler;
// ★ v4.36.0（M-E2）系统级提醒：开关读写 + 通道自检
pub mod notifier;
// ★ v4.42.0：上手进度（首页引导卡）
pub mod onboarding;
pub mod session;
// ★ v4.98.0：设置持久化 / 路径展示 / 开机自启 / 版本比对
pub mod settings;
pub mod skill;
pub mod staleness;
pub mod task;
pub mod template;
pub mod ui;
pub mod version;
pub mod kb;
pub mod suggestion;
pub mod selfcheck;
pub mod roi;
pub mod ledger;
pub mod trend;
pub mod price_analysis;
pub mod route;
pub mod plugins;
// ★ v4.49.4：开工就绪度（启动时挑一款真能打卡的游戏）
pub mod readiness;
// ★ v4.50.0：功能就绪度（每一块功能现在到底能不能用）
pub mod capability;
// ★ v4.51.0：首次数据引导（把「打开软件 → 第一笔数据」收敛成一次对话）
pub mod quickstart;
// ★ v4.21.0 联网 RAG：抓取来源页正文（只读 GET）
pub mod web;
pub mod search;
// ★ v4.76.0 星元趋势（P1-1）IPC：手动录入 / 趋势聚合 / 一次性导入
pub mod xingyuan;
// ★ v4.92.0 阶段 A（P0）：画廊 + 音乐存储迁移到 SQLite（C1/G1/M1）
pub mod gallery;
pub mod music;
// ★ v4.93.0（M4）：电台 ICY 当前曲名
pub mod radio;
// ★ v4.97.0（B3 本地 MV）：本地视频库（导入落盘 / 播放路径 / 续播位置）
pub mod video;
// ★ v4.128.0：本地有声书库（文件夹导入 + LibriVox 目录增强 + 续播）
pub mod audiobook;
// ★ v4.141.0：内容榜与来源台账（独立页签，不侵入音乐榜契约）
pub mod content;

// ★ v4.31.0 金价行情：采集/解析/展示的 IPC 入口
pub mod gold;
// ★ v4.60.0 交易猫只读市场参考（只读行情，绝不参与到账 / 绝不编价 / 绝不 RMT）
pub mod jym;
// ★ v4.33.0 M-E4 个人待办：与排班引擎互补的「人自己的待办」
pub mod todo;
// ★ v4.150.0：视频/直播/短视频/图片源/统一播放记录 IPC（联网命令全部 async + spawn_blocking）
pub mod media;
// ★ v4.158.0：通用任务打卡栏 IPC
pub mod taskcheck;
