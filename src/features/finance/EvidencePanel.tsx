// v3 B.4 收益溯源（只读）
// 给定一笔净收益里的物品，回放它来自哪几次记账：谁记的、哪次、多少、什么来源、置信度。
// 所有数据来自只读聚合命令，不操作游戏、不改任何数据。

import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';
import { Empty, Note, SectionTitle, Skeleton, Tag } from '../../design/ui';

const todayRange = () => {
  const d = new Date();
  const start = new Date(d.getFullYear(), d.getMonth(), d.getDate(), 0, 0, 0, 0).getTime();
  return { start, end: start + 86_400_000 };
};

interface ItemOpt {
  code: string;
  unit?: string;
}

interface EvidenceRow {
  completion_id: number;
  account_label: string;
  character_name?: string;
  occurred_on: string;
  qty: number;
  unit?: string;
  confidence: string;
  source_type: string;
}

/**
 * ★ v4.49.0：溯源回放的整体结果。
 * `rows` 只是**回放出来的**样本；扫了多少、有没有坏数据、是否被截断都要一并给。
 * 只给 rows 会让人默认"看到的就是全部"——少列样本和编造样本一样是谎报。
 */
interface EvidenceResult {
  rows?: EvidenceRow[];
  scanned?: number;
  /** 该物品在区间内的明细样本**真实总数**，不受 limit 裁剪 */
  matched?: number;
  unreadable?: number;
  returned?: number;
  truncated?: boolean;
  /** true 时 matched 只是**下限**，不许当结论念 */
  scan_capped?: boolean;
  limit?: number;
}

interface SumResult {
  lines?: { item_code: string; unit?: string }[];
}

type Scope = 'game' | 'account' | 'all';

interface Props {
  gameId: number;
  accountId: number;
}

/**
 * ★ v4.49.0：置信度**原始档位**（observed / confirmed / custom / estimate /
 *   stale / unknown），不再压成 3 档。
 *   压成 3 档会把"已过期、该修正"和"压根没数据"都报成 estimate，
 *   等于把"我不知道"说成"我估算了一下"。溯源时用户恰恰要靠这个区分去核对。
 */
const CONF_COLOR: Record<string, string> = {
  observed: '#22D3EE',
  confirmed: '#22C55E',
  custom: '#60A5FA',
  estimate: '#A78BFA',
  stale: '#FB923C',
  unknown: '#B0BDD0',
};

const CONF_TEXT: Record<string, string> = {
  observed: '实测均值',
  confirmed: '已核实',
  custom: '手动确认',
  estimate: '估算',
  stale: '估算·已过期',
  unknown: '无数据',
};

/**
 * 保守兜底：认不出的档位**绝不落到绿色**。
 * 旧版 `Record<string,string>` 直接 `CONF_COLOR[r.confidence]`，
 * 认不出时 Tag 拿到 undefined，颜色掉成默认 —— 界面不报错，但用户看不出来。
 */
function confView(c: string): { text: string; color: string } {
  return {
    text: CONF_TEXT[c] ?? `未知档位（${c || '空'}）`,
    color: CONF_COLOR[c] ?? '#B0BDD0',
  };
}

export function EvidencePanel({ gameId, accountId }: Props) {
  const [items, setItems] = useState<ItemOpt[]>([]);
  const [itemKey, setItemKey] = useState('');
  const [scope, setScope] = useState<Scope>('game');
  const [rows, setRows] = useState<EvidenceRow[]>([]);
  /** ★ v4.49.0：溯源统计口径。命中数 / 坏数据条数 / 是否被截断，都要如实呈现。 */
  const [meta, setMeta] = useState({
    scanned: 0,
    matched: 0,
    unreadable: 0,
    returned: 0,
    truncated: false,
    scan_capped: false,
    limit: 100,
  });
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState<string | null>(null);

  // 拉取「今日有收益的物品」作为可选项（来自 earnings_summary 的同口径）
  const loadItems = useCallback(async () => {
    const { start, end } = todayRange();
    try {
      const sum = await invoke<SumResult>('earnings_summary', {
        gameId,
        cycle: 'daily',
        accountId: null,
        periodStartMs: start,
        periodEndMs: end,
      });
      const ls = sum.lines ?? [];
      const seen = new Set<string>();
      const opts: ItemOpt[] = [];
      for (const l of ls) {
        if (l.item_code && !seen.has(l.item_code)) {
          seen.add(l.item_code);
          opts.push({ code: l.item_code, unit: l.unit });
        }
      }
      setItems(opts);
      if (opts.length && !itemKey) setItemKey(opts[0].code);
    } catch {
      /* 物品列表非必须，忽略 */
    }
  }, [gameId, itemKey]);

  const loadEvidence = useCallback(async () => {
    if (!itemKey) {
      setRows([]);
      return;
    }
    setLoading(true);
    setErr(null);
    const { start, end } = todayRange();
    try {
      const r = await invoke<EvidenceResult>('earning_evidence', {
        req: {
          game_id: gameId,
          scope,
          scope_id: scope === 'account' ? accountId : null,
          item_key: itemKey,
          period_start_ms: start,
          period_end_ms: end,
          limit: 100,
        },
      });
      setRows(r?.rows ?? []);
      setMeta({
        scanned: r?.scanned ?? 0,
        matched: r?.matched ?? 0,
        unreadable: r?.unreadable ?? 0,
        returned: r?.returned ?? 0,
        truncated: r?.truncated ?? false,
        scan_capped: r?.scan_capped ?? false,
        limit: r?.limit ?? 100,
      });
    } catch (e) {
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  }, [gameId, accountId, scope, itemKey]);

  useEffect(() => {
    void loadItems();
  }, [loadItems]);
  useEffect(() => {
    void loadEvidence();
  }, [loadEvidence]);

  const fmtQty = (q: number, u?: string) => `${q}${u ? ` ${u}` : ''}`;

  return (
    <div className="ui-card">
      <SectionTitle sub="每一笔净收益都可追溯到原始记账 —— 谁记的、哪次、多少、什么来源">
        收益溯源
      </SectionTitle>

      <div className="ev-controls">
        <label className="ev-field">
          <span>物品</span>
          <select value={itemKey} onChange={(e) => setItemKey(e.target.value)}>
            {items.length === 0 && <option value="">（今日暂无收益项）</option>}
            {items.map((it) => (
              <option key={it.code} value={it.code}>
                {it.code}
                {it.unit ? ` (${it.unit})` : ''}
              </option>
            ))}
          </select>
        </label>
        <label className="ev-field">
          <span>范围</span>
          <select value={scope} onChange={(e) => setScope(e.target.value as Scope)}>
            <option value="game">本游戏</option>
            <option value="account">本账号</option>
            <option value="all">全部</option>
          </select>
        </label>
      </div>

      {loading && <Skeleton rows={4} />}
      {err && <Note kind="bad">{err}</Note>}
      {!loading && !err && rows.length === 0 && (
        <Empty
          icon="🔍"
          title="没有可溯源的记账"
          desc={itemKey ? '该物品在今日区间内没有 qty>0 的完整记账' : '请先选择物品'}
        />
      )}

      {/* ★ v4.49.0：命中数 / 坏数据 / 截断三件事都要说出来。
          只列结果不列口径，用户会把"回放出来的"当成"全部"。 */}
      {!loading && !err && rows.length > 0 && (
        <Note kind="info">
          {/* ★ v4.49.1：`matched` 是真实总数、`rows.length` 是本次回放条数，
              两个数字各自照实说，不再出现「超过上限 100 条 / 只回放 3 条」这种自相矛盾。 */}
          今日共扫 {meta.scanned} 次记账，命中 <b>{meta.matched}</b> 条明细，此处回放{' '}
          {rows.length} 条
          {meta.truncated ? `（超出单次回放上限 ${meta.limit} 条，更早的请缩小日期范围）` : ''}。
          {meta.scan_capped
            ? ` ⚠️ 今日记账记录过多，只扫到最近 ${meta.scanned} 次 —— 上面的 ${meta.matched} 条是下限，实际可能更多。`
            : ''}
          {meta.unreadable > 0
            ? `另有 ${meta.unreadable} 条产出数据格式异常，未能解析、未参与回放 —— 命中数因此偏少，不代表这些账没记过。`
            : ''}
        </Note>
      )}

      <ul className="ev-list">
        {rows.map((r, i) => {
          const cv = confView(r.confidence);
          return (
            <li key={`${r.completion_id}_${i}`} className="ev-row">
              <div className="ev-row-top">
                <span className="ev-acct">
                  {r.account_label}
                  {r.character_name ? ` / ${r.character_name}` : ''}
                </span>
                <Tag color={cv.color}>{cv.text}</Tag>
              </div>
              <div className="ev-row-mid">
                {fmtQty(r.qty, r.unit)} · {r.source_type}
              </div>
              <div className="ev-row-sub">{r.occurred_on}</div>
            </li>
          );
        })}
      </ul>

      <Note kind="info">
        仅回放 qty&gt;0 的完整记账；每条标注它**当时**的置信度档位
        （实测 / 已核实 / 手动确认 / 估算 / 估算·已过期 / 无数据），
        不做压缩。本功能只读，不修改任何数据。
      </Note>
    </div>
  );
}
