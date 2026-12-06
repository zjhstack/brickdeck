// 设置中心（页签 key: settingsCenter）
//
// ★ 为什么要单开一个页签：
//   原来的「快捷键浮窗」页签占着 `settings` 这个 key，而它实际上只管热键与浮窗。
//   用户想改主题、看数据存在哪、设开机自启时，在那个页签里根本找不到 ——
//   所以这里新开一个真正的「设置」，两边互不干扰（旧的 `settings` 页签一字未动）。
//
// ★ 三条写作纪律（本页每一条说明都照此写）：
//   1. **如实** —— 做不到的事就写"做不到"。例如：定时清理只存配置、更新检查只做本地比对。
//   2. **不重复实现开关** —— 通知开关真身在「系统提醒」页且存在后端 SQLite，
//      本页只显示状态 + 给跳转按钮；另存一份前端状态必然会出现"界面显示开、实际没弹"。
//   3. **每个 invoke 都有失败出口** —— 落到界面上的错误区，绝不静默吞错。
//      偏好类写入（localStorage）失败才静默：那只是丢偏好，不是功能坏了。
//
// ⚠️ 本页只做展示与配置，不产生任何游戏操作。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, LoadFailed, Modal, Note, SectionTitle, Skeleton, Tag } from '../../design/ui';
import { toast } from '../../design/toast';
import { t, useLang, LANGS, LANG_NAMES, type Lang } from '../../design/i18n';
import { loadPrefs, savePrefs } from '../../design/prefs';
import { loadTheme, THEME_NAMES } from '../../design/theme';

// ── 后端契约（与 src-tauri/src/ipc 一一对应，字段名不要想当然改）──────────────
interface SettingRow { key: string; value: string; updated_at: number }

interface AppPaths {
  data_root: string; db: string; backups: string; reports: string;
  video: string; music: string; gallery: string; logs: string; startup_log: string;
}

interface AutostartState { enabled: boolean; path: string; supported: boolean; note: string }

interface UpdateInfo {
  current: string; latest_known: string | null; has_newer: boolean;
  note: string; release_note: string | null;
}

/** 通知开关在后端 settings 表的这个键里（JSON 串），与 SystemReminderPanel 同源 */
const NOTIFY_KEY = 'notify_cfg';
/** 隐私开关的后端键 */
const PRIVACY_KEY = 'privacy.allow_network_fetch';

type Sub = 'appearance' | 'language' | 'notify' | 'privacy' | 'paths' | 'startup' | 'update' | 'advanced';

const SUBS: Sub[] = ['appearance', 'language', 'notify', 'privacy', 'paths', 'startup', 'update', 'advanced'];

/** 平台判断：启动项在 Windows 之外没有实现，不能摆一个点了没用的开关 */
function isWindows(): boolean {
  try {
    return navigator.userAgent.toLowerCase().includes('windows');
  } catch {
    return false;
  }
}

export function SettingsCenterPanel({ onGo }: { onGo?: (k: string) => void }) {
  const [lang, setLangTick] = useLang();
  const [sub, setSub] = useState<Sub>('appearance');

  // ── 外观 ──
  const [themeName, setThemeName] = useState<string>('—');
  const [density, setDensity] = useState<'cozy' | 'compact'>('cozy');
  const [fontScale, setFontScale] = useState<'normal' | 'large' | 'xlarge'>('normal');

  // ── 通知（只读状态）──
  const [notifyOn, setNotifyOn] = useState<boolean | null>(null);
  const [notifyErr, setNotifyErr] = useState<string | null>(null);
  const [notifyLoading, setNotifyLoading] = useState(true);

  // ── 隐私开关 ──
  const [allowNet, setAllowNet] = useState<boolean | null>(null);
  const [privacyErr, setPrivacyErr] = useState<string | null>(null);
  const [privacyBusy, setPrivacyBusy] = useState(false);

  // ── 存储路径 ──
  const [paths, setPaths] = useState<AppPaths | null>(null);
  const [pathsErr, setPathsErr] = useState<string | null>(null);
  const [pathsLoading, setPathsLoading] = useState(true);

  // ── 启动项 ──
  const [auto, setAuto] = useState<AutostartState | null>(null);
  const [autoErr, setAutoErr] = useState<string | null>(null);
  const [autoLoading, setAutoLoading] = useState(true);
  const [autoBusy, setAutoBusy] = useState(false);

  // ── 更新 ──
  const [upd, setUpd] = useState<UpdateInfo | null>(null);
  const [updErr, setUpdErr] = useState<string | null>(null);
  const [updBusy, setUpdBusy] = useState(false);

  // ── 高级 ──
  const [prefix, setPrefix] = useState('');
  const [rows, setRows] = useState<SettingRow[]>([]);
  const [advErr, setAdvErr] = useState<string | null>(null);
  const [advLoading, setAdvLoading] = useState(false);
  const [resetOpen, setResetOpen] = useState(false);
  const [resetBusy, setResetBusy] = useState(false);

  // ── 外观：主题名与两个界面偏好都是**本地**持久化，读不到就是默认值 ──
  useEffect(() => {
    try {
      setThemeName(THEME_NAMES[loadTheme().theme] ?? '—');
    } catch {
      setThemeName('—');
    }
    const p = loadPrefs();
    setDensity(p.density);
    setFontScale(p.fontScale);
  }, []);

  const applyDensity = (d: 'cozy' | 'compact') => {
    setDensity(d);
    savePrefs({ density: d });
  };
  const applyFont = (f: 'normal' | 'large' | 'xlarge') => {
    setFontScale(f);
    savePrefs({ fontScale: f });
  };

  // ── 通知状态：只读后端，不落前端副本 ──
  const loadNotify = useCallback(async () => {
    setNotifyLoading(true);
    setNotifyErr(null);
    try {
      const raw = await invoke<string | null>('settings_get', { key: NOTIFY_KEY });
      if (raw === null || raw === undefined || raw === '') {
        // 键不存在 = 从来没配过，不是"关"，也不假称是"开"
        setNotifyOn(null);
        return;
      }
      const o = JSON.parse(raw) as { enabled?: unknown };
      setNotifyOn(typeof o.enabled === 'boolean' ? o.enabled : null);
    } catch (e) {
      // ★ 读不出来就明说读不出来，不要显示"关" —— 那是在猜
      setNotifyOn(null);
      setNotifyErr(String(e));
    } finally {
      setNotifyLoading(false);
    }
  }, []);

  // ── 隐私开关 ──
  const loadPrivacy = useCallback(async () => {
    setPrivacyErr(null);
    try {
      const raw = await invoke<string | null>('settings_get', { key: PRIVACY_KEY });
      if (raw === null || raw === undefined || raw === '') {
        // 没配过 → 视为未开启（保守口径：不联网是更安全的一侧）
        setAllowNet(false);
        return;
      }
      setAllowNet(raw === '1' || raw === 'true');
    } catch (e) {
      setAllowNet(null);
      setPrivacyErr(String(e));
    }
  }, []);

  const togglePrivacy = async () => {
    if (allowNet === null) return;
    const next = !allowNet;
    setAllowNet(next);
    setPrivacyBusy(true);
    setPrivacyErr(null);
    try {
      await invoke('settings_set', { key: PRIVACY_KEY, value: next ? '1' : '0' });
    } catch (e) {
      // ★ 没存住就翻回来 —— 界面上"点了没反应/其实没存"是最坏的一种假象
      setAllowNet(!next);
      setPrivacyErr(`${t('common.save_failed')}：${String(e)}`);
      toast.err(`${t('common.save_failed')}：${String(e)}`);
    } finally {
      setPrivacyBusy(false);
    }
  };

  // ── 存储路径 ──
  const loadPaths = useCallback(async () => {
    setPathsLoading(true);
    setPathsErr(null);
    try {
      setPaths(await invoke<AppPaths>('app_paths'));
    } catch (e) {
      setPaths(null);
      setPathsErr(String(e));
    } finally {
      setPathsLoading(false);
    }
  }, []);

  // ── 启动项 ──
  const loadAuto = useCallback(async () => {
    setAutoLoading(true);
    setAutoErr(null);
    try {
      setAuto(await invoke<AutostartState>('autostart_get'));
    } catch (e) {
      setAuto(null);
      setAutoErr(String(e));
    } finally {
      setAutoLoading(false);
    }
  }, []);

  const toggleAuto = async () => {
    if (!auto || !auto.supported) return;
    const next = !auto.enabled;
    setAutoBusy(true);
    setAutoErr(null);
    try {
      await invoke('autostart_set', { enabled: next });
      setAuto(await invoke<AutostartState>('autostart_get'));
    } catch (e) {
      setAutoErr(`${t('common.save_failed')}：${String(e)}`);
      toast.err(`${t('common.save_failed')}：${String(e)}`);
    } finally {
      setAutoBusy(false);
    }
  };

  // ── 更新检查 ──
  //
  // ★ 措辞纪律：后端 `update_check()` 只做**本地版本比对**（拿当前版本和本地记录的
  //   已知版本比），没有联网更新服务器。所以按钮叫「检查更新」，结果区**原样**展示
  //   后端返回的 note，绝不代它写"已联网检查" —— 那是界面在替后端撒谎。
  const doUpdateCheck = async () => {
    setUpdBusy(true);
    setUpdErr(null);
    try {
      setUpd(await invoke<UpdateInfo>('update_check'));
    } catch (e) {
      // ★ 检查失败也要说失败，不能让按钮"转了一下然后什么都没发生"
      setUpd(null);
      setUpdErr(String(e));
      toast.err(`${t('common.load_failed')}：${String(e)}`);
    } finally {
      setUpdBusy(false);
    }
  };

  // ── 高级：列出将要被清掉的键，让「恢复默认」这件事可被核对 ──
  const loadRows = useCallback(async () => {
    setAdvLoading(true);
    setAdvErr(null);
    try {
      setRows(await invoke<SettingRow[]>('settings_list', { prefix: prefix.trim() || null }));
    } catch (e) {
      setRows([]);
      setAdvErr(String(e));
    } finally {
      setAdvLoading(false);
    }
  }, [prefix]);

  const doReset = async () => {
    setResetBusy(true);
    setAdvErr(null);
    try {
      const n = await invoke<number>('settings_reset', { prefix: prefix.trim() });
      toast.ok(`${t('settings.advanced.reset_done')}${n}${t('settings.advanced.reset_unit')}`);
      setResetOpen(false);
      await loadRows();
    } catch (e) {
      setAdvErr(`${t('common.save_failed')}：${String(e)}`);
      toast.err(`${t('common.save_failed')}：${String(e)}`);
    } finally {
      setResetBusy(false);
    }
  };

  useEffect(() => {
    if (sub === 'notify') void loadNotify();
    if (sub === 'privacy') {
      void loadPrivacy();
      // 隐私页要给出"数据存在哪"的答案，所以顺带把路径也取回来
      void loadPaths();
    }
    if (sub === 'paths') void loadPaths();
    if (sub === 'startup') void loadAuto();
    if (sub === 'advanced') void loadRows();
  }, [sub, loadNotify, loadPrivacy, loadPaths, loadAuto, loadRows]);

  const copyPath = async (p: string) => {
    try {
      await navigator.clipboard.writeText(p);
      toast.ok(t('common.copied'));
    } catch {
      // 复制失败就把路径原样报错出来 —— 用户至少还能手抄，不至于什么都没有
      toast.err(`${t('common.copy_failed')}：${p}`);
    }
  };

  const pathRows = useMemo(() => {
    if (!paths) return [];
    return [
      ['settings.paths.root', paths.data_root],
      ['settings.paths.db', paths.db],
      ['settings.paths.backups', paths.backups],
      ['settings.paths.reports', paths.reports],
      ['settings.paths.video', paths.video],
      ['settings.paths.music', paths.music],
      ['settings.paths.gallery', paths.gallery],
      ['settings.paths.logs', paths.logs],
      ['settings.paths.startup_log', paths.startup_log],
    ] as [string, string][];
  }, [paths]);

  const win = isWindows();

  return (
    <div className="st2">
      <Card>
        <SectionTitle sub={t('settings.sub')}>{t('settings.title')}</SectionTitle>
        <Note kind="info">{t('common.scope_note')}</Note>
      </Card>

      <div className="af-tabs">
        {SUBS.map((s) => (
          <button
            key={s}
            type="button"
            className={sub === s ? 'af-t on' : 'af-t'}
            onClick={() => setSub(s)}
          >
            {t(`settings.group.${s}`)}
          </button>
        ))}
      </div>

      {/* ── 外观 ── */}
      {sub === 'appearance' && (
        <Card>
          <div className="af-hd">
            <span className="af-sname">{t('settings.appearance.theme')}</span>
            <Tag color="var(--cyan)">{themeName}</Tag>
            <Btn kind="ghost" onClick={() => onGo?.('theme')}>{t('settings.appearance.goto_theme')}</Btn>
          </div>

          <div className="af-times">
            <label className="cp-f">
              {t('settings.appearance.density')}
              <select
                className="cp-in"
                value={density}
                onChange={(e) => applyDensity(e.target.value as 'cozy' | 'compact')}
              >
                <option value="cozy">{t('settings.appearance.density.cozy')}</option>
                <option value="compact">{t('settings.appearance.density.compact')}</option>
              </select>
            </label>
            <label className="cp-f">
              {t('settings.appearance.font')}
              <select
                className="cp-in"
                value={fontScale}
                onChange={(e) => applyFont(e.target.value as 'normal' | 'large' | 'xlarge')}
              >
                <option value="normal">{t('settings.appearance.font.normal')}</option>
                <option value="large">{t('settings.appearance.font.large')}</option>
                <option value="xlarge">{t('settings.appearance.font.xlarge')}</option>
              </select>
            </label>
          </div>
          <div className="af-note">{t('settings.appearance.restart_note')}</div>
        </Card>
      )}

      {/* ── 语言 ── */}
      {sub === 'language' && (
        <Card>
          <div className="af-hd">
            <span className="af-sname">{t('settings.lang.label')}</span>
          </div>
          <div className="af-times">
            <label className="cp-f">
              <select
                className="cp-in"
                value={lang}
                onChange={(e) => {
                  setLangTick(e.target.value as Lang);
                  toast.ok(t('settings.lang.saved'));
                }}
              >
                {LANGS.map((l) => (
                  <option key={l} value={l}>{LANG_NAMES[l]}</option>
                ))}
              </select>
            </label>
          </div>
          <div className="af-note">{t('common.scope_note')}</div>
        </Card>
      )}

      {/* ── 通知 ── */}
      {sub === 'notify' && (
        <Card>
          <div className="af-hd">
            <span className="af-sname">{t('settings.notify.state')}</span>
            {notifyLoading ? (
              <Tag>{t('common.loading')}</Tag>
            ) : notifyOn === null ? (
              <Tag color="var(--dim2)">{notifyErr ? t('settings.notify.read_failed') : t('common.unknown')}</Tag>
            ) : (
              <Tag color={notifyOn ? 'var(--ok, #34d399)' : 'var(--dim2)'}>
                {notifyOn ? t('common.on') : t('common.off')}
              </Tag>
            )}
            <Btn kind="primary" onClick={() => onGo?.('sysreminder')}>{t('settings.notify.goto')}</Btn>
          </div>
          {notifyErr && (
            <div className="cp-hint bad" role="alert">
              {t('settings.notify.read_failed')}：{notifyErr}
              <div style={{ marginTop: 6 }}>
                <Btn kind="ghost" onClick={() => void loadNotify()}>{t('common.retry')}</Btn>
              </div>
            </div>
          )}
          <div className="af-note">{t('settings.notify.note')}</div>
        </Card>
      )}

      {/* ── 账号与隐私 ── */}
      {sub === 'privacy' && (
        <Card>
          <Note kind="ok">{t('settings.privacy.no_plaintext')}</Note>
          <div className="af-hd" style={{ marginTop: 10 }}>
            <span className="af-sname">账号与角色管理</span>
            <Btn kind="primary" onClick={() => onGo?.('chars')}>去角色名录管理账号/角色</Btn>
          </div>
          <div className="af-note">账号（分组）与角色名在「角色名录」页签管理——新增、改名、删除都在那里。</div>
          <div className="af-hd" style={{ marginTop: 10 }}>
            <span className="af-sname">{t('settings.privacy.secrets')}</span>
            <Tag color="var(--dim2)">secrets.json</Tag>
          </div>
          <div className="af-note">{t('settings.privacy.secrets_note')}</div>
          {paths?.data_root && (
            <div className="af-note" style={{ wordBreak: 'break-all' }}>
              {t('settings.paths.root')}：{paths.data_root}
            </div>
          )}

          <div className="af-hd" style={{ marginTop: 10 }}>
            <span className="af-sname">{t('settings.privacy.allow_net')}</span>
            {allowNet === null ? (
              <Tag color="var(--dim2)">{t('common.unknown')}</Tag>
            ) : (
              <Tag color={allowNet ? 'var(--ok, #34d399)' : 'var(--dim2)'}>
                {allowNet ? t('common.on') : t('common.off')}
              </Tag>
            )}
            <label className="bk-chk">
              <input
                type="checkbox"
                checked={allowNet === true}
                disabled={allowNet === null || privacyBusy}
                onChange={() => void togglePrivacy()}
              />
              {privacyBusy ? t('common.saving') : t('settings.privacy.allow_net')}
            </label>
          </div>
          <div className="af-note">{t('settings.privacy.allow_net.note')}</div>
          {privacyErr && <div className="cp-hint bad" role="alert">{privacyErr}</div>}
        </Card>
      )}

      {/* ── 存储路径 ── */}
      {sub === 'paths' && (
        <Card>
          <div className="af-hd">
            <span className="af-sname">{t('settings.group.paths')}</span>
            <Btn kind="ghost" disabled={pathsLoading} onClick={() => void loadPaths()}>
              {pathsLoading ? t('common.refreshing') : t('common.refresh')}
            </Btn>
          </div>
          {pathsLoading ? (
            <Skeleton rows={4} />
          ) : pathsErr || !paths ? (
            <LoadFailed what={t('settings.group.paths')} err={pathsErr} onRetry={() => void loadPaths()} />
          ) : (
            <>
              <div className="af-list">
                {pathRows.map(([k, v]) => (
                  <div key={k} className="af-card">
                    <div className="af-hd">
                      <span className="af-sname">{t(k)}</span>
                      <Btn kind="ghost" onClick={() => void copyPath(v)}>{t('common.copy')}</Btn>
                    </div>
                    <div className="af-note" style={{ wordBreak: 'break-all' }}>{v || '—'}</div>
                  </div>
                ))}
              </div>
              <Note kind="warn">{t('settings.paths.split_note')}</Note>
            </>
          )}
        </Card>
      )}

      {/* ── 启动项 ── */}
      {sub === 'startup' && (
        <Card>
          {autoLoading ? (
            <Skeleton rows={2} />
          ) : autoErr || !auto ? (
            <LoadFailed what={t('settings.group.startup')} err={autoErr} onRetry={() => void loadAuto()} />
          ) : (
            <>
              <div className="af-hd">
                <span className="af-sname">{t('settings.startup.toggle')}</span>
                <Tag color={auto.supported && auto.enabled ? 'var(--ok, #34d399)' : 'var(--dim2)'}>
                  {!auto.supported ? t('common.not_supported') : auto.enabled ? t('common.on') : t('common.off')}
                </Tag>
                {auto.supported && (
                  <Btn kind="primary" disabled={autoBusy} onClick={() => void toggleAuto()}>
                    {autoBusy ? t('common.saving') : auto.enabled ? t('common.off') : t('common.on')}
                  </Btn>
                )}
              </div>
              {!auto.supported && (
                <div className="af-note">
                  {t('settings.startup.win_only')}{win ? 'Windows' : navigator.platform || '—'}）
                </div>
              )}
              {auto.path && <div className="af-note">{t('settings.startup.path')}：{auto.path}</div>}
              {auto.note && <div className="af-note">{t('common.hint_prefix')}{auto.note}</div>}
              <div className="af-note">{t('settings.startup.note')}</div>
              {autoErr && <div className="cp-hint bad" role="alert">{autoErr}</div>}
            </>
          )}
        </Card>
      )}

      {/* ── 检查更新 ── */}
      {sub === 'update' && (
        <Card>
          <div className="af-hd">
            <span className="af-sname">{t('settings.group.update')}</span>
            <Btn kind="primary" disabled={updBusy} onClick={() => void doUpdateCheck()}>
              {updBusy ? t('settings.update.checking') : t('settings.update.check')}
            </Btn>
          </div>
          {updErr && (
            <div className="cp-hint bad" role="alert">
              {t('common.load_failed')}：{updErr}
            </div>
          )}
          {upd ? (
            <>
              <div className="af-times">
                <div><span>{t('settings.update.current')}</span><b>{upd.current || '—'}</b></div>
                <div>
                  <span>{t('settings.update.latest')}</span>
                  <b>{upd.latest_known || '—'}</b>
                </div>
              </div>
              <div style={{ marginTop: 8 }}>
                {upd.has_newer ? (
                  <Tag color="var(--orange, #fbbf24)">{t('settings.update.has_newer')}</Tag>
                ) : (
                  <Tag color="var(--dim2)">{t('settings.update.no_newer')}</Tag>
                )}
              </div>
              {/* ★ 后端 note 原样展示，一个字不改：它写的是"本地比对"就显示"本地比对" */}
              {upd.note && (
                <div className="af-note">
                  {t('settings.update.note_prefix')}{upd.note}
                </div>
              )}
              {upd.release_note && (
                <>
                  <div className="af-hd" style={{ marginTop: 10 }}>
                    <span className="af-sname">{t('settings.update.release_note')}</span>
                  </div>
                  <pre className="af-note" style={{ whiteSpace: 'pre-wrap' }}>{upd.release_note}</pre>
                </>
              )}
            </>
          ) : !updErr ? (
            <div className="af-note">{t('settings.update.check')}</div>
          ) : null}
        </Card>
      )}

      {/* ── 高级 ── */}
      {sub === 'advanced' && (
        <Card>
          <div className="af-hd">
            <span className="af-sname">{t('settings.group.advanced')}</span>
            <Btn kind="ghost" disabled={advLoading} onClick={() => void loadRows()}>
              {advLoading ? t('common.refreshing') : t('common.refresh')}
            </Btn>
            {/* ★ 空前缀后端会直接拒绝（"拒绝清空全部设置：必须指定前缀"），
                所以这里**禁用**按钮而不是让用户点了才收到一条报错 ——
                能提前拦住的失败就不要等它发生。 */}
            <Btn
              kind="danger"
              disabled={advLoading || resetBusy || !prefix.trim()}
              title={prefix.trim() ? undefined : t('settings.advanced.prefix_required')}
              onClick={() => setResetOpen(true)}
            >
              {t('settings.advanced.reset')}
            </Btn>
          </div>
          <label className="cp-f">
            {t('settings.advanced.prefix')}
            <input
              className="cp-in"
              style={{ minWidth: 240 }}
              value={prefix}
              onChange={(e) => setPrefix(e.target.value)}
              placeholder="cache.auto."
            />
          </label>
          {!prefix.trim() && (
            <div className="af-note">{t('settings.advanced.prefix_required')}</div>
          )}
          {advErr && <div className="cp-hint bad" role="alert">{advErr}</div>}
          {advLoading ? (
            <Skeleton rows={3} />
          ) : rows.length === 0 ? (
            <div className="af-note">
              {advErr ? t('common.load_failed') : t('settings.advanced.no_rows')}
            </div>
          ) : (
            <div className="af-list" style={{ marginTop: 10 }}>
              {rows.map((r) => (
                <div key={r.key} className="af-card">
                  <div className="af-hd">
                    <span className="af-sname">{r.key}</span>
                    <Tag color="var(--dim2)">
                      {r.updated_at ? new Date(r.updated_at).toLocaleString('zh-CN') : '—'}
                    </Tag>
                  </div>
                  <div className="af-note" style={{ wordBreak: 'break-all' }}>{r.value}</div>
                </div>
              ))}
            </div>
          )}
        </Card>
      )}

      {resetOpen && (
        <Modal
          title={t('settings.advanced.reset')}
          width={520}
          onClose={() => !resetBusy && setResetOpen(false)}
          footer={
            <>
              <Btn kind="ghost" disabled={resetBusy} onClick={() => setResetOpen(false)}>
                {t('common.cancel')}
              </Btn>
              <Btn kind="danger" disabled={resetBusy} onClick={() => void doReset()}>
                {resetBusy ? t('common.saving') : t('common.confirm')}
              </Btn>
            </>
          }
        >
          <div>{t('settings.advanced.reset_confirm')}</div>
          <div style={{ marginTop: 8 }}>
            {t('settings.advanced.prefix')}：<b>{prefix.trim()}</b>
          </div>
          <div className="af-note">
            {t('cache.confirm.irreversible')}
          </div>
        </Modal>
      )}
    </div>
  );
}
