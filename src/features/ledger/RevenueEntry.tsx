// v4.20.0 收益录入闭环 —— 账本里的「收益补录」卡片
//
// ★ 这是把"收益录入"做成一等公民的入口：
//   - 选账号 + 选日期（支持补录历史日期，不止今天）+ 填金额 → 写入 account_health_daily。
//   - 「从场次汇总」按钮：把该账号当天已计时的场次收益（play_sessions.revenue_cents）
//     重新拉回唯一真源，无需改动手工录入部分。
//
// 无论用哪种方式录入，ROI / 账本 / 净收益 / 趋势 四个面板都只读 account_health_daily.revenue_cents，
// 所以录入后这些面板会立刻出数 —— 这就是"闭环"。
import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { fmtLocalDate } from '../../design/tokens';
import { toast } from '../../design/toast';
// ★ v4.48.0：读取失败要与「真的没账号」分开
import { LoadFailed, SectionTitle } from '../../design/ui';
// ★ v4.67.0：按「数量 × 单价」录入（第四路收益通道，所有游戏通用）
import { QtyEarningCard } from './QtyEarningCard';

interface Acct {
  id: number;
  label: string;
  game_id: number;
}

interface Props {
  gameId: number;
}

export function RevenueEntry({ gameId }: Props) {
  const [accounts, setAccounts] = useState<Acct[]>([]);
  // ★ v4.48.0：list_accounts 失败 ≠ 该游戏下没有账号
  const [err, setErr] = useState<string | null>(null);
  const [accountId, setAccountId] = useState<number>(0);
  const [date, setDate] = useState(fmtLocalDate());
  const [amount, setAmount] = useState('');
  const [busy, setBusy] = useState(false);
  // ★ v4.48.0：失败后可原地重试（本组件没有 loading 状态，用 key 触发 effect 重跑）
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        setErr(null);
        const all = await invoke<Acct[]>('list_accounts');
        const mine = all.filter((a) => a.game_id === gameId);
        if (alive) {
          setAccounts(mine);
          // 默认选中第一个；切换游戏时若当前选择不属于本游戏则重置
          setAccountId((cur) => (cur && mine.some((a) => a.id === cur) ? cur : (mine[0]?.id ?? 0)));
        }
      } catch (e) {
        // ★ v4.48.0：原来 `catch { setAccounts([]) }` —— list_accounts 失败被显示成
        //   「该游戏下还没有账号」，用户会去建账号，而问题根本不在那里。
        if (alive) setErr(String(e));
      }
    })();
    return () => {
      alive = false;
    };
  }, [gameId, reloadKey]);

  const cents = amount.trim() ? Math.round(Number(amount) * 100) : NaN;

  const saveManual = async () => {
    if (!accountId || !date.trim()) {
      toast.err('先选账号和日期');
      return;
    }
    if (!amount.trim() || !Number.isFinite(cents) || cents < 0) {
      toast.err('金额要填合法数字（元）');
      return;
    }
    setBusy(true);
    try {
      // ★ 明确"覆盖"：update_health 是整行 upsert，不是累加。
      //   这里传的 revenue_cents 是「手工录入」部分，后端会把它和当天场次收益相加。
      await invoke('update_health', {
        req: {
          account_id: accountId,
          date,
          revenue_cents: cents,
          active_minutes: null,
          tasks_done: null,
          tasks_total: null,
          quota_used: null,
          quota_limit: null,
        },
      });
      toast.ok(`已写入 ${date} 收益 ¥${(cents / 100).toFixed(2)}`);
      setAmount('');
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(false);
  };

  const pullFromSessions = async () => {
    if (!accountId || !date.trim()) {
      toast.err('先选账号和日期');
      return;
    }
    setBusy(true);
    try {
      // 纯重算：把该账号当天的场次收益汇总进唯一真源，不动手工录入部分。
      await invoke('reconcile_revenue', { accountId, date });
      toast.ok(`已按 ${date} 的场次收益重新汇总`);
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(false);
  };

  // ★ v4.48.0：读取失败时可重试；原来失败会显示成「该游戏下还没有账号」，
  //   用户会去建账号，而问题根本不在那里。
  if (err) {
    return (
      <div className="ui-card">
        <LoadFailed what="账号列表" err={err} onRetry={() => setReloadKey((k) => k + 1)} />
      </div>
    );
  }

  if (accounts.length === 0) {
    return (
      <div className="ui-card">
        <SectionTitle sub="补录任意日期的账号收益，或按场次汇总">收益补录</SectionTitle>
        <div className="re-note">该游戏下还没有账号，先在「账号健康」里加一个。</div>
      </div>
    );
  }

  return (
    <div className="ui-card">
      <SectionTitle sub="补录任意日期的账号收益，或按场次汇总">收益补录</SectionTitle>

      <div className="re-row">
        <label className="re-f">
          <span className="re-l">账号</span>
          <select className="re-sel" value={accountId} onChange={(e) => setAccountId(Number(e.target.value))}>
            {accounts.map((a) => (
              <option key={a.id} value={a.id}>{a.label}</option>
            ))}
          </select>
        </label>
        <label className="re-f">
          <span className="re-l">日期</span>
          <input className="re-dt" type="date" value={date} onChange={(e) => setDate(e.target.value)} />
        </label>
        <label className="re-f">
          <span className="re-l">收益（元）</span>
          <input
            className="re-in"
            value={amount}
            placeholder="120.5"
            inputMode="decimal"
            onChange={(e) => setAmount(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && saveManual()}
          />
        </label>
      </div>

      <div className="re-actions">
        <button className="roi-pbtn roi-on" disabled={busy} onClick={saveManual}>写入收益</button>
        <button className="roi-pbtn" disabled={busy} onClick={pullFromSessions}>从场次汇总</button>
        {Number.isFinite(cents) && cents >= 0 && amount.trim() && (
          <span className="re-prev">将记 ¥{(cents / 100).toFixed(2)}（覆盖该日手工录入，不与场次收益冲突）</span>
        )}
      </div>

      <div className="re-note">
        写入后，ROI / 账本 / 净收益 / 趋势 四个面板会立刻反映这笔收益。「从场次汇总」会把已计时的
        场次收益（结算页补录的）重新拉回，无需改手动填的数。
      </div>

      {/* ★ v4.67.0：数量 × 单价录入 —— 与上面「手工填金额」并列，互不覆盖 */}
      <QtyEarningCard gameId={gameId} />
    </div>
  );
}
