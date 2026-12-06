// T-TASK-04 完成确认与观测回流（自校准核心 UI）
// 依据：docs/11_任务模板数据库与数据溯源机制.md §2.3 / §7
//
// ★ 流程：勾选完成 → 展示自动填入的草稿 → 用户改成真实值 → 回流为观测样本
//   置信度呈现规则（防止误信）：
//     observed  绿·可直接确认（你自己打出来的滚动均值）
//     confirmed 绿·可直接确认（模板里已核实过的固定产出）
//     custom    蓝·可直接确认
//     estimate  黄·需确认
//     stale     灰显·需确认并提示修正
//     unknown   空·禁止自动填入

import { memo, useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from '../../design/toast';

interface FillResult {
  qty: number | null;
  min_qty: number | null;
  max_qty: number | null;
  item_code: string;
  source: string;
  confidence: string;
  sample_size: number | null;
  badge: string | null;
  unit: string | null;
}

interface OutlierCheck {
  is_outlier: boolean;
  method: string | null;
  deviation: number | null;
  reason: string | null;
  hist_median: number | null;
  hist_mean: number | null;
  hist_count: number;
  skipped_due_to_samples: boolean;
  /** ★ v4.1.0：生效的样本门槛，由后端下发（outlier_rules.min_samples）。
   *  前端不许自己写「不足 N 条」—— 真值随游戏配置变。 */
  min_samples: number;
}

interface FeedbackResult {
  new_samples: number;
  outliers: number;
  now_uses_rolling_avg: boolean;
  sample_total: number;
}

const CONF_STYLE: Record<string, { cls: string; label: string; canAutoPost: boolean }> = {
  observed: { cls: 'cf-ok', label: '实测均值', canAutoPost: true },
  confirmed: { cls: 'cf-ok', label: '已核实', canAutoPost: true },
  custom: { cls: 'cf-custom', label: '自定义', canAutoPost: true },
  estimate: { cls: 'cf-warn', label: '估算', canAutoPost: false },
  stale: { cls: 'cf-stale', label: '已过期', canAutoPost: false },
  unknown: { cls: 'cf-unknown', label: '无数据', canAutoPost: false },
};

/**
 * ★ v4.73.3：单行产出录入，抽出来并 memo。
 *
 * 为什么：这个弹窗是「点格子打卡 → 填数字」的落点。旧写法是
 * `fills.map(...)` 整列在父组件里展开，每敲一个数字就 setValues 一次，
 * 于是**所有行**连带偏离提示一起重渲染 —— 产出项多的任务
 * （周常副本动辄 5~10 个物品）在连续快速输入时就是肉眼可见的掉帧。
 *
 * memo 之后：输入只重渲染正在打的那一行，其余行 props 不变直接跳过。
 * 前提是两个回调必须是稳定引用（见下面的 useCallback），
 * 否则每次渲染都传新函数，memo 等于没写。
 */
/**
 * ★ v4.73.4：产出行。**回调签名必须是 (code, value)**，父级只传两个 useCallback
 * 稳住的函数本体。
 *
 * 上一版（v4.73.3）虽然给 CdRow 包了 memo，但调用点写的是
 *   onChange={(v) => patchValue(f.item_code, v)}
 * 这个箭头每次渲染都是新引用 → memo 的 props 比较必然失败 → 每敲一个数字，
 * 全部产出行连同偏离提示一起重渲染。**memo 写了而回调没稳，等于没写。**
 * 所以这里把 code 作为第一个参数下沉进回调本体，调用点直接传函数引用。
 */
const CdRow = memo(function CdRow({
  code,
  fill,
  value,
  warn,
  onChange,
  onBlur,
}: {
  code: string;
  fill: FillResult;
  value: string;
  warn?: OutlierCheck;
  onChange: (code: string, v: string) => void;
  onBlur: (code: string, v: string) => void;
}) {
  const st = CONF_STYLE[fill.confidence] ?? CONF_STYLE.unknown;
  return (
    <div className={`cd-row ${st.cls}`}>
      <div className="cd-item">
        <span className="cd-iname">{fill.item_code}</span>
        <span className={`bd ${st.cls}`}>{st.label}</span>
        {!st.canAutoPost && <span className="cd-need">需确认</span>}
      </div>
      <input
        className="cd-input"
        type="number"
        // ★ inputMode：移动端/触屏弹起数字键盘；桌面上让浏览器知道这是纯数字，
        //   也顺带关掉部分输入法对数字框的干预。
        inputMode="numeric"
        autoComplete="off"
        value={value}
        placeholder="暂无数据，请填写实际值"
        onChange={(e) => onChange(code, e.target.value)}
        onBlur={(e) => onBlur(code, e.target.value)}
      />
      {warn?.skipped_due_to_samples && (
        <div className="cd-note-sm">
          历史样本不足 {warn.min_samples} 条，暂不做比对
        </div>
      )}
      {warn?.is_outlier && (
        <div className="cd-outlier">
          ⚠ {warn.reason || '偏离历史区间'}
          {warn.hist_median !== null && (
            <span className="cd-outlier-h">
              历史中位数 {warn.hist_median}
              {warn.deviation !== null && ` · 偏离 ${warn.deviation.toFixed(1)}σ`}
            </span>
          )}
        </div>
      )}
      <div className="cd-badge">{fill.badge}</div>
    </div>
  );
});

/**
 * ★ v4.73.4：手动补录的产出行，抽出来并 memo。
 *
 * 旧写法把每行手补产出的 JSX 直接 inline 在 `.map` 里，回调全用 `setExtra((x)=>...)` 箭头，
 * 敲任意一格 `setExtra` 会把整个 `extra` 数组换引用 → 所有手补行一起重渲染
 * （外加每格各自的 inline 箭头回调，memo 也无从谈起）。
 *
 * 现在抽成 ExtraRow：四个操作经 useCallback 稳成稳定引用（见下方 onExtraCode/onExtraQty/
 * removeRow/checkExtra），且 `setExtra` 的 `.map` 对未改动的行**保留原对象引用**，
 * 于是 memo 只在「被改的那一格」上失效、其余行 props 不变直接跳过。
 */
const ExtraRow = memo(function ExtraRow({
  row,
  warn,
  onCode,
  onQty,
  onQtyBlur,
  onRemove,
}: {
  row: { id: number; code: string; qty: string };
  warn?: OutlierCheck;
  onCode: (id: number, v: string) => void;
  onQty: (id: number, v: string) => void;
  onQtyBlur: (id: number, code: string, qty: number) => void;
  onRemove: (id: number) => void;
}) {
  return (
    <div className="cd-row custom">
      <div className="cd-item">
        <span className="cd-iname">
          <input
            className="cd-code"
            value={row.code}
            placeholder="物品代号（如 gold_coin）"
            onChange={(e) => onCode(row.id, e.target.value)}
          />
        </span>
        <span className="bd cf-custom">自定义</span>
      </div>
      <input
        className="cd-input"
        type="number"
        inputMode="numeric"
        autoComplete="off"
        value={row.qty}
        placeholder="实际数量"
        onChange={(e) => onQty(row.id, e.target.value)}
        onBlur={(e) => onQtyBlur(row.id, row.code, Number(e.target.value))}
      />
      <button className="cd-x" onClick={() => onRemove(row.id)} title="删除此行">×</button>
      {warn?.skipped_due_to_samples && (
        <div className="cd-note-sm">历史样本不足，暂不做比对</div>
      )}
      {warn?.is_outlier && (
        <div className="cd-outlier">
          ⚠ {warn?.reason || '偏离历史区间'}
          {warn?.hist_median !== null && (
            <span className="cd-outlier-h">
              历史中位数 {warn?.hist_median}
              {warn?.deviation !== null &&
                ` · 偏离 ${warn?.deviation?.toFixed(1)}σ`}
            </span>
          )}
        </div>
      )}
    </div>
  );
});

interface Props {
  gameId: number;
  templateId: number;
  taskName: string;
  cycle: string;
  accountId: number;
  characterId?: number;
  /** ★ v4.73.0：本任务本周期角色级次数上限（null/undefined = 无上限，不显示次数输入）。
   *  由调用方从 limits_json 解析后透传（唯一解析真源在后端 checklist::extract_char_limit）。 */
  limitMax?: number | null;
  /** 计数单位（"次" / "个"…），与 limitMax 一起用于文案 */
  limitUnit?: string | null;
  /** ★ v4.73.0：上限说明原文（含「前 3 次有额外奖励」这类激励信息），原样展示不改写 */
  limitNote?: string | null;
  onClose: () => void;
  onConfirmed: () => void;
}

export function CompletionDialog({
  gameId, templateId, taskName, cycle, accountId, characterId,
  limitMax, limitUnit, limitNote, onClose, onConfirmed,
}: Props) {
  const [fills, setFills] = useState<FillResult[]>([]);
  const [loading, setLoading] = useState(true);
  const [values, setValues] = useState<Record<string, string>>({});
  const [result, setResult] = useState<FeedbackResult | null>(null);
  /** ★ v4.73.0：本次记录代表「本周期做了 N 次」。只有上限 > 1 次的任务才问，
   *  且默认 1（点一下格子就记 1 次的那条快路在打卡矩阵，这里填的是实际次数）。
   *  ⚠️ 产出填的是这 N 次的**合计**，不是每次的量 —— 系统不按次数乘法，
   *     避免把用户填的总量再乘一遍。 */
  const [runs, setRuns] = useState<string>('1');
  // ★ 输入时实时校验：数量明显偏离历史就当场提示，
  //   避免手误（多打一个 0）污染后续所有均值与预计收益。
  const [warns, setWarns] = useState<Record<string, OutlierCheck>>({});
  /** ★ v4.23.0：模板未配置产出、或用户要补录模板里没有的产出时，可手动加行。
   *   这是"子任务数值回流"闭环的前端入口——没有它，空 rewards 的模板永远录不进任何观测，
   *   写进 player_observations 的 item_code 下轮也列不出来。 */
  const [extra, setExtra] = useState<{ id: number; code: string; qty: string }[]>([]);
  const [extraWarns, setExtraWarns] = useState<Record<string, OutlierCheck>>({});
  const extraSeq = useRef(1);
  /** ★ v4.1.0：异常校验失败要说出来。
   *  以前这里是裸 `catch {}`，于是「后端报错」和「不是异常」在前端长得一模一样 ——
   *  `check_outlier` 里一个列名写错（查 o.item_key，而表列叫 o.item_code）
   *  可以藏很久：界面上永远看不到偏离提示，打卡却照常成功，没人会发现。
   *  仍然**不阻断记录**（这是设计），但把失败说清楚。 */
  const [checkErr, setCheckErr] = useState<string | null>(null);

  useEffect(() => {
    (async () => {
      try {
        const r = await invoke<FillResult[]>('preview_fill', {
          templateId, accountId, characterId: characterId ?? null,
        });
        setFills(r);
        const init: Record<string, string> = {};
        for (const f of r) {
          // ★ unknown 必须留空，不得预填任何数字
          init[f.item_code] = f.qty !== null ? String(f.qty) : '';
        }
        setValues(init);
      } catch (e) {
        console.error(e);
        // 取不到待填项时弹窗会变成一个空表单，看着像「这次什么都不用填」——
        // 必须说明是读取失败，否则用户会直接点确认，把一次空产出回流成观测样本。
        toast.err(`待填产出项加载失败：${e}`);
      } finally {
        setLoading(false);
      }
    })();
  }, [templateId, accountId, characterId]);

  // ★ v4.73.3：两个回调必须 useCallback 稳住引用，否则 CdRow 的 memo 失效
  //   （每次渲染都传新函数 = 每行都重渲染，memo 白写）。
  // ★ v4.73.4：签名统一成 (code, value) 并直接当 onBlur 传下去 ——
  //   code 由 CdRow 自己带，父级不再需要包一层箭头（包了 memo 就被击穿）。
  const patchValue = useCallback((code: string, v: string) => {
    setValues((prev) => ({ ...prev, [code]: v }));
  }, []);

  const checkOne = useCallback(async (itemCode: string, raw: string) => {
    const qty = Number(raw);
    if (!Number.isFinite(qty) || qty <= 0) {
      setWarns((w) => {
        const n = { ...w };
        delete n[itemCode];
        return n;
      });
      return;
    }
    try {
      const r = await invoke<OutlierCheck>('check_outlier', {
        req: { game_id: gameId, item_key: itemCode, value: qty },
      });
      setWarns((w) => ({ ...w, [itemCode]: r }));
      setCheckErr(null);
    } catch (e) {
      // 不阻断记录（这仍是设计），但**不再静默**
      setCheckErr(String(e));
      setWarns((w) => {
        const n = { ...w };
        delete n[itemCode];
        return n;
      });
    }
  }, [gameId]);

  // ★ v4.23.0：加一行产出行
  const addRow = () =>
    setExtra((e) => [...e, { id: extraSeq.current++, code: '', qty: '' }]);

  // ★ v4.73.4：extra 行的四个操作全部 useCallback 化，供 ExtraRow 的 memo 使用。
  //   否则每次父渲染都传新函数引用，ExtraRow 的 memo 被击穿 —— 敲一个框所有手补行一起重渲染。
  //   注意：setExtra / setExtraWarns 都是 React 稳定引用，空依赖数组即可。
  const removeRow = useCallback((id: number) => {
    setExtra((e) => e.filter((r) => r.id !== id));
    setExtraWarns((w) => {
      const n = { ...w };
      delete n[`x${id}`];
      return n;
    });
  }, []);

  const checkExtra = useCallback(async (id: number, code: string, qty: number) => {
    if (!code.trim() || !Number.isFinite(qty) || qty <= 0) {
      setExtraWarns((w) => {
        const n = { ...w };
        delete n[`x${id}`];
        return n;
      });
      return;
    }
    try {
      const r = await invoke<OutlierCheck>('check_outlier', {
        req: { game_id: gameId, item_key: code.trim(), value: qty },
      });
      setExtraWarns((w) => ({ ...w, [`x${id}`]: r }));
      setCheckErr(null);
    } catch (e) {
      setCheckErr(String(e));
      setExtraWarns((w) => {
        const n = { ...w };
        delete n[`x${id}`];
        return n;
      });
    }
  }, [gameId]);

  const onExtraCode = useCallback((id: number, v: string) => {
    setExtra((x) => x.map((y) => (y.id === id ? { ...y, code: v } : y)));
  }, []);
  const onExtraQty = useCallback((id: number, v: string) => {
    setExtra((x) => x.map((y) => (y.id === id ? { ...y, qty: v } : y)));
  }, []);

  const confirm = async () => {
    const outputs = fills
      .map((f) => ({
        item_code: f.item_code,
        qty: Number(values[f.item_code] ?? 0),
        unit: f.unit,
      }))
      .filter((o) => Number.isFinite(o.qty) && o.qty > 0);
    // ★ 补录：用户手填、但模板 rewards 里没有的产出项
    for (const r of extra) {
      const code = r.code.trim();
      const q = Number(r.qty);
      if (code && Number.isFinite(q) && q > 0) {
        outputs.push({ item_code: code, qty: q, unit: null });
      }
    }

    // ★ v4.73.0：次数归一。空 / 非整数 / <1 → 按 1 次记并明示（不静默）；
    //   >999 后端会拒（同一份 MAX_RUNS 口径），这里先挡一道并说清楚。
    const runsNum = Number(runs);
    const runsOk = Number.isInteger(runsNum) && runsNum >= 1 && runsNum <= 999;

    // ★ 2026-10-19 用户报障「打卡点了没反应」的根因修复：
    //   原先这里是两个**裸 await**，任一步 invoke 失败时 Promise rejection
    //   没有任何承接 —— 界面停在原状、草稿可能已落库、控制台报一句没人看的错误，
    //   用户看到的就是「点了没反应」。打卡是最高频操作，失败必须当场说清楚，
    //   而且要说清楚是哪一步坏的（写草稿 vs 确认回流），否则用户不知道该不该重试。
    try {
      await invoke('record_completion', {
        templateId, accountId, characterId: characterId ?? null, cycle, prefilled: fills,
        runs: runsOk ? runsNum : 1,
      });
    } catch (e) {
      console.error('record_completion 失败', e);
      toast.err(`记录失败（草稿未写入）：${e instanceof Error ? e.message : String(e)}`);
      return;
    }
    try {
      const fb = await invoke<FeedbackResult>('confirm_completion', {
        req: { template_id: templateId, account_id: accountId, character_id: characterId ?? null, cycle, outputs },
      });
      setResult(fb);
    } catch (e) {
      console.error('confirm_completion 失败', e);
      // 草稿已落库、只是确认这步坏了 —— 明说，别让用户以为整笔都没记上。
      toast.err(`已记下草稿，但确认失败：${e instanceof Error ? e.message : String(e)}。请重试一次，或关闭后从打卡矩阵重新打卡。`);
    }
  };

  if (loading) return <div className="cd-mask"><div className="cd">加载中…</div></div>;

  if (result) {
    return (
      <div className="cd-mask" onClick={onClose}>
        <div className="cd" onClick={(e) => e.stopPropagation()}>
          <div className="cd-title">已记录</div>
          <div className="cd-fb">
            {/* ★ v4.73.0：次数型任务把「记了几次」说清楚 —— 只显示样本数，
                用户会不知道这次打卡到底记了 1 次还是 3 次。 */}
            {limitMax != null && limitMax > 1 && (
              <div>
                本次记录 <b>{Number.isInteger(Number(runs)) && Number(runs) >= 1 ? Number(runs) : 1}</b> 次
                （上限 {limitMax} {limitUnit ?? '次'}）
              </div>
            )}
            <div>新增观测样本 <b>{result.new_samples}</b> 条</div>
            {result.outliers > 0 && (
              <div className="cd-warn">
                {result.outliers} 条偏离历史均值较大，已标记待核对
              </div>
            )}
            <div>
              累计样本 <b>{result.sample_total}</b> 条
            </div>
            {result.now_uses_rolling_avg ? (
              <div className="cd-ok">
                ✓ 样本已足够，下次完成该任务将自动填入<b>你自己的实测均值</b>
              </div>
            ) : (
              <div className="cd-hint">
                再积累 {Math.max(0, 3 - result.sample_total)} 条样本后，将开始用你的实测均值自动填入
              </div>
            )}
          </div>
          <button className="cd-btn primary" onClick={onConfirmed}>完成</button>
        </div>
      </div>
    );
  }

  return (
    <div className="cd-mask" onClick={onClose}>
      <div className="cd" onClick={(e) => e.stopPropagation()}>
        <div className="cd-title">{taskName} · 确认产出</div>
        <div className="cd-sub">已自动填入草稿，请改成实际数值（改动会让以后越来越准）</div>

        {/* ★ v4.73.0：次数型任务（本周期上限 > 1 次）才问「打了几回」。
            烽行险道每周 10 次、前 3 次有额外奖励 —— 这一栏就是让
            「每周 10 次」的目标在软件里可记、可见、可激励。 */}
        {limitMax != null && limitMax > 1 && (
          <div className="cd-runs">
            <div className="cd-runs-hd">
              <label className="cd-runs-lab" htmlFor="cd-runs-input">
                本次完成次数
              </label>
              <input
                id="cd-runs-input"
                className="cd-input cd-runs-input"
                type="number"
                inputMode="numeric"
                autoComplete="off"
                min={1}
                max={999}
                step={1}
                value={runs}
                onChange={(e) => setRuns(e.target.value)}
              />
              <span className="cd-runs-cap">
                {characterId != null ? '本角色' : '本账号'}本周期上限 {limitMax} {limitUnit ?? '次'}
              </span>
            </div>
            <div className="cd-hint">
              次数与产出是两件事：<b>次数</b>记你这几天打了几回（矩阵会显示 N/{limitMax}），
              <b>产出</b>填这几回的合计获得 —— 系统不按次数乘法，不会把你的总量再乘一遍。
            </div>
            {/* 上限说明原文照搬（含「前 3 次有额外奖励」这类官方/实测口径），不改写不概括 */}
            {limitNote && <div className="cd-runs-note">{limitNote}</div>}
          </div>
        )}

        <div className="cd-list">
          {fills.map((f) => (
            <CdRow
              key={f.item_code}
              code={f.item_code}
              fill={f}
              value={values[f.item_code] ?? ''}
              warn={warns[f.item_code]}
              onChange={patchValue}
              onBlur={checkOne}
            />
          ))}
        </div>

        {fills.length === 0 && extra.length === 0 && (
          <div className="cd-hint">
            该玩法尚未配置产出物品，请点「＋ 添加产出」补录你实际打到的产出——录一次后下次会自动带出。
          </div>
        )}

        {/* ★ v4.23.0：手动加行（模板未配置 / 需补录模板外的产出）。
            ★ v4.73.4：改用 memo 化的 ExtraRow，敲一格只重渲染那一行。 */}
        <div className="cd-extra">
          {extra.map((r) => (
            <ExtraRow
              key={r.id}
              row={r}
              warn={extraWarns[`x${r.id}`]}
              onCode={onExtraCode}
              onQty={onExtraQty}
              onQtyBlur={checkExtra}
              onRemove={removeRow}
            />
          ))}
          <button className="cd-btn add" onClick={addRow}>＋ 添加产出</button>
        </div>

        {checkErr && (
          <div className="cd-warn" role="alert">
            ⚠ 历史比对未完成（{checkErr}）—— <b>记录不受影响</b>，
            但本页不会给出「偏离历史均值」提示。这属于功能异常，不是"数据正常"。
          </div>
        )}

        <div className="cd-actions">
          <button className="cd-btn" onClick={onClose}>取消</button>
          <button className="cd-btn primary" onClick={confirm}>确认并记录</button>
        </div>
      </div>
    </div>
  );
}
