// 成本反摊与真实时薪 + ★ v4.62.0 T-D04 养成/Build 目标成本透视
//
// ★ 关键：光能"算"不够，必须能把自己的真实成本【存进去】。
//   seed 里的成本项是示例金额且默认禁用——不登记不代表没成本，只是这笔账还没算进来。
//   ★ T-D04：成本项可打 scope 标签（全局 / 某游戏 / 某账号 / 某角色），
//     养成目标成本透视区把已登记成本聚到某个具体目标，全局项始终并入。不编路线模板。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { toast } from '../../design/toast';
import { Note } from '../../design/ui';

interface CostItem {
  id:number; name:string; kind:string; kind_label:string;
  amount_cents:number; period:string; period_label:string;
  scope:string; scope_ref:number|null; useful_life_months:number|null;
  enabled:boolean; hourly_cost_cents:number;
}

interface AllocationResult {
  items:CostItem[]; total_cost_cents:number; revenue_cents:number;
  net_cents:number; hours:number;
  gross_hourly_cents:number; net_hourly_cents:number;
  cost_ratio:number; is_loss:boolean; hint:string|null;
  /** ★ v4.43.0：本次核算实际参与的启用成本项条数（未启用的不算） */
  enabled_items:number;
  /** ★ v4.43.0：有没有启用中的成本项。false 时真实时薪=名义时薪，不能当净时薪看 */
  cost_ready:boolean;
}

interface GameOpt { id:number; code:string; name_cn:string; }
interface AcctOpt { id:number; label:string; game_id:number; }
interface CharOpt { id:number; account_id:number; account_label:string; name:string; }

interface TargetCostLine {
  id:number; name:string; kind:string; kind_label:string; amount_cents:number;
  period:string; period_label:string; scope:string; scope_ref:number|null;
  useful_life_months:number|null; matched_by:string; monthly_cents:number;
}
interface KindTotal { kind:string; kind_label:string; one_time_cents:number; monthly_cents:number; }
interface TargetCostResult {
  lines:TargetCostLine[]; total_one_time_cents:number; monthly_run_rate_cents:number;
  by_kind:KindTotal[]; has_target_scoped:boolean; target_label:string;
}

const KINDS = [
  {v:'time', l:'点卡/时长'},
  {v:'subscription', l:'月卡/订阅'},
  {v:'hardware', l:'硬件折旧'},
  {v:'utility', l:'电费宽带'},
  {v:'other', l:'其他'},
];
const PERIODS = [
  {v:'hour', l:'每小时'},
  {v:'day', l:'每天'},
  {v:'month', l:'每月'},
  {v:'one_time', l:'一次性'},
];
const SCOPES = [
  {v:'global', l:'全局（所有目标）'},
  {v:'game', l:'某游戏'},
  {v:'account', l:'某账号'},
  {v:'character', l:'某角色'},
];

const yuan = (cents:number) => (cents/100).toFixed(2);

/** 把库里可能写成的 'all'（历史 UI 写法）归一为 'global'，避免下拉框找不到匹配项 */
const normScope = (s:string) => (s === 'all' ? 'global' : s);

export function CostPanel() {
  const [days, setDays] = useState(30);
  const [minutes, setMinutes] = useState(3600);
  const [revenue, setRevenue] = useState('');
  const [result, setResult] = useState<AllocationResult|null>(null);
  const [items, setItems] = useState<CostItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [editing, setEditing] = useState<CostItem|null>(null);
  const [isNew, setIsNew] = useState(false);
  /**
   * ★ v4.73.3：金额输入框的**输入中草稿**。
   *
   * 为什么必须有：这一框以前是 `value={(editing.amount_cents/100).toFixed(2)}`
   * —— 存的是分、显示时每敲一下就 toFixed(2) 重排一次。后果是：
   *   · 打「12.」→ parseFloat 得 12 → 1200 分 → 显示回「12.00」，
   *     小数点**当场被吃掉**，后面无论怎么打都拼不出小数；
   *   · 打「12.59」→ 1259 分 → 「12.59」；再打个 9 变「12.599」→
   *     取整成 1260 分 → 显示「12.60」—— 最后一位永远进不去。
   *   这就是「输入数字卡 / 打不进去」的一种：不是性能问题，是受控值在跟用户对着干。
   *
   * 现在输入期间原样显示用户打的字符串（`amtText`），
   * 失焦后再回到规范化显示；`amount_cents` 照旧同步更新，保存逻辑不变。
   */
  const [amtText, setAmtText] = useState<string|null>(null);
  /** 失焦后回显的规范化金额（元）。抽成变量是为了让 JSX 里的 value 保持纯净：
   *  `value={amtText ?? amtNorm}` —— 输入期间原样显示草稿，不被 toFixed 重排。 */
  const amtNorm = editing ? (editing.amount_cents / 100).toFixed(2) : '';

  // ★ v4.62.0 T-D04：scope 打标 + 目标透视所需的下拉数据源
  const [games, setGames] = useState<GameOpt[]>([]);
  const [accounts, setAccounts] = useState<AcctOpt[]>([]);
  const [characters, setCharacters] = useState<CharOpt[]>([]);
  // ★ v4.148.0：三个下拉数据源加载失败不再静默——区分「读取失败」与「确实为空」
  const [listsErr, setListsErr] = useState<string | null>(null);

  // 目标透视区状态
  const [tLevel, setTLevel] = useState<'global'|'game'|'account'|'character'>('global');
  const [tRef, setTRef] = useState<number|''>('');
  const [tResult, setTResult] = useState<TargetCostResult|null>(null);
  const [tLoading, setTLoading] = useState(false);

  const loadItems = useCallback(async()=>{
    try{ setItems(await invoke<CostItem[]>('list_costs')); }
    catch(e){ console.error(e); toast.err(`成本项加载失败：${e}`); }
  },[]);

  const loadLists = useCallback(async()=>{
    setListsErr(null);
    try{
      const gs = await invoke<GameOpt[]>('list_games');
      setGames(gs.map(g=>({ id:g.id, code:g.code, name_cn:g.name_cn })));
      const acs = await invoke<AcctOpt[]>('list_accounts');
      setAccounts(acs.map(a=>({ id:a.id, label:a.label, game_id:a.game_id })));
      const chs = await invoke<CharOpt[]>('list_characters', { accountId: 0 });
      setCharacters(chs.map(c=>({ id:c.id, account_id:c.account_id, account_label:c.account_label, name:c.name })));
    }catch(e){
      // ★ v4.148.0：原来只有 console.error，下拉全空且无提示，
      //   用户会误以为「没有游戏/账号/角色」。如实报错 + 可重试。
      setListsErr(String(e));
      toast.err(`游戏/账号/角色列表加载失败：${e}`);
    }
  },[]);

  useEffect(()=>{ loadItems(); loadLists(); },[loadItems, loadLists]);

  const run = async () => {
    setLoading(true);
    try{
      const r = await invoke<AllocationResult>('allocate_cost', {
        req:{ days, play_minutes:minutes, revenue_cents: Math.round(parseFloat(revenue||'0')*100), game_id:null }
      });
      setResult(r);
    }catch(e){
      console.error(e);
      toast.err(`成本反摊计算失败：${e}`);
    }
    finally{setLoading(false);}
  };

  const save = async (it:CostItem) => {
    try{
      await invoke('save_cost', { cost:{
        id: isNew ? null : it.id,
        name: it.name, kind: it.kind, amount_cents: it.amount_cents,
        period: it.period, scope: normScope(it.scope), scope_ref: it.scope_ref,
        game_id: null, useful_life_months: it.useful_life_months, note: null,
      }});
      setEditing(null); setIsNew(false); loadItems();
    }catch(e){ alert('保存失败：'+e); }
  };

  const toggle = async (it:CostItem) => {
    await save({...it, name:it.name});
  };

  const delCost = async (it:CostItem) => {
    if (!window.confirm(`删除成本项「${it.name}」？删除后无法恢复。`)) return;
    try {
      await invoke('delete_cost', { id: it.id });
      toast.ok('已删除');
      loadItems();
    } catch (e) { toast.err(String(e)); }
  };

  // ★ v4.62.0 T-D04：目标成本透视
  const runTarget = async () => {
    setTLoading(true);
    try{
      const req:any = { game_id:null, account_id:null, character_id:null };
      if (tLevel === 'game' && tRef !== '') req.game_id = tRef;
      if (tLevel === 'account' && tRef !== '') req.account_id = tRef;
      if (tLevel === 'character' && tRef !== '') req.character_id = tRef;
      const r = await invoke<TargetCostResult>('cost_by_target', { req });
      setTResult(r);
    }catch(e){
      console.error(e);
      toast.err(`目标成本透视失败：${e}`);
    }
    finally{ setTLoading(false); }
  };

  const blank: CostItem = {
    id:0, name:'', kind:'other', kind_label:'其他', amount_cents:0,
    period:'month', period_label:'每月', scope:'global', scope_ref:null,
    useful_life_months:null, enabled:true, hourly_cost_cents:0,
  };

  // scope 下拉数据源（按编辑框当前 scope 选）
  const scopeRefs = () => {
    const s = normScope(editing?.scope || 'global');
    if (s === 'game') return games.map(g=>({ id:g.id, label:g.name_cn }));
    if (s === 'account') return accounts.map(a=>({ id:a.id, label:a.label }));
    if (s === 'character') return characters.map(c=>({ id:c.id, label:`${c.name}（${c.account_label}）` }));
    return [];
  };
  // 目标透视区的下拉数据源（按 tLevel 选）
  const targetRefs = () => {
    if (tLevel === 'game') return games.map(g=>({ id:g.id, label:g.name_cn }));
    if (tLevel === 'account') return accounts.map(a=>({ id:a.id, label:a.label }));
    if (tLevel === 'character') return characters.map(c=>({ id:c.id, label:`${c.name}（${c.account_label}）` }));
    return [];
  };

  const matchedBadge = (m:string) => {
    const map:Record<string,string> = { global:'全局', game:'该游戏', account:'该账号', character:'该角色' };
    return map[m] || m;
  };

  return (
    <div className="cst">
      <div className="cp-warn">
        <b>不登记不代表没成本</b> · seed 里的成本项是示例金额且默认禁用 ·
        启用并改成你的真实支出后，时薪才是准的
      </div>

      {listsErr && (
        <div className="cp-warn" style={{ color: '#ffb4b4' }}>
          <b>游戏/账号/角色列表加载失败</b> · 相关下拉暂不可用：{listsErr}
          <button className="cd-btn" style={{ marginLeft: 8 }} onClick={() => void loadLists()}>重试</button>
        </div>
      )}

      <div className="cp-form">
        <label className="cp-f">统计天数
          <input className="cp-in" type="number" value={days} onChange={(e)=>setDays(Number(e.target.value))} /></label>
        <label className="cp-f">游戏分钟
          <input className="cp-in" type="number" value={minutes} onChange={(e)=>setMinutes(Number(e.target.value))} /></label>
        <label className="cp-f">毛收入（元）
          <input className="cp-in" value={revenue} placeholder="1200" onChange={(e)=>setRevenue(e.target.value)} /></label>
        <button className="cp-run" onClick={run} disabled={loading}>{loading?'计算中…':'计算'}</button>
      </div>

      {result && (
        <div className="cp-result">
          <div className="cp-grid">
            <div className="cp-cell"><span>名义时薪</span><b>{yuan(Math.round(result.gross_hourly_cents))} 元</b></div>
            <div className={result.cost_ready ? 'cp-cell hl' : 'cp-cell hl cp-pending'}>
              <span>真实时薪</span>
              <b>{result.cost_ready
                    ? <>{yuan(Math.round(result.net_hourly_cents))} 元</>
                    : <>未算 · 等成本数据</>}</b>
            </div>
            <div className="cp-cell"><span>总成本</span>
              <b>{result.cost_ready ? `${yuan(result.total_cost_cents)} 元` : '—（未登记）'}</b>
            </div>
            <div className="cp-cell">
              <span>{result.cost_ready ? '净利润' : '毛利（未扣成本）'}</span>
              <b className={result.is_loss?'bad':''}>{yuan(result.cost_ready ? result.net_cents : result.revenue_cents)} 元</b>
            </div>
          </div>
          {result.hint && <div className="cp-hint">{result.hint}</div>}
        </div>
      )}

      <div className="cp-sec">
        <div className="cp-sec-hd">
          <span className="cp-sec-t">成本项</span>
          <button className="af-btn sm" onClick={()=>{setEditing({...blank});setIsNew(true);}}>+ 新增</button>
        </div>

        {items.length===0 ? (
          <div className="cp-note">还没有成本项。点「新增」把点卡、月卡、电费、硬件折旧登记进来。</div>
        ) : (
          <div className="af-list">
            {items.map(it=>(
              <div key={it.id} className={`af-card ${it.enabled?'':'off'}`}>
                <div className="af-hd">
                  <span className="af-sname">{it.name}</span>
                  <span className="bd bd-gray">{it.kind_label}</span>
                  <span className="bd bd-gray">{it.period_label}</span>
                  {normScope(it.scope) !== 'global' && it.scope_ref != null &&
                    <span className="bd bd-gray">专属#{it.scope_ref}</span>}
                  {!it.enabled && <span className="bd bd-gray">已禁用</span>}
                  <button className="af-btn sm" onClick={()=>{setEditing(it);setIsNew(false);}}>编辑</button>
                  <button className="af-btn ghost sm" onClick={()=>toggle({...it,name:it.name})}>
                    {it.enabled?'禁用':'启用'}
                  </button>
                  <button className="af-btn ghost sm" onClick={()=>delCost(it)}>删除</button>
                </div>
                <div className="af-times">
                  <div><span>金额</span><b>{yuan(it.amount_cents)} 元</b></div>
                  <div><span>折算时薪</span><b>{yuan(Math.round(it.hourly_cost_cents))} 元/时</b></div>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {/* ★ v4.62.0 T-D04：养成 / Build 目标成本透视 */}
      <div className="cp-sec">
        <div className="cp-sec-hd">
          <span className="cp-sec-t">养成目标成本透视</span>
          <button className="af-btn sm" onClick={runTarget} disabled={tLoading}>{tLoading?'计算中…':'计算'}</button>
        </div>
        <Note kind="info">
          把成本项按「专属范围」聚到某个游戏 / 账号 / 角色。全局成本（电费、宽带、整机折旧）始终并入。
          没给某目标登记专属成本项时，这里只并入全局成本——不会凭空编一个养成费用。
        </Note>

        <div className="cp-form" style={{marginTop:8}}>
          <label className="cp-f">目标层级
            <select className="cp-in" value={tLevel}
              onChange={(e)=>{ setTLevel(e.target.value as any); setTRef(''); setTResult(null); }}>
              {SCOPES.map(s=><option key={s.v} value={s.v}>{s.l}</option>)}
            </select>
          </label>
          {tLevel !== 'global' && (
            <label className="cp-f">{tLevel==='game'?'选择游戏':tLevel==='account'?'选择账号':'选择角色'}
              <select className="cp-in" value={tRef}
                onChange={(e)=>{ setTRef(e.target.value?Number(e.target.value):''); setTResult(null); }}>
                <option value="">请选择</option>
                {targetRefs().map(o=><option key={o.id} value={o.id}>{o.label}</option>)}
              </select>
            </label>
          )}
        </div>

        {tResult && (
          <div className="cp-result" style={{marginTop:10}}>
            <div className="cp-hint"><b>{tResult.target_label}</b></div>
            {!tResult.has_target_scoped && tLevel !== 'global' && (
              <div className="cp-note" style={{marginTop:6}}>
                该目标还没有专属成本项；当前只并入全局成本（电费 / 宽带 / 整机折旧等）。
                要给这个号单独记一笔，在上方成本项里把「专属范围」设成对应游戏 / 账号 / 角色。
              </div>
            )}
            {tResult.lines.length === 0 ? (
              <div className="cp-note" style={{marginTop:6}}>还没有任何启用的成本项。</div>
            ) : (
              <>
                <div className="cp-grid">
                  <div className="cp-cell"><span>累计一次性投入</span><b>{yuan(tResult.total_one_time_cents)} 元</b></div>
                  <div className="cp-cell hl"><span>月度运行成本</span><b>{yuan(tResult.monthly_run_rate_cents)} 元/月</b></div>
                  <div className="cp-cell"><span>计入成本项</span><b>{tResult.lines.length} 条</b></div>
                  <div className="cp-cell"><span>其中专属</span><b>{tResult.has_target_scoped ? '有' : '仅全局'}</b></div>
                </div>

                {tResult.by_kind.length > 0 && (
                  <div style={{marginTop:10}}>
                    <div className="cp-sec-t" style={{marginBottom:6}}>按类型拆分</div>
                    <div className="af-list">
                      {tResult.by_kind.map(k=>(
                        <div key={k.kind} className="af-card">
                          <div className="af-hd">
                            <span className="af-sname">{k.kind_label}</span>
                            {k.one_time_cents > 0 &&
                              <span className="bd bd-gray">一次性 {yuan(k.one_time_cents)} 元</span>}
                            <span className="bd bd-gray">{yuan(k.monthly_cents)} 元/月</span>
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                <div style={{marginTop:10}}>
                  <div className="cp-sec-t" style={{marginBottom:6}}>明细</div>
                  <div className="af-list">
                    {tResult.lines.map(l=>(
                      <div key={l.id} className="af-card">
                        <div className="af-hd">
                          <span className="af-sname">{l.name}</span>
                          <span className="bd bd-gray">{l.kind_label}</span>
                          <span className="bd bd-gray">{l.period_label}</span>
                          <span className="bd">{matchedBadge(l.matched_by)}</span>
                        </div>
                        <div className="af-times">
                          <div><span>金额</span><b>{yuan(l.amount_cents)} 元</b></div>
                          <div><span>折算到月</span>
                            <b>{l.period === 'one_time'
                              ? `月折旧 ${yuan(l.monthly_cents)} 元`
                              : `${yuan(l.monthly_cents)} 元/月`}</b></div>
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              </>
            )}
          </div>
        )}
        {!tResult && <div className="cp-note" style={{marginTop:8}}>选择目标层级后点「计算」。</div>}
      </div>

      {editing && (
        <div className="cd-mask" onClick={()=>setEditing(null)}>
          <div className="cd" onClick={(e)=>e.stopPropagation()}>
            <div className="cd-title">{isNew?'新增成本项':'编辑成本项'}</div>
            <div className="cd-sub">填你的真实支出。一次性支出（硬件）可填使用月数，会按月折旧。</div>
            <div className="cd-list">
              <div className="cd-row cf-custom">
                <div className="cd-item"><span className="cd-iname">名称</span></div>
                <input className="cd-input" style={{minWidth:200}} value={editing.name}
                  placeholder="如 月卡 / 电费"
                  onChange={(e)=>setEditing({...editing,name:e.target.value})} />
              </div>
              <div className="cd-row cf-custom">
                <div className="cd-item"><span className="cd-iname">类型</span></div>
                <select className="cd-input" value={editing.kind}
                  onChange={(e)=>setEditing({...editing,kind:e.target.value})}>
                  {KINDS.map(k=><option key={k.v} value={k.v}>{k.l}</option>)}
                </select>
              </div>
              <div className="cd-row cf-custom">
                <div className="cd-item"><span className="cd-iname">金额（元）</span></div>
                <input className="cd-input" type="number" step="0.01" inputMode="decimal" autoComplete="off"
                  value={amtText ?? amtNorm}
                  onChange={(e)=>{
                    const v = e.target.value;
                    setAmtText(v);              // 输入中原样回显，不被 toFixed 重排
                    const n = Number(v);
                    if (v.trim() !== '' && Number.isFinite(n)) {
                      setEditing({...editing, amount_cents: Math.round(n*100)});
                    }
                  }}
                  onBlur={()=>setAmtText(null)} /* 失焦回到规范化显示 */
                />
              </div>
              <div className="cd-row cf-custom">
                <div className="cd-item"><span className="cd-iname">周期</span></div>
                <select className="cd-input" value={editing.period}
                  onChange={(e)=>setEditing({...editing,period:e.target.value})}>
                  {PERIODS.map(p=><option key={p.v} value={p.v}>{p.l}</option>)}
                </select>
              </div>
              <div className="cd-row cf-custom">
                <div className="cd-item"><span className="cd-iname">专属范围</span></div>
                <select className="cd-input" value={normScope(editing.scope)}
                  onChange={(e)=>setEditing({...editing, scope:e.target.value, scope_ref:null })}>
                  {SCOPES.map(s=><option key={s.v} value={s.v}>{s.l}</option>)}
                </select>
              </div>
              {normScope(editing.scope) !== 'global' && (
                <div className="cd-row cf-custom">
                  <div className="cd-item"><span className="cd-iname">
                    {normScope(editing.scope)==='game'?'游戏':normScope(editing.scope)==='account'?'账号':'角色'}
                  </span></div>
                  <select className="cd-input" value={editing.scope_ref ?? ''}
                    onChange={(e)=>setEditing({...editing, scope_ref: e.target.value?Number(e.target.value):null })}>
                    <option value="">请选择</option>
                    {scopeRefs().map(o=><option key={o.id} value={o.id}>{o.label}</option>)}
                  </select>
                </div>
              )}
              {editing.period==='one_time' && (
                <div className="cd-row cf-custom">
                  <div className="cd-item"><span className="cd-iname">使用月数</span><span className="cd-need">用于折旧</span></div>
                  <input className="cd-input" type="number" value={editing.useful_life_months??36}
                    onChange={(e)=>setEditing({...editing,useful_life_months:Number(e.target.value)})} />
                </div>
              )}
            </div>
            <div className="cd-actions">
              <button className="cd-btn" onClick={()=>setEditing(null)}>取消</button>
              <button className="cd-btn primary" onClick={()=>save(editing)} disabled={!editing.name}>
                保存
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
