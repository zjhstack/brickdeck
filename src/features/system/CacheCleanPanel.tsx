// 缓存清理（页签 key: cacheClean）
//
// ★ 本页的红线（写在界面上，也写在这里）：
//   **只清缓存**。账号、角色、打卡、账本、凭证、备份这些业务数据永远不在清理范围内，
//   本页也不提供任何"一键清空数据库"的入口 —— 那种按钮一旦存在，误点一次就是不可逆的事故。
//
// ★ 三条写作纪律：
//   1. **清理前必须弹确认**，确认框里写清"即将删除什么 / 多少体积 / 是否可逆"。
//      删文件这一步是不可逆的（不进回收站），界面不能含糊。
//   2. **结果逐条回显**：成功多少、失败哪几条、失败原因是什么，都要看得见。
//      只弹一句"清理完成"等于把失败藏起来。
//   3. **定时清理目前只存配置** —— 后端调度线程是后续阶段的事，界面上如实写明，
//      绝不摆一个"已开启"让人以为它真的会自己跑。
//
// ⚠️ 本页只做展示与配置，不产生任何游戏操作。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, LoadFailed, Modal, Note, SectionTitle, Skeleton, Tag } from '../../design/ui';
import { toast } from '../../design/toast';
import { t, hasKey, useLang } from '../../design/i18n';
import { clearAsyncCache, useLatestAsync } from '../../design/useLatestAsync';
import { formatBytes } from '../../design/format';

// ── 后端契约 ────────────────────────────────────────
interface CacheItem {
  id: string; label: string; category: string; path: string;
  bytes: number; count: number; risk: 'safe' | 'careful' | string;
  cleanable: boolean; note: string;
}
interface CacheReport { items: CacheItem[]; total_bytes: number; scanned_at: number }
interface ClearResult { id: string; ok: boolean; freed_bytes: number; removed: number; msg: string }
interface ClearReport { results: ClearResult[]; freed_bytes: number }
interface AutoCleanCfg { enabled: boolean; interval_days: number; last_clean_ms: number; next_due_ms: number }

/** 体积格式化：>1GB 用 GB，>1MB 用 MB，>1KB 用 KB，其余按字节 */
function fmtSize(b: number): string {
  // ★ v4.137.0：与备份页 / 整机包页共用同一套 B / KB / MB / GB 口径与小数位。
  return formatBytes(b);
}

/** 时间戳格式化。0 / 非法值统一显示"从未"，不假造一个时间 */
function fmtTime(ms: number, neverText: string): string {
  if (typeof ms !== 'number' || !Number.isFinite(ms) || ms <= 0) return neverText;
  return new Date(ms).toLocaleString('zh-CN');
}

export function CacheCleanPanel() {
  useLang(); // 语言切换时本页要跟着重渲染
  const run = useLatestAsync();

  const [rep, setRep] = useState<CacheReport | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);

  const [sel, setSel] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [results, setResults] = useState<ClearResult[] | null>(null);
  /** 待确认的清理（null = 没弹窗）。存 id 列表，确认时才真正删 */
  const [pending, setPending] = useState<string[] | null>(null);

  const [auto, setAuto] = useState<AutoCleanCfg | null>(null);
  const [autoErr, setAutoErr] = useState<string | null>(null);
  const [autoBusy, setAutoBusy] = useState(false);
  // ★ 不叫 setInterval：那会遮住全局的 window.setInterval，是在给自己埋雷
  const [intervalDays, setIntervalDays] = useState<string>('7');

  // ── 扫描 ─────────────────────────────────────────
  //
  // ★ 不用跨页签缓存（不传 cacheKey）：缓存体积是"删了就没了"的量，
  //   60 秒的旧值会让用户刚清完又看到原来的体积，那是界面在说谎。
  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    const res = await run(() => invoke<CacheReport>('cache_scan'), setRep);
    if (res === 'stale') return;
    if (res === 'error') {
      setRep(null);
      setErr(t('cache.scan_hint'));
    }
    setLoading(false);
  }, [run]);

  useEffect(() => {
    void load();
  }, [load]);

  // ── 定时清理配置 ─────────────────────────────────
  const loadAuto = useCallback(async () => {
    setAutoErr(null);
    try {
      const c = await invoke<AutoCleanCfg>('cache_autoclean_get');
      setAuto(c);
      setIntervalDays(String(typeof c?.interval_days === 'number' ? c.interval_days : 0));
    } catch (e) {
      setAuto(null);
      setAutoErr(String(e));
    }
  }, []);

  useEffect(() => {
    void loadAuto();
  }, [loadAuto]);

  const saveAuto = async (enabled: boolean, days: number) => {
    setAutoBusy(true);
    setAutoErr(null);
    try {
      // ★ 参数命名：项目命令默认 camelCase（如 list_characters 的 account_id → accountId），
      //   故 Rust 侧的 interval_days 在这里写作 intervalDays。
      await invoke('cache_autoclean_set', { enabled, intervalDays: days });
      await loadAuto();
      toast.ok(t('cache.autoclean.saved'));
    } catch (e) {
      setAutoErr(`${t('common.save_failed')}：${String(e)}`);
      toast.err(`${t('common.save_failed')}：${String(e)}`);
    } finally {
      setAutoBusy(false);
    }
  };

  // ── 分组 / 选择 ──────────────────────────────────
  const items = rep?.items ?? [];

  const groups = useMemo(() => {
    const m = new Map<string, CacheItem[]>();
    for (const it of items) {
      const k = it.category || 'other';
      if (!m.has(k)) m.set(k, []);
      m.get(k)!.push(it);
    }
    return [...m.entries()];
  }, [items]);

  const safeIds = useMemo(
    () => items.filter((i) => i.cleanable && i.risk === 'safe').map((i) => i.id),
    [items],
  );

  const toggle = (id: string) => {
    setSel((s) => (s.includes(id) ? s.filter((x) => x !== id) : [...s, id]));
  };

  const selItems = useMemo(() => items.filter((i) => sel.includes(i.id)), [items, sel]);
  const selBytes = selItems.reduce((a, b) => a + (b.bytes || 0), 0);
  /** 选中项里有没有"需确认"的 —— 确认框要据此加一句警告 */
  const selHasCareful = selItems.some((i) => i.risk !== 'safe');

  // ── 清理 ─────────────────────────────────────────
  const doClear = async (ids: string[]) => {
    setBusy(true);
    setResults(null);
    setPending(null);
    try {
      const r = await invoke<ClearReport>('cache_clear', { ids });
      const res = r?.results ?? [];
      setResults(res);
      const okN = res.filter((x) => x.ok).length;
      const failN = res.length - okN;
      // ★ 汇总如实：成功几条 + 失败几条 + 释放多少，有失败就走 err 通道（不当成"完成"）
      const msg = `${t('cache.result.title')}：${t('cache.result.ok')} ${okN} ${t('cache.result.unit')}`
        + (failN > 0 ? `，${t('cache.result.fail')} ${failN} ${t('cache.result.unit')}` : '')
        + ` · ${t('cache.result.freed')} ${fmtSize(r?.freed_bytes ?? 0)}`;
      if (failN > 0) toast.err(msg);
      else toast.ok(msg);
    } catch (e) {
      setResults(null);
      toast.err(`${t('common.save_failed')}：${String(e)}`);
    } finally {
      setBusy(false);
      // ★ 清理会改变别的页签正在显示的数据（例如画廊缩略图），
      //   跨页签缓存必须一起失效，否则切过去会看到已经删掉的东西。
      clearAsyncCache();
      setSel([]);
      await load();
    }
  };

  const askClear = (ids: string[]) => {
    if (ids.length === 0) return;
    setPending(ids);
  };

  const pendingItems = useMemo(
    () => items.filter((i) => (pending ?? []).includes(i.id)),
    [items, pending],
  );
  const pendingBytes = pendingItems.reduce((a, b) => a + (b.bytes || 0), 0);
  const pendingHasCareful = pendingItems.some((i) => i.risk !== 'safe');

  return (
    <div className="st2">
      <Card>
        <SectionTitle sub={t('cache.sub')}>{t('cache.title')}</SectionTitle>
        <Note kind="warn">{t('cache.redline')}</Note>
      </Card>

      <Card>
        <div className="af-hd">
          <span className="af-sname">{t('cache.total')}</span>
          {loading ? (
            <Tag>{t('common.loading')}</Tag>
          ) : (
            <Tag color="var(--cyan)">{fmtSize(rep?.total_bytes ?? 0)}</Tag>
          )}
          <span className="af-note" style={{ marginLeft: 'auto' }}>
            {t('cache.scanned_at')}：{fmtTime(rep?.scanned_at ?? 0, '—')}
          </span>
          <Btn kind="ghost" disabled={loading || busy} onClick={() => void load()}>
            {loading ? t('common.refreshing') : t('common.refresh')}
          </Btn>
        </div>

        <div className="af-acts">
          <Btn kind="ghost" disabled={busy || safeIds.length === 0} onClick={() => setSel(safeIds)}>
            {t('cache.select_all_safe')}
          </Btn>
          <Btn kind="primary" disabled={busy || sel.length === 0} onClick={() => askClear(sel)}>
            {busy ? t('cache.clearing') : `${t('cache.clear_selected')}（${sel.length}）`}
          </Btn>
          <Btn kind="danger" disabled={busy || safeIds.length === 0} onClick={() => askClear(safeIds)}>
            {t('cache.clear_safe')}
          </Btn>
        </div>
        <div className="af-note">
          {t('cache.selected_n')}：{sel.length} · {fmtSize(selBytes)}
          {selHasCareful ? ` · ⚠ ${t('cache.risk.careful')}` : ''}
        </div>
        {busy && <div className="af-note">{t('cache.clearing')}</div>}
      </Card>

      {/* ── 列表 ── */}
      {loading ? (
        <Card><Skeleton rows={5} /></Card>
      ) : err || !rep ? (
        <Card>
          <LoadFailed what={t('cache.load_failed')} err={err} onRetry={() => void load()} />
        </Card>
      ) : items.length === 0 ? (
        <Card>
          {/* ★ desc 写清"下一步点哪"，action 直接把那一步摆在眼前 ——
              空态只说"你没有数据"等于把用户晾在那里。 */}
          <Empty
            icon="🧹"
            title={t('cache.empty')}
            desc={t('cache.empty_desc')}
            action={<Btn kind="ghost" onClick={() => void load()}>{t('common.refresh')}</Btn>}
          />
        </Card>
      ) : (
        groups.map(([cat, list]) => (
          <Card key={cat}>
            <div className="af-hd">
              {/* 分类名：译得出来就用译名，译不出来就原样显示后端给的英文分类，
                  绝不显示一个空串 —— 空串等于告诉用户"这个分组没有名字"。 */}
              <span className="af-sname">{hasKey(`cache.cat.${cat}`) ? t(`cache.cat.${cat}`) : cat}</span>
              <Tag color="var(--dim2)">{list.length}</Tag>
            </div>
            <div className="af-list">
              {list.map((it) => {
                const on = sel.includes(it.id);
                const can = it.cleanable !== false;
                return (
                  <div key={it.id} className={`af-card${can ? '' : ' off'}`}>
                    <div className="af-hd">
                      <label className="bk-chk">
                        <input
                          type="checkbox"
                          checked={on}
                          disabled={!can || busy}
                          onChange={() => toggle(it.id)}
                        />
                      </label>
                      <span className="af-sname">{it.label}</span>
                      {it.risk === 'safe' ? (
                        <Tag color="var(--ok, #34d399)">{t('cache.risk.safe')}</Tag>
                      ) : it.risk === 'careful' ? (
                        <Tag color="var(--orange, #fbbf24)">{t('cache.risk.careful')}</Tag>
                      ) : (
                        <Tag color="var(--dim2)">{t('cache.risk.unknown')}</Tag>
                      )}
                      {!can && <Tag color="var(--dim2)">{t('cache.not_cleanable')}</Tag>}
                    </div>
                    <div className="af-times">
                      <div><span>{t('cache.col.path')}</span><b style={{ wordBreak: 'break-all' }}>{it.path || '—'}</b></div>
                      <div><span>{t('cache.col.size')}</span><b>{fmtSize(it.bytes)}</b></div>
                      <div><span>{t('cache.col.count')}</span><b>{it.count ?? 0}</b></div>
                    </div>
                    {it.note && <div className="af-note">{it.note}</div>}
                  </div>
                );
              })}
            </div>
          </Card>
        ))
      )}

      {/* ── 清理结果 ── */}
      {results && (
        <Card>
          <SectionTitle sub={`${t('cache.result.freed')} ${fmtSize(results.reduce((a, b) => a + (b.freed_bytes || 0), 0))}`}>
            {t('cache.result.title')}
          </SectionTitle>
          <div className="af-list">
            {results.map((r) => (
              <div key={r.id} className={`af-card${r.ok ? '' : ' gone'}`}>
                <div className="af-hd">
                  <span className="af-sname">{r.id}</span>
                  <Tag color={r.ok ? 'var(--ok, #34d399)' : 'var(--bad, #f87171)'}>
                    {r.ok ? `✓ ${fmtSize(r.freed_bytes)}` : `✕ ${t('common.load_failed')}`}
                  </Tag>
                  <span className="af-note">
                    {t('cache.result.removed')} {r.removed ?? 0} {t('cache.result.unit')}
                  </span>
                </div>
                {/* ★ 失败原因必须看得见 —— 用户要能判断"为什么这条没清掉" */}
                {r.msg && <div className="af-note">{r.ok ? r.msg : `${t('cache.result.fail_reason')}：${r.msg}`}</div>}
              </div>
            ))}
          </div>
        </Card>
      )}

      {/* ── 定时清理 ── */}
      <Card>
        <SectionTitle sub={t('cache.autoclean.title')}>{t('cache.autoclean.title')}</SectionTitle>
        {autoErr ? (
          <LoadFailed what={t('cache.autoclean.title')} err={autoErr} onRetry={() => void loadAuto()} />
        ) : !auto ? (
          <Skeleton rows={2} />
        ) : (
          <>
            <div className="af-times">
              <label className="bk-chk">
                <input
                  type="checkbox"
                  checked={auto.enabled}
                  disabled={autoBusy}
                  onChange={(e) => {
                    const days = Number(intervalDays);
                    void saveAuto(e.target.checked, Number.isFinite(days) && days > 0 ? Math.floor(days) : 7);
                  }}
                />
                {t('cache.autoclean.enabled')}
              </label>
              <label className="cp-f">
                {t('cache.autoclean.interval')}
                <input
                  className="cp-in"
                  type="number"
                  min={0}
                  style={{ width: 96 }}
                  value={intervalDays}
                  onChange={(e) => setIntervalDays(e.target.value)}
                  onBlur={() => {
                    const days = Number(intervalDays);
                    const d = Number.isFinite(days) && days >= 0 ? Math.floor(days) : 0;
                    void saveAuto(d > 0, d);
                  }}
                />
              </label>
            </div>
            <div className="af-note">{t('cache.autoclean.interval_zero')}</div>
            <div className="af-times">
              <div><span>{t('cache.autoclean.last')}</span><b>{fmtTime(auto.last_clean_ms, t('cache.autoclean.never'))}</b></div>
              <div><span>{t('cache.autoclean.next')}</span><b>{fmtTime(auto.next_due_ms, '—')}</b></div>
            </div>
            <Note kind="warn">{t('cache.autoclean.scheduler_note')}</Note>
          </>
        )}
      </Card>

      {/* ── 清理确认 ── */}
      {pending && (
        <Modal
          title={t('cache.confirm.title')}
          width={560}
          onClose={() => !busy && setPending(null)}
          footer={
            <>
              <Btn kind="ghost" disabled={busy} onClick={() => setPending(null)}>{t('common.cancel')}</Btn>
              <Btn kind="danger" disabled={busy} onClick={() => void doClear(pending)}>
                {busy ? t('cache.clearing') : t('cache.confirm.go')}
              </Btn>
            </>
          }
        >
          <div>
            {t('cache.confirm.what')} <b>{pendingItems.length}</b> {t('cache.result.unit')} ·{' '}
            {t('cache.confirm.size_total')} <b>{fmtSize(pendingBytes)}</b>
          </div>
          <div className="af-list" style={{ marginTop: 10 }}>
            {pendingItems.map((it) => (
              <div key={it.id} className="af-card">
                <div className="af-hd">
                  <span className="af-sname">{it.label}</span>
                  <Tag color={it.risk === 'safe' ? 'var(--ok, #34d399)' : 'var(--orange, #fbbf24)'}>
                    {it.risk === 'safe' ? t('cache.risk.safe') : t('cache.risk.careful')}
                  </Tag>
                  <b>{fmtSize(it.bytes)}</b>
                </div>
                <div className="af-note" style={{ wordBreak: 'break-all' }}>{it.path}</div>
              </div>
            ))}
          </div>
          <div style={{ marginTop: 10 }}>
            <Note kind="info">{t('cache.confirm.reversible')}</Note>
            <Note kind="bad">{t('cache.confirm.irreversible')}</Note>
            {pendingHasCareful && <Note kind="warn">{t('cache.confirm.careful_warn')}</Note>}
          </div>
        </Modal>
      )}
    </div>
  );
}
