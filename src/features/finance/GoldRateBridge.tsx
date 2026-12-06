// 把「采到的行情」写进「汇率」—— 金价 → 收益之间那段一直缺的桥（v4.117.0）
//
// ★ 为什么需要这一页：
//   真库实测（2026-10-28）：`exchange_rates` 0 条，`account_health_daily` 有 308 行
//   但**最近 5 天 `revenue_cents` 全是 0** —— 打卡在发生，只是没有汇率可乘，
//   银两折不成人民币。而 DD373 公开页上就挂着 `1元=1.5625万银`。
//
// ★ 三条界面纪律（与后端 `core/gold_bridge.rs` 一一对应）：
//   1. **能写的默认勾上，不能写的说明原因**，不隐藏 skip 行 —— 他要知道「为什么这几款没写」。
//   2. **口径写在脸上**：这是平台公开挂牌价（reference），不是他的成交价；
//      库里若已有他 24 小时内手填的价，后端会拒绝覆盖，这里提前标出来。
//   3. **不点就不联网**：进页面不自动采集，只有点「读取最新行情」才发请求。

import { useCallback, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Card, Empty, Note, SectionTitle, Tag } from '../../design/ui';
import { toast } from '../../design/toast';
import { C, fmtAgo } from '../../design/tokens';

export interface ExistingRate {
  cents_per_unit: number;
  units_per_yuan: number | null;
  source: string;
  confidence: string;
  observed_at: number;
  age_hours: number;
}

export interface BridgeRow {
  game_code: string;
  game_name: string;
  game_id: number | null;
  currency_code: string | null;
  unit_raw: string | null;
  scale: number;
  platform_per_yuan: number | null;
  cents_per_unit: number | null;
  /** auto | skip */
  status: string;
  reason: string;
  existing: ExistingRate | null;
  delta_pct: number | null;
  source_url: string;
}

export interface BridgePreview {
  rows: BridgeRow[];
  auto_count: number;
  skip_count: number;
  as_of_ms: number;
}

export interface BridgeApplyResult {
  written: number;
  skipped: number;
  recomputed_days: number;
  details: string[];
}

/** 每单位多少分 → 好读的写法。0.0064 分/单位 = 1 万单位 64 元。 */
export function fmtCentsPerUnit(c?: number | null): string {
  if (typeof c !== 'number' || !Number.isFinite(c) || c <= 0) return '—';
  if (c >= 1) return `${c.toFixed(4)} 分/单位`;
  if (c >= 0.0001) return `${c.toFixed(6)} 分/单位`;
  return `${c.toExponential(2)} 分/单位`;
}

/** 「这个价折算成 1 万单位多少钱」—— 本项目用户习惯用「元/万」报价 */
export function fmtYuanPerWan(c?: number | null): string {
  if (typeof c !== 'number' || !Number.isFinite(c) || c <= 0) return '—';
  const yuan = (c * 10000) / 100;
  // 0.64 元要显示成「¥0.64」而不是「¥0.6400」——他习惯看两位小数。
  // ★ 极小的值不许显示成 ¥0.0000：暗黑4 的「金」实测 4.8e-11 元/个，
  //   折成「元/万」是 4.8e-7 —— 写成 0.0000 就是在说「不要钱」。
  if (yuan >= 0.01) return `¥${yuan.toFixed(2)} / 万`;
  if (yuan >= 0.0001) return `¥${yuan.toFixed(4)} / 万`;
  return `¥${yuan.toExponential(2)} / 万`;
}

export function fmtDeltaPct(d?: number | null): string {
  if (typeof d !== 'number' || !Number.isFinite(d)) return '—';
  const s = d > 0 ? '+' : '';
  return `${s}${d.toFixed(2)}%`;
}

export function GoldRateBridge() {
  const [preview, setPreview] = useState<BridgePreview | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState('');
  const [applying, setApplying] = useState(false);
  const [result, setResult] = useState<BridgeApplyResult | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setErr('');
    setResult(null);
    try {
      const p = await invoke<BridgePreview>('gold_rate_bridge_preview');
      setPreview(p);
      // 只默认勾上后端判 auto 的行 —— skip 的行勾了也写不进去（后端会再挡一次）
      setPicked(new Set(p.rows.filter((r) => r.status === 'auto').map((r) => r.game_code)));
    } catch (e: unknown) {
      // ★ 失败不是空态：错误留在原地 + 可重试
      setErr(String(e));
      setPreview(null);
      setPicked(new Set());
    } finally {
      setLoading(false);
    }
  }, []);

  const toggle = (code: string) => {
    setPicked((prev) => {
      const next = new Set(prev);
      if (next.has(code)) next.delete(code);
      else next.add(code);
      return next;
    });
  };

  const submit = useCallback(async () => {
    if (!preview) return;
    if (picked.size === 0) {
      toast.warn('一行都没勾 —— 先勾要写入的再点写入');
      return;
    }
    setApplying(true);
    try {
      const res = await invoke<BridgeApplyResult>('gold_rate_bridge_apply', {
        rows: preview.rows, // 原样回传；单价与状态由后端重算，前端改不动
        picked: Array.from(picked),
      });
      setResult(res);
      if (res.written > 0) {
        toast.ok(
          `写入 ${res.written} 条汇率` +
            (res.recomputed_days > 0 ? `，重算了 ${res.recomputed_days} 天收益` : ''),
        );
      } else {
        toast.warn('一条都没写进去 —— 原因见下方明细');
      }
      // 写完立刻重读一遍：库里的真实状态才是真状态，不能拿本地的乐观值当结果
      await load();
      setResult(res);
    } catch (e: unknown) {
      toast.err('写入汇率失败：' + String(e));
    } finally {
      setApplying(false);
    }
  }, [preview, picked, load]);

  const autoRows = preview?.rows.filter((r) => r.status === 'auto') ?? [];
  const skipRows = preview?.rows.filter((r) => r.status !== 'auto') ?? [];

  return (
    <>
      <SectionTitle>把行情写进汇率（收益折算的桥）</SectionTitle>
      <Card>
        <Note>
          打卡只记「做了多少」，要把银两折成人民币必须有一条汇率。库里现在没有汇率时，
          每日收益会一直是 0。这里把 DD373 公开挂牌价折算成
          <b> 每单位多少分 </b>写进「汇率到手」——
          口径是<b>平台参考价</b>（source=dd373_market / confidence=reference），
          <b>不冒充你的成交价</b>；如果你 24 小时内手填过同一款的价，这一款不会被覆盖。
        </Note>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', marginTop: 10, flexWrap: 'wrap' }}>
          <Btn onClick={() => void load()} disabled={loading}>
            {loading ? '正在采集…' : preview ? '重新读取行情' : '读取最新行情并预览'}
          </Btn>
          {preview && (
            <>
              <Tag color={C.green}>可写 {preview.auto_count}</Tag>
              <Tag color={C.orange}>跳过 {preview.skip_count}</Tag>
              <span style={{ opacity: 0.65, fontSize: 12 }}>
                采集于 {fmtAgo(preview.as_of_ms)}
              </span>
            </>
          )}
        </div>

        {err && (
          <div style={{ marginTop: 10 }}>
            <div style={{ color: C.red, fontSize: 13, marginBottom: 6 }}>
              读取行情失败：{err}
            </div>
            <Btn kind="plain" onClick={() => void load()}>
              重试
            </Btn>
          </div>
        )}

        {!err && !preview && !loading && (
          <div style={{ marginTop: 10 }}>
            <Empty
              title="还没读过行情"
              desc="点上面的按钮才会发请求（本页不会自动联网）。采集 16 个公开页面，约 3~5 秒。"
            />
          </div>
        )}

        {preview && autoRows.length === 0 && (
          <div style={{ marginTop: 10 }}>
            <Empty
              title="这一轮没有可写的行情"
              desc="原因见下方每一款。常见是：页面单位认不出（写「个」）、或与你手填的价冲突。"
            />
          </div>
        )}

        {autoRows.length > 0 && (
          <div style={{ marginTop: 12 }}>
            <div className="pr-hd" style={{ marginBottom: 6 }}>
              <span className="pr-hd-n">可写入（勾哪几款就写哪几款）</span>
            </div>
            {autoRows.map((r) => (
              <label
                key={r.game_code}
                style={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  gap: 10,
                  alignItems: 'center',
                  padding: '6px 0',
                  borderBottom: '1px solid rgba(128,128,128,0.25)',
                  cursor: 'pointer',
                }}
              >
                <input
                  type="checkbox"
                  checked={picked.has(r.game_code)}
                  onChange={() => toggle(r.game_code)}
                />
                <b style={{ minWidth: 120 }}>{r.game_name}</b>
                <span style={{ fontSize: 12.5 }}>
                  页面：1 元 = {r.platform_per_yuan ?? '—'} {r.unit_raw ?? ''}
                </span>
                <span style={{ fontSize: 12.5 }}>→ {fmtCentsPerUnit(r.cents_per_unit)}</span>
                <span style={{ fontSize: 12.5, opacity: 0.8 }}>({fmtYuanPerWan(r.cents_per_unit)})</span>
                {r.currency_code && <Tag color={C.blue}>{r.currency_code}</Tag>}
                {r.existing ? (
                  <span style={{ fontSize: 12, opacity: 0.8 }}>
                    库内 {fmtCentsPerUnit(r.existing.cents_per_unit)} · {r.existing.source} ·{' '}
                    {fmtAgo(r.existing.observed_at)}
                    {r.delta_pct !== null && ` · 偏差 ${fmtDeltaPct(r.delta_pct)}`}
                  </span>
                ) : (
                  <span style={{ fontSize: 12, opacity: 0.6 }}>库内还没有这一款的汇率</span>
                )}
              </label>
            ))}
            <div style={{ display: 'flex', gap: 8, alignItems: 'center', marginTop: 10 }}>
              <Btn onClick={() => void submit()} disabled={applying || picked.size === 0}>
                {applying ? '正在写入…' : `写入已勾选的 ${picked.size} 条`}
              </Btn>
              <span style={{ fontSize: 12, opacity: 0.65 }}>
                写入后会按游戏重算受影响日期的收益（只写不重算等于白写）
              </span>
            </div>
          </div>
        )}

        {result && (
          <div style={{ marginTop: 12, fontSize: 13 }}>
            <div style={{ marginBottom: 4 }}>
              写入 <b>{result.written}</b> 条，跳过 <b>{result.skipped}</b> 条
              {result.recomputed_days > 0 ? (
                <>
                  ，重算了 <b>{result.recomputed_days}</b> 天收益
                </>
              ) : (
                <>，没有需要重算的历史收益（这几款还没有打卡记录）</>
              )}
            </div>
            {result.details.length > 0 && (
              <ul style={{ margin: '4px 0 0 18px', padding: 0, opacity: 0.85, fontSize: 12.5 }}>
                {result.details.map((d, i) => (
                  <li key={i} style={{ marginBottom: 2 }}>
                    {d}
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}

        {skipRows.length > 0 && (
          <div style={{ marginTop: 12 }}>
            <div className="pr-hd" style={{ marginBottom: 6 }}>
              <span className="pr-hd-n">跳过（如实写出原因，不猜）</span>
            </div>
            {skipRows.map((r) => (
              <div
                key={r.game_code + r.game_name}
                style={{
                  display: 'flex',
                  flexWrap: 'wrap',
                  gap: 10,
                  alignItems: 'center',
                  padding: '5px 0',
                  borderBottom: '1px solid rgba(128,128,128,0.18)',
                  opacity: 0.85,
                }}
              >
                <b style={{ minWidth: 120 }}>{r.game_name}</b>
                {r.unit_raw && <span style={{ fontSize: 12 }}>单位：{r.unit_raw}</span>}
                <span style={{ fontSize: 12.5, color: C.orange }}>{r.reason}</span>
              </div>
            ))}
            <div style={{ fontSize: 12, opacity: 0.6, marginTop: 6 }}>
              这些款要汇率的话，去「汇率到手」手动记一笔真实成交价 —— 那是你自己的数据，
              比任何平台参考价都准。
            </div>
          </div>
        )}
      </Card>
    </>
  );
}
