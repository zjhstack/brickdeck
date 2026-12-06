// 《诛仙世界》授权码快捷区
// ══════════════════════════════════════════════════════════════
// ★ 需求来源：诛仙世界每换一个角色都要重填一次授权码，
//   而用户有 4 个账号 —— 反复手抄又慢又容易错。
//   这里把 4 个授权码存好，用的时候一键复制。
//
// ★ 只对《诛仙世界》显示：gameCode !== 'zsx' 时整个组件返回 null，
//   其他游戏不会看到这块界面，也不会有任何相关数据流动。
//
// ★ 关于安全（必须知道）：
//   存储位置是 %LOCALAPPDATA%\BrickDeck\secrets.json，**明文**（用户明确选择）。
//   这意味着：任何能读你磁盘的程序都能拿到这 4 个码。
//   因此本组件做了三件事把风险压小：
//     1. 默认只显示掩码（前 4 后 4），不显示原文；
//     2. 看原文 / 复制必须由你主动点按钮（走单独的 authcode_reveal 接口）；
//     3. 界面上明确告知存储位置与风险，不藏着。
//   这些码不会被写进日志、不会进备份、不会被发给任何 AI 模型。
//
// ★ 账号名（v2.16.0 新增，修「账号输入框点不动」）：
//   每个槽位可以填一个账号名/角色名，用来对上号。
//   它跟授权码存在同一个文件里（zsx_auth_labels），但**性质完全不同**：
//   账号名不是凭证 —— 不打码、不进掩码规则、不参与任何鉴权。
//   之所以不放进数据库：清了码却留下名字会产生"对不上号"的悬空状态，
//   而且名字属于个人信息，放独立文件里备份/导出天然不会带走。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { useLatestAsync } from '../../design/useLatestAsync';
import { toast } from '../../design/toast';
import { Btn } from '../../design/ui';

interface SlotView {
  slot: number;
  /** ★ 用户自己填的账号名/角色名；未填为空串。不是凭证，不打码。 */
  label: string;
  filled: boolean;
  masked: string;
  length: number;
}

export function AuthCodeBar({ gameCode }: { gameCode: string }) {
  const [slots, setSlots] = useState<SlotView[]>([]);
  const [open, setOpen] = useState(false);
  const [drafts, setDrafts] = useState<Record<number, string>>({});
  /** 账号名输入框的本地草稿；回车/失焦时提交 */
  const [labels, setLabels] = useState<Record<number, string>>({});
  const [busy, setBusy] = useState<number | null>(null);
  const [revealed, setRevealed] = useState<Record<number, string>>({});
  const run = useLatestAsync();

  const load = useCallback(async () => {
    await run(() => invoke<SlotView[]>('authcode_slots'), setSlots);
  }, [run]);

  useEffect(() => {
    if (gameCode === 'zsx') void load();
  }, [gameCode, load]);

  // ★ 非诛仙世界：整块不渲染
  if (gameCode !== 'zsx') return null;

  const filledCount = slots.filter((s) => s.filled).length;

  const save = async (slot: number) => {
    const code = (drafts[slot] ?? '').trim();
    if (!code) {
      toast.warn('授权码不能为空（要清空请用右侧「清除」）');
      return;
    }
    setBusy(slot);
    try {
      const next = await invoke<SlotView[]>('authcode_set', { req: { slot, code } });
      setSlots(next);
      setDrafts((d) => ({ ...d, [slot]: '' }));
      setRevealed((r) => ({ ...r, [slot]: '' }));
      toast.ok(`账号 ${slot} 授权码已保存`);
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(null);
  };

  const clear = async (slot: number) => {
    setBusy(slot);
    try {
      const next = await invoke<SlotView[]>('authcode_clear', { slot });
      setSlots(next);
      setRevealed((r) => ({ ...r, [slot]: '' }));
      setLabels((d) => ({ ...d, [slot]: '' }));
      toast.ok(`账号 ${slot} 已清除`);
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(null);
  };

  /**
   * 清空全部槽位（授权码 + 账号名一起清）。
   *
   * ★ 为什么要有这个按钮：换号 / 换绑时逐个点「清除」要 4 次点击 + 4 次写入磁盘，
   *   而后端早就提供了 `authcode_clear_all` 一次做完这件事 —— 只是界面从没调过它。
   *   一个"写了但没人调"的命令，等于没写（本项目最典型的一类缺陷）。
   *
   * ★ 为什么必须二次确认：这是**破坏性**操作，且清掉的是明文凭证 ——
   *   用户手抄一遍要重新去游戏里翻，代价很高。参照 BackupPanel / SettingsPanel
   *   的做法，用原生 confirm 拦住。
   *
   * ★ 为什么连账号名也一起清：后端 clear_all 就是这么实现的（它同时 clear 两个 map）。
   *   留着名字而码没了，界面上会剩下一排"有名字 / 未填写"的悬空槽位，
   *   用户反而更困惑。文案里已明确告知会一起清。
   */
  const clearAll = async () => {
    const n = slots.filter((s) => s.filled).length;
    if (n === 0) return;
    if (
      !confirm(
        `会把 ${slots.length} 个槽位里的授权码和账号名全部清除，且不可撤销（没有备份）。\n\n` +
          `这个动作只在"换号 / 换绑"时才需要。确定要清空吗？`,
      )
    ) {
      return;
    }
    setBusy(-1); // -1 = 全部清除进行中（单个槽位是 1..4，不会撞号）
    try {
      const next = await invoke<SlotView[]>('authcode_clear_all');
      setSlots(next);
      setRevealed({});
      setDrafts({});
      setLabels({});
      toast.ok(`已清空全部 ${slots.length} 个槽位`);
    } catch (e) {
      toast.err(String(e));
    }
    setBusy(null);
  };

  /**
   * 保存账号名。
   *
   * ★ 与授权码分开保存：改名不该被迫重贴一遍授权码，
   *   所以后端也是一个独立命令（athcode_set_label）。
   * ★ 值没变就**不发请求** —— 失焦即提交的模式下，
   *   每次点开再点走都会白写一次磁盘。
   */
  const saveLabel = async (slot: number, raw: string) => {
    const cur = slots.find((s) => s.slot === slot);
    const next = raw.trim();
    if ((cur?.label ?? '') === next) return;
    try {
      const list = await invoke<SlotView[]>('authcode_set_label', {
        req: { slot, label: next },
      });
      setSlots(list);
      // 以后端规整后的值为准（它做了去空白 + 截断），避免本地草稿与磁盘不一致
      const saved = list.find((s) => s.slot === slot);
      setLabels((d) => ({ ...d, [slot]: saved?.label ?? '' }));
      toast.ok(
        saved?.label ? `账号 ${slot} 已命名为「${saved.label}」` : `账号 ${slot} 的名称已清空`,
      );
    } catch (e) {
      toast.err(String(e));
      // 失败就把草稿拉回磁盘上的值，不留下"看起来改了其实没存"的假象
      setLabels((d) => ({ ...d, [slot]: cur?.label ?? '' }));
    }
  };

  /** 复制：走 reveal 拿原文 → 写剪贴板 → 立刻从内存里清掉，不长期持有明文 */
  const copy = async (slot: number) => {
    setBusy(slot);
    try {
      const code = await invoke<string>('authcode_reveal', { slot });
      if (!code) {
        toast.warn(`账号 ${slot} 还没填授权码`);
      } else {
        await navigator.clipboard.writeText(code);
        toast.ok(`账号 ${slot} 授权码已复制到剪贴板`);
      }
    } catch {
      toast.err('复制失败：系统剪贴板不可用');
    }
    setBusy(null);
  };

  /** 显示/隐藏：只在用户点了之后才去取原文 */
  const toggleReveal = async (slot: number) => {
    if (revealed[slot]) {
      setRevealed((r) => ({ ...r, [slot]: '' }));
      return;
    }
    try {
      const code = await invoke<string>('authcode_reveal', { slot });
      setRevealed((r) => ({ ...r, [slot]: code }));
    } catch (e) {
      toast.err(String(e));
    }
  };

  return (
    <div className={open ? 'ac-bar open' : 'ac-bar'}>
      <div className="ac-hd">
        <span className="ac-dot" aria-hidden="true">◈</span>
        <b className="ac-title">诛仙世界 · 账号授权码</b>
        <span className="ac-prog">
          {/* ★ v4.0.0：原来是写死的 `/4`。槽位数是后端 ipc::authcode::SLOTS 决定的，
              写死之后一改槽位数这里就会说错话（而且不会报错）。改成按实际返回的长度算。 */}
          已填 <b>{filledCount}</b>/{slots.length}
        </span>
        {!open && (
          <span className="ac-hint">每次选角色都要重填，这里存好可一键复制</span>
        )}
        {open && (
          <span className="ac-hint">
            先给每个槽填上账号名对上号，再贴授权码
          </span>
        )}
        <button className="ac-toggle" type="button" onClick={() => setOpen((v) => !v)}>
          {open ? '收起 ▴' : '展开 ▾'}
        </button>
        {/* ★ 接上孤儿命令 authcode_clear_all。
            只在展开后、且确实有已填的槽位时才出现 —— 空的时候给一个"清空全部"按钮
            只会让人误以为它会清掉别的东西（其它游戏的数据？密钥存储设置？）。 */}
        {open && filledCount > 0 && (
          <button
            className="ac-clear-all"
            type="button"
            disabled={busy !== null}
            onClick={() => void clearAll()}
            title={`清除全部 ${slots.length} 个槽位的授权码与账号名（不可撤销）`}
          >
            全部清除
          </button>
        )}
      </div>

      {open && (
        <>
          <div className="ac-warn">
            ⚠ 这 {slots.length} 个授权码以<b>明文</b>保存在
            <code>%LOCALAPPDATA%\BrickDeck\secrets.json</code>。
            任何能读你磁盘的程序都能拿到它们 —— 这是你在「密钥存储方式」里选择的方案。
            本工具不会把它写进日志、不放进备份、也绝不会发送给任何 AI。
            若想改成加密存储，告诉我一声即可。
          </div>

          <div className="ac-grid">
            {slots.map((s) => (
              <div key={s.slot} className={s.filled ? 'ac-slot on' : 'ac-slot'}>
                <div className="ac-slot-hd">
                  <span className="ac-slot-n">账号 {s.slot}</span>
                  {/* ★ 账号名输入框 —— 必须可编辑。
                      此前这里是个不可点击的 <span>，4 个槽全叫「账号 1..4」，
                      用户分不清哪个码对应哪个号，只能靠记忆。
                      注意：这不是凭证，所以用普通文本框、不打码、不遮。 */}
                  <input
                    className="ac-name"
                    type="text"
                    maxLength={24}
                    value={labels[s.slot] ?? s.label}
                    placeholder="账号名 / 角色名"
                    title="给这个槽起个名字，方便对上号（可留空）"
                    onChange={(e) => setLabels((d) => ({ ...d, [s.slot]: e.target.value }))}
                    onBlur={(e) => void saveLabel(s.slot, e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') e.currentTarget.blur();
                      if (e.key === 'Escape') {
                        setLabels((d) => ({ ...d, [s.slot]: s.label }));
                        e.currentTarget.blur();
                      }
                    }}
                  />
                  {s.filled ? (
                    <span className="ac-slot-ok" title={`长度 ${s.length} 字符`}>已保存</span>
                  ) : (
                    <span className="ac-slot-no">未填写</span>
                  )}
                </div>

                <div className="ac-slot-cur">
                  {s.filled ? (
                    <>
                      <code className="ac-code">{revealed[s.slot] || s.masked}</code>
                      <button
                        className="ac-mini"
                        type="button"
                        onClick={() => void toggleReveal(s.slot)}
                        title={revealed[s.slot] ? '隐藏原文' : '显示原文'}
                      >
                        {revealed[s.slot] ? '隐藏' : '显示'}
                      </button>
                    </>
                  ) : (
                    <span className="ac-none">还没有填</span>
                  )}
                </div>

                <div className="ac-slot-in">
                  <input
                    type="password"
                    className="ac-input"
                    placeholder={s.filled ? '粘贴新码可覆盖' : '粘贴授权码'}
                    value={drafts[s.slot] ?? ''}
                    onChange={(e) => setDrafts((d) => ({ ...d, [s.slot]: e.target.value }))}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void save(s.slot);
                    }}
                  />
                  <Btn kind="primary" disabled={busy === s.slot} onClick={() => void save(s.slot)}>
                    保存
                  </Btn>
                </div>

                <div className="ac-slot-ops">
                  <Btn
                    kind="ghost"
                    disabled={!s.filled || busy === s.slot}
                    onClick={() => void copy(s.slot)}
                    title="复制到剪贴板，切角色时直接粘贴"
                  >
                    复制
                  </Btn>
                  <Btn kind="ghost" disabled={!s.filled || busy === s.slot} onClick={() => void clear(s.slot)}>
                    清除
                  </Btn>
                </div>
              </div>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
