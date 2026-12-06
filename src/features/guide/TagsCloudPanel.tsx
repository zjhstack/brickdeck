// v3 D.5 标签云（纯前端聚合，复用 list_guides）
// 把攻略库里所有条目的 tags 聚合成云，点击标签筛选对应攻略。
// 只读，不操作游戏；攻略 tags 为逗号分隔文本。
// 字号缩放用预设档位 class（不写内联 style，守设计令牌纪律）。

import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Empty, Note, SectionTitle, Skeleton, Tag } from '../../design/ui';

interface GuideRow {
  id: number;
  title: string;
  summary: string;
  source_type: string;
  source_label: string;
  confidence: string;
  tags: string;
}

interface TagCount {
  tag: string;
  count: number;
}

interface Props {
  gameId: number;
  gameName?: string;
  onGo?: (k: string) => void;
}

const SRC_COLOR: Record<string, string> = {
  ai_unverified: '#FBBF24',
  official: '#4ADE80',
  wiki: '#22D3EE',
  media: '#3B82F6',
  community: '#A78BFA',
};

export function TagsCloudPanel({ gameId, gameName, onGo }: Props) {
  const [rows, setRows] = useState<GuideRow[]>([]);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [sel, setSel] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    try {
      const g = await invoke<GuideRow[]>('list_guides', {
        gameId,
        category: null,
        sourceType: null,
        confidence: null,
        keyword: null,
      });
      setRows(g ?? []);
    } catch (e) {
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  }, [gameId]);

  useEffect(() => {
    void load();
  }, [load]);

  const cloud = useMemo<TagCount[]>(() => {
    const m = new Map<string, number>();
    for (const r of rows) {
      for (const t of (r.tags || '')
        .split(',')
        .map((s) => s.trim())
        .filter(Boolean)) {
        m.set(t, (m.get(t) ?? 0) + 1);
      }
    }
    return [...m.entries()]
      .map(([tag, count]) => ({ tag, count }))
      .sort((a, b) => b.count - a.count);
  }, [rows]);

  const maxCount = cloud.length ? Math.max(...cloud.map((c) => c.count)) : 1;
  const filtered = useMemo(
    () =>
      sel
        ? rows.filter((r) =>
            (r.tags || '')
              .split(',')
              .map((s) => s.trim())
              .includes(sel),
          )
        : [],
    [rows, sel],
  );

  if (loading) return <div className="ui-card"><Skeleton rows={6} /></div>;
  if (err) return <div className="ui-card"><Note kind="bad">{err}</Note></div>;

  return (
    <div className="ui-card">
      <SectionTitle sub="攻略标签云：点击标签筛选对应攻略；标签越多字号越大">
        标签云{gameName ? ` · ${gameName}` : ''}
      </SectionTitle>

      {cloud.length === 0 ? (
        <Empty
          icon="🏷"
          title="暂无标签"
          desc="在攻略库为条目打上标签（逗号分隔）后，这里会出现标签云"
        />
      ) : (
        <div className="tc-cloud">
          {cloud.map((c) => {
            const lvl = Math.min(3, Math.floor((c.count / maxCount) * 4));
            const active = sel === c.tag;
            return (
              <button
                key={c.tag}
                type="button"
                className={`tc-tag tc-sz-${lvl}${active ? ' tc-active' : ''}`}
                onClick={() => setSel(active ? null : c.tag)}
                title={`${c.tag} · ${c.count} 条`}
              >
                {c.tag}
                <sup>{c.count}</sup>
              </button>
            );
          })}
        </div>
      )}

      {sel && (
        <div className="tc-result">
          <div className="tc-result-head">
            <span>
              标签「{sel}」下的攻略（{filtered.length}）
            </span>
            <button type="button" className="tc-clear" onClick={() => setSel(null)}>
              清除
            </button>
          </div>
          {filtered.length === 0 ? (
            <Empty
              icon="🔍"
              title="没有匹配当前筛选的攻略"
              desc="点上方标签里的「全部」看所有已收录内容。若这里确实很空，说明该游戏/分类的攻略还没收录 —— 自己去游戏里问一遍再补进来比抄别人的准。"
            />
          ) : (
            <ul className="tc-list">
              {filtered.map((r) => (
                <li key={r.id} className="tc-item">
                  <div className="tc-item-top">
                    <span className="tc-title">{r.title}</span>
                    <Tag color={SRC_COLOR[r.source_type]}>{r.confidence}</Tag>
                  </div>
                  {r.summary && <div className="tc-summary">{r.summary}</div>}
                  <div className="tc-meta">
                    <span>{r.source_label}</span>
                    {onGo && (
                      <button type="button" className="tc-link" onClick={() => onGo('glib')}>
                        去攻略库 →
                      </button>
                    )}
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      <Note kind="info">标签来自攻略库（逗号分隔）。本面板只读聚合，不修改任何数据。</Note>
    </div>
  );
}
