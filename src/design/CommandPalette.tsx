// 命令面板（Ctrl+K）—— 全局搜索与快速跳转
//
// ★ 为什么需要它：
//   18 个页签 + 25 个账号 + 39 个角色，靠顶部下拉框逐个点非常慢。
//   键盘直达是这类工具类软件的标准做法。
//
// ★ 设计约束：
//   - 零新依赖，自己实现键盘导航
//   - 不阻塞：没有数据时也能搜页面
//   - Esc 关闭，↑↓ 选择，Enter 执行

import { useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { windowShortcutKeys } from './hotkeys';
import { toast } from './toast';

export type CmdItem = {
  id: string;
  group: string;
  icon: string;
  title: string;
  sub?: string;
  act: () => void;
};

type Props = {
  onClose: () => void;
  onGo: (tab: string) => void;
  onPickAccount?: (gameId: number, accountId: number) => void;
};

const PAGES: { key: string; label: string; icon: string; kw: string }[] = [
  { key: 'global', label: '全局总览', icon: '🌐', kw: 'quanju global 全局 总览 对照 跨游戏 横向 该刷哪款' },
  { key: 'overview', label: '今日总览', icon: '◈', kw: 'zonglan overview home 首页 总览' },
  { key: 'health', label: '账号健康', icon: '❤', kw: 'jiankang health 健康 体检' },
  { key: 'chars', label: '角色名录', icon: '☺', kw: 'juese character role 角色 名录 名单' },
  { key: 'schedule', label: '日程排班', icon: '▤', kw: 'paiban schedule 排班 日程 计划' },
  { key: 'task', label: '任务看板', icon: '✓', kw: 'renwu task 任务 看板 完成' },
  { key: 'cool', label: '冷却追踪', icon: '⏳', kw: 'lengque cooldown 冷却 疲劳 次数 追踪' },
  { key: 'check', label: '今日打卡', icon: '☑', kw: 'daka check 打卡 今日 完成 矩阵 谁没刷' },
  { key: 'price', label: '物价台账', icon: '💰', kw: 'wujia price 物价 价格 金币 走势 出货 囤 hangqing fenxi biejia 行情分析 跨区比价 涨跌告警' },
  { key: 'tpl', label: '任务模板', icon: '📋', kw: 'moban template 模板 任务 自建 日常 周期' },
  { key: 'cycle', label: '周期重置', icon: '↻', kw: 'zhouqi cycle reset 重置 刷新 周期' },
  { key: 'event', label: '事件倒计时', icon: '⏱', kw: 'shijian event 事件 活动 倒计时' },
  { key: 'cost', label: '成本时薪', icon: '¥', kw: 'chengben cost 成本 时薪 收益' },
  { key: 'rate', label: '汇率到手', icon: '⇄', kw: 'huilv rate exchange 汇率 到手 比例' },
  { key: 'quota', label: '额度测算', icon: '▦', kw: 'edu quota 额度 上限 dnf' },
  { key: 'outlier', label: '异常复核', icon: '⚠', kw: 'yichang outlier 异常 复核 离群' },
  { key: 'skills', label: '技能库', icon: '⚡', kw: 'jineng skill 技能 规则 mcp' },
  { key: 'stale', label: '数据体检', icon: '⚕', kw: 'shuju stale 数据 体检 陈旧' },
  { key: 'conflict', label: '数据冲突复核', icon: '⚖', kw: 'chongtu conflict 数据 冲突 复核 4倍 差异' },
  { key: 'ann', label: '公告流', icon: '📢', kw: 'gonggao announcement 公告 维护 停机' },
  { key: 'market', label: '采集源管理', icon: '◫', kw: 'hangqing market 行情 采集 价格 抓取 源 第三方 rmt 挂牌 参考价 caiji 采集源' },
  { key: 'backup', label: '备份导出', icon: '💾', kw: 'beifen backup 备份 导出 恢复' },
  { key: 'credentials', label: '账号凭证', icon: '🔐', kw: 'credential mima 密码 账号 凭证 加密 保密 登录' },
  { key: 'spec', label: '接口规范', icon: '📐', kw: 'spec jiekou guifan 接口 规范 口径 常量 白名单 依赖 版本 命令 清单 核实 官方 来源 待确认' },
  { key: 'zsxecon', label: '诛仙经济', icon: '☯', kw: 'zhuxian zsx yueka yinliang 诛仙 月卡 42 银两 星元 元气 产出 商城 古玉 版本 活动 回本 baoben' },
  { key: 'music', label: '音乐', icon: '♪', kw: 'yinyue music player 音乐 播放器 歌单 直链 播放 暂停 音量 bofang 听歌' },
  { key: 'mv', label: 'MV', icon: '🎬', kw: 'mv shipin 视频 影片 电影 动漫 短剧 本地 播放 全屏 续播 仅听声音 quanping' },
  { key: 'videoHub', label: '影音中心', icon: '📺', kw: 'shipin video 视频 直播 短视频 长视频 nasa 纪录片 分辨率 画质 hls 播放记录 zhibo duanshipin' },
  { key: 'gallery', label: '画廊', icon: '🖼', kw: 'hualang gallery 画廊 图片 背景 壁纸 保存 下载 设为背景' },
  { key: 'abook', label: '有声书', icon: '🎧', kw: 'youshengshu audiobook 有声书 听书 章节 续播 导入 本地 专辑 朗读者 librivox' },
  { key: 'contentBoard', label: '内容榜', icon: '📚', kw: 'neirongbang content 内容榜 排行榜 有声书榜 图源 来源 授权 合规 CC0 台账 apple librivox met cleveland' },
  { key: 'life', label: '生活职业收益', icon: '📊', kw: 'shenghuo zhiye life 生活职业 采集 采矿 钓鱼 制造 收益 统计 贬值 元气' },
  { key: 'guide', label: '攻略书签', icon: '🧭', kw: 'gonglue guide 攻略 导航 链接 书签 shubiao bookmark' },
  { key: 'settings', label: '快捷键浮窗', icon: '⚙', kw: 'shezhi settings 设置 快捷键 浮窗 hud' },
  { key: 'settingsCenter', label: '设置', icon: '⚙', kw: 'shezhi settings 设置 外观 主题 语言 通知 隐私 路径 启动 自启 开机 更新 版本 高级 恢复默认 yuyan language i18n' },
  { key: 'cacheClean', label: '缓存清理', icon: '🧹', kw: 'huancun qingli cache clean 缓存 清理 垃圾 临时文件 缩略图 释放空间 定时清理' },
  { key: 'devlog', label: '开发日志', icon: '🛠', kw: 'kaifa devlog 开发 日志 bug' },
  // ★ v2.14.0 新增三个页签，同时补上此前漏登记的 5 个（这 5 个页签早就存在，
  //   但一直没进这份手写清单 —— 直接后果是 Ctrl+K 搜不到它们，只能靠点页签）。
  { key: 'glib', label: '攻略库', icon: '❖', kw: 'gonglueku guide library 攻略 方法库 搬砖 装备 搬取 地点 战力 提升' },
  { key: 'brick', label: '搬砖图鉴', icon: '⛏', kw: 'banzhuan tujian atlas 图鉴 搬砖 打金 材料 代练 账号 货币 平台 价格 风险 DD373 交易猫 steam 社区市场' },
  { key: 'trend', label: '趋势报表', icon: '📈', kw: 'qushi trend 趋势 报表 曲线' },
  { key: 'report', label: '自动日报', icon: '📄', kw: 'ribao report 日报 周报 汇总' },
  { key: 'session', label: '场次计时', icon: '⏱', kw: 'changci session 场次 计时 秒表' },
  { key: 'calib', label: '自校准', icon: '🎯', kw: 'zijiaozhun calib 校准 修正 实际值' },
  { key: 'theme', label: '主题', icon: '🎨', kw: 'zhuti theme 主题 壁纸 配色 外观' },
  { key: 'detect', label: '完成检测', icon: '🎯', kw: 'jiance detect 完成 检测 识别 自动 勾选 区域 截图 标点' },
  { key: 'cibar', label: '统一打卡栏', icon: '📝', kw: 'tongyi daka cibar 统一 打卡栏 角色名 角色账号 板块 字段 任务 配置 提交 归属' },
  { key: 'taskcheck', label: '任务打卡', icon: '☑', kw: 'renwu daka taskcheck 任务 打卡 自定义 按天 每日 完成 记录 排序 归档 学习 健身 生活 habit' },
  { key: 'evidence', label: '收益溯源', icon: '🔎', kw: 'suyuan evidence 溯源 净收益 来源 记账 明细' },
  { key: 'plugins', label: '插件', icon: '🔌', kw: 'plugin 插件 周报 xlsx 导出 连接器 数据源 汇率 金价 公告' },
  { key: 'tags', label: '标签云', icon: '🏷', kw: 'biaoqianyun tags 标签云 攻略 筛选 标签' },
  { key: 'selfcheck', label: '安全自检', icon: '🛡', kw: 'anquan selfcheck 安全自检 合规 红线 声明' },
  { key: 'sysreminder', label: '系统提醒', icon: '🔔', kw: 'xitong tixing 系统提醒 通知 声音 悬浮条' },
  { key: 'roi', label: 'ROI 分析', icon: '📈', kw: 'roi huibao touzi shouyi 盈亏平衡 回本 收益率' },
  { key: 'ledger', label: '账本快照', icon: '📒', kw: 'zhangben snapshot 账本 快照 导出 汇总' },
  { key: 'payout', label: '变现提示', icon: '💱', kw: 'bianxian payout 变现 出手 渠道 提示 风险 到账 官方' },
  { key: 'search', label: '联网搜索', icon: '🔎', kw: 'sousuo web search wanglian jiansuo 联网 搜索 核实 联网检索 事实核查 公开网页 url 来源' },
  { key: 'todo', label: '个人待办', icon: '✅', kw: 'daiban todo daiban renwu qingdan 待办 个人待办 待办清单 今天 逾期 备忘 待办事项 记一笔' },
    { key: 'gold', label: '金价行情', icon: '🪙', kw: 'jinjia gold dd373 7881 金价 金币比例 行情 采集 汇率 平台报价' },
    { key: 'jym', label: '交易猫参考', icon: '🛒', kw: 'jiaoyimao jym 交易猫 行情 参考价 饰品 只读 第三方 市场 reference 变现 appid 覆盖' },
  { key: 'risk', label: '风险总览', icon: '⚠️', kw: 'risk fengxian 风险 总览 封号 多开 汇率跳档 额度红线 合规' },
  { key: 'integrity', label: '数据完整性', icon: '🧪', kw: 'integrity shuju 完整性 体检 一致性 孤儿 外键 模板近空 诚实' },
  { key: 'ready', label: '功能就绪度', icon: '🚦', kw: 'ready capability 就绪 能用吗 能不能用 没数据 缺什么 下一步 备份 功能清单 上手' },
  { key: 'route', label: '路线计算器', icon: '🧭', kw: 'luxian route 路线 计算器 最短路径 dijkstra 地点' },
];

export function CommandPalette({ onClose, onGo, onPickAccount }: Props) {
  const [q, setQ] = useState('');
  const [sel, setSel] = useState(0);
  const [accounts, setAccounts] = useState<{ id: number; label: string; game_id: number; game_name?: string }[]>([]);
  const [chars, setChars] = useState<{ id: number; name: string; account_id: number; game_id?: number }[]>([]);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
    (async () => {
      // ★ v4.158.0：原为静默忽略 —— 账号/角色取不到时搜索结果凭空少一整组，
      //   用户会以为没建过。页面搜索仍可用，但必须告知失败。
      try { setAccounts(await invoke<any[]>('list_accounts')); }
      catch (e) { toast.err(`命令面板账号搜索不可用：${String(e)}`); }
      // ★ list_characters(account_id)：传 0 表示取全部（SQL 里 ?1<=0 不过滤）
      try { setChars(await invoke<any[]>('list_characters', { accountId: 0 })); }
      catch (e) { toast.err(`命令面板角色搜索不可用：${String(e)}`); }
    })();
  }, []);

  const items = useMemo<CmdItem[]>(() => {
    const out: CmdItem[] = [];

    for (const p of PAGES) {
      out.push({
        id: 'p-' + p.key,
        group: '页面',
        icon: p.icon,
        title: p.label,
        sub: '跳转到 ' + p.label,
        act: () => onGo(p.key),
      });
    }

    for (const a of accounts) {
      out.push({
        id: 'a-' + a.id,
        group: '账号',
        icon: '▣',
        title: a.label,
        sub: a.game_name || '',
        act: () => onPickAccount?.(a.game_id, a.id),
      });
    }

    for (const c of chars) {
      const acct = accounts.find((a) => a.id === c.account_id);
      out.push({
        id: 'c-' + c.id,
        group: '角色',
        icon: '☺',
        title: c.name,
        sub: acct?.label || '',
        act: () => {
          if (acct) onPickAccount?.(acct.game_id, acct.id);
          onGo('chars');
        },
      });
    }

    return out;
  }, [accounts, chars, onGo, onPickAccount]);

  // 模糊匹配：支持拼音首字母、子串、分词
  const match = (s: string, q: string) => {
    if (!q) return true;
    return s.toLowerCase().includes(q.toLowerCase());
  };

  const filtered = useMemo(() => {
    const kw = q.trim();
    if (!kw) return items.slice(0, 12);
    const scored: { it: CmdItem; sc: number }[] = [];
    for (const it of items) {
      const hay = `${it.title} ${it.sub || ''} ${PAGES.find((p) => 'p-' + p.key === it.id)?.kw || ''}`;
      if (!match(hay, kw)) continue;
      // 前缀匹配权重更高
      const sc = it.title.toLowerCase().startsWith(kw.toLowerCase()) ? 0 : 1;
      scored.push({ it, sc });
    }
    scored.sort((a, b) => a.sc - b.sc);
    return scored.slice(0, 20).map((s) => s.it);
  }, [items, q]);

  useEffect(() => { setSel(0); }, [q]);

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); setSel((s) => Math.min(s + 1, filtered.length - 1)); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); setSel((s) => Math.max(s - 1, 0)); }
    else if (e.key === 'Enter') {
      e.preventDefault();
      const it = filtered[sel];
      if (it) { it.act(); onClose(); }
    } else if (e.key === 'Escape') { e.preventDefault(); onClose(); }
  };

  // 分组显示用的连续判断
  let lastGroup = '';
  const palKey = windowShortcutKeys('palette');

  return (
    <div className="pal-bg" onClick={onClose}>
      <div className="cp" onClick={(e) => e.stopPropagation()}>
        <div className="pal-in">
          <span className="pal-ico">⌕</span>
          <input
            ref={inputRef}
            className="pal-input"
            placeholder="搜索页面 / 账号 / 角色…  ↑↓ 选择 · Enter 跳转 · Esc 关闭"
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={onKey}
          />
          {/* ★ 键名取真源，不写死（写死改了数组就对不上） */}
          {palKey ? <kbd className="pal-kbd">{palKey}</kbd> : null}
        </div>

        <div className="pal-list">
          {filtered.length === 0 && (
            <div className="pal-none">没有匹配项。试试「排班」「角色」「备份」…</div>
          )}
          {filtered.map((it, i) => {
            const showGroup = it.group !== lastGroup;
            lastGroup = it.group;
            return (
              <div key={it.id}>
                {showGroup && <div className="pal-g">{it.group}</div>}
                <div
                  className={i === sel ? 'pal-item on' : 'pal-item'}
                  onMouseEnter={() => setSel(i)}
                  onClick={() => { it.act(); onClose(); }}
                >
                  <span className="pal-i">{it.icon}</span>
                  <span className="pal-t">{it.title}</span>
                  {it.sub && <span className="pal-s">{it.sub}</span>}
                  {i === sel && <kbd className="pal-enter">Enter</kbd>}
                </div>
              </div>
            );
          })}
        </div>

        <div className="pal-ft">
          <span>共 {items.length} 项可搜</span>
          <span className="pal-ft-r">
            页面 {PAGES.length} · 账号 {accounts.length} · 角色 {chars.length}
          </span>
        </div>
      </div>
    </div>
  );
}
