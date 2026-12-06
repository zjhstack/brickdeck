// BrickDeck 主界面
//
// ★ v2.28 改版：顶部横向页签条 → 左侧分组导航侧栏 + 顶栏（品牌/上下文/工具），
//   当时 34 个面板全部收进侧栏分组；此后持续增加，**v4.1.0 实际为 43 个**。
//   新增过的页签包括「版本速览」（联网核实的版本/活动资讯）、
//   「完成检测」（只读截屏标定 + 本软件内一键自动勾选，绝不操作游戏）等。
//
// ⚠️ 本页面只做展示与提醒，不产生任何游戏操作。
// ★ 面板数的**权威来源是 `scripts/check_tabs.cjs`**（断言 P / TAB_GROUPS / render / PAGES
//   四处一致）。这个注释里原来写的「32 个」「34 个」两个数字早就过期了 ——
//   凡是"数一下有几个"的数字写进注释都必然过期，要写就写脚本名。

import { invoke } from '@tauri-apps/api/core';
import { Suspense, lazy, memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Icon, probeIcons } from './design/Icon';
import { ToastHost, toast } from './design/toast';
import { loadPrefs, savePrefs } from './design/prefs';
import { filterGroups, pushRecent, recentGroup, toggleCollapsed } from './design/navLayout';
import { ErrorBoundary } from './design/ErrorBoundary';
import { markBootOk, markBootStart, resolveStartTab, clearCrash } from './design/crashGuard';
import { ThemeBackdrop, useTheme } from './design/ThemeProvider';
import { NAV_STYLES, THEME_NAMES, THEME_IDS, type ThemeId } from './design/theme';
import { CommandPalette } from './design/CommandPalette';
import { QuickAdd } from './design/QuickAdd';
import { ShortcutHelp } from './design/ShortcutHelp';
import { startHotkeys, onHotkey, onHotkeysChanged, matchWindowShortcut, windowShortcutKeys } from './design/hotkeys';
import { MiniBar } from './features/ledger/MiniBar';
import { ReadOnlyHud } from './features/overlay/ReadOnlyHud';
import { UpdateDialog } from './features/system/UpdateDialog';
// ★ Phase 0：提醒宿主（后台监听后端 reminder 事件，转 toast；无可见 UI）
import { ReminderHost } from './features/reminder/ReminderHost';
// ★ v2.14.0：诛仙世界授权码快捷区。常驻顶栏下方，所以用静态引入（不懒加载）。
import { AuthCodeBar } from './features/zsx/AuthCodeBar';
import { Skeleton } from './design/ui';

// ── 懒加载面板 ──────────────────────────────────────
// 每个面板一个 chunk，首屏只加载真正要看的那个。
const P = {
  global: lazy(() => import('./features/dashboard/GlobalOverviewPanel').then((m) => ({ default: m.GlobalOverviewPanel }))),
  overview: lazy(() => import('./features/health/OverviewPanel').then((m) => ({ default: m.OverviewPanel }))),
  health: lazy(() => import('./features/health/HealthBoard').then((m) => ({ default: m.HealthBoard }))),
  chars: lazy(() => import('./features/account/CharacterPanel').then((m) => ({ default: m.CharacterPanel }))),
  check: lazy(() => import('./features/task/ChecklistPanel').then((m) => ({ default: m.ChecklistPanel }))),
  schedule: lazy(() => import('./features/schedule/ScheduleBoard').then((m) => ({ default: m.ScheduleBoard }))),
  task: lazy(() => import('./features/task/TaskBoard').then((m) => ({ default: m.TaskBoard }))),
  tpl: lazy(() => import('./features/task/TemplatePanel').then((m) => ({ default: m.TemplatePanel }))),
  cool: lazy(() => import('./features/account/CooldownPanel').then((m) => ({ default: m.CooldownPanel }))),
  calib: lazy(() => import('./features/task/CalibrationPanel').then((m) => ({ default: m.CalibrationPanel }))),
  cycle: lazy(() => import('./features/schedule/CycleCountdown').then((m) => ({ default: m.CycleCountdown }))),
  event: lazy(() => import('./features/schedule/EventCountdown').then((m) => ({ default: m.EventCountdown }))),
  cost: lazy(() => import('./features/finance/CostPanel').then((m) => ({ default: m.CostPanel }))),
  rate: lazy(() => import('./features/finance/RateLedger').then((m) => ({ default: m.RateLedger }))),
  price: lazy(() => import('./features/finance/PricePanel').then((m) => ({ default: m.PricePanel }))),
  quota: lazy(() => import('./features/finance/QuotaPanel').then((m) => ({ default: m.QuotaPanel }))),
  trend: lazy(() => import('./features/data/TrendPanel').then((m) => ({ default: m.TrendPanel }))),
  report: lazy(() => import('./features/finance/ReportPanel').then((m) => ({ default: m.ReportPanel }))),
  session: lazy(() => import('./features/task/SessionPanel').then((m) => ({ default: m.SessionPanel }))),
  outlier: lazy(() => import('./features/data/OutlierPanel').then((m) => ({ default: m.OutlierPanel }))),
  skills: lazy(() => import('./features/system/SkillPanel').then((m) => ({ default: m.SkillPanel }))),
  stale: lazy(() => import('./features/data/StalenessBoard').then((m) => ({ default: m.StalenessBoard }))),
  conflict: lazy(() => import('./features/data/DataConflictBoard').then((m) => ({ default: m.DataConflictBoard }))),
  ann: lazy(() => import('./features/data/AnnouncementFeed').then((m) => ({ default: m.AnnouncementFeed }))),
  backup: lazy(() => import('./features/system/BackupPanel').then((m) => ({ default: m.BackupPanel }))),
  guide: lazy(() => import('./features/system/GuidePanel').then((m) => ({ default: m.GuidePanel }))),
  settings: lazy(() => import('./features/system/SettingsPanel').then((m) => ({ default: m.SettingsPanel }))),
  // ★ 设置中心：真正的「设置」。`settings` 这个 key 已被「快捷键浮窗」占用，故另起名。
  settingsCenter: lazy(() => import('./features/system/SettingsCenterPanel').then((m) => ({ default: m.SettingsCenterPanel }))),
  cacheClean: lazy(() => import('./features/system/CacheCleanPanel').then((m) => ({ default: m.CacheCleanPanel }))),
  theme: lazy(() => import('./features/system/ThemePanel').then((m) => ({ default: m.ThemePanel }))),
  devlog: lazy(() => import('./features/system/DevLogPanel').then((m) => ({ default: m.DevLogPanel }))),
  // ── v2.14.0 新增 ──
  glib: lazy(() => import('./features/guide/GuideLibraryPanel').then((m) => ({ default: m.GuideLibraryPanel }))),
  // ★ v4.90.0：搬砖图鉴（每款游戏「怎么搬砖」的结构化档案，可搜可筛可排序）
  brick: lazy(() => import('./features/guide/BrickAtlasPanel').then((m) => ({ default: m.BrickAtlasPanel }))),
  // ★ v4.167.0：AI 助手页签已整体移除（用户从未配置过 provider，聊天与攻略库 AI 草稿
  //   从未跑通；外部 AI 客户端体验更好）。工作台不再内嵌任何 AI 对话能力。
  // ── 行情采集（只读行情源抓取）──
  market: lazy(() => import('./features/data/MarketBoard').then((m) => ({ default: m.MarketBoard }))),
  // ── v2.28.0 新增 ──
  detect: lazy(() => import('./features/task/DetectPanel').then((m) => ({ default: m.DetectPanel }))),
  evidence: lazy(() => import('./features/finance/EvidencePanel').then((m) => ({ default: m.EvidencePanel }))),
  roi: lazy(() => import('./features/finance/RoiPanel').then((m) => ({ default: m.RoiPanel }))),
  ledger: lazy(() => import('./features/finance/LedgerSnapshotPanel').then((m) => ({ default: m.LedgerSnapshotPanel }))),
  // ★ v4.61.0：原 `pricex`「行情分析」页签已并入 `price`「物价台账」的第二个视图。
  //   依据：PriceAnalysisPanel 读的就是手工物价台账的 price_records —— 同源数据两个入口。
  //   组件本身保留（被 PricePanel 以子视图方式引用），只是不再单独注册页签。
  payout: lazy(() => import('./features/finance/PayoutGuide').then((m) => ({ default: m.PayoutGuide }))),
  // ── v4.31.0：金价行情（自动采集公开游戏币页）──
  gold: lazy(() => import('./features/finance/GoldSourcePanel').then((m) => ({ default: m.GoldSourcePanel }))),
  // ── v4.32.0：联网搜索（检索公开网页，来源可核验）──
  search: lazy(() => import('./features/search/WebSearchPanel').then((m) => ({ default: m.WebSearchPanel }))),
  // ★ v4.33.0 M-E4 个人待办（与排班引擎互补：管「人自己的事」，不是游戏周期任务）
  todo: lazy(() => import('./features/task/TodoPanel').then((m) => ({ default: m.TodoPanel }))),
  // ── v4.6.0 新增：风险总览 / 数据完整性（只读评估，不改数据）──
  risk: lazy(() => import('./features/risk/RiskBoard').then((m) => ({ default: m.RiskBoard }))),
  integrity: lazy(() => import('./features/integrity/IntegrityBoard').then((m) => ({ default: m.IntegrityBoard }))),
  // ★ v4.50.0：功能就绪度 —— 「很多功能我都没用」的真正答案在这里
  ready: lazy(() => import('./features/system/ReadinessPanel').then((m) => ({ default: m.ReadinessPanel }))),
  route: lazy(() => import('./features/route/RoutePlannerPanel').then((m) => ({ default: m.RoutePlannerPanel }))),
  tags: lazy(() => import('./features/guide/TagsCloudPanel').then((m) => ({ default: m.TagsCloudPanel }))),
  selfcheck: lazy(() => import('./features/system/SelfCheckPanel').then((m) => ({ default: m.SelfCheckPanel }))),
  sysreminder: lazy(() => import('./features/system/SystemReminderPanel').then((m) => ({ default: m.SystemReminderPanel }))),
  // ── v4.15.0：插件（本地文档生成 + 数据源连接器）──
  plugins: lazy(() => import('./features/system/PluginsPanel').then((m) => ({ default: m.PluginsPanel }))),
  // ★ v4.59.0：加密账号凭证（集中管理各游戏账号密码，DPAPI 密文存储）
  credentials: lazy(() => import('./features/credentials/CredentialPanel').then((m) => ({ default: m.CredentialPanel }))),
  // ★ v4.60.0：交易猫只读市场参考（第三方参考价，绝不参与到账）
  jym: lazy(() => import('./features/finance/JymMarketPanel').then((m) => ({ default: m.JymMarketPanel }))),
  // ★ v4.73.3：接口规范与数据口径核实台账（data/api_spec.json，只读 + 守卫核对）
  spec: lazy(() => import('./features/system/SpecPanel').then((m) => ({ default: m.SpecPanel }))),
  // ★ v4.91.0：诛仙世界经济（唯一输入 = 42 元/月月卡，其余联网核实并标注来源与时间）
  zsxecon: lazy(() => import('./features/zsx/ZsxEconomyPanel').then((m) => ({ default: m.ZsxEconomyPanel }))),
  // ★ v4.91.0：音乐播放器（自建歌单 + 第三方音频直链，本地保存）
  music: lazy(() => import('./features/music/MusicPlayerPanel').then((m) => ({ default: m.MusicPlayerPanel }))),
  // ★ v4.97.0：本地 MV（导入本机视频文件 → asset 协议直读盘播放 + 续播）
  mv: lazy(() => import('./features/video/MvPanel').then((m) => ({ default: m.MvPanel }))),
  // ★ v4.150.0：影音中心（长视频 / 直播 / 短视频 三板块，NASA 官方源 + 分辨率切换）
  videoHub: lazy(() => import('./features/video/VideoHubPanel').then((m) => ({ default: m.VideoHubPanel }))),
  // ★ v4.92.0：画廊（保存/删除/下载图片 + 设为软件背景）
  gallery: lazy(() => import('./features/gallery/GalleryPanel').then((m) => ({ default: m.GalleryPanel }))),
  // ★ v4.128.0：本地有声书库（导入本机文件夹 + 本地播放续播 + LibriVox 目录只读增强）
  abook: lazy(() => import('./features/audiobook/AudiobookPanel').then((m) => ({ default: m.AudiobookPanel }))),
  // ★ v4.141.0：内容榜与来源台账（有声书榜 / CC0 图源目录 / 来源合规状态）
  contentBoard: lazy(() => import('./features/content/ContentBoardPanel').then((m) => ({ default: m.ContentBoardPanel }))),
  // ★ v4.92.0：生活职业收益统计（采集/采矿/钓鱼/制造；恢复并完善此前暂停的收益统计）
  life: lazy(() => import('./features/zsx/LifeProfessionPanel').then((m) => ({ default: m.LifeProfessionPanel }))),
  // ★ v4.124.0：统一可配置「打卡栏」（全局默认 + 板块覆盖；提交带板块归属）
  cibar: lazy(() => import('./features/checkin/UnifiedCheckinBoard').then((m) => ({ default: m.UnifiedCheckinBoard }))),
  // ★ v4.158.0：通用任务打卡栏（不绑游戏，任意场景按天打卡）
  taskcheck: lazy(() => import('./features/checkin/TaskCheckPanel').then((m) => ({ default: m.TaskCheckPanel }))),
};

type Tab = keyof typeof P;

// 页签分组（侧栏导航）：按用途分组。**组数与面板数以 check_tabs.cjs 断言为准**，
// 这里不写死数字 —— 本行原来写着「34 个面板按用途分六组」，早已过期。
// ★ v4.74.0 重组：原「工具」组 21 项过胖（数据体检/冲突/风险/完整性/就绪度混在
//   搜索/备份/主题里），按「数据 · 工具 · 系统」拆成三组；「钱」组里的
//   金价行情/交易猫参考独立成「行情」组（都是第三方价格源，与账务核算不同性质）。
//   组序按工作流：日常 → 账号 → 周期 → 钱 → 行情 → 资讯 → 数据 → 工具 → 系统。
const TAB_GROUPS: { name: string; items: { key: Tab; label: string }[] }[] = [
  { name: '日常', items: [
    { key: 'global', label: '全局总览' },
    { key: 'overview', label: '今日总览' },
    { key: 'check', label: '打卡' },
    { key: 'task', label: '任务看板' },
    { key: 'schedule', label: '日程排班' },
    { key: 'session', label: '计时' },
    { key: 'tpl', label: '任务模板' },
    { key: 'cool', label: '冷却追踪' },
    { key: 'calib', label: '自校准' },
    { key: 'detect', label: '完成检测' },
    { key: 'cibar', label: '统一打卡' },
    { key: 'taskcheck', label: '任务打卡' },
  ]},
  { name: '账号', items: [
    { key: 'health', label: '账号健康' },
    { key: 'chars', label: '角色名录' },
  ]},
  { name: '周期', items: [
    { key: 'cycle', label: '周期重置' },
    { key: 'event', label: '事件倒计时' },
  ]},
  { name: '钱', items: [
    { key: 'cost', label: '成本时薪' },
    { key: 'rate', label: '汇率到手' },
    { key: 'price', label: '物价台账' },
    { key: 'quota', label: '额度测算' },
    { key: 'trend', label: '趋势报表' },
    { key: 'report', label: '自动日报' },
    { key: 'evidence', label: '收益溯源' },
    { key: 'roi', label: 'ROI 分析' },
    { key: 'ledger', label: '账本快照' },
    { key: 'payout', label: '变现提示' },
  ]},
  { name: '行情', items: [
    { key: 'gold', label: '金价行情' },
    { key: 'jym', label: '交易猫参考' },
  ]},
  { name: '资讯', items: [
    { key: 'ann', label: '公告流' },
    { key: 'glib', label: '攻略库' },
    { key: 'brick', label: '搬砖图鉴' },
    { key: 'zsxecon', label: '诛仙经济' },
    { key: 'life', label: '生活职业收益' },
    { key: 'tags', label: '标签云' },
    { key: 'market', label: '采集源管理' },
  ]},
  { name: '数据', items: [
    { key: 'stale', label: '数据体检' },
    { key: 'outlier', label: '异常复核' },
    { key: 'conflict', label: '数据冲突复核' },
    { key: 'integrity', label: '数据完整性' },
    { key: 'risk', label: '风险总览' },
    { key: 'ready', label: '功能就绪度' },
  ]},
  { name: '工具', items: [
    { key: 'search', label: '联网搜索' },
    { key: 'skills', label: '技能库' },
    { key: 'route', label: '路线计算器' },
    { key: 'todo', label: '个人待办' },
    { key: 'music', label: '音乐' },
    { key: 'mv', label: 'MV' },
    { key: 'videoHub', label: '影音中心' },
    { key: 'gallery', label: '画廊' },
    { key: 'abook', label: '有声书' },
    { key: 'contentBoard', label: '内容榜' },
    { key: 'plugins', label: '插件' },
  ]},
  { name: '系统', items: [
    { key: 'backup', label: '备份导出' },
    { key: 'credentials', label: '账号凭证' },
    { key: 'settings', label: '快捷键浮窗' },
    { key: 'settingsCenter', label: '设置' },
    { key: 'cacheClean', label: '缓存清理' },
    { key: 'sysreminder', label: '系统提醒' },
    { key: 'theme', label: '主题' },
    { key: 'selfcheck', label: '安全自检' },
    { key: 'spec', label: '接口规范' },
    { key: 'guide', label: '攻略书签' },
    { key: 'devlog', label: '开发日志' },
  ]},
];

const FONT_LABEL: Record<string, string> = { normal: '字号', large: '大', xlarge: '特大' };

// icons/tabs/ 里没有的页签，用字符兜底（Icon 加载失败会自动降级到它）
const TAB_GLYPH: Partial<Record<Tab, string>> = {
  global: '🌐',
  session: '⏱',
  report: '▦',
  glib: '❖',
  brick: '⛏',
  market: '◫',
  detect: '🎯',
  ann: '📢',
  evidence: '🔎',
  roi: '📈',
  ledger: '📒',
  payout: '💱',
  gold: '🪙',
  jym: '🛒',
  search: '🔎',
  todo: '✅',
  risk: '⚠️',
  integrity: '🧪',
  // ★ icons/tabs/ 里没有 ready.jpg，所以这里必须给字符兜底（与 check 有图就不补是同一条规则）
  ready: '🚦',
  route: '🧭',
  plugins: '🔌',
  tags: '🏷',
  selfcheck: '🛡',
  sysreminder: '🔔',
  credentials: '🔐',
  spec: '📐',
  zsxecon: '☯',
  music: '♪',
  mv: '🎬',
  videoHub: '📺',
  gallery: '🖼',
  abook: '🎧',
  contentBoard: '📚',
  life: '📊',
  cibar: '📝',
  taskcheck: '☑',
  settingsCenter: '⚙',
  cacheClean: '🧹',
};

/**
 * ★ v4.118.0：诛仙世界授权码只在这几个页签显示。
 *
 * 用户原话：「诛仙世界账号授权码只限于诛仙世界板块，其他板块不要显示」。
 * 改之前只有 `gameCode === 'zsx'` 一道条件 —— 于是**只要选中的游戏是诛仙，
 * 任何页签顶上都会挂一行授权码**，连音乐 / 画廊 / 设置都不例外。
 *
 * 这里的口径：**诛仙世界主流程板块**才算（用户 2026-10-28 二选一确认的范围）。
 *   · `zsxecon` 诛仙经济     —— 银两产出、角色经济，与授权码同一套上下文
 *   · `life`    生活职业收益 —— 同为诛仙世界专属
 *   · `check`   打卡         / `task` 任务看板 / `chars` 角色名录 —— 诛仙主流程，
 *     他在这三页切 18 个角色、对号授权码，是最高频的使用场景。
 * 音乐 / 画廊 / 设置 / 行情 / 数据 / 系统 等**与诛仙无关**的板块一律不显示。
 *
 * 两道闸都要过（v4.118.2 定稿）：
 *   ① 页签在白名单里（上面 5 个）；
 *   ② **顶栏当前游戏是诛仙**（`gameCode === 'zsx'`）—— 否则选了 DNF 之类的游戏，
 *      在「打卡 / 任务看板」上挂着诛仙授权码是错的（4.118.1 矫枉过正，漏了这道闸）。
 * 组件内部 `AuthCodeBar` 仍保留 `gameCode !== 'zsx' → return null` 作为第二道保险，
 * 但渲染处这道 `gameCode === 'zsx'` 条件才是把「选了别的游戏就藏起来」真正做对的地方。
 * 将来要加页签，往这个集合里加 key 即可 —— 但请只加**诛仙世界主流程**的。
 */
const ZSX_AUTH_TABS = new Set<Tab>(['zsxecon', 'life', 'check', 'task', 'chars']);

/** 页签中文名（从 TAB_GROUPS 派生，不另写一份 —— 否则加了页签这里就漏） */
const TAB_LABEL: Record<string, string> = Object.fromEntries(
  TAB_GROUPS.flatMap((g) => g.items.map((i) => [i.key, i.label])),
);

// ★ v4.3.1 启动防呆（第一半）：进界面之前先落一个"未完成"标记。
//   页面真正挂载后会改写为 ok:true（见下面的 useEffect）。
//   如果下次启动读到 ok:false，说明**上次连挂载都没走完**（卡死 / 被强杀），
//   那时就不再信任"上次的页签"，一律回今日总览。
//   放在模块顶层：它在渲染之前执行，且只执行一次。
markBootStart();

// ★ v4.61.0：已合并页签的**旧 key 别名**。
//
//   合并会把旧页签从注册表里摘掉，而用户的页签偏好还留在 localStorage 里 ——
//   不做映射的话，他下次打开会被 crashGuard 降级回「今日总览」并弹一句
//   「上次的页签「pricex」在当前版本已不存在」。提示本身是诚实的，
//   但用户的心智是「我上次就停在这一页，怎么回来了」。
//   这里把旧 key 映射到合并后的新入口，偏好得以延续，且不改变任何页面行为。
//
//   只映射**确实被合并**的四个 key；其余不存在的 key 仍走 crashGuard 的降级路径。
const TAB_ALIAS: Record<string, string> = {
  dashboard: 'overview', // 驾驶舱 → 今日总览（同调 overview_cmd）
  ver: 'glib',           // 版本速览 → 攻略库「游戏更新」（其只读子集）
  pricex: 'price',       // 行情分析 → 物价台账（第二个视图）
  timetable: 'schedule', // 时间表 → 日程排班（第二个视图）
};

/**
 * ★ v4.73.4：左侧导航侧栏抽成 memo。
 * 这样在 App 里打开命令面板 / 浮窗 / 帮助（quick / palette / overlay 等不相关的 state 变化）
 * 时，50+ 个页签按钮和图标不会跟着重绘。所有回调引用稳定（goTab / cycleNav 等均为 useCallback）。
 */
/**
 * ★ v4.118.0：单个导航按钮抽成 memo。
 *
 * 页签 59 个：每次切页签，Sidebar 整体重渲染会把 **59 个 button 全算一遍**，
 * 而实际只有「旧选中项」和「新选中项」两个的样式变了。
 * 拆成 memo 组件后，其余 57 个的 props 引用不变（onPick 由 goTab 稳定提供），
 * 直接被跳过 —— 切页签的工作量从 59 项降到 2 项。
 *
 * ⚠️ 前提是 `onPick` 必须稳定（useCallback）。若哪天有人传了内联箭头函数，
 *    memo 会全量失效且**不报错** —— 这一点写在契约测试里钉住。
 */
const NavBtn = memo(function NavBtn({
  k,
  label,
  on,
  showIcons,
  onPick,
}: {
  k: Tab;
  label: string;
  on: boolean;
  showIcons: boolean;
  onPick: (t: Tab) => void;
}) {
  return (
    <button
      className={on ? 'nav-item on' : 'nav-item'}
      onClick={() => onPick(k)}
      type="button"
      title={label}
    >
      {showIcons && (
        <span className="nav-ico">
          <Icon name={k} dir="tabs" size={16} fallback={TAB_GLYPH[k] ?? '•'} />
        </span>
      )}
      <span className="nav-label">{label}</span>
    </button>
  );
});

const Sidebar = memo(function Sidebar({
  tab,
  showIcons,
  density,
  fontScale,
  appearance,
  navRecent,
  navCollapsed,
  goTab,
  onToggleGroup,
  onCollapseAll,
  cycleNav,
  toggleDensity,
  cycleFont,
  toggleAppearance,
}: {
  tab: Tab;
  showIcons: boolean;
  density: 'cozy' | 'compact';
  fontScale: 'normal' | 'large' | 'xlarge';
  appearance: 'refined' | 'classic';
  navRecent: string[];
  navCollapsed: string[];
  goTab: (t: Tab) => void;
  onToggleGroup: (name: string) => void;
  onCollapseAll: (collapse: boolean) => void;
  cycleNav: () => void;
  toggleDensity: () => void;
  cycleFont: () => void;
  toggleAppearance: () => void;
}) {
  // ★ v4.118.0：页签 59 个，靠滚动找太慢。这里加一个过滤框（本地 state，不进偏好 ——
  //   重启后还留着上次的搜索词会让人以为页签丢了）。
  const [q, setQ] = useState('');
  // 过滤态下**忽略折叠**：搜出来的一定要看得见，否则「搜到了却点不到」。
  const searching = q.trim().length > 0;
  const groups = useMemo(() => filterGroups(TAB_GROUPS, q), [q]);
  const recent = useMemo(() => recentGroup(TAB_GROUPS, navRecent, tab), [navRecent, tab]);

  const renderItem = (t: { key: string; label: string }) => (
    <NavBtn
      key={t.key}
      k={t.key as Tab}
      label={t.label}
      on={tab === t.key}
      showIcons={showIcons}
      onPick={goTab}
    />
  );

  return (
    <aside className="side">
      <div className="side-brand">
        <span className="side-logo">◈</span>
        <div>
          <div className="side-name">BrickDeck</div>
          <div className="side-sub">搬砖驾驶舱</div>
        </div>
      </div>

      <div className="nav-search">
        <input
          type="search"
          value={q}
          placeholder="找页签…（空格分词）"
          aria-label="找页签"
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => {
            // 回车直接跳第一个命中项 —— 打字比点快
            if (e.key === 'Enter') {
              const first = groups[0]?.items[0];
              if (first) goTab(first.key as Tab);
            }
            if (e.key === 'Escape') setQ('');
          }}
        />
        {q && (
          <button className="nav-search-clear" type="button" onClick={() => setQ('')} title="清空">
            ✕
          </button>
        )}
      </div>

      <nav className="side-nav">
        {!searching && (
          <div className="nav-tools">
            <button
              type="button"
              onClick={() => onCollapseAll(true)}
              title="把所有分组收起来，只留分组标题"
              disabled={navCollapsed.length >= TAB_GROUPS.length}
            >
              ⊟ 全部收起
            </button>
            <button
              type="button"
              onClick={() => onCollapseAll(false)}
              title="把收起来的分组全部展开"
              disabled={navCollapsed.length === 0}
            >
              ⊞ 全部展开
            </button>
          </div>
        )}
        {!searching && recent && (
          <div className="nav-grp nav-recent">
            <div className="nav-grp-hd">{recent.name}</div>
            {recent.items.map(renderItem)}
          </div>
        )}
        {searching && groups.length === 0 && (
          <div className="nav-grp-hd" style={{ padding: '10px 12px' }}>
            没有匹配的页签
          </div>
        )}
        {groups.map((g) => {
          const folded = !searching && navCollapsed.includes(g.name);
          return (
            <div key={g.name} className={folded ? 'nav-grp folded' : 'nav-grp'}>
              <button
                className="nav-grp-hd"
                type="button"
                onClick={() => onToggleGroup(g.name)}
                title={folded ? `展开「${g.name}」` : `折叠「${g.name}」`}
                aria-expanded={!folded}
              >
                <span className="nav-grp-caret">{folded ? '▸' : '▾'}</span>
                {g.name}
                {folded && <span className="nav-grp-n">{g.items.length}</span>}
              </button>
              {!folded && g.items.map(renderItem)}
            </div>
          );
        })}
      </nav>

      <div className="side-foot">
        <button className="side-tool" onClick={cycleNav} type="button" title="切换导航栏款式">☰ 导航</button>
        <button className="side-tool" onClick={toggleDensity} type="button" title="切换紧凑/舒适">
          {density === 'cozy' ? '▤ 紧凑' : '▥ 舒适'}
        </button>
        <button className="side-tool" onClick={cycleFont} type="button" title="切换字号">{FONT_LABEL[fontScale]}</button>
        <button className="side-tool" onClick={toggleAppearance} type="button" title="切换精致/标准外观">
          {appearance === 'refined' ? '◈ 精致' : '◇ 标准'}
        </button>
      </div>
    </aside>
  );
});

/**
 * ★ v4.73.4：顶栏抽成 memo。
 * 同样避免 quick / palette / overlay 等不相关状态变化时重绘游戏/账号下拉与一组工具按钮。
 */
const TopBar = memo(function TopBar({
  games,
  accounts,
  gameId,
  accountId,
  theme,
  onTheme,
  themeOptions,
  showIcons,
  onGameChange,
  onAccountPick,
  onToggleIcons,
  onQuick,
  onPalette,
  onHelp,
  quickKey,
  paletteKey,
  quickAuto,
  goTab,
}: {
  games: { id: number; code: string; name_cn: string }[];
  accounts: { id: number; label: string; game_id: number }[];
  gameId: number;
  accountId: number;
  theme: string;
  onTheme: (v: ThemeId) => void;
  themeOptions: ThemeId[];
  showIcons: boolean;
  onGameChange: (gid: number) => void;
  onAccountPick: (aid: number) => void;
  onToggleIcons: () => void;
  onQuick: () => void;
  onPalette: () => void;
  onHelp: () => void;
  quickKey: string;
  paletteKey: string;
  quickAuto: () => Promise<void>;
  goTab: (t: Tab) => void;
}) {
  return (
    <header className="app-hd">
      <div className="app-picks">
        <label className="app-pick">
          <span>游戏</span>
          <select value={gameId} onChange={(e) => onGameChange(Number(e.target.value))}>
            {games.map((g) => <option key={g.id} value={g.id}>{g.name_cn}</option>)}
          </select>
        </label>
        <label className="app-pick">
          <span>账号</span>
          <select
            value={accountId}
            onChange={(e) => onAccountPick(Number(e.target.value))}
          >
            {accounts.filter((a) => a.game_id === gameId).map((a) => (
              <option key={a.id} value={a.id}>{a.label}</option>
            ))}
          </select>
        </label>
        <button className="app-btn" type="button" onClick={() => goTab('chars')}
          title="到角色名录新增账号与角色">
          <span>+ 加账号</span>
        </button>
      </div>

      <div className="app-tools">
        <button className="app-btn primary" onClick={() => void quickAuto()} type="button"
          title="对当前游戏每日周期跑一次只读识别 + 本软件账本勾选">
          <span>🎯</span>
          <span>自动完成</span>
        </button>

        <label className="app-pick app-pick-sm" title="切换整套界面主题">
          <span>主题</span>
          <select
            value={theme}
            onChange={(e) => onTheme(e.target.value as ThemeId)}
          >
            {themeOptions.map((t) => <option key={t} value={t}>{THEME_NAMES[t] ?? t}</option>)}
          </select>
        </label>

        <button className={showIcons ? 'app-btn on' : 'app-btn'} type="button"
          onClick={onToggleIcons}
          title={showIcons ? '关闭页签图标（回到纯文字）' : '开启页签图标'}>
          {showIcons && <Icon name="theme" dir="tabs" size={16} round fallback="◈" />}
          <span>{showIcons ? '图标开' : '图标关'}</span>
        </button>

        <button className="app-btn" onClick={onQuick} type="button"
          title={quickKey ? `快速补记今日数据（${quickKey}）` : '快速补记今日数据'}>
          {showIcons && <Icon name="quickadd" dir="action" size={16} round />}
          <span>补记</span>
          {quickKey ? <kbd>{quickKey}</kbd> : null}
        </button>

        <button className="app-btn" onClick={onPalette} type="button"
          title={paletteKey ? `搜索页面 / 账号 / 角色（${paletteKey}）` : '搜索页面 / 账号 / 角色'}>
          {showIcons
            ? <Icon name="search" dir="action" size={16} round fallback="⌕" />
            : <span>⌕</span>}
          <span>搜索</span>
          {paletteKey ? <kbd>{paletteKey}</kbd> : null}
        </button>

        <button className="app-btn app-btn-icon" onClick={onHelp} type="button"
          title="快捷键帮助（?）">
          {showIcons
            ? <Icon name="help" dir="action" size={16} round fallback="?" />
            : <span>?</span>}
        </button>
      </div>
    </header>
  );
});

export default function App() {
  // ★ 从 localStorage 恢复上次的上下文 —— 25 个账号每次重选很烦
  // v4.157：启动快照只算一次；旧写法在每次 render 重复 getItem/JSON.parse。
  const pref0 = useMemo(() => loadPrefs(), []);
  // ★ v4.3.1 启动防呆（第二半）：不允许"原样恢复到一个上次崩过的页签"。
  //   用户报的「重启后仍直接进入同一异常界面」就是这一步缺失造成的：
  //   页签偏好存在 localStorage，坏页签会跟着一起被恢复，于是每次启动都重演。
  //   ★ 关键：初始页签**必须过 resolveStartTab** —— 它结合 lastCrash / boot.ok
  //     两条记录决定要不要降级到「今日总览」，而不是原样跳回那个坏页签。
  //     光有 crashGuard 里的函数没用，必须在启动决策处真正调用它。
  const start0 = useMemo(
    () => resolveStartTab(TAB_ALIAS[pref0.tab ?? ''] ?? pref0.tab, Object.keys(P)),
    [pref0.tab],
  );
  const [tab, setTab] = useState<Tab>((start0.tab as Tab) || 'overview');
  const [gameId, setGameId] = useState(pref0.gameId);
  const [accountId, setAccountId] = useState(pref0.accountId);
  const [density, setDensity] = useState<'cozy' | 'compact'>(pref0.density);
  const [fontScale, setFontScale] = useState<'normal' | 'large' | 'xlarge'>(pref0.fontScale);
  const [showIcons, setShowIcons] = useState<boolean>(pref0.showIcons);
  // v4.16.0 外观：refined = 精致排版（默认）；classic = 沿用旧观感，可一键回退
  const [appearance, setAppearance] = useState<'refined' | 'classic'>(pref0.appearance);
  // ★ v4.118.0：最近访问 + 分组折叠。页签 59 个，靠翻列表找太慢。
  //   两者都只是「显示层」状态，落后端注册表不动（check_tabs.cjs 仍管注册一致性）。
  const [navRecent, setNavRecent] = useState<string[]>(pref0.navRecent);
  const [navCollapsed, setNavCollapsed] = useState<string[]>(pref0.navCollapsed);

  const { conf, cfg, set: setTheme } = useTheme();

  const [showHelp, setShowHelp] = useState(false);
  const [games, setGames] = useState<{ id: number; code: string; name_cn: string }[]>([]);
  const [accounts, setAccounts] = useState<{ id: number; label: string; game_id: number }[]>([]);
  // ★ 启动状态：数据库若降级为内存库，顶部弹红条说明原因——绝不静默失败
  const [boot, setBoot] = useState<{
    degraded: boolean;
    secondary: boolean;
    log: string;
    log_path: string;
  } | null>(null);
  const [showUpdate, setShowUpdate] = useState(false);
  const [palette, setPalette] = useState(false);
  const [quick, setQuick] = useState(false);

  // ★ v4.2.0：顶栏按钮上印的键名也从 WINDOW_SHORTCUTS 取，不再写死。
  //   写死的话，改了那个数组后按钮印的键与实际生效的键会不一致。
  const quickKey = windowShortcutKeys('quicklog');
  const paletteKey = windowShortcutKeys('palette');

  useEffect(() => {
    const t = setTimeout(() => setShowUpdate(true), 300);
    return () => clearTimeout(t);
  }, []);

  /**
   * ★ v4.3.1：启动防呆收尾。
   *
   * ① 界面挂载完成 → 标记 `boot.ok = true`（下次启动就知道"上次是好的"）。
   * ② 若本次是**降级启动**（上次崩过的页签 / 上次没启动成功），明确告诉用户为什么，
   *    而不是默默把他丢回总览页 —— 静默改变行为同样属于"界面在说谎"。
   * ③ 告知之后清掉崩溃记录：用户已经知道，且该页仍可从侧栏手动打开；
   *    若再崩一次会重新记录，不会失去保护。
   */
  useEffect(() => {
    markBootOk();
    if (start0.downgraded) {
      toast.info(start0.downgraded);
      clearCrash();
    }
    // 只在首次挂载时跑一次：start0 是本次启动的常量决策
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /**
   * ★ v4.99.0（P0 首屏埋点）：主界面首次渲染完成后，把渲染耗时上报后端。
   *
   * frontendMs = performance.now() 此刻的值，是**前端从 WebView 导航开始**算的耗时，
   * 与 Rust 那边的 run() 基准点不是同一零点 —— 所以后端单独记、标签写清「frontend」，
   * 不假称能和 db_ready 直接相减。真实首屏 ≈ WebView 启动开销 + 这一值。
   * 失败静默忽略（埋点不能有副作用、不能因为上报失败把界面搞崩）。
   */
  useEffect(() => {
    const t = Math.round(performance.now());
    invoke('report_frontend_render', { frontendMs: t }).catch(() => {});
    // 只上报一次
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    (async () => {
      try {
        // ★ v4.137.0：两个互不依赖的启动查询改为并发，首屏少一个 IPC 往返。
        const [gs, as] = await Promise.all([
          invoke<any[]>('list_games'),
          invoke<any[]>('list_accounts'),
        ]);
        setGames(gs);
        setAccounts(as);
      } catch (e) {
        // ★ 启动数据加载失败必须说出来：否则顶栏游戏/账号全空、面板一片空白，
        //   用户只会以为「软件坏了」，却拿不到任何原因。
        console.error(e);
        toast.err(`启动数据加载失败：${e}`);
      }
      try { setBoot(await invoke<any>('boot_status')); }
      catch (e) {
        console.error(e);
        toast.err(`启动状态读取失败：${e}`);
      }
    })();
  }, []);

  // ★ 账号/角色在「角色名录」增删改后，顶栏需要同步刷新。
  //   约定：CharacterPanel 增删改账号或角色后会派发 'brickdeck:accounts-changed'，
  //   这里重新拉一次全量账号并做选中态保护：当前选中的账号若已不属于当前游戏
  //   （被删除 / 残留上一游戏的值），回落到该游戏首个账号；该游戏无账号则归 0，
  //   让下拉显示占位而不是错值。依赖 accountId/gameId 保证回落判断用的是最新值。
  useEffect(() => {
    const refresh = async () => {
      try {
        const list = await invoke<any[]>('list_accounts');
        setAccounts(list);
        const stillValid = accountId > 0
          && list.some((a) => a.id === accountId && a.game_id === gameId);
        if (!stillValid) {
          const first = list.find((a) => a.game_id === gameId);
          const next = first ? first.id : 0;
          setAccountId(next);
          savePrefs({ accountId: next });
        }
      } catch (e) {
        console.error(e);
      }
    };
    window.addEventListener('brickdeck:accounts-changed', refresh);
    return () => window.removeEventListener('brickdeck:accounts-changed', refresh);
  }, [accountId, gameId]);

  // ★ v4.49.4：启动挑一款「真能开工」的游戏
  //
  // 背景：`prefs.ts` 的默认值已改为诛仙世界（game_id=1、account_id=1，
  //   6 个账号、18 个角色，全新用户落地即可开工）。这道引导仍作为兜底保留：
  //   若用户上次选的游戏现在一个可打卡内容都没有（例如早先默认落在 DNF，
  //   6 个账号、0 个角色，矩阵一行一个角色 → 一个格子都没有还不报错、不提示），
  //   就自动切到当前真正能开工的游戏，并说清原因。
  //
  // 三条纪律：
  // ① **只在当前这款确实开工不了时才换** —— 用户选过一款能用的就别动他的选择；
  // ② **换必须说清为什么**，悄悄换游戏属于另一种「界面在说谎」；
  // ③ **失败一律静默降级到原样** —— 一个辅助功能不该有能力让首页打不开。
  const pickedOnce = useRef(false);
  useEffect(() => {
    if (pickedOnce.current) return;
    // games 是游戏种子，永远先于两者到位；账号只是顺带一起切，切不成功也不影响。
    if (games.length === 0) return;
    pickedOnce.current = true;
    (async () => {
      try {
        const p = await invoke<any>('pick_startup_game', {
          cycle: 'daily',
          current: gameId > 0 ? gameId : null,
        });
        const to = p?.game_id;
        if (!to || to === gameId) return;
        const first = accounts.find((a) => a.game_id === to);
        setGameId(to);
        if (first) setAccountId(first.id);
        savePrefs({ gameId: to, ...(first ? { accountId: first.id } : {}) });
        const target = p.suggested
          ? `「${p.suggested.name_cn}」（${p.suggested.characters} 个角色）`
          : '另一款现在能开工的游戏';
        const why = p.current?.blocked_reason ?? '当前这款游戏现在没有可打卡的内容';
        toast.info(`${why} —— 已切到 ${target}。想用别的游戏，顶栏随时可切回。`);
      } catch {
        // 引导类调用失败 = 保持原样，绝不让首页因此打不开
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [accounts]);

  const goTab = useCallback((t: Tab) => {
    setTab(t);
    savePrefs({ tab: t });
    // ★ v4.118.0：顺手记一笔「最近访问」（去重 + 上限 6 条），侧栏顶部据此生成「最近」组
    setNavRecent((prev) => {
      const next = pushRecent(prev, t);
      savePrefs({ navRecent: next });
      return next;
    });
  }, []);

  /**
   * ★ v4.118.0：一键全收 / 全开。
   * 分组有 8 个，想「只留标题扫一眼」时逐个点太笨。
   * 全收 = 把所有分组名都放进折叠表；全开 = 清空。
   */
  const onCollapseAllGroups = useCallback((collapse: boolean) => {
    const next = collapse ? TAB_GROUPS.map((g) => g.name) : [];
    setNavCollapsed(next);
    savePrefs({ navCollapsed: next });
  }, []);

  /** 折叠/展开一个导航分组（记住状态，重启后保持） */
  const onToggleNavGroup = useCallback((name: string) => {
    setNavCollapsed((prev) => {
      const next = toggleCollapsed(prev, name);
      savePrefs({ navCollapsed: next });
      return next;
    });
  }, []);

  const onGameChange = useCallback((gid: number) => {
    setGameId(gid);
    // 切到无账号的游戏时，accountId 必须归零，否则下拉选中值不在选项里 → 显示空白，
    // 且残留的上一游戏账号会污染打卡/矩阵的账号筛选。一次性落盘，避免写两次偏好。
    const first = accounts.find((a) => a.game_id === gid);
    const nextAccount = first ? first.id : 0;
    setAccountId(nextAccount);
    savePrefs({ gameId: gid, accountId: nextAccount });
  }, [accounts]);

  const onPickAccount = useCallback((gid: number, aid: number) => {
    setGameId(gid);
    setAccountId(aid);
    savePrefs({ gameId: gid, accountId: aid });
  }, []);

  /** ★ v4.73.4：顶栏账号下拉专用（只切账号、不动 gameId），供 TopBar memo 复用稳定引用 */
  const onAccountPick = useCallback((aid: number) => {
    setAccountId(aid);
    savePrefs({ accountId: aid });
  }, []);

  const toggleDensity = useCallback(() => {
    const next = density === 'cozy' ? 'compact' : 'cozy';
    setDensity(next);
    savePrefs({ density: next });
  }, [density]);

  const cycleFont = useCallback(() => {
    setFontScale((cur) => {
      const next = cur === 'normal' ? 'large' : cur === 'large' ? 'xlarge' : 'normal';
      savePrefs({ fontScale: next });
      return next;
    });
  }, []);

  /** v4.16.0：外观切换（精致 ⇄ 标准）。不满意新版可一键回到旧观感。 */
  const toggleAppearance = useCallback(() => {
    const next = appearance === 'refined' ? 'classic' : 'refined';
    setAppearance(next);
    savePrefs({ appearance: next });
    toast.ok(next === 'refined' ? '外观：精致' : '外观：标准', 1400);
  }, [appearance]);

  /** ★ v4.73.4：页签图标开关（含首次开启时探测图标目录），抽成稳定回调供 TopBar memo 复用 */
  const toggleShowIcons = useCallback(async () => {
    const next = !showIcons;
    setShowIcons(next);
    savePrefs({ showIcons: next });
    if (next) {
      const ok = await probeIcons();
      if (!ok) toast.warn('图标目录没找到 —— 把 icons/ 放到 BrickDeck 项目根目录');
    }
  }, [showIcons]);

  /** ★ v4.73.4：顶栏用到的稳定回调（避免内联箭头破坏 memo） */
  const onThemeChange = useCallback((v: ThemeId) => setTheme({ theme: v }), [setTheme]);
  const openQuick = useCallback(() => setQuick(true), []);
  const openPalette = useCallback(() => setPalette(true), []);
  const openHelp = useCallback(() => setShowHelp(true), []);

  // ★ T-UI-13：hotkeys 表终于有人消费了。
  // ★ v4.2.0：改成**可重绑**。原来只在挂载时注册一次，
  //   用户在「设置 · 热键」里改完键之后，系统上生效的仍是旧键、
  //   而帮助页按表显示新键 —— 界面从此说谎，非要重启才对得上。
  //   现在改键会广播 HOTKEYS_CHANGED_EVENT，这里收到就重新注册。
  useEffect(() => {
    let stop: (() => Promise<void>) | null = null;
    let alive = true;

    const bind = async () => {
      if (stop) { const s = stop; stop = null; await s(); }
      const s = await startHotkeys();
      if (alive) stop = s;
      else await s(); // 组件已卸载：立刻注销，别把系统热键留在外面
    };

    void bind();
    const off = onHotkeysChanged(() => { void bind(); });
    return () => {
      alive = false;
      off();
      if (stop) void stop();
    };
  }, []);

  /** 只读浮窗（HUD）显隐 —— 由热键 toggle_overlay 切换 */
  const [overlay, setOverlay] = useState(false);

  const [desktopHud, setDesktopHud] = useState(false);

  useEffect(() => {
    void invoke<boolean>('hud_is_open')
      .then(setDesktopHud)
      .catch(() => { /* 拿不到就按"未弹出"显示，不编造状态 */ });
  }, []);

  const toggleDesktopHud = useCallback(async () => {
    try {
      if (desktopHud) {
        await invoke('hud_close');
        setDesktopHud(false);
        toast.ok('桌面浮窗已收回');
      } else {
        await invoke('hud_open', { screenW: window.screen.availWidth });
        setDesktopHud(true);
        toast.ok('桌面浮窗已弹出：置顶 + 点击穿透，不挡游戏操作');
      }
    } catch (e) {
      toast.err(String(e));
    }
  }, [desktopHud]);

  useEffect(() => onHotkey((action) => {
    if (action === 'quick_log') { setQuick((v) => !v); return; }
    if (action === 'toggle_overlay') {
      setOverlay((v) => !v);
      return;
    }
    if (action === 'emergency_stop') {
      void invoke('emergency_stop_cmd')
        .then(() => toast.ok('已紧急停止：计时与后台活动已停'))
        .catch((e) => toast.err(String(e)));
    }
  }), []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // ★ v4.2.0：判定逻辑全部搬去 `design/hotkeys.ts::WINDOW_SHORTCUTS`。
      //   原来这里是**手写的一串 if**，而 `ShortcutHelp.tsx` 里另有一份展示用的表 ——
      //   两处各写一份的结果是：帮助页列了 Ctrl+Q 却**完全没列 F1~F4 与 Ctrl+Shift+Q**，
      //   而那五个才是能穿透到游戏前台、真正省事的。
      //   现在只有一份，加/改快捷键只改那个数组。
      const hit = matchWindowShortcut(e);
      if (!hit) return;
      e.preventDefault();
      switch (hit.id) {
        case 'palette': setPalette((v) => !v); break;
        case 'quicklog': setQuick((v) => !v); break;
        case 'help': setShowHelp((v) => !v); break;
        case 'close': setPalette(false); setQuick(false); setShowHelp(false); break;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const themeOptions = useMemo<ThemeId[]>(() => {
    const ids = Object.keys(cfg?.themes ?? {}) as ThemeId[];
    const base = ids.length ? ids : THEME_IDS.filter((t) => t !== 'none');
    return [...base, 'none' as ThemeId];
  }, [cfg]);

  const gameName = useMemo(
    () => games.find((g) => g.id === gameId)?.name_cn ?? '',
    [games, gameId],
  );

  // ★ v4.118.2：顶栏当前游戏（授权码栏是否出现的两道闸之一）。
  //   4.118.1 曾把它去掉、直接传 "zsx"，结果选了别的游戏授权码还在 —— 错。
  //   正确口径：授权码只在「白名单页 **且** 当前游戏是诛仙」时出现。
  const gameCode = useMemo(
    () => games.find((g) => g.id === gameId)?.code ?? '',
    [games, gameId],
  );

  const cycleNav = useCallback(() => {
    const i = NAV_STYLES.findIndex((s) => s.id === conf.nav);
    const next = NAV_STYLES[(i + 1) % NAV_STYLES.length];
    setTheme({ nav: next.id });
    toast.ok(`导航栏：${next.name}`, 1400);
  }, [conf.nav, setTheme]);

  // ★ 顶栏「自动完成」：对当前游戏每日周期跑一次只读识别 + 本软件账本勾选
  //   v4.137.0：加 in-flight 锁。识别 + 批量写账本要跑一会儿，
  //   连点两次会并发写同一批完成记录，界面也分不清哪次结果是谁的。
  const autoBusy = useRef(false);
  const quickAuto = useCallback(async () => {
    if (autoBusy.current) { toast.info('上一次自动完成还在识别中，请稍候'); return; }
    autoBusy.current = true;
    try {
      const s = await invoke<any>('auto_complete_game', { gameId, cycle: 'daily' });
      const msg = `检测 ${s.regions_checked} 处 · 命中 ${s.templates_matched} · 勾选 ${s.targets_written}`;
      if (s.targets_written > 0) toast.ok('自动完成：' + msg);
      else toast.info('自动完成：' + (s.regions_checked ? msg + '（未命中或已勾选）' : '请先在「完成检测」里框选区域'));
    } catch (e) { toast.err(String(e)); }
    finally { autoBusy.current = false; }
  }, [gameId]);

  return (
    <div className={`app d-${density} f-${fontScale} a-${appearance}`}>
      <ThemeBackdrop slot={tab} />
      <ToastHost />
      <ReminderHost />
      {showUpdate && <UpdateDialog onClose={() => setShowUpdate(false)} />}
      {palette && (
        <CommandPalette
          onClose={() => setPalette(false)}
          onGo={(k) => goTab(k as Tab)}
          onPickAccount={onPickAccount}
        />
      )}
      {showHelp && <ShortcutHelp onClose={() => setShowHelp(false)} />}
      {quick && (
        <QuickAdd onClose={() => setQuick(false)} accountId={accountId} onPick={onPickAccount} />
      )}

      <div className="shell">
        {/* ── 左侧分组导航侧栏（v4.73.4：memo 化，避免无关 state 变化时重绘 50+ 图标） ─────────────────── */}
        <Sidebar
          tab={tab}
          showIcons={showIcons}
          density={density}
          fontScale={fontScale}
          appearance={appearance}
          navRecent={navRecent}
          navCollapsed={navCollapsed}
          goTab={goTab}
          onToggleGroup={onToggleNavGroup}
          onCollapseAll={onCollapseAllGroups}
          cycleNav={cycleNav}
          toggleDensity={toggleDensity}
          cycleFont={cycleFont}
          toggleAppearance={toggleAppearance}
        />

        {/* ── 右侧内容列 ─────────────────── */}
        <div className="content">
          {/* ── 顶栏：上下文 / 工具区（v4.73.4：memo 化） ───────────────── */}
          <TopBar
            games={games}
            accounts={accounts}
            gameId={gameId}
            accountId={accountId}
            theme={conf.theme}
            onTheme={onThemeChange}
            themeOptions={themeOptions}
            showIcons={showIcons}
            onGameChange={onGameChange}
            onAccountPick={onAccountPick}
            onToggleIcons={toggleShowIcons}
            onQuick={openQuick}
            onPalette={openPalette}
            onHelp={openHelp}
            quickKey={quickKey}
            paletteKey={paletteKey}
            quickAuto={quickAuto}
            goTab={goTab}
          />

          {/* ★ v2.14.0：诛仙世界授权码快捷区
              ★ v4.118.0 收窄：此前只判了「当前选中的游戏是不是诛仙」——
                 结果是**在任何页签都会出现**（只要选中的游戏是诛仙），
                 连音乐 / 画廊 / 设置这种与授权码毫无关系的界面顶上也被它占一行。
              ★ v4.118.1：范围按用户确认放宽到「诛仙主流程」5 页
                 （诛仙经济 / 生活职业收益 / 打卡 / 任务看板 / 角色名录）。
              ★ v4.118.2：修 4.118.1 的矫枉过正——那版为去掉「顶栏游戏必须是诛仙」这道闸，
                 直接传 gameCode="zsx"，结果选了别的游戏（如 DNF）授权码仍在。
                 正确口径是两道闸都要过：页签在白名单 **且** 当前游戏是诛仙。
                 所以这里写回 `<AuthCodeBar gameCode={gameCode} />`，且前面加 `gameCode === 'zsx'` 条件。 */}
          {ZSX_AUTH_TABS.has(tab) && gameCode === 'zsx' && <AuthCodeBar gameCode={gameCode} />}

          {boot?.degraded && (
            <div className="boot-alert">
              <div className="boot-alert-hd">
                <b>⚠ 数据库未能打开，当前运行在内存模式</b>
                <span>本次录入的数据不会被保存</span>
              </div>
              <div className="boot-alert-body">
                {/* ★ v3.3.0：补上「最常见的原因」。
                    实测中这条红条十有八九是**多开**引起的 —— 第二份 BrickDeck
                    抢不到 SQLite 的锁。而原文案只说"数据不会被保存"，
                    用户会以为数据库坏了、数据要丢了，实际只是多开了一个窗口。
                    后端已改成先等锁再重试（core/boot.rs），
                    这里再把成因写清楚，两边都堵上。 */}
                <div className="boot-alert-hint">
                  <b>最常见的原因：已经开着另一个 BrickDeck 窗口</b>
                  —— 同一份数据不能被两个窗口同时写。关掉其他窗口后重启即可恢复。
                  若确认只开了一个窗口，再看下面的日志。
                </div>
                <div className="boot-alert-hint">日志文件：{boot.log_path || '（未生成）'}</div>
                <pre className="boot-log">{boot.log}</pre>
              </div>
            </div>
          )}

          {/* ★ v4.17.0（P0-2）：多开提示条。
              与上面那条红条的区别：这条出现时数据库**是正常打开的**，
              只是已经有一个窗口在跑。所以语气是提醒而不是告警，
              也不说"数据不会被保存" —— 那是会吓到人的假警报。 */}
          {boot?.secondary && !boot?.degraded && (
            <div className="boot-alert boot-alert-warn">
              <div className="boot-alert-hd">
                <b>检测到另一个 BrickDeck 正在运行</b>
                <span>两个窗口同时改同一份数据可能互相覆盖，建议只保留一个</span>
              </div>
            </div>
          )}

          <main className="app-main">
            <Suspense fallback={<div className="ui-card"><Skeleton rows={4} /></div>}>
              {/* ★ v4.3.1：**页签级**错误边界（key=tab，切页签即重置）。
                  在此之前一个都没有，于是单个面板里的一行运行时错误会把整棵树卸载：
                  内容全无、按钮全失效 —— 正是用户看到的"卡死"。
                  现在崩了只坏这一页，侧栏/顶栏照常，并且下次启动会绕开这个页签。 */}
              <ErrorBoundary
                key={tab}
                tab={tab}
                title={TAB_LABEL[tab]}
                onGoHome={() => goTab('overview')}
              >
              {tab === 'global' && (
                <P.global
                  onGo={(k) => goTab(k as Tab)}
                  onPickGame={(gid, t) => {
                    onGameChange(gid);
                    if (t) goTab(t as Tab);
                  }}
                />
              )}
              {tab === 'overview' && <P.overview gameId={gameId} accountId={accountId} onGo={(k) => goTab(k as Tab)} />}
              {tab === 'health' && <P.health />}
              {tab === 'chars' && <P.chars gameId={gameId} gameName={gameName} accountId={accountId} />}
              {tab === 'schedule' && <P.schedule gameId={gameId} accountId={accountId} />}
              {tab === 'task' && <P.task gameId={gameId} gameName={gameName} accountId={accountId} onGo={(k) => goTab(k as Tab)} />}
              {tab === 'cycle' && <P.cycle gameId={gameId} gameName={gameName} />}
              {tab === 'event' && <P.event gameId={gameId} onGo={(k) => goTab(k as Tab)} />}
              {tab === 'cost' && <P.cost />}
              {tab === 'rate' && <P.rate gameId={gameId} />}
              {tab === 'quota' && <P.quota />}
              {tab === 'outlier' && <P.outlier gameId={gameId} />}
              {tab === 'skills' && <P.skills />}
              {/* ★ gameId 传 null 是**有意的**：数据体检要一次看完所有游戏，不按当前游戏缩窄。
                  defaultGameId 只用于「版本记录」页的默认选中游戏。 */}
              {tab === 'stale' && <P.stale gameId={null} defaultGameId={gameId} />}
              {tab === 'conflict' && <P.conflict />}
              {tab === 'ann' && <P.ann gameId={null} />}
              {tab === 'trend' && <P.trend />}
              {tab === 'cool' && <P.cool accountId={accountId} />}
              {tab === 'check' && <P.check gameId={gameId} accountId={accountId} onGoTemplates={() => goTab('tpl')} onGo={(k) => goTab(k as Tab)} />}
              {tab === 'cibar' && <P.cibar gameId={gameId} gameName={gameName} />}
              {tab === 'taskcheck' && <P.taskcheck />}
              {tab === 'price' && <P.price gameId={gameId} />}
              {tab === 'tpl' && <P.tpl gameId={gameId} />}
              {tab === 'calib' && <P.calib gameId={gameId} gameName={gameName} />}
              {tab === 'session' && <P.session accountId={accountId} />}
              {tab === 'report' && <P.report />}
              {tab === 'evidence' && <P.evidence gameId={gameId} accountId={accountId} />}
              {tab === 'roi' && <P.roi gameId={gameId} />}
              {tab === 'ledger' && <P.ledger gameId={gameId} />}
              {tab === 'payout' && <P.payout gameId={gameId} />}
              {tab === 'gold' && <P.gold />}
              {tab === 'jym' && <P.jym />}
              {tab === 'search' && <P.search />}
              {tab === 'todo' && <P.todo />}
              {tab === 'risk' && <P.risk gameId={gameId} />}
              {tab === 'integrity' && <P.integrity />}
              {tab === 'ready' && <P.ready onGo={(k) => goTab(k as Tab)} />}
              {tab === 'route' && <P.route gameId={gameId} />}
              {tab === 'backup' && <P.backup />}
              {tab === 'settings' && <P.settings />}
              {tab === 'settingsCenter' && <P.settingsCenter onGo={(k) => goTab(k as Tab)} />}
              {tab === 'cacheClean' && <P.cacheClean />}
              {tab === 'theme' && <P.theme />}
              {tab === 'guide' && <P.guide />}
              {tab === 'devlog' && <P.devlog />}
              {tab === 'selfcheck' && <P.selfcheck />}
              {tab === 'sysreminder' && <P.sysreminder />}
              {/* ── v2.14.0 新增三个页签 ── */}
              {tab === 'glib' && <P.glib gameId={gameId} gameName={gameName} />}
              {tab === 'brick' && <P.brick />}
              {tab === 'tags' && <P.tags gameId={gameId} gameName={gameName} onGo={(k) => goTab(k as Tab)} />}
              {tab === 'market' && <P.market gameId={gameId} />}
              {/* ── v2.28.0 新增 ── */}
              {tab === 'detect' && <P.detect gameId={gameId} gameName={gameName} />}
              {tab === 'plugins' && <P.plugins gameId={gameId} />}
              {tab === 'credentials' && <P.credentials />}
              {tab === 'spec' && <P.spec />}
              {tab === 'zsxecon' && <P.zsxecon />}
              {tab === 'music' && <P.music />}
              {tab === 'mv' && <P.mv />}
              {tab === 'videoHub' && <P.videoHub />}
              {tab === 'gallery' && <P.gallery />}
              {tab === 'abook' && <P.abook />}
              {tab === 'contentBoard' && <P.contentBoard />}
              {tab === 'life' && <P.life gameId={gameId} gameName={gameName} />}
              </ErrorBoundary>
            </Suspense>
          </main>

          <footer className="app-ft">
            数据仅供参考 · 数值随版本与服务器波动，请以游戏内实际为准 · 只读感知 · 绝不操作游戏
          </footer>
        </div>
      </div>

      {/* ★ 常驻底栏：启停计时 / 写今日收益，不用切页签 */}
      <MiniBar accountId={accountId} />

      <ReadOnlyHud
        open={overlay}
        onClose={() => setOverlay(false)}
        desktopOpen={desktopHud}
        onToggleDesktop={() => { void toggleDesktopHud(); }}
      />
    </div>
  );
}
