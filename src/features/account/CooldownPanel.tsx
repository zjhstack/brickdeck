// 角色冷却 / 次数追踪
//
// ★ 为什么需要这个页面：
//   「日程排班」告诉你**该做什么**（按模板和周期排）
//   本页告诉你**现在能做什么**（这个号疲劳用完没、周本还剩几次）
//   对 106 个角色来说，这才是每天开电脑第一眼要看的东西。
//
// ★ 一个刻意的设计：不自动重置。
//   各游戏重置时间并不固定（冒险岛 9/10 周三、9/15 周二、9/16 周三都停过机，
//   DNF 周本历史上分过周一/二/四/六）。自动重置会在错误的时间点清零，
//   让你以为"还能刷"——那比不显示更糟。
//   所以：**你看到重置发生了，自己点一下**。
//
// ⚠️ 本页只做台账，不读游戏进程、不读内存、不探测客户端（红线 R1/R3）。

import { useCallback, useEffect, useMemo, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Bar, Btn, Card, Empty, Modal, Note, SectionTitle, Stat, Tag } from '../../design/ui';
import { C, fmt } from '../../design/tokens';
import { toast } from '../../design/toast';

type Cd = {
  id: number;
  character_id: number;
  character_name: string;
  account_label: string;
  kind: string;
  label: string;
  limit_total: number | null;
  used: number;
  reset_at: number | null;
  note: string | null;
  remaining: number | null;
  exhausted: boolean;
  reset_in_ms: number | null;
};

type Char = { id: number; name: string; account_id: number; account_label?: string };

const KIND_LABEL: Record<string, string> = {
  fatigue: '疲劳',
  daily: '每日',
  weekly: '每周',
  monthly: '每月',
  custom: '自定义',
};

const KIND_COLOR: Record<string, string> = {
  fatigue: C.orange,
  daily: C.cyan,
  weekly: C.purple,
  monthly: C.blue,
  custom: C.dim,
};

/** 毫秒 → "3 天 4 小时" */
function fmtLeft(ms: number): string {
  const m = Math.floor(ms / 60000);
  if (m < 60) return `${m} 分钟`;
  const h = Math.floor(m / 60);
  if (h < 24) return `${h} 小时 ${m % 60} 分`;
  const d = Math.floor(h / 24);
  return `${d} 天 ${h % 24} 小时`;
}

export function CooldownPanel({ accountId }: { accountId: number }) {
  const [all, setAll] = useState<Cd[]>([]);
  const [chars, setChars] = useState<Char[]>([]);
  const [loading, setLoading] = useState(true);
  const [onlyActive, setOnlyActive] = useState(false);
  const [kw, setKw] = useState('');
  const [editing, setEditing] = useState<Cd | null>(null);
  const [form, setForm] = useState({
    character_id: 0,
    kind: 'daily',
    label: '',
    limit_total: '',
    used: '',
    note: '',
  });
  const [showAdd, setShowAdd] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setAll(await invoke<Cd[]>('list_cooldowns', { characterId: 0, onlyActive: false }));
    } catch (e) {
      toast.err(String(e));
    }
    try {
      setChars(await invoke<Char[]>('list_characters', { accountId: 0 }));
    } catch { /* 忽略 */ }
    setLoading(false);
  }, []);

  useEffect(() => { load(); }, [load]);

  const filtered = useMemo(() => {
    let arr = all;
    if (accountId > 0) {
      // 只留当前账号下的角色
      const ids = new Set(chars.filter((c) => c.account_id === accountId).map((c) => c.id));
      arr = arr.filter((x) => ids.has(x.character_id));
    }
    if (onlyActive) arr = arr.filter((x) => !x.exhausted);
    if (kw.trim()) {
      const k = kw.trim().toLowerCase();
      arr = arr.filter(
        (x) =>
          x.character_name.toLowerCase().includes(k) ||
          x.label.toLowerCase().includes(k) ||
          x.account_label.toLowerCase().includes(k),
      );
    }
    return arr;
  }, [all, chars, accountId, onlyActive, kw]);

  // 按角色分组
  const grouped = useMemo(() => {
    const m = new Map<number, { name: string; acct: string; items: Cd[] }>();
    for (const x of filtered) {
      if (!m.has(x.character_id)) {
        m.set(x.character_id, { name: x.character_name, acct: x.account_label, items: [] });
      }
      m.get(x.character_id)!.items.push(x);
    }
    return [...m.entries()].sort((a, b) => a[1].name.localeCompare(b[1].name, 'zh'));
  }, [filtered]);

  const totalItems = filtered.length;
  const exhaustedN = filtered.filter((x) => x.exhausted).length;
  const soonN = filtered.filter((x) => x.reset_in_ms !== null && x.reset_in_ms < 6 * 3600000).length;

  const save = async () => {
    if (!form.label.trim()) { toast.warn('名称不能为空'); return; }
    try {
      await invoke('upsert_cooldown', {
        req: {
          id: editing?.id ?? null,
          character_id: form.character_id,
          kind: form.kind,
          label: form.label.trim(),
          limit_total: form.limit_total.trim() ? Number(form.limit_total) : null,
          used: form.used.trim() ? Number(form.used) : 0,
          reset_at: editing?.reset_at ?? null,
          note: form.note.trim() || null,
        },
      });
      toast.ok(editing ? '已更新' : '已添加');
      setShowAdd(false);
      setEditing(null);
      setForm({ character_id: 0, kind: 'daily', label: '', limit_total: '', used: '', note: '' });
      load();
    } catch (e) { toast.err(String(e)); }
  };

  const bump = async (id: number, delta: number) => {
    try {
      await invoke('bump_cooldown', { id, delta });
      load();
    } catch (e) { toast.err(String(e)); }
  };

  const del = async (id: number) => {
    try {
      await invoke('delete_cooldown', { id });
      toast.ok('已删除');
      load();
    } catch (e) { toast.err(String(e)); }
  };

  const resetOne = async (cid: number) => {
    try {
      const n = await invoke<number>('reset_cooldowns', { characterId: cid });
      toast.ok(`已重置 ${n} 项`);
      load();
    } catch (e) { toast.err(String(e)); }
  };

  const openAdd = (cid?: number) => {
    setEditing(null);
    setForm({
      character_id: cid ?? (chars[0]?.id ?? 0),
      kind: 'daily',
      label: '',
      limit_total: '',
      used: '0',
      note: '',
    });
    setShowAdd(true);
  };

  const openEdit = (x: Cd) => {
    setEditing(x);
    setForm({
      character_id: x.character_id,
      kind: x.kind,
      label: x.label,
      limit_total: x.limit_total === null ? '' : String(x.limit_total),
      used: String(x.used),
      note: x.note ?? '',
    });
    setShowAdd(true);
  };

  if (loading) {
    return (
      <div className="tb-wrap">
        <SectionTitle>角色冷却</SectionTitle>
        <div className="tb-loading" role="status">加载中…</div>
      </div>
    );
  }

  return (
    <div className="tb-wrap">
      <SectionTitle
        sub="排班告诉你「该做什么」，这里告诉你「现在能做什么」"
        right={
          <>
            <Btn onClick={() => setOnlyActive((v) => !v)} kind={onlyActive ? 'primary' : 'plain'}>
              {onlyActive ? '✓ 只看未用完' : '只看未用完'}
            </Btn>
            <Btn onClick={() => openAdd()} kind="primary">＋ 新增</Btn>
            <Btn onClick={load}>刷新</Btn>
          </>
        }
      >
        角色冷却 / 次数追踪
      </SectionTitle>

      <div className="tr-stats">
        <Stat label="追踪项" value={fmt(totalItems)} />
        <Stat label="已用完" value={fmt(exhaustedN)} color={exhaustedN > 0 ? C.orange : undefined} />
        <Stat label="6小时内重置" value={fmt(soonN)} color={soonN > 0 ? C.cyan : undefined} />
        <Stat label="涉及角色" value={fmt(grouped.length)} />
      </div>

      <Note kind="warn">
        <b>不做自动重置</b> —— 各游戏重置时间并不固定（冒险岛 9/10 周三、9/15 周二、9/16 周三都停过机；
        DNF 周本历史上分过周一/二/四/六）。自动清零会在错误的时间点让你以为"还能刷"，
        那比不显示更糟。你看到重置发生了，自己点「重置」。
      </Note>

      <div className="cdl-filter">
        <input
          className="tb-in"
          placeholder="搜角色名 / 冷却名…"
          value={kw}
          onChange={(e) => setKw(e.target.value)}
        />
        {kw && <Btn onClick={() => setKw('')} kind="ghost">清除</Btn>}
      </div>

      {grouped.length === 0 ? (
        <Empty
          icon="⏳"
          title={all.length === 0 ? '还没有追踪任何冷却' : '当前筛选下没有匹配项'}
          desc={
            all.length === 0
              ? '点「＋ 新增」给角色加一条。比如 DNF 的疲劳值（上限 156）、周本次数（上限 3）。加了之后这里会显示剩余多少、多久重置。'
              : '换个关键词，或关掉「只看未用完」。'
          }
          action={<Btn kind="primary" onClick={() => openAdd()}>＋ 新增</Btn>}
        />
      ) : (
        grouped.map(([cid, g]) => (
          <Card key={cid}>
            <div className="cdl-hd">
              <span className="cdl-name">{g.name}</span>
              <span className="cdl-acct">{g.acct}</span>
              <div className="cdl-hd-r">
                <Btn onClick={() => openAdd(cid)}>+ 加一条</Btn>
                <Btn
                  onClick={() => resetOne(cid)}
                  title="把这个角色所有冷却的已用数清零"
                >
                  重置
                </Btn>
              </div>
            </div>

            <div className="cdl-list">
              {g.items.map((x) => {
                const pct = x.limit_total
                  ? Math.min(100, (x.used / x.limit_total) * 100)
                  : 0;
                const col = KIND_COLOR[x.kind] || C.dim;
                return (
                  <div key={x.id} className={x.exhausted ? 'cdl-item done' : 'cdl-item'}>
                    <div className="cdl-top">
                      <Tag color={col}>{KIND_LABEL[x.kind] || x.kind}</Tag>
                      <span className="cdl-label">{x.label}</span>
                      <span className="cdl-num">
                        {x.limit_total !== null ? (
                          <>
                            <b style={{ color: x.exhausted ? C.red : '#fff' }}>
                              {x.remaining}
                            </b>
                            <span className="cdl-slash">/ {x.limit_total}</span>
                          </>
                        ) : (
                          <b>已用 {x.used}</b>
                        )}
                      </span>
                    </div>

                    {x.limit_total !== null && (
                      <div className="cdl-bar">
                        <Bar
                          value={x.used}
                          max={x.limit_total}
                          color={x.exhausted ? C.red : pct >= 80 ? C.orange : col}
                          h={5}
                        />
                      </div>
                    )}

                    <div className="cdl-meta">
                      {x.exhausted && <span className="cdl-bad">已用完</span>}
                      {x.reset_in_ms !== null ? (
                        <span className="cdl-left">
                          {fmtLeft(x.reset_in_ms)}后重置
                        </span>
                      ) : x.reset_at ? (
                        <span className="cdl-left dim">已过重置时间</span>
                      ) : (
                        <span className="cdl-left dim">未设重置</span>
                      )}
                      {x.note && <span className="cdl-note">{x.note}</span>}
                    </div>

                    <div className="cdl-ops">
                      <button className="cdl-op" onClick={() => bump(x.id, 1)} title="消耗 1 次">+1</button>
                      <button className="cdl-op" onClick={() => bump(x.id, -1)} title="撤销 1 次">−1</button>
                      <button className="cdl-op" onClick={() => openEdit(x)}>编辑</button>
                      <button className="cdl-op danger" onClick={() => del(x.id)}>删除</button>
                    </div>
                  </div>
                );
              })}
            </div>
          </Card>
        ))
      )}

      {showAdd && (
        <Modal
          title={editing ? '编辑冷却项' : '新增冷却项'}
          onClose={() => { setShowAdd(false); setEditing(null); }}
          width={480}
          footer={
            <>
              <Btn onClick={() => { setShowAdd(false); setEditing(null); }}>取消</Btn>
              <Btn kind="primary" onClick={save}>保存</Btn>
            </>
          }
        >
          <div className="qa">
            <label className="qa-row">
              <span className="qa-l">角色</span>
              <select
                className="tb-in"
                value={form.character_id}
                onChange={(e) => setForm({ ...form, character_id: Number(e.target.value) })}
              >
                {chars.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.account_label ? `${c.account_label} · ` : ''}{c.name}
                  </option>
                ))}
              </select>
            </label>

            <label className="qa-row">
              <span className="qa-l">类型</span>
              <select
                className="tb-in"
                value={form.kind}
                onChange={(e) => setForm({ ...form, kind: e.target.value })}
              >
                {Object.entries(KIND_LABEL).map(([k, v]) => (
                  <option key={k} value={k}>{v}</option>
                ))}
              </select>
            </label>

            <label className="qa-row">
              <span className="qa-l">名称</span>
              <input
                className="tb-in"
                placeholder="如：疲劳值 / 周本次数 / 每日委托"
                value={form.label}
                onChange={(e) => setForm({ ...form, label: e.target.value })}
                autoFocus
              />
            </label>

            <div className="qa-grid">
              <label className="qa-row">
                <span className="qa-l">上限</span>
                <input
                  className="tb-in"
                  placeholder="留空=不限"
                  value={form.limit_total}
                  onChange={(e) => setForm({ ...form, limit_total: e.target.value })}
                  inputMode="numeric"
                />
              </label>
              <label className="qa-row">
                <span className="qa-l">已用</span>
                <input
                  className="tb-in"
                  placeholder="0"
                  value={form.used}
                  onChange={(e) => setForm({ ...form, used: e.target.value })}
                  inputMode="numeric"
                />
              </label>
            </div>

            <label className="qa-row">
              <span className="qa-l">备注</span>
              <input
                className="tb-in"
                placeholder="如：周三 6:00 重置（待核实）"
                value={form.note}
                onChange={(e) => setForm({ ...form, note: e.target.value })}
              />
            </label>

            <div className="qa-foot">
              重置时间先不填也行 —— 界面会显示「未设重置」。
              等你在游戏里确认了实际重置点，再来编辑填时间。
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
