// T-TASK-08 数据过期扫描与版本绑定
//
// ★ 核心：游戏一更新，之前填的产出值可能全变了。
//   扫描只做标记，绝不自动改你的数据。你核对一次，它就不吵了。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Btn, LoadFailed } from '../../design/ui';
import { toast } from '../../design/toast';

interface StaleItem {
  level: string; label: string; css: string; weight: number;
  target_type: string; target_id: number;
  game_code: string; game_name: string;
  title: string; item_key: string | null; value_text: string | null;
  confidence: string; as_of: number | null;
  age_days: number | null; remain_days: number | null;
  bound_version: string | null; current_version: string | null;
  action: string;
}

interface ScanResult {
  scanned_at: number;
  /**
   * ★ v4.49.2：字段名照抄后端 —— 它**不是**「扫到的总数」，是「其中多少条需要注意」。
   * 原名 `total`，名字比含义大一圈，于是下面列表空态拿它当"扫到的总数"用，
   * 空库时得出「数据全部有效」（一个条目都没扫到，却声称全部有效 = 空真陈述）。
   */
  attention: number;
  /**
   * 本次**真正扫到**的条目总数（= attention + fresh）。
   * 靠它区分两个长得一模一样的 0：
   *   evaluated === 0                  → 什么都没扫到，**无从判断**
   *   attention === 0 && evaluated > 0 → 真的都有效
   */
  evaluated: number;
  fresh: number; unknown: number; stale: number; expired: number; review: number;
  items: StaleItem[]; health_score: number; hint: string | null;
  /**
   * ★ v4.41.0：本次是否真的扫到了可评分的数据。false = 一条都没有。
   * 旧版空库 health_score 返回 100，界面渲染成绿色大号「100 数据健康分」——
   * 一条数据都没有却像满分（假绿）。现在由本字段决定显示「—」还是显示分数。
   */
  scored: boolean;
}

const LEVEL_FILTERS = [
  { key: 'all', label: '全部' },
  { key: 'review', label: '版本失效' },
  { key: 'expired', label: '已过期' },
  { key: 'stale', label: '待核实' },
  { key: 'unknown', label: '来源不明' },
];

export function StalenessBoard({ gameId, defaultGameId }: {
  /**
   * 扫描范围：`null` = **全部游戏**。
   * ★ 这是有意的，不是漏传：数据体检的用途就是"一次看完所有游戏里哪些数据过期了"，
   *   按当前游戏缩窄反而会让你看不见别的游戏。App 里那句 `gameId={null}` 别改成当前游戏。
   */
  gameId: number | null;
  /** 「版本记录」页默认选中的游戏 —— 取顶栏上下文里选的那个 */
  defaultGameId: number;
}) {
  const [res, setRes] = useState<ScanResult | null>(null);
  const [loading, setLoading] = useState(true);
  const [filter, setFilter] = useState('all');
  const [verifying, setVerifying] = useState<StaleItem | null>(null);
  const [tab, setTab] = useState<'list' | 'version'>('list');
  const [versions, setVersions] = useState<any[]>([]);
  // ★ v4.48.0：读取失败要与「确实没有版本记录」分开
  const [err, setErr] = useState<string | null>(null);
  const [games, setGames] = useState<{ id: number; code: string; name_cn: string }[]>([]);
  /**
   * ★ v4.2.0：原来是 `useState<number>(1)` —— 写死的自增主键。
   *   1 号游戏未必是你在玩的那个，于是"登记客户端版本"会把版本号挂到**别的游戏**上，
   *   而版本记录一挂错，绑定旧版本的数据就会被大面积误判为「版本失效」。
   *   现在默认取顶栏当前游戏；读不到游戏列表时**留空**并说明，不猜。
   */
  const [vGameId, setVGameId] = useState<number | null>(null);
  const [vVer, setVVer] = useState('');
  const [vMajor, setVMajor] = useState(false);
  const [vMsg, setVMsg] = useState<string | null>(null);

  /** 扫描（范围 = 全部游戏 / 指定游戏） */
  const scan = useCallback(async () => {
    setLoading(true);
    try {
      setRes(await invoke<ScanResult>('scan_staleness', { gameId }));
    } catch (e) {
      console.error(e);
      // ★ 不用上面的 err —— 那个是「版本记录」专用，重试入口指向 loadVersions，
      //   串台会让用户看到「游戏版本记录读取失败」而实际坏的是扫描。
      toast.err(`过期扫描失败：${e}`);
    } finally {
      setLoading(false);
    }
  }, [gameId]);

  /** 版本记录（范围 = 单个游戏） */
  const loadVersions = useCallback(async (gid: number | null) => {
    if (gid === null) { setVersions([]); return; }
    try { setVersions(await invoke<any[]>('list_game_versions', { gameId: gid })); }
    catch (e) {
      // ★ v4.48.0：原来 `catch { setVersions([]) }` —— 版本记录取不到时
      //   静默变成"没有版本记录"，而那一栏正是判断游戏版本是否已核对的依据。
      setErr(String(e));
      setVersions([]);
    }
  }, []);

  // ★ v4.2.0：原来扫描与版本记录挤在同一个 useCallback（依赖 [gameId, vGameId]），
  //   结果是「在版本记录里换个游戏」会顺带把整张过期扫描重跑一遍 —— 又慢又出人意料。
  //   现在两件事各自独立：切游戏只重拉版本记录。
  useEffect(() => { void scan(); }, [scan]);

  useEffect(() => {
    void (async () => {
      try { setGames(await invoke<any[]>('list_games')); }
      catch (e) {
        // ★ v4.145.0：游戏列表取不到 ≠ 没有游戏。原来静默 setGames([])
        //   让整页表现成"空数据"，无法区分故障与真空（与 loadVersions 同类）。
        setErr('游戏列表加载失败：' + String(e));
        setGames([]);
      }
    })();
  }, []);

  // 游戏列表到位后定默认值：优先顶栏当前游戏，其次第一个；**一个都没有就留空**
  useEffect(() => {
    if (!games.length) return;
    setVGameId((prev) => {
      if (prev !== null && games.some((g) => g.id === prev)) return prev;
      return games.find((g) => g.id === defaultGameId)?.id ?? games[0].id;
    });
  }, [games, defaultGameId]);

  useEffect(() => { void loadVersions(vGameId); }, [loadVersions, vGameId]);

  if (loading) return <div className="tb-loading" role="status">扫描中…</div>;

  // ★ v4.48.0：版本记录取不到 ≠ 没有版本记录。
  //   那一栏是判断「游戏版本是否已核对」的依据，吞掉失败会让用户
  //   以为自己的游戏还没被核过，从而放心地继续用旧数据。
  if (err) return (
    <LoadFailed what="游戏版本记录" err={err} onRetry={() => { setErr(null); void loadVersions(vGameId); }} />
  );
  // 失败必须给出独立错误态 + 重试入口，不能只留一行字让用户去重启软件
  if (!res) return (
    <div className="tb-loading tb-nospin" role="alert">
      扫描失败
      <Btn kind="primary" onClick={() => void scan()}>重试</Btn>
    </div>
  );

  const shown = filter === 'all' ? res.items : res.items.filter((i) => i.level === filter);

  // ★ v4.41.0：没有可评分数据时画「—」（灰），不画分数。
  //   旧版空库 health_score=100 → 绿色大号 100，看起来像"数据都核实过了"。
  const noData = res.scored === false;
  const scoreColor = noData
    ? '#9CA3AF'
    : res.health_score >= 80 ? '#6EE7B7' : res.health_score >= 50 ? '#FDBA74' : '#FCA5A5';

  return (
    <div className="sl">
      <div className="sl-top">
        <div className="sl-score">
          <div className="sl-sv" style={{ color: scoreColor }}>
            {noData ? '—' : res.health_score}
          </div>
          <div className="sl-sl">{noData ? '无可评分数据' : '数据健康分'}</div>
        </div>
        <div className="sl-counts">
          <div className="sl-c fresh"><b>{res.fresh}</b><span>仍然有效</span></div>
          <div className="sl-c review"><b>{res.review}</b><span>版本失效</span></div>
          <div className="sl-c expired"><b>{res.expired}</b><span>已过期</span></div>
          <div className="sl-c stale"><b>{res.stale}</b><span>待核实</span></div>
          <div className="sl-c unknown"><b>{res.unknown}</b><span>来源不明</span></div>
        </div>
        <button className="sl-rescan" onClick={() => void scan()}>重新扫描</button>
      </div>

      {res.hint && <div className="cp-hint">{res.hint}</div>}

      <div className="af-tabs">
        <button className={tab === 'list' ? 'af-t on' : 'af-t'} onClick={() => setTab('list')}>待处理</button>
        <button className={tab === 'version' ? 'af-t on' : 'af-t'} onClick={() => setTab('version')}>版本记录</button>
      </div>

      {tab === 'version' && (
        <div className="af-test">
          <div className="af-warn">
            <b>登记客户端版本</b> · 版本一变，绑定旧版本的数据会全部标记为「版本失效」 ·
            这是数据体检里优先级最高的一类
          </div>
          <div className="cp-form">
            {/* ★ v4.2.0：从"手填游戏 ID 数字框"改成下拉。
                原来要用户自己知道游戏在库里的自增主键是多少 —— 没人知道，
                于是十有八九就填了默认的 1，把版本号挂到了别的游戏上。 */}
            <label className="cp-f">游戏
              {games.length === 0 ? (
                <input className="cp-in" value="（读不到游戏列表）" disabled readOnly />
              ) : (
                <select className="cp-in" value={vGameId ?? ''}
                  onChange={(e) => setVGameId(Number(e.target.value))}>
                  {games.map((g) => (
                    <option key={g.id} value={g.id}>{g.name_cn}</option>
                  ))}
                </select>
              )}
            </label>
            <label className="cp-f">版本号
              <input className="cp-in" value={vVer} placeholder="如 1.0.3.15"
                onChange={(e) => setVVer(e.target.value)} /></label>
            <label className="bk-chk">
              <input type="checkbox" checked={vMajor}
                onChange={(e) => setVMajor(e.target.checked)} /> 重大改版
            </label>
            <button className="af-btn" onClick={async () => {
              if (!vVer.trim()) { setVMsg('请填版本号'); return; }
              // ★ 不猜游戏：没得选就直说，绝不回落到"默认 1 号游戏"
              if (vGameId === null) { setVMsg('请先选择游戏（游戏列表还没读到）'); return; }
              setVMsg(null);
              try {
                await invoke('record_game_version', { req: {
                  game_id: vGameId, version: vVer, released_at: null,
                  is_major: vMajor, note: null, source_url: null,
                }});
                setVVer(''); setVMsg('已登记');
                await loadVersions(vGameId);
                void scan();
              } catch (e: any) { setVMsg(String(e)); }
            }}>登记</button>
          </div>
          {vMsg && <div className="cp-hint">{vMsg}</div>}
          <div className="af-list">
            {versions.length === 0 ? (
              <div className="cp-note">
                {vGameId === null
                  ? '还没读到游戏列表，选不了游戏 —— 先确认「游戏」下拉是否为空。'
                  : '该游戏还没有版本记录。登记后，绑定旧版本的数据会被标记需复核。'}
              </div>
            ) : versions.map((v, i) => (
              <div key={i} className={`af-src ${v.is_current ? 'on' : ''}`}>
                <div className="af-hd">
                  <span className="af-sname">{v.version}</span>
                  {v.is_current && <span className="bd bd-ok">当前</span>}
                  {v.is_major && <span className="bd bd-red">重大改版</span>}
                </div>
                <div className="af-note">
                  检测于 {new Date(v.detected_at).toLocaleString('zh-CN')}
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {tab === 'list' && (<>
      <div className="sl-filters">
        {LEVEL_FILTERS.map((f) => (
          <button
            key={f.key}
            className={filter === f.key ? 'sl-f on' : 'sl-f'}
            onClick={() => setFilter(f.key)}
          >
            {f.label}
          </button>
        ))}
      </div>

      {/*
        ★ v4.49.2：这里原来只有一个分支 `res.total === 0` → 直接显示「数据全部有效」。
        而 `total` 的真实含义是「**需要注意**的条数」。空库时它同样是 0，
        于是「一条产出数据都没扫到」被显示成「数据全部有效 ✓」——
        这是**空真陈述**：对空集合断言"全部都有效"永远成立，但毫无信息。
        v4.41.0 给分数修了假绿（加了 `scored`），却漏了这个分支。
        ⇒ 拆成两支，并且跟 v4.41.0 同一条判据：**先看"扫到没有"，再看"有没有问题"**。
      */}
      {res.evaluated === 0 ? (
        <div className="tb-empty">
          <div className="tb-empty-icon">—</div>
          <div className="tb-empty-title">没有可核实的产出数据</div>
          <div className="tb-empty-desc">
            本次一条产出数据都没扫到，所以<b>无从判断</b>是否过期 —— 这不等于"数据都有效"。
            下一步：到「任务模板」给模板填上产出项，或先去打卡页完成一次任务，这里才会有东西可查。
          </div>
        </div>
      ) : res.attention === 0 ? (
        <div className="tb-empty">
          <div className="tb-empty-icon">✓</div>
          <div className="tb-empty-title">数据全部有效</div>
          <div className="tb-empty-desc">
            已扫描 {res.evaluated} 条产出数据，全部在有效期内，且没有版本变化导致的失效项。
          </div>
        </div>
      ) : shown.length === 0 ? (
        <div className="tb-empty">
          <div className="tb-empty-icon">✓</div>
          <div className="tb-empty-title">该类问题暂无</div>
        </div>
      ) : (
        <div className="sl-list">
          {shown.map((it, i) => (
            <div key={`${it.target_id}-${it.item_key}-${i}`} className={`sl-item ${it.level}`}>
              <div className="sl-main">
                <div className="sl-t">
                  <span className="sl-g">{it.game_name}</span>
                  <span className="sl-name">{it.title}</span>
                  {it.item_key && <span className="bd bd-gray">{it.item_key}</span>}
                  <span className={`bd ${it.css}`}>{it.label}</span>
                </div>
                <div className="sl-meta">
                  {it.value_text && <span className="sl-v">{it.value_text}</span>}
                  {it.age_days !== null && <span>{it.age_days} 天前的数据</span>}
                  {it.remain_days !== null && it.remain_days < 0 && (
                    <span className="sl-over">超期 {Math.abs(it.remain_days)} 天</span>
                  )}
                  {it.bound_version && it.current_version && it.bound_version !== it.current_version && (
                    <span className="sl-ver">
                      {it.bound_version} → {it.current_version}
                    </span>
                  )}
                </div>
                <div className="sl-action">{it.action}</div>
              </div>
              <button className="sl-btn" onClick={() => setVerifying(it)}>核实</button>
            </div>
          ))}
        </div>
      )}

      </>)}

      {verifying && (
        <VerifyDialog
          item={verifying}
          onClose={() => setVerifying(null)}
          onDone={() => { setVerifying(null); void scan(); }}
        />
      )}
    </div>
  );
}

function VerifyDialog({
  item, onClose, onDone,
}: { item: StaleItem; onClose: () => void; onDone: () => void }) {
  const [value, setValue] = useState('');
  const [result, setResult] = useState('confirmed');
  const [saving, setSaving] = useState(false);

  const save = async () => {
    setSaving(true);
    try {
      await invoke('verify_data', {
        req: {
          target_type: item.target_type,
          target_id: item.target_id,
          item_key: item.item_key,
          result,
          actual_value: value ? Number(value) : null,
          note: null,
          game_version: item.current_version,
        },
      });
      onDone();
    } catch (e) {
      console.error(e);
      alert('保存失败：' + e);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="cd-mask" onClick={onClose}>
      <div className="cd" onClick={(e) => e.stopPropagation()}>
        <div className="cd-title">{item.title}</div>
        <div className="cd-sub">
          {item.item_key ? `核实产出项「${item.item_key}」` : '核实该任务'}
          {item.value_text && <span style={{color:'var(--cyan)'}}> · 当前 {item.value_text}</span>}
        </div>

        <div className="cd-list">
          <div className="cd-row cf-custom">
            <div className="cd-item"><span className="cd-iname">核实结果</span></div>
            <select className="cd-input" value={result} onChange={(e) => setResult(e.target.value)}>
              <option value="confirmed">确认无误</option>
              <option value="corrected">修正为实际值</option>
              <option value="invalid">该项已失效</option>
            </select>
          </div>

          {result === 'corrected' && (
            <div className="cd-row cf-ok">
              <div className="cd-item"><span className="cd-iname">实际值</span><span className="cd-need">填游戏内真实数字</span></div>
              <input
                className="cd-input"
                type="number"
                value={value}
                placeholder="如 450000"
                onChange={(e) => setValue(e.target.value)}
              />
              <div className="cd-badge">
                填一次就会成为你自己的基准值，之后自动填入优先用它
              </div>
            </div>
          )}
        </div>

        <div className="cd-actions">
          <button className="cd-btn" onClick={onClose}>取消</button>
          <button className="cd-btn primary" onClick={save} disabled={saving}>
            {saving ? '保存中…' : '记录核实'}
          </button>
        </div>
      </div>
    </div>
  );
}
