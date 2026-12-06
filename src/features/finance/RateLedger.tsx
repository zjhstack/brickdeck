// 汇率台账与到手计算
//
// ★ 关键：光能"算"不够，必须能把自己的真实成交价【记进去】。
//   只记录你自己录入的成交价，不抓取任何第三方平台行情（合规 + 数据不可靠）。
//
// 手续费会跳档惩罚：偏离基准越多，费率越高，最高吃掉 95%。
//
// ★ 2026-09 修掉的两个坑（都是"界面看着正常、数字却是假的"）：
//   ① 币种被后端写死成 `gold`。不管你在哪款游戏，算的都是 DNF 金价。
//      现在币种默认取该游戏的基准通货（games.base_currency），也能手动改。
//   ② 台账里没有该币种的汇率时，后端原本用 `unwrap_or(0.003)` 兜底 ——
//      那个 0.003 是迁移文件注释里的**举例**，被抄成了生产兜底值。
//      于是你什么都没录，它照样算出一个金额给你看。
//      现在后端返回 has_rate=false，这里显示"未录入汇率"，不显示任何金额。

import { downloadBlob } from '../../design/feedback';
import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
/**
 * ★ v4.55.0：「打卡页 → 去补汇率」贴过来的一次性上下文。
 *   详见 `src/design/jumpContext.ts`（take 即清；字段与后端 RateMissing 同构）
 */
import { takeJumpRateContext, type JumpRateContext } from '../../design/jumpContext';
import { toast } from '../../design/toast';

/**
 * ★ v4.86.0 修：这个接口此前与后端 `exchange::RateRecord` **漂移了**——
 *   写的是 `qty / cents / note` 三个列，而 `exchange_rates` 表里根本没有这三列
 *   （真实列是 cents_per_unit / units_per_yuan / source / confidence / source_note）。
 *
 *   后果很隐蔽：台账为空时页面完全正常，一旦有成交记录，
 *   `r.qty.toLocaleString()` 就是 `undefined.toLocaleString()` → 整个面板崩。
 *   TypeScript 不会报，因为 `invoke<T>` 的泛型是我们自己填的、不校验运行时。
 *
 *   现在按后端真实字段对齐（见 src-tauri/src/core/exchange.rs）。
 */
interface RateRecord {
  id:number; observed_at:number; currency_code:string;
  /** 1 单位 = 多少分（人民币） */
  cents_per_unit:number;
  /** 1 元能买多少单位（报价形式，便于展示） */
  units_per_yuan:number|null;
  platform:string|null;
  fee_permille:number;
  source:string;
  confidence:string;
}

interface NetProceeds {
  qty:number; currency_code:string;
  gross_cents:number; fee_cents:number; net_cents:number;
  fee_permille:number; rejected:boolean; hint:string|null;
  /** false = 台账里没有该币种汇率 → 三个金额都是 0，界面必须显示"未录入" */
  has_rate:boolean;
}

interface GameRow { id:number; code:string; name_cn:string; base_currency:string|null }

/** v4.24.0 A3 批量录入：单行解析结果。ok=false 时 reason 必填（失败行绝不静默丢弃）。 */
interface ParsedLine {
  line_no:number; raw:string; ok:boolean;
  game_code:string|null; currency_code:string|null;
  qty:number|null; cents:number|null; cents_per_unit:number|null;
  warn:string|null; reason:string|null;
}
/** v4.56.0：补完价后被重新折算的 (账号, 日期) 数组数。0 也是真话，见下方说明条 */
interface BulkResult { ok:number; failed:number; errors:string[]; recomputed_days:number }
/** v4.56.0：`record_exchange` 的返回。多带一个真数，界面才不用猜 */
interface RateWriteResult { id:number; recomputed_days:number }
/** v4.57.0：成交金额「建议值」（只读，绝不代填） */
interface RateSuggestion {
  has_history:boolean;
  cents_per_unit:number|null;
  suggested_cents:number|null;
  basis:string;
  sample_count:number;
}

const yuan = (c:number) => (c/100).toFixed(2);
/**
 * ★ v4.86.0：单价按「分 → 元」显示。
 *   游戏币单价常常极小（例：100 万金币 = 30 元 → 1 金币 = 0.00003 元），
 *   直接 toFixed(2) 会一律显示成 0.00 —— 看着像没数据。所以按量级选精度。
 */
const fmtUnitYuan = (centsPerUnit:number) => {
  const v = (centsPerUnit ?? 0) / 100;
  if (!Number.isFinite(v)) return '—';
  if (v === 0) return '0';
  if (v >= 1) return v.toFixed(2);
  if (v >= 0.01) return v.toFixed(4);
  return v.toPrecision(3);
};
const fmtQty = (n:number) =>
  Number.isFinite(n) ? n.toLocaleString('zh-CN', { maximumFractionDigits: 2 }) : '—';
const fmtT = (ms:number) =>
  new Date(ms).toLocaleString('zh-CN',{month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit'});

export function RateLedger({ gameId }: { gameId: number }) {
  const [records, setRecords] = useState<RateRecord[]>([]);
  const [qty, setQty] = useState('');
  const [cents, setCents] = useState('');
  const [code, setCode] = useState('');
  const [platform, setPlatform] = useState('');
  // 偏离度：相对基准价的倍数。1.0 = 平价，1.5 = 高出 50%
  const [ratio, setRatio] = useState('1.0');
  const [res, setRes] = useState<NetProceeds|null>(null);
  const [busy, setBusy] = useState(false);
  const [games, setGames] = useState<GameRow[]>([]);
  // ── v4.24.0 A3 批量录入 ──
  const [bulkOpen, setBulkOpen] = useState(false);
  const [bulkText, setBulkText] = useState('');
  const [parsed, setParsed] = useState<ParsedLine[]|null>(null);
  const [bulkRes, setBulkRes] = useState<BulkResult|null>(null);
  const [bulkBusy, setBulkBusy] = useState(false);

  // ── v4.55.0：从打卡页「去补汇率」带过来的上下文 ──
  // ★ 为什么用「懒初始化 ref」而不是放进 useEffect：
  //   StrictMode 下 effect 会跑两次（挂载 → 卸载 → 再挂载）。在 effect 里 take，
  //   第一次就把便签撕了、第二次拿到 null ⇒ **预填静默消失**（prod 侥幸能用、dev 里永远不生效）。
  //   懒初始化只在「还没取过」时取一次；模拟重挂载时 ref 仍然保留 ⇒ 两种模式都对。
  //   三态：undefined = 还没取；null = 取过但没有；对象 = 取到了。
  const jumpRef = useRef<JumpRateContext | null | undefined>(undefined);
  if (jumpRef.current === undefined) jumpRef.current = takeJumpRateContext();
  const jump = jumpRef.current;
  /** 预填成功时，"为什么是这个币"的说明条 */
  const [ctxNote, setCtxNote] = useState<string | null>(null);
  /** 上下文对不上当前游戏时的拒绝说明条。★ 宁可说明白，也不许静默填错币种 */
  const [ctxReject, setCtxReject] = useState<string | null>(null);
  /**
   * v4.56.0：记完一笔之后的回报。
   * ★ 只说**后端真的做了**的事：`recomputed_days` 是后端现算的，不是前端猜的。
   *   补完汇率到底把哪几天的金额补上了，用户有权知道 ——
   *   否则「补了但金额还是 0」和「压根没补上」在他眼里一模一样。
   */
  const [savedNote, setSavedNote] = useState<string | null>(null);

  /**
   * v4.57.0：成交金额建议值（仅供参照，绝不代填）。
   * 币种 + 数量都合法时，按历史成交价给一个建议金额摆出来；
   * 用户点了「填入建议值」才真填 —— 系统不替他代填。
   * ★ 币种 / 数量一变就重算；用户手改金额（或手动收尾）就撤掉提示，
   *   否则旧建议配新值 = 界面在说谎。
   */
  const [suggest, setSuggest] = useState<RateSuggestion | null>(null);

  /**
   * 币种默认取该游戏的基准通货。
   * ★ 不让用户凭记忆敲 code：敲错一个字母，汇率就永远查不到，
   *   而且**不会报错** —— 界面只会安静地显示"未录入汇率"。
   */
  useEffect(() => {
    let alive = true;
    (async () => {
      try {
        const gs = await invoke<GameRow[]>('list_games');
        if (!alive) return;
        setGames(gs);
        const g = gs.find((x) => x.id === gameId);
        // 兜底仍是基准通货；下面带上「去补汇率」上下文时会改用产出那个币种
        setCode(g?.base_currency ?? '');
        if (!alive) return;
        if (!jump) { setCtxNote(null); setCtxReject(null); return; }
        // ★ 上下文是别款游戏的 ⇒ **拒绝预填**并说清原因。
        //   拿别款的币种/数量填进来会静默录进一笔错汇率，比干脆不填糟得多。
        if (jump.game_id !== gameId) {
          const other = gs.find((x) => x.id === jump.game_id);
          const otherName = other?.name_cn || other?.code || `第 ${jump.game_id} 款游戏`;
          const here = g?.name_cn || g?.code || `第 ${gameId} 款游戏`;
          setCtxNote(null);
          setCtxReject(
            `刚才打卡缺汇率的是「${otherName}」，跟顶栏现在选中的「${here}」不是同一款，`
            + '所以没有替你预填币种和数量 —— 填错币种会污染整张汇率台账。'
            + `把顶栏切到「${otherName}」，再从打卡页点一次「去补汇率」就行。`,
          );
          return;
        }
        setCtxReject(null);
        setCode(jump.currency_code);
        if (jump.qty > 0) setQty(String(jump.qty));
        setCtxNote(
          `已按刚才打卡折不出钱的那个币种预填：${jump.currency_name || jump.currency_code}`
          + `（${jump.currency_code}）`
          + (jump.qty > 0 ? ` × ${jump.qty.toLocaleString('zh-CN')}` : '')
          + '。它不是这款游戏的基准通货，正是你刚打卡的产出币种 —— '
          + '补上它的成交价，折钱时就能对上账。',
        );
      } catch (e) {
        // 这里只是「按上次打卡的币种预填」——锦上添花。
        // 拿不到币种清单就按默认币种继续，不该为此弹错误打扰用户。
        console.error('list_games', e);
      }
    })();
    return () => { alive = false; };
  }, [gameId]);

  const load = useCallback(async()=>{
    if (!code) { setRecords([]); return; }
    try{
      setRecords(await invoke<RateRecord[]>('list_rates', {
        gameId, currencyCode: code, limit: 20,
      }));
    }catch(e){ console.error(e); toast.err(`成交记录加载失败：${e}`); }
  },[gameId,code]);
  // ★ v4.73.4：币种输入框每敲一下都触发 load（list_rates IPC）。加 220ms 尾随防抖，
  //   连续输入只发最后一次；`load` 自身无 in-flight 取消，但 records 列表本身已是最新值，
  //   快速打字时少打几十次 IPC，录入框不再一下一下"顿"。
  useEffect(() => {
    const t = setTimeout(() => { load(); }, 220);
    return () => clearTimeout(t);
  }, [load]);

  /**
   * ★ v4.86.0 导出成交台账（导入通道的另一半）
   *
   * ★ 刻意不复用列表里的 `records`：那是 `list_rates(limit: 20)` 取回的**最近 20 条**，
   *   拿它当备份就是假备份（用户以为全存了，实际只有 20 条）。
   *   所以另调 export_rates：不带 limit，币种留空时含**全部币种**。
   */
  const exportRates = async () => {
    try {
      const rows = await invoke<RateRecord[]>('export_rates', { gameId, currencyCode: null });
      if (!rows || rows.length === 0) {
        toast.warn('还没有成交记录，没什么可导出的');
        return;
      }
      const cell = (c: string) => `"${(c ?? '').replace(/"/g, '""')}"`;
      const head = ['currency_code','observed_at','cents_per_unit','units_per_yuan',
                    'fee_permille','platform','source','confidence'];
      const csv =
        '\uFEFF' +
        [head, ...rows.map((r) => [
          r.currency_code,
          new Date(r.observed_at).toISOString(),
          String(r.cents_per_unit),
          r.units_per_yuan == null ? '' : String(r.units_per_yuan),
          String(r.fee_permille),
          r.platform ?? '',
          r.source,
          r.confidence,
        ])]
          .map((row) => row.map(cell).join(','))
          .join('\r\n');
      const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' });
      downloadBlob(blob, `BrickDeck汇率台账_${new Date().toISOString().slice(0, 10)}.csv`);
      toast.ok(`已导出 ${rows.length} 条成交记录（含全部币种）`);
    } catch (e) {
      toast.err('导出失败：' + String(e));
    }
  };

  // ── v4.57.0：成交金额建议值（币种 + 数量都合法时按历史均价给个参照）──
  // ★ v4.73.4：数量/币种每敲一个字符都会触发 suggest_rate IPC。加 220ms 尾随防抖 +
  //   单飞（alive 守卫 + clearTimeout）：连续输入只发最后一次，旧请求结果作废，
  //   不让一次按键就发一次网络/IPC 往返把输入框拖卡。
  useEffect(() => {
    let alive = true;
    const code2 = code.trim();
    const qtyN = Number(qty);
    if (!code2 || !(qtyN > 0)) { setSuggest(null); return; }
    const t = setTimeout(() => {
      invoke<RateSuggestion>('suggest_rate', {
        gameId, currencyCode: code2, qty: qtyN,
      })
        .then((s) => { if (alive) setSuggest(s); })
        .catch((e) => { console.error('suggest_rate', e); if (alive) setSuggest(null); });
    }, 220);
    return () => { alive = false; clearTimeout(t); };
  }, [gameId, code, qty]);

  const calc = async () => {
    setBusy(true);
    try{
      // ★ 签名：gameId / platform / qty / ratio / currencyCode
      //   不传 currencyCode 时后端会回落到该游戏的 base_currency
      const r = await invoke<NetProceeds>('calc_net_proceeds', {
        gameId, platform: platform || '', qty: Number(qty||0),
        ratio: ratio ? Number(ratio) : null,
        currencyCode: code || null,
      });
      setRes(r);
    }catch(e){ alert('计算失败：'+e); }
    finally{setBusy(false);}
  };

  const save = async () => {
    if(!qty || !cents){ alert('请先填数量和成交金额'); return; }
    if(!code){ alert('请先填币种（该游戏没有基准通货，需要先在游戏信息里补上）'); return; }
    try{
      const r = await invoke<RateWriteResult>('record_exchange', { req:{
        game_id: gameId, server_id: null, currency_code: code,
        qty: Number(qty), cents: Math.round(parseFloat(cents)*100),
        platform: platform || null, fee_permille: null, note: null,
      }});
      setQty(''); setCents(''); load();
      // ★ 说"重算了 N 天"必须拿后端给的真数。0 天也是真话 ——
      //   那就是这款游戏还没有打卡记录，不许写成"已重算"充数。
      setSavedNote(
        r.recomputed_days > 0
          ? `已记录。按这个新价重算了 ${r.recomputed_days} 天的日收益 ——`
            + '之前因为缺汇率没折成钱的那几天，金额现在补上了（趋势 / 账本 / ROI 会跟着变）。'
          : '已记录。这款游戏目前还没有打卡记录，所以这次没有需要重算的日收益 ——'
            + '等打了卡，就会按这个价折算。',
      );
    }catch(e){ alert('保存失败：'+e); }
  };

  // ── v4.89.0：成交记录的「改 / 删」（板块增删改齐全）──
  // ★ 改价只动单价一列：cents_per_unit（分/单位）。改完由后端按该游戏
  //   重算缺汇率那几天的日收益 —— 所以界面不显示"重算 N 天"，
  //   那是后端 core::exchange::update_rate 在同一事务里做的事。
  const editRate = async (r: RateRecord) => {
    const cur = (r.cents_per_unit / 100).toPrecision(6);
    const inp = window.prompt(
      `改正这条成交记录的单价（元 / 单位）。\n当前：${cur}\n例：100 万金币 = 30 元 → 0.00003`,
      cur,
    );
    if (inp == null) return;
    const yuanPerUnit = Number(inp.trim());
    if (!Number.isFinite(yuanPerUnit) || yuanPerUnit <= 0) {
      toast.err('单价必须是一个大于 0 的数字');
      return;
    }
    try {
      await invoke('update_rate', {
        id: r.id,
        req: { cents_per_unit: yuanPerUnit * 100 },
      });
      toast.ok('已改正，并按新价重算了相关日收益');
      load();
    } catch (e) { toast.err('改正失败：' + String(e)); }
  };
  // ★ 删除是硬删除（汇率台账是事实流水，不是草稿）：
  //   删掉后该游戏缺汇率的那些天会被重算 —— 可能从"有钱"变回"没钱"，
  //   这正是不让系统替你编汇率的结果，确认时说清楚。
  const delRate = async (r: RateRecord) => {
    if (!window.confirm(
      `删除这条 ${r.currency_code} 成交记录（${fmtT(r.observed_at)}，`
      + `${fmtUnitYuan(r.cents_per_unit)} 元/单位）？\n`
      + '删除后，之前靠它折出钱来的打卡日收益会被重算，'
      + '没有别的成交价兜底时会重新变成"未录入汇率"。此操作不可撤销。',
    )) return;
    try {
      await invoke<number>('delete_rate', { id: r.id });
      toast.ok('已删除，并重算了相关日收益');
      load();
    } catch (e) { toast.err('删除失败：' + String(e)); }
  };

  // ── 批量解析预览：只解析不写库，逐行给出成功/失败与量级提醒 ──
  // ★ v4.28.0 M-A3：抽成 runParse(text)，粘贴与文件导入共用同一解析通道
  const runParse = async (text: string) => {
    setBulkBusy(true);
    try {
      const lines = await invoke<ParsedLine[]>('parse_rate_preview', {
        text,
        defaultGameCode: games.find((g) => g.id === gameId)?.code ?? null,
      });
      setParsed(lines);
      setBulkRes(null);
    } catch (e) { alert('解析失败：' + e); }
    finally { setBulkBusy(false); }
  };
  const doParse = () => runParse(bulkText);

  // ── v4.28.0 M-A3：CSV 文件导入 —— 读文件文本后走同一解析通道（不另写解析逻辑）──
  const onPickFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const f = e.target.files?.[0];
    if (!f) return;
    try {
      const text = await f.text();
      setBulkText(text);
      setBulkOpen(true);
      runParse(text);
    } catch (err) { alert('读取文件失败：' + err); }
    finally { e.target.value = ''; }
  };

  // ── 确认写入：逐行独立，失败行逐条回传 ──
  const doImport = async () => {
    if (!parsed) return;
    const rows = parsed.filter((l) => l.ok).map((l) => ({
      game_id: games.find((g) => g.code === l.game_code)?.id ?? gameId,
      currency_code: l.currency_code,
      qty: l.qty,
      cents: l.cents,
      platform: null,
      note: l.raw,
    }));
    setBulkBusy(true);
    try {
      const r = await invoke<BulkResult>('record_rates_bulk', { rows });
      setBulkRes(r);
      if (r.failed === 0) { setBulkText(''); setParsed(null); }
      load();
    } catch (e) { alert('写入失败：' + e); }
    finally { setBulkBusy(false); }
  };

  const okCount = parsed?.filter((l) => l.ok).length ?? 0;
  const badCount = parsed?.filter((l) => !l.ok).length ?? 0;

  return (
    <div className="cp">
      <div className="af-warn">
        <b>只记录你自己录入的成交价</b> · 不抓取任何第三方交易平台行情 ·
        手续费会跳档惩罚，偏离基准越多扣得越狠
      </div>

      {/* ★ v4.55.0：从打卡页跳过来时的「为什么是这个币」/「拒绝预填」两条说明。
          用户一手动改币种或数量，说明就过期了 —— 那时必须撤掉，
          否则界面会顶着"这是刚才打卡那个币"的字样，说明的却是用户自己敲的值。 */}
      {ctxReject && (
        <div className="cp-hint" style={{ textAlign: 'left', marginTop: 9 }}>
          ⚠️ {ctxReject}
        </div>
      )}
      {ctxNote && (
        <div className="cp-hint" style={{ textAlign: 'left', marginTop: 9 }}>
          {ctxNote}
        </div>
      )}

      <div className="cp-form">
        <label className="cp-f">币种（通货 code）
          <input className="cp-in" value={code} placeholder="如 gold / silver / mhbar"
            onChange={(e)=>{ setCode(e.target.value); setCtxNote(null); setCtxReject(null); setSavedNote(null); }} /></label>
        <label className="cp-f">数量
          <input className="cp-in" value={qty} placeholder="1000000"
            onChange={(e)=>{ setQty(e.target.value); setCtxNote(null); setCtxReject(null); setSavedNote(null); }} /></label>
        <label className="cp-f">平台
          <input className="cp-in" value={platform} placeholder="选填" onChange={(e)=>setPlatform(e.target.value)} /></label>
        <label className="cp-f">偏离度
          <input className="cp-in" value={ratio} placeholder="1.0" onChange={(e)=>setRatio(e.target.value)} /></label>
        <button className="cp-run" onClick={calc} disabled={busy}>{busy?'计算中…':'计算到手'}</button>
      </div>

      <div className="cp-note">
        偏离度 = 你的报价 ÷ 基准价。1.0 平价、1.5 高出 50%。
        偏离越大费率越高——180% 以上那档会吃掉 95%。
        <br />
        币种默认取该游戏的基准通货，只有它才连得上你录的成交价。
      </div>

      {res && (
        <div className="cp-result">
          {res.rejected ? (
            <div className="cp-hint bad">
              {res.hint ?? '报价偏离均价过大，无法上架'}
            </div>
          ) : res.has_rate === false ? (
            /* ★ 没有汇率就**一个金额都不显示**。
               旧版这里会显示一个用 0.003 默认汇率算出来的数字 —— 那是编的。 */
            <div className="cp-hint bad">
              {res.hint ?? `台账里还没有「${res.currency_code || '该币种'}」的成交记录，算不得到手价。`}
            </div>
          ) : (
            <>
              <div className="cp-grid">
                <div className="cp-cell"><span>毛收入</span><b>{yuan(res.gross_cents)} 元</b></div>
                <div className="cp-cell"><span>手续费</span><b className="bad">-{yuan(res.fee_cents)} 元</b></div>
                <div className="cp-cell hl"><span>实际到手</span><b>{yuan(res.net_cents)} 元</b></div>
                <div className="cp-cell"><span>费率</span><b>{(res.fee_permille/10).toFixed(1)}%</b></div>
              </div>
              <div className="cp-note" style={{marginTop:6}}>
                按你录入的 <b>{res.currency_code}</b> 成交价折算（{res.qty.toLocaleString()} 单位）。
              </div>
              {res.hint && <div className="cp-hint bad">{res.hint}</div>}
            </>
          )}
        </div>
      )}

      {/* ── v4.24.0 A3 批量录入：一次粘贴多行，逐行可核对 ── */}
      <div className="cp-sec">
        <div className="cp-sec-hd">
          <span className="cp-sec-t">批量录入</span>
          <label className="af-btn" style={{ marginLeft: 'auto', cursor: 'pointer' }}>
            导入 CSV / TXT
            <input
              type="file"
              accept=".csv,.txt,text/csv,text/plain"
              style={{ display: 'none' }}
              onChange={onPickFile}
            />
          </label>
          <button className="af-btn"
            onClick={() => setBulkOpen((v) => !v)}>
            {bulkOpen ? '收起' : '展开'}
          </button>
        </div>
        {bulkOpen && (
          <>
            <div className="cp-note">
              一次粘贴多行，或点「导入 CSV / TXT」选本地文件。每行形如
              「dnf 100万金币=30元」「诛仙世界 100万银两 = 52元」，
              CSV 也支持逗号分隔：<b>dnf 100万金币,52元</b>。
              支持 = : → 与逗号分隔，单位 万 / 千 / 亿；没写游戏名时按当前游戏处理，
              币种认不出时用该游戏的基准通货兜底。
              <br />
              ★ 解析不出来的行会<b>逐行列出原因</b>，绝不静默丢掉；
              与参考区间相差 3 倍以上<b>只提醒复核</b>，系统不会替你改。
            </div>
            <textarea
              className="cp-in"
              rows={6}
              style={{ width: '100%', fontFamily: 'inherit' }}
              value={bulkText}
              placeholder={'dnf 100万金币=30元\n诛仙世界 100万银两=52元\nmhxy 100万梦幻币=77元'}
              onChange={(e) => setBulkText(e.target.value)}
            />
            <div className="cp-form">
              <button className="cp-run" onClick={doParse}
                disabled={bulkBusy || !bulkText.trim()}>
                {bulkBusy ? '处理中…' : '解析预览'}
              </button>
              {parsed && okCount > 0 && (
                <button className="af-btn" onClick={doImport} disabled={bulkBusy}>
                  确认写入 {okCount} 条
                </button>
              )}
            </div>

            {parsed && (
              <div className="af-list">
                {parsed.map((l) => (
                  <div key={l.line_no} className="af-card">
                    <div className="af-hd">
                      <span className="bd bd-gray">第 {l.line_no} 行</span>
                      {l.ok
                        ? <span className="bd bd-cyan">{l.currency_code}</span>
                        : <span className="bd bd-red">无法解析</span>}
                      <span className="af-v">{l.raw}</span>
                    </div>
                    {l.ok ? (
                      <div className="af-times">
                        <div><span>数量</span><b>{l.qty?.toLocaleString()}</b></div>
                        <div><span>成交</span><b>{yuan(l.cents ?? 0)} 元</b></div>
                        <div><span>折合</span><b>{l.cents_per_unit?.toFixed(6)} 分/单位</b></div>
                      </div>
                    ) : (
                      <div className="cp-hint bad">{l.reason}</div>
                    )}
                    {l.warn && (
                      <div className="cp-hint" style={{ marginTop: 6 }}>⚠️ {l.warn}</div>
                    )}
                  </div>
                ))}
                <div className="cp-note">
                  共 {parsed.length} 行：{okCount} 行可写入
                  {badCount > 0 ? `，${badCount} 行需修改后再来` : ''}。
                </div>
              </div>
            )}

            {bulkRes && (
              <div className="cp-note">
                写入完成：成功 <b>{bulkRes.ok}</b> 条
                {bulkRes.failed > 0 && <>，失败 <b>{bulkRes.failed}</b> 条</>}。
                {/* ★ v4.56.0：批量补价同样要说清回算了多少天（按游戏去重后的真数） */}
                {bulkRes.recomputed_days > 0 && (
                  <> 并按新价重算了 <b>{bulkRes.recomputed_days}</b> 天的日收益。</>
                )}
                {bulkRes.errors.map((e, i) => (
                  <div key={i} className="cp-hint bad">{e}</div>
                ))}
              </div>
            )}
          </>
        )}
      </div>

      <div className="cp-sec">
        <div className="cp-sec-hd">
          <span className="cp-sec-t">成交记录{code ? `（${code}）` : ''}</span>
          {records.length > 0 && (
            <button
              className="af-btn"
              style={{ marginLeft: 8 }}
              title="导出全部成交记录（不受上面 20 条的限制，币种留空则含全部币种）"
              onClick={() => void exportRates()}
            >
              导出 CSV
            </button>
          )}
          <div className="cp-form" style={{marginLeft:'auto',marginBottom:0}}>
            <label className="cp-f">成交金额（元）
              <input className="cp-in" value={cents} placeholder="30"
                onChange={(e)=>{ setCents(e.target.value); setSavedNote(null); setSuggest(null); }} /></label>
            <button className="af-btn" onClick={save}>记一笔</button>
          </div>
        </div>
        {/* ★ v4.57.0：成交金额建议值（仅供参照，绝不代填）。
            只在「有历史 + 折算得出来」时才出现；口径、样本数、金额一并摆清，
            用户点「填入建议值」才真填，系统绝不代填。 */}
        {suggest && suggest.has_history && suggest.suggested_cents != null && (
          <div className="cp-hint" style={{ textAlign: 'left', marginTop: 6 }}>
            💡 历史建议（{suggest.basis}，{suggest.sample_count} 个样本，
            {(suggest.cents_per_unit ?? 0).toFixed(6)} 分/单位）：按当前数量约{' '}
            <b>{yuan(suggest.suggested_cents)} 元</b>。
            <span style={{ color: '#888' }}> 仅供参考，不代填。</span>
            <button className="af-btn" style={{ marginLeft: 8 }}
              onClick={() => setCents((suggest.suggested_cents! / 100).toFixed(2))}>
              填入建议值
            </button>
          </div>
        )}
        {/* ★ v4.56.0：记完一笔的回报 —— 说清"补的这个价把哪几天的金额补上了"。
            用户一改币种/数量/金额，这条就过期，必须跟着撤掉。 */}
        {savedNote && (
          <div className="cp-hint" style={{ textAlign: 'left', marginTop: 6 }}>
            ✅ {savedNote}
          </div>
        )}
        {records.length===0 ? (
          <div className="cp-note">
            还没有成交记录。填一次真实成交价，之后就会累积成你自己的行情基线。
            <br />
            ★ 没有成交记录时，"计算到手"不会给你任何金额 —— 系统不替你编一个汇率。
          </div>
        ) : (
          <div className="af-list">
            {records.map(r=>{
              // ★ v4.28.0 M-A3：超过 30 天没更新过的成交记录标黄提醒（不删不改，只提示复核）
              const staleDays = Math.floor((Date.now() - r.observed_at) / 86_400_000);
              const isStale = staleDays > 30;
              return (
              <div key={r.id} className={`af-card${isStale ? ' stale' : ''}`}>
                <div className="af-hd">
                  <span className="bd bd-gray">{r.currency_code}</span>
                  <span className="af-v">{fmtT(r.observed_at)}</span>
                  {r.platform && <span className="bd bd-gray">{r.platform}</span>}
                  {isStale && (
                    <span className="bd bd-amber" title={`已 ${staleDays} 天未更新`}>
                      ⚠ 已 {staleDays} 天未更新
                    </span>
                  )}
                </div>
                <div className="af-times">
                  {/* ★ 显示真实存在的字段：单价（分→元）+ 1元兑多少单位。
                      不是以前的 qty / cents —— 那两列在库里并不存在。 */}
                  <div><span>单价</span><b>{fmtUnitYuan(r.cents_per_unit)} 元</b></div>
                  {r.units_per_yuan != null && (
                    <div><span>1元兑</span><b>{fmtQty(r.units_per_yuan)}</b></div>
                  )}
                  <div><span>费率</span><b>{(r.fee_permille/10).toFixed(1)}%</b></div>
                </div>
                {isStale && (
                  <div className="cp-hint" style={{ marginTop: 6 }}>
                    ⚠ 这条成交记录超过 30 天没更新，行情可能已变，建议重新录一笔当前价。
                  </div>
                )}
                {/* v4.89.0：每条成交记录都能就地改 / 删，不靠"再录一笔新的盖过去" */}
                <div style={{ display: 'flex', gap: 6, marginTop: 6 }}>
                  <button className="cd-op" onClick={() => editRate(r)} title="改正这条成交记录的单价">改</button>
                  <button className="cd-op danger" onClick={() => delRate(r)}>删</button>
                </div>
              </div>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
