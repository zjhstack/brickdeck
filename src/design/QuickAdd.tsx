// 快速补记（Ctrl+Q）—— 不用切页签就能记一笔
//
// ★ 为什么需要它：
//   想记"今天这个号赚了多少"，原本要切到「账号健康」→ 找账号 → 找输入框。
//   3 次跳转。快速补记把它压成 1 次浮层。
//
// ★ 刻意限制范围：
//   只做**手动补记今日数据**（update_health），不做任务完成。
//   因为 record_completion 需要模板/预填等一整套参数，
//   塞进快速浮层会让界面变复杂，反而不好用。
//   记任务完成请去「任务看板」——那里本来就有预填。

import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, Modal } from './ui';
import { fmtDur } from './tokens';
import { toast } from './toast';
import { finiteIn, intIn } from './validate';
import { errText } from './feedback';

type Acct = { id: number; label: string; game_id: number; game_name?: string };

export function QuickAdd({
  onClose,
  accountId,
  onPick,
}: {
  onClose: () => void;
  accountId: number;
  onPick?: (gid: number, aid: number) => void;
}) {
  const [accounts, setAccounts] = useState<Acct[]>([]);
  const [aid, setAid] = useState(accountId);
  const [revenue, setRevenue] = useState('');   // 元
  const [minutes, setMinutes] = useState('');   // 分钟
  const [done, setDone] = useState('');
  const [total, setTotal] = useState('');
  const [saving, setSaving] = useState(false);
  const [msg, setMsg] = useState<{ ok: boolean; t: string } | null>(null);

  useEffect(() => {
    (async () => {
      try {
        const gs = await invoke<{ id: number; name_cn: string }[]>('list_games');
        const as = await invoke<Acct[]>('list_accounts');
        const gm = new Map(gs.map((g) => [g.id, g.name_cn]));
        setAccounts(as.map((a) => ({ ...a, game_name: gm.get(a.game_id) || '' })));
      } catch (e) {
        // ★ v4.158.0：原为静默忽略 —— 账号列表取不到时下拉全空，
        //   用户会以为「还没建账号」。必须给出可见错误与下一步。
        toast.err(`补记所需的账号列表读取失败：${errText(e)}。请稍后重试或到「账号健康」检查。`);
      }
    })();
  }, []);

  const today = () => {
    const d = new Date();
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  };

  const save = async () => {
    if (saving) return;
    setMsg(null);
    // ★ v4.137.0：原先用 parseFloat / parseInt 直接解析输入框 ——
    //   「abc」会变成 NaN、「12abc」会被静默截成 12，写进健康快照后界面还提示「已保存」。
    //   统一走共享校验：非法输入当场拦下，并说清是哪个字段、为什么不行。
    const fail = (reason: string) => {
      setMsg({ ok: false, t: reason });
      toast.warn(reason);
    };
    let cents: number | null = null;
    let mins: number | null = null;
    let doneN: number | null = null;
    let totalN: number | null = null;
    if (revenue.trim()) {
      const r = finiteIn(revenue, -1_000_000_000, 1_000_000_000, '收益（元）');
      if (!r.ok) { fail(r.reason); return; }
      cents = Math.round(r.value * 100);
    }
    if (minutes.trim()) {
      const r = intIn(minutes, 0, 1_000_000, '活跃分钟');
      if (!r.ok) { fail(r.reason); return; }
      mins = r.value;
    }
    if (done.trim()) {
      const r = intIn(done, 0, 1_000_000, '已完成数');
      if (!r.ok) { fail(r.reason); return; }
      doneN = r.value;
    }
    if (total.trim()) {
      const r = intIn(total, 0, 1_000_000, '总任务数');
      if (!r.ok) { fail(r.reason); return; }
      totalN = r.value;
    }
    if (doneN !== null && totalN !== null && doneN > totalN) {
      fail('已完成数不能大于总任务数');
      return;
    }
    setSaving(true);
    try {
      await invoke('update_health', {
        req: {
          account_id: aid,
          date: today(),
          active_minutes: mins,
          tasks_done: doneN,
          tasks_total: totalN,
          revenue_cents: cents,
          quota_used: null,
          quota_limit: null,
        },
      });
      setMsg({ ok: true, t: '已保存' });
      toast.ok('已保存今日数据');
      // 保存后清空，方便连着记下一个账号
      setRevenue(''); setMinutes(''); setDone(''); setTotal('');
    } catch (e: any) {
      setMsg({ ok: false, t: errText(e) });
      toast.err(errText(e));
    }
    setSaving(false);
  };

  const hasAny = revenue.trim() || minutes.trim() || done.trim() || total.trim();

  return (
    <Modal
      title="快速补记 · 今日数据"
      onClose={onClose}
      width={460}
      footer={
        <>
          <Btn onClick={onClose}>关闭</Btn>
          <Btn kind="primary" onClick={save} disabled={saving || !hasAny}>
            {saving ? '保存中…' : '保存'}
          </Btn>
        </>
      }
    >
      <div className="qa">
        <label className="qa-row">
          <span className="qa-l">账号</span>
          <select
            className="tb-in"
            value={aid}
            onChange={(e) => {
              const id = Number(e.target.value);
              setAid(id);
              const a = accounts.find((x) => x.id === id);
              if (a) onPick?.(a.game_id, id);
            }}
          >
            {accounts.map((a) => (
              <option key={a.id} value={a.id}>
                {a.game_name ? `${a.game_name} · ` : ''}{a.label}
              </option>
            ))}
          </select>
        </label>

        <div className="qa-hint">
          只填你知道的字段，留空的不覆盖已有数据。
        </div>

        <div className="qa-grid">
          <label className="qa-row">
            <span className="qa-l">今日收益</span>
            <div className="qa-in-wrap">
              <input
                className="tb-in"
                placeholder="0.00"
                value={revenue}
                onChange={(e) => setRevenue(e.target.value)}
                inputMode="decimal"
                autoFocus
              />
              <span className="qa-unit">元</span>
            </div>
          </label>
          <label className="qa-row">
            <span className="qa-l">投入时长</span>
            <div className="qa-in-wrap">
              <input
                className="tb-in"
                placeholder="0"
                value={minutes}
                onChange={(e) => setMinutes(e.target.value)}
                inputMode="numeric"
              />
              <span className="qa-unit">分钟</span>
            </div>
          </label>
          <label className="qa-row">
            <span className="qa-l">完成任务</span>
            <input
              className="tb-in"
              placeholder="0"
              value={done}
              onChange={(e) => setDone(e.target.value)}
              inputMode="numeric"
            />
          </label>
          <label className="qa-row">
            <span className="qa-l">任务总数</span>
            <input
              className="tb-in"
              placeholder="0"
              value={total}
              onChange={(e) => setTotal(e.target.value)}
              inputMode="numeric"
            />
          </label>
        </div>

        {minutes.trim() && (
          <div className="qa-prev">
            时长 {fmtDur(Number(minutes) || 0)}
            {revenue.trim() && Number(minutes) > 0 && (
              // ★ v4.137.0：预览里还留着一个裸 parseFloat，输「12abc」会显示 ¥12.0/小时，
              //   分钟数为 0 又会显示 ¥Infinity。与保存走同一套校验，算不出就显示「—」。
              <> · 时薪 ¥{(() => {
                const r = finiteIn(revenue, -1_000_000_000, 1_000_000_000, '收益（元）');
                const m = intIn(minutes, 0, 1_000_000, '活跃分钟');
                if (!r.ok || !m.ok) return '—';
                if (m.value <= 0) return '—';
                return (r.value / (m.value / 60)).toFixed(1);
              })()}</>
            )}
          </div>
        )}

        {msg && (
          <div className={msg.ok ? 'qa-msg ok' : 'qa-msg bad'}>
            {msg.ok ? '✓ ' : '✕ '}{msg.t}
          </div>
        )}

        <div className="qa-foot">
          日期固定为今天（{today()}）。
          <b>留空字段不会覆盖</b> —— 只更新你填的。
        </div>
      </div>
    </Modal>
  );
}
