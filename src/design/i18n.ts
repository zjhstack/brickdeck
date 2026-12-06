// 最小国际化（i18n）—— 只为「设置」与「缓存清理」两个新页面服务
//
// ★ 范围声明（**务必看清，别把它当成全量 i18n**）：
//   本文件只收录 `SettingsCenterPanel` / `CacheCleanPanel` 两个页面用到的文案。
//   仓库里其余一百多个面板仍然是**硬编码中文**，本文件的存在不代表项目已国际化 ——
//   全量文案抽取与翻译是后续阶段的事，界面上也如实标注了这一点。
//   所以这里刻意不做「自动扫描源码」「运行时收集」之类的框架，
//   那是范围蔓延，只会造出一个谁也不敢信的半成品。
//
// ★ 两条纪律：
//   1. **`t()` 查不到就原样返回 key**。绝不能返回空串 —— 空白的界面是"界面在说谎"：
//      它看起来像"这一项没有内容"，其实是"这个词没翻译"。返回 key 至少能一眼看出缺哪条。
//      想判断某 key 是否存在用 `hasKey()`，不要用 `t()` 的返回值去猜。
//   2. 语言只影响**这两个页面**。切换语言不需要重启，也不需要刷新列表之外的任何东西。
//
// ⚠️ 本模块只做文案，不涉及任何游戏操作。

import { useCallback, useEffect, useState } from 'react';
import { readLocal, writeLocal } from './localStore';

export type Lang = 'zh-CN' | 'en-US';

const KEY = 'brickdeck.lang.v1';

/** 可选语言（顺序即下拉框顺序） */
export const LANGS: Lang[] = ['zh-CN', 'en-US'];

/** 语言显示名（语言切换下拉用；**语言名本身不翻译**，否则用户认不出自己的语言） */
export const LANG_NAMES: Record<Lang, string> = {
  'zh-CN': '简体中文',
  'en-US': 'English',
};

// ── 字典 ────────────────────────────────────────────
// key 用点号分段：`页面.分组.项`。两份字典的 key **必须一一对应**，
// 少一条 zh-CN 会让英文界面出现裸 key（t() 的兜底），少一条 en-US 同理。
const DICT: Record<Lang, Record<string, string>> = {
  'zh-CN': {
    // ── 通用 ──
    'common.loading': '加载中…',
    'common.load_failed': '加载失败',
    'common.retry': '重试',
    'common.refresh': '刷新',
    'common.refreshing': '刷新中…',
    'common.copy': '复制路径',
    'common.copied': '已复制',
    'common.copy_failed': '复制失败',
    'common.save_failed': '保存失败',
    'common.on': '开',
    'common.off': '关',
    'common.unknown': '未知',
    'common.cancel': '取消',
    'common.confirm': '确认',
    'common.saving': '保存中…',
    'common.not_supported': '不支持',
    'common.hint_prefix': '说明：',
    'common.scope_note': '本页与「缓存清理」页支持中英切换；其余页面仍为简体中文（全量翻译是后续阶段的事）。',

    // ── 设置中心 ──
    'settings.title': '设置',
    'settings.sub': '外观 / 语言 / 通知 / 隐私 / 路径 / 启动 / 更新 / 高级 —— 每一项都写明它真实做了什么',
    'settings.group.appearance': '外观',
    'settings.group.language': '语言',
    'settings.group.notify': '通知',
    'settings.group.privacy': '账号与隐私',
    'settings.group.paths': '存储路径',
    'settings.group.startup': '启动项',
    'settings.group.update': '检查更新',
    'settings.group.advanced': '高级',

    // 外观
    'settings.appearance.theme': '当前主题',
    'settings.appearance.goto_theme': '去主题页调整',
    'settings.appearance.density': '界面密度',
    'settings.appearance.density.cozy': '舒适',
    'settings.appearance.density.compact': '紧凑',
    'settings.appearance.font': '字号',
    'settings.appearance.font.normal': '标准',
    'settings.appearance.font.large': '大',
    'settings.appearance.font.xlarge': '特大',
    'settings.appearance.restart_note': '密度与字号写在本地偏好里，程序启动时读取 —— 改完重启后完全生效。',

    // 语言
    'settings.lang.label': '界面语言',
    'settings.lang.saved': '语言已切换',

    // 通知
    'settings.notify.state': '系统通知开关',
    'settings.notify.goto': '去「系统提醒」页配置',
    'settings.notify.read_failed': '通知开关状态读取失败',
    'settings.notify.note': '真正的开关在「系统提醒」页（存后端 SQLite），本页只显示当前状态，不另存一份 —— 两份会互相说谎。',

    // 隐私
    'settings.privacy.no_plaintext': '本库不保存任何明文密码：账号凭证用 Windows DPAPI 加密后入库。',
    'settings.privacy.secrets': '密钥/令牌文件',
    'settings.privacy.secrets_note': '密钥与日志文件放在另一个数据根（%LOCALAPPDATA%\\BrickDeck），不在数据库所在的 com.brickdeck.app 下 —— 详见「存储路径」。',
    'settings.privacy.allow_net': '允许联网抓取公告 / 行情',
    'settings.privacy.allow_net.note': '关闭后，公告流与行情采集不再发起外网请求。已抓到本地的数据不受影响。',

    // 存储路径
    'settings.paths.root': '数据根目录',
    'settings.paths.db': '数据库',
    'settings.paths.backups': '备份',
    'settings.paths.reports': '报表',
    'settings.paths.video': '视频',
    'settings.paths.music': '音乐',
    'settings.paths.gallery': '图片',
    'settings.paths.logs': '日志',
    'settings.paths.startup_log': '启动日志',
    'settings.paths.split_note': '注意：本项目历史上存在两个数据根 —— 数据库在 %LOCALAPPDATA%\\com.brickdeck.app，而密钥与日志在 %LOCALAPPDATA%\\BrickDeck。这不是本页能合并的事，照实列出供你核对。',

    // 启动项
    'settings.startup.toggle': '开机自启动',
    'settings.startup.win_only': '仅 Windows 支持（当前平台：',
    'settings.startup.path': '快捷方式位置',
    'settings.startup.note': '开关写的是系统启动项，不是本软件内的一个字段。',

    // 检查更新
    'settings.update.current': '当前版本',
    'settings.update.latest': '本地已知版本',
    'settings.update.check': '检查更新',
    'settings.update.checking': '检查中…',
    'settings.update.has_newer': '本地记录的已知版本比当前新',
    'settings.update.no_newer': '没有比当前更新的版本记录',
    'settings.update.note_prefix': '后端说明：',
    'settings.update.release_note': '更新说明',

    // 高级
    'settings.advanced.reset': '恢复默认设置',
    'settings.advanced.reset_confirm': '将删除后端 settings 表里所有匹配的记录，且不可撤销。确定继续？',
    'settings.advanced.reset_done': '已恢复默认设置，删除',
    'settings.advanced.reset_unit': '条',
    'settings.advanced.prefix': '要清理的设置前缀（如 cache.auto.）',
    'settings.advanced.no_rows': '当前前缀下没有设置记录。',
    'settings.advanced.prefix_required': '前缀不能为空：后端拒绝清空全部设置（那是事故不是"恢复默认"），必须显式指定一个前缀。',

    // ── 缓存清理 ──
    'cache.title': '缓存清理',
    'cache.sub': '只清缓存与临时文件；账号 / 角色 / 打卡 / 账本等业务数据永远不在清理范围内',
    'cache.redline': '红线：本页只清理缓存类文件（缩略图、临时下载、日志、抓取的网页快照等）。账号、角色、打卡记录、账本、凭证、备份一律不碰，本页也不提供任何"清空数据库"入口。',
    'cache.total': '总占用',
    'cache.scanned_at': '扫描时间',
    'cache.empty': '没有可清理的缓存',
    'cache.empty_desc': '扫描已执行完毕，当前没有命中任何缓存项。可以点下面这个「刷新」再扫一次；这并不代表磁盘上没有其它临时文件 —— 只说明后端这一段扫描没有找到。',
    'cache.load_failed': '缓存扫描',
    'cache.scan_hint': 'cache_scan 命令没有返回数据（后端未实现，或执行失败）。',

    'cache.col.name': '名称',
    'cache.col.path': '路径',
    'cache.col.size': '体积',
    'cache.col.count': '条目数',
    'cache.col.risk': '风险',
    'cache.risk.safe': '可安全清理',
    'cache.risk.careful': '需确认',
    'cache.risk.unknown': '风险未知',
    'cache.not_cleanable': '不可清理',

    'cache.select_all_safe': '全选安全项',
    'cache.clear_selected': '清理选中',
    'cache.clear_safe': '一键清理安全项',
    'cache.clearing': '正在清理…',
    'cache.selected_n': '已选',

    'cache.confirm.title': '确认清理',
    'cache.confirm.what': '即将删除',
    'cache.confirm.reversible': '这些是缓存文件，删除后会在需要时重新生成，不会丢失业务数据。',
    'cache.confirm.irreversible': '删除不可逆：文件直接从磁盘移除，不进回收站。',
    'cache.confirm.careful_warn': '选中项里包含"需确认"的项目，删掉后可能需要重新抓取或重新生成。',
    'cache.confirm.go': '确认删除',
    'cache.confirm.size_total': '合计体积',

    'cache.result.title': '清理结果',
    'cache.result.ok': '成功',
    'cache.result.fail': '失败',
    'cache.result.freed': '共释放',
    'cache.result.fail_reason': '失败原因',
    'cache.result.removed': '删除',
    'cache.result.unit': '项',

    'cache.autoclean.title': '定时清理',
    'cache.autoclean.enabled': '开启定时清理',
    'cache.autoclean.interval': '间隔天数',
    'cache.autoclean.interval_zero': '填 0 表示关闭',
    'cache.autoclean.last': '上次清理',
    'cache.autoclean.next': '下次到期',
    'cache.autoclean.never': '从未执行',
    'cache.autoclean.scheduler_note': '如实说明：定时执行的调度线程由后端在后续阶段接入，当前这一步只保存配置，不会真的自动清理。',
    'cache.autoclean.saved': '定时清理配置已保存',

    // ★ 分类取值照抄 core/cache.rs 实际返回的 category：log / export / backup /
    //   memory / orphan / db。译不出来时界面会原样显示后端给的英文分类，不会留空。
    'cache.cat.log': '日志',
    'cache.cat.export': '导出文件',
    'cache.cat.backup': '备份',
    'cache.cat.memory': '内存缓存',
    'cache.cat.orphan': '孤儿文件',
    'cache.cat.db': '数据库内缓存',
    'cache.cat.other': '其它',
  },

  'en-US': {
    // ── 通用 ──
    'common.loading': 'Loading…',
    'common.load_failed': 'Failed to load',
    'common.retry': 'Retry',
    'common.refresh': 'Refresh',
    'common.refreshing': 'Refreshing…',
    'common.copy': 'Copy path',
    'common.copied': 'Copied',
    'common.copy_failed': 'Copy failed',
    'common.save_failed': 'Save failed',
    'common.on': 'On',
    'common.off': 'Off',
    'common.unknown': 'Unknown',
    'common.cancel': 'Cancel',
    'common.confirm': 'Confirm',
    'common.saving': 'Saving…',
    'common.not_supported': 'Not supported',
    'common.hint_prefix': 'Note: ',
    'common.scope_note': 'This page and "Cache Cleanup" support Chinese/English. All other pages remain Chinese (full translation is a later phase).',

    // ── 设置中心 ──
    'settings.title': 'Settings',
    'settings.sub': 'Appearance / Language / Notifications / Privacy / Paths / Startup / Update / Advanced — each item states what it really does',
    'settings.group.appearance': 'Appearance',
    'settings.group.language': 'Language',
    'settings.group.notify': 'Notifications',
    'settings.group.privacy': 'Account & Privacy',
    'settings.group.paths': 'Storage Paths',
    'settings.group.startup': 'Startup',
    'settings.group.update': 'Check for Updates',
    'settings.group.advanced': 'Advanced',

    'settings.appearance.theme': 'Current theme',
    'settings.appearance.goto_theme': 'Open theme page',
    'settings.appearance.density': 'Density',
    'settings.appearance.density.cozy': 'Cozy',
    'settings.appearance.density.compact': 'Compact',
    'settings.appearance.font': 'Font size',
    'settings.appearance.font.normal': 'Normal',
    'settings.appearance.font.large': 'Large',
    'settings.appearance.font.xlarge': 'Extra large',
    'settings.appearance.restart_note': 'Density and font size are local prefs read at startup — a restart is required for the change to fully apply.',

    'settings.lang.label': 'Interface language',
    'settings.lang.saved': 'Language switched',

    'settings.notify.state': 'System notification switch',
    'settings.notify.goto': 'Configure on the System Reminder page',
    'settings.notify.read_failed': 'Failed to read notification switch state',
    'settings.notify.note': 'The real switch lives on the "System Reminder" page (stored in backend SQLite). This page only shows its current state and keeps no second copy — two copies would contradict each other.',

    'settings.privacy.no_plaintext': 'No plaintext passwords are stored: credentials are encrypted with Windows DPAPI before they hit the DB.',
    'settings.privacy.secrets': 'Secrets / token file',
    'settings.privacy.secrets_note': 'Secrets and logs live in a different data root (%LOCALAPPDATA%\\BrickDeck), not under com.brickdeck.app where the database lives — see "Storage Paths".',
    'settings.privacy.allow_net': 'Allow fetching announcements / market data online',
    'settings.privacy.allow_net.note': 'When off, the announcement feed and market collectors make no outbound requests. Data already fetched locally is unaffected.',

    'settings.paths.root': 'Data root',
    'settings.paths.db': 'Database',
    'settings.paths.backups': 'Backups',
    'settings.paths.reports': 'Reports',
    'settings.paths.video': 'Video',
    'settings.paths.music': 'Music',
    'settings.paths.gallery': 'Gallery',
    'settings.paths.logs': 'Logs',
    'settings.paths.startup_log': 'Startup log',
    'settings.paths.split_note': 'Heads-up: this project historically has two data roots — the database lives in %LOCALAPPDATA%\\com.brickdeck.app while secrets and logs live in %LOCALAPPDATA%\\BrickDeck. This page cannot merge them; both are listed here so you can verify.',

    'settings.startup.toggle': 'Launch at startup',
    'settings.startup.win_only': 'Windows only (current platform: ',
    'settings.startup.path': 'Shortcut location',
    'settings.startup.note': 'This switch writes the real OS startup entry — it is not merely a field inside this app.',

    'settings.update.current': 'Current version',
    'settings.update.latest': 'Latest version known locally',
    'settings.update.check': 'Check for updates',
    'settings.update.checking': 'Checking…',
    'settings.update.has_newer': 'A newer version is recorded locally',
    'settings.update.no_newer': 'No version newer than the current one is recorded',
    'settings.update.note_prefix': 'Backend note: ',
    'settings.update.release_note': 'Release note',

    'settings.advanced.reset': 'Restore default settings',
    'settings.advanced.reset_confirm': 'This deletes every matching row in the backend settings table and cannot be undone. Continue?',
    'settings.advanced.reset_done': 'Defaults restored, deleted ',
    'settings.advanced.reset_unit': ' row(s)',
    'settings.advanced.prefix': 'Settings prefix to clear (e.g. cache.auto.)',
    'settings.advanced.no_rows': 'No settings rows under this prefix.',
    'settings.advanced.prefix_required': 'Prefix cannot be empty: the backend refuses to wipe every setting (that is an incident, not a "restore defaults"), so an explicit prefix is required.',

    // ── 缓存清理 ──
    'cache.title': 'Cache Cleanup',
    'cache.sub': 'Only caches and temp files; accounts / characters / check-ins / ledger are never in scope',
    'cache.redline': 'Red line: this page only removes cache files (thumbnails, temp downloads, logs, fetched page snapshots, etc.). Accounts, characters, check-ins, ledger, credentials and backups are never touched, and no "wipe the database" entry exists here.',
    'cache.total': 'Total size',
    'cache.scanned_at': 'Scanned at',
    'cache.empty': 'Nothing to clean',
    'cache.empty_desc': 'The scan finished and matched no cache entries. Hit "Refresh" below to scan again; this does not mean the disk has no other temp files — only that this scan found none.',
    'cache.load_failed': 'Cache scan',
    'cache.scan_hint': 'The cache_scan command returned no data (not implemented yet, or it failed).',

    'cache.col.name': 'Name',
    'cache.col.path': 'Path',
    'cache.col.size': 'Size',
    'cache.col.count': 'Items',
    'cache.col.risk': 'Risk',
    'cache.risk.safe': 'Safe to clean',
    'cache.risk.careful': 'Needs confirmation',
    'cache.risk.unknown': 'Unknown risk',
    'cache.not_cleanable': 'Not cleanable',

    'cache.select_all_safe': 'Select all safe',
    'cache.clear_selected': 'Clean selected',
    'cache.clear_safe': 'Clean all safe items',
    'cache.clearing': 'Cleaning…',
    'cache.selected_n': 'Selected',

    'cache.confirm.title': 'Confirm cleanup',
    'cache.confirm.what': 'About to delete',
    'cache.confirm.reversible': 'These are cache files; they are regenerated when needed. No business data is lost.',
    'cache.confirm.irreversible': 'Deletion is irreversible: files are removed from disk directly, not sent to the recycle bin.',
    'cache.confirm.careful_warn': 'The selection includes items marked "needs confirmation" — deleting them may require re-fetching or regeneration.',
    'cache.confirm.go': 'Delete',
    'cache.confirm.size_total': 'Total size',

    'cache.result.title': 'Cleanup result',
    'cache.result.ok': 'succeeded',
    'cache.result.fail': 'failed',
    'cache.result.freed': 'Freed',
    'cache.result.fail_reason': 'Failure reason',
    'cache.result.removed': 'Removed',
    'cache.result.unit': ' item(s)',

    'cache.autoclean.title': 'Scheduled cleanup',
    'cache.autoclean.enabled': 'Enable scheduled cleanup',
    'cache.autoclean.interval': 'Interval (days)',
    'cache.autoclean.interval_zero': '0 = disabled',
    'cache.autoclean.last': 'Last cleanup',
    'cache.autoclean.next': 'Next due',
    'cache.autoclean.never': 'Never',
    'cache.autoclean.scheduler_note': 'Honest note: the scheduler thread that actually runs this is a later backend phase. Right now this only saves the config — nothing is cleaned automatically yet.',
    'cache.autoclean.saved': 'Scheduled cleanup config saved',

    'cache.cat.log': 'Logs',
    'cache.cat.export': 'Exports',
    'cache.cat.backup': 'Backups',
    'cache.cat.memory': 'In-memory cache',
    'cache.cat.orphan': 'Orphaned files',
    'cache.cat.db': 'In-DB cache',
    'cache.cat.other': 'Other',
  },
};

// ── 读写 ────────────────────────────────────────────

function loadLang(): Lang {
  return readLocal<Lang>(KEY, 'zh-CN', (o) => (LANGS.includes(o as Lang) ? (o as Lang) : null));
}

let current: Lang = loadLang();

/** 订阅者：切换语言时让所有 `useLang()` 的使用方重渲染 */
const subs = new Set<() => void>();

export function getLang(): Lang {
  return current;
}

export function setLang(l: Lang): void {
  if (!LANGS.includes(l)) return;
  current = l;
  writeLocal(KEY, l);
  for (const f of subs) f();
}

/**
 * 取一条文案。
 *
 * ★ 查不到就**原样返回 key**（不是空串）：空串会让界面变成一片空白，
 *   用户会以为"这一项本来就没内容"，那是界面在说谎；返回 key 至少能一眼看出缺哪条。
 */
export function t(key: string): string {
  return DICT[current]?.[key] ?? DICT['zh-CN']?.[key] ?? key;
}

/** key 是否存在于当前或回退字典中。判断"要不要显示这一项"时用这个，别拿 t() 的返回值去猜。 */
export function hasKey(key: string): boolean {
  return !!(DICT[current]?.[key] ?? DICT['zh-CN']?.[key]);
}

/** `[当前语言, 设置语言]`；设置后所有使用方自动重渲染。 */
export function useLang(): [Lang, (l: Lang) => void] {
  const [lang, set] = useState<Lang>(current);
  useEffect(() => {
    const f = () => set(current);
    subs.add(f);
    return () => {
      subs.delete(f);
    };
  }, []);
  const setter = useCallback((l: Lang) => setLang(l), []);
  return [lang, setter];
}
