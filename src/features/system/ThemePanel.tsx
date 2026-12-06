// 主题 —— 多套壁纸主题，可切换、可调、所见即所得
//
// ★ 本轮重写的理由：
//   旧版改完配置**界面上不会变**——因为 App.tsx 从没消费过 theme.ts。
//   现在配置走 ThemeProvider，改一个选项全站立刻生效，本页只负责 UI。
//
// ★ 这个页签存在的真正理由：
//   壁纸最常见的翻车方式是「好看但看不清数据」。
//   所以这里不仅有预览，还把暗化/模糊做成滑杆，并放了真实数据做样张，
//   让你在贴之前就能确认：这张图压暗后还能不能读数。
//
// ★ 为什么图在 wallpapers/ 而不是打进代码：
//   换图不该改代码。把任意 jpg 丢进 wallpapers/2k/，
//   改 wallpapers/themes.json 的映射，界面立刻变 —— 一行代码都不用动。
//
// ⚠️ 本页只做展示配置，不涉及任何游戏操作。

import { useMemo, useState } from 'react';
import {
  NAV_STYLES, THEME_ACCENT, THEME_DESC, THEME_NAMES, type ResMode, type ThemeId,
} from '../../design/theme';
import { useTheme } from '../../design/ThemeProvider';
import { Bar, Btn, Card, Note, SectionTitle, Tag } from '../../design/ui';
import { toast } from '../../design/toast';

/** 板块 key → 中文名，与 App.tsx 的 64 个页签一一对应 */
const SLOT_CN: Record<string, string> = {
  global: '全局总览', overview: '今日总览', health: '账号健康', chars: '角色名录',
  check: '打卡', schedule: '日程排班', task: '任务看板', tpl: '任务模板',
  cool: '冷却追踪', calib: '自校准', cycle: '周期重置', event: '事件倒计时',
  cost: '成本时薪', rate: '汇率到手', price: '物价台账', quota: '额度测算',
  trend: '趋势报表', report: '自动日报', session: '计时', outlier: '异常复核',
  skills: '技能库', stale: '数据体检', conflict: '数据冲突复核', ann: '公告流',
  backup: '备份导出', guide: '攻略书签', settings: '快捷键浮窗', settingsCenter: '设置',
  cacheClean: '缓存清理', theme: '主题', devlog: '开发日志', glib: '攻略库',
  brick: '搬砖图鉴', market: '采集源管理', detect: '完成检测',
  evidence: '收益溯源', roi: 'ROI 分析', ledger: '账本快照', payout: '变现提示',
  gold: '金价行情', search: '联网搜索', todo: '个人待办', risk: '风险总览',
  integrity: '数据完整性', ready: '功能就绪度', route: '路线计算器', tags: '标签云',
  selfcheck: '安全自检', sysreminder: '系统提醒', plugins: '插件', credentials: '账号凭证',
  jym: '交易猫参考', spec: '接口规范', zsxecon: '诛仙经济', music: '音乐',
  mv: 'MV', videoHub: '影音中心', gallery: '画廊', abook: '有声书',
  contentBoard: '内容榜', life: '生活职业收益', cibar: '统一打卡', taskcheck: '任务打卡',
};

const RES_CN: Record<string, string> = {
  auto: '自动（按屏幕）',
  '2k': '2K · 2560×1440',
  '4k': '4K · 3840×2160',
  original: '原始 · 2048×1152',
};

/** 小方块缩略图。加载失败显示占位，不留下空洞。 */
function Thumb({ url, size = 44 }: { url: string | null; size?: number }) {
  return (
    <span
      className="th-thumb"
      style={{
        width: size, height: size,
        backgroundImage: url ? `url("${url}")` : undefined,
      }}
      title={url ?? '未配置'}
    />
  );
}

export function ThemePanel() {
  const { conf, cfg, cfgErr, res, set, reset, urlOf, fileOf } = useTheme();
  const [probe, setProbe] = useState<'idle' | 'ok' | 'fail'>('idle');
  const [peek, setPeek] = useState<string | null>(null);

  const themeIds = useMemo<ThemeId[]>(() => {
    const ids = Object.keys(cfg?.themes ?? {}) as ThemeId[];
    return ids.length ? [...ids, 'none' as ThemeId] : ['none' as ThemeId];
  }, [cfg]);

  const resOptions = useMemo(
    () => (['auto', ...Object.keys(cfg?.resolutions ?? { '2k': '2k' })] as ResMode[]),
    [cfg],
  );

  // 预览用的板块：默认 overview，点了板块清单就换成那个
  const slot = peek ?? 'overview';
  const previewUrl = urlOf(slot);
  const previewFile = fileOf(slot);

  const probeImg = () => {
    if (!previewUrl) { setProbe('idle'); return; }
    const im = new Image();
    im.onload = () => { setProbe('ok'); toast.ok(`壁纸加载成功：${res}/${previewFile}`, 2200); };
    im.onerror = () => {
      setProbe('fail');
      toast.err(`加载失败：${previewUrl} —— 确认 wallpapers/ 已放进项目根`);
    };
    im.src = previewUrl;
  };

  // ★ 配置表读不到时不要假装没事 —— 明确告诉用户缺什么、该放哪
  if (cfgErr && !cfg) {
    return (
      <div className="tb-wrap">
        <SectionTitle>主题</SectionTitle>
        <Card>
          <div className="tb-err">没能读到壁纸配置：{cfgErr}</div>
          <div className="tb-hint" style={{ marginTop: 10 }}>
            把整个 <code className="tb-code">wallpapers/</code> 目录放到项目根{' '}
            <code className="tb-code">D:\KF\BrickDeck\wallpapers\</code> 下，
            里面应含 <code className="tb-code">2k/</code> 与{' '}
            <code className="tb-code">themes.json</code>。<br />
            也可以在项目根跑 <code className="tb-code">python scripts/gen_themes.py</code> 重新生成映射表。
          </div>
        </Card>
      </div>
    );
  }

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub={`壁纸在 wallpapers/ 目录 · 换图不用改代码 · 当前取用 ${res}`}
        right={<Btn onClick={() => { reset(); toast.ok('已恢复默认主题'); }}>恢复默认</Btn>}
      >
        主题
      </SectionTitle>

      {/* ① 选主题 */}
      <Card>
        <div className="th-h">① 选一套主题<span className="th-h-sub">{themeIds.length - 1} 套可用</span></div>
        <div className="th-grid">
          {themeIds.map((t) => {
            const on = conf.theme === t;
            const u = urlOf2(cfg, t, 'overview', res);
            return (
              <button
                key={t}
                type="button"
                className={on ? 'th-t on' : 'th-t'}
                onClick={() => set({ theme: t })}
                style={{
                  backgroundImage: u ? `url("${u}")` : undefined,
                  borderColor: on ? THEME_ACCENT[t] : undefined,
                }}
              >
                <span
                  className="th-t-mask"
                  style={{ background: on ? 'rgba(8,11,20,.42)' : 'rgba(8,11,20,.74)' }}
                />
                <span className="th-t-in">
                  <b>{cfg?.themes?.[t]?.name ?? THEME_NAMES[t]}</b>
                  <span>{cfg?.themes?.[t]?.desc ?? THEME_DESC[t]}</span>
                </span>
                {t !== 'none' && (
                  <span className="th-t-dot" style={{ background: THEME_ACCENT[t] }} />
                )}
              </button>
            );
          })}
        </div>
        <div className="tb-hint" style={{ marginTop: 10 }}>
          顶栏的「主题」下拉也能切换，不用每次回到这个页签。
        </div>
      </Card>

      {/* ⑤ 导航栏款式（v2.24.0）—— 五种外观，点一下实时生效（与主题是否贴壁纸无关） */}
      <Card>
        <div className="th-h">
          导航栏款式
          <span className="th-h-sub">{NAV_STYLES.length} 种可选 · 点一下实时生效</span>
        </div>
        <div className="nav-style-grid">
          {NAV_STYLES.map((s) => {
            const on = conf.nav === s.id;
            return (
              <button
                key={s.id}
                type="button"
                className={on ? 'nav-style on' : 'nav-style'}
                onClick={() => {
                  set({ nav: s.id });
                  toast.ok(`导航栏已切换为「${s.name}」`, 1600);
                }}
              >
                <b>{s.name}</b>
                <span>{s.desc}</span>
              </button>
            );
          })}
        </div>
        <div className="tb-hint" style={{ marginTop: 10 }}>
          五种款式共用同一条页签条，只换外观不动结构：<b style={{ color: '#fff' }}>胶囊</b>最醒目、
          <b style={{ color: '#fff' }}>下划线</b>最清爽、
          <b style={{ color: '#fff' }}>霓虹描边</b>赛博朋克感最强、
          <b style={{ color: '#fff' }}>分段控件</b>像一组开关、
          <b style={{ color: '#fff' }}>极简</b>最省空间。选择记在本机，下次打开仍是这一套。
        </div>
      </Card>

      {conf.theme !== 'none' && (
        <>
          {/* ② 调清晰度 */}
          <Card>
            <div className="th-h">② 调清晰度（这一步别跳过）</div>
            <div className="th-sl">
              <label>
                <span>暗化 <b>{conf.dim.toFixed(2)}</b></span>
                <input type="range" min={0} max={0.9} step={0.02}
                  value={conf.dim} onChange={(e) => set({ dim: Number(e.target.value) })} />
              </label>
              <label>
                <span>模糊 <b>{conf.blur}px</b></span>
                <input type="range" min={0} max={8} step={1}
                  value={conf.blur} onChange={(e) => set({ blur: Number(e.target.value) })} />
              </label>
              <label>
                <span>分辨率</span>
                <select className="tb-sel" value={conf.res}
                  onChange={(e) => set({ res: e.target.value as ResMode })}>
                  {resOptions.map((r) => (
                    <option key={r} value={r}>{RES_CN[r] ?? r}</option>
                  ))}
                </select>
              </label>
              <label className="th-sw">
                <input type="checkbox" checked={conf.chrome}
                  onChange={(e) => set({ chrome: e.target.checked })} />
                <span>顶栏也透出壁纸</span>
              </label>
            </div>
            <div className="tb-hint" style={{ marginTop: 8 }}>
              当前实际取用：<b style={{ color: '#fff' }}>{res}</b>
              {previewFile ? ` · ${previewFile}` : ''}
            </div>
          </Card>

          {/* ③ 预览 */}
          <Card>
            <div className="th-h">
              ③ 预览 · {SLOT_CN[slot] ?? slot}
              {peek && <Btn kind="ghost" onClick={() => setPeek(null)}>回到总览</Btn>}
            </div>
            <div className="th-stage">
              <div className="th-stage-img" style={{
                backgroundImage: previewUrl ? `url("${previewUrl}")` : undefined,
              }} />
              <div className="th-stage-mask" style={{
                background: `rgba(8,11,20,${conf.dim})`,
                backdropFilter: conf.blur > 0 ? `blur(${conf.blur}px)` : undefined,
              }} />
              <div className="th-stage-in">
                <div style={{ fontSize: 15, fontWeight: 700, color: '#fff', marginBottom: 6 }}>
                  今日净收益 ¥128.50
                </div>
                <div style={{ fontSize: 13, color: 'rgba(230,237,247,.75)', marginBottom: 10 }}>
                  真实时薪 ¥82/时 · 任务 12/18 · 2 项待核实
                </div>
                <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
                  <Tag color="green">已全清 3</Tag>
                  <Tag color="orange">待核实 2</Tag>
                  <Tag color="cyan">周期 2026-09-19</Tag>
                </div>
              </div>
            </div>
            <div className="tb-hint" style={{ marginTop: 8 }}>
              上面这段是模拟的真实数据。如果它已经看不清，就把暗化往上调。
              <b style={{ color: '#fff' }}>好看但读不出数的界面是失败的界面</b>。
            </div>
            <div className="tb-row" style={{ marginTop: 10 }}>
              <Btn onClick={probeImg}>检测壁纸能否加载</Btn>
              {probe === 'ok' && <span className="tb-ok">✓ 加载正常</span>}
              {probe === 'fail' && <span className="tb-err">✗ 加载失败，看上面的路径提示</span>}
            </div>
          </Card>

          {/* ④ 各板块用图 */}
          <Card>
            <div className="th-h">
              ④ 各板块分别用哪张图
              <span className="th-h-sub">点任意一块可在上方预览</span>
            </div>
            <div className="th-slots">
              {(cfg?.slots ?? []).map((s) => {
                const u = urlOf(s);
                const on = slot === s;
                return (
                  <button
                    key={s}
                    type="button"
                    className={on ? 'th-slot on' : 'th-slot'}
                    onClick={() => setPeek(s)}
                    title={u ?? '未配置'}
                  >
                    <Thumb url={u} />
                    <span className="th-slot-n">{SLOT_CN[s] ?? s}</span>
                    <code className="th-slot-f">{fileOf(s) ?? '—'}</code>
                  </button>
                );
              })}
            </div>
            <div className="tb-hint" style={{ marginTop: 10 }}>
              本套「{cfg?.themes?.[conf.theme]?.name ?? THEME_NAMES[conf.theme]}」共{' '}
              {cfg?.slots?.length ?? 0} 个板块，
              用到 {new Set(cfg?.slots?.map((s) => fileOf(s)) ?? []).size} 张不同壁纸。
              {conf.theme === 'byuse' && '（按用途分配：同类页签共用风格相近的壁纸）'}
            </div>
          </Card>
        </>
      )}

      {conf.theme === 'none' && (
        <Card>
          <div className="th-h">当前不贴壁纸</div>
          <div className="tb-hint">
            纯深色背景，最省眼、最不影响读数。想贴的话在上方选一套主题。
          </div>
          <div style={{ marginTop: 12 }}>
            <Bar value={100} color="linear-gradient(90deg,#22D3EE,#A78BFA)" />
          </div>
        </Card>
      )}

      <Note>
        <b>换图方法</b>：把任意 jpg / webp 放进 <code className="tb-code">wallpapers/2k/</code>
        （内置图是 webp，体积只有同画质 jpg 的约 1/4；放 jpg 也能用），
        改 <code className="tb-code">wallpapers/themes.json</code> 里对应板块的文件名即可，
        代码不需要改。<br />
        <b>重新生成映射表</b>：<code className="tb-code">python scripts/gen_themes.py</code>
        （板块分组写在这个脚本顶部的 <code className="tb-code">BY_USE</code> 里）。
      </Note>
    </div>
  );
}

/** 取指定主题在指定板块的壁纸 URL（预览用，不受当前主题影响） */
function urlOf2(
  cfg: { themes?: Record<string, { images?: Record<string, string> }> } | null,
  theme: string,
  slot: string,
  res: string,
): string | null {
  if (!cfg || theme === 'none') return null;
  const f = cfg.themes?.[theme]?.images?.[slot];
  return f ? `wallpapers/${res}/${f}` : null;
}
