// T-UI-12 快捷键与只读浮窗设置
//
// ⚠️ 两个必须让用户看见的约束：
//   1. 热键只监听不回放——不向任何窗口（含游戏）发送按键
//   2. 浮窗强制鼠标穿透——click_through 恒为 true，不可关闭

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { notifyHotkeysChanged } from '../../design/hotkeys';

interface Hotkey {
  id:number; action:string; combo:string;
  is_global:boolean; enabled:boolean; label:string;
  description:string|null; is_builtin:boolean;
}

interface OverlayCfg {
  enabled:boolean; click_through:boolean;
  x:number; y:number; width:number; height:number; opacity:number;
  always_on_top:boolean; show_timer:boolean; show_today_income:boolean;
  show_next_task:boolean; show_quota:boolean; only_in_game:boolean;
}

export function SettingsPanel() {
  const [tab, setTab] = useState<'key'|'hud'>('key');
  const [keys, setKeys] = useState<Hotkey[]>([]);
  const [ov, setOv] = useState<OverlayCfg|null>(null);
  const [editing, setEditing] = useState<string|null>(null);
  const [combo, setCombo] = useState('');
  const [err, setErr] = useState<string|null>(null);
  // ★ 热键触发日志：热键「看着没反应」时，这里能证明它到底有没有被按下
  const [log, setLog] = useState<any[]>([]);
  const [hud, setHud] = useState<any>(null);

  const load = useCallback(async()=>{
    try{
      const today = new Date();
      const ds = `${today.getFullYear()}-${String(today.getMonth()+1).padStart(2,'0')}-${String(today.getDate()).padStart(2,'0')}`;
      const h = await invoke<any>('get_hud_data', { today: ds }).catch(() => null);
      setHud(h);
      const [k,o] = await Promise.all([
        invoke<Hotkey[]>('list_hotkeys'),
        invoke<OverlayCfg>('get_overlay_config'),
      ]);
      // ★ v4.158.0：原为静默置空，日志读失败被显示成「还没按过快捷键」。
      try { setLog(await invoke<any[]>('recent_hotkey_log', { limit: 15 })); }
      catch (e) { setLog([]); setErr(`热键日志读取失败：${e}（快捷键配置本身不受影响）`); }
      setKeys(k); setOv(o);
    }catch(e){
      console.error(e);
      // 热键/浮窗配置读不出来时，面板会静默显示成"还没配置过"
      setErr(`设置加载失败：${e}`);
    }
  },[]);
  useEffect(()=>{load();},[load]);

  const saveCombo = async (action:string) => {
    setErr(null);
    const ok = await invoke<boolean>('validate_hotkey',{combo});
    if (!ok) {
      setErr('无效组合：F1–F24 可裸用；其他键必须带 Ctrl/Alt/Shift（避免打字误触）');
      return;
    }
    try{
      await invoke('update_hotkey',{req:{action, combo, enabled:null, is_global:null}});
      setEditing(null); load();
      // ★ v4.2.0：告诉 App 重新注册一遍系统热键。
      //   没有这一步，「改键」只改了数据库 —— 系统上生效的仍是旧键，
      //   而帮助页会按表显示新键，界面从此说谎，非重启不可恢复。
      notifyHotkeysChanged();
    }catch(e:any){ setErr(String(e)); }
  };

  const toggleKey = async (k:Hotkey) => {
    await invoke('update_hotkey',{req:{action:k.action, combo:null, enabled:!k.enabled, is_global:null}});
    load();
    // 启停也要重绑：禁用的热键必须**真的**从系统上摘掉，而不是只在界面上变灰
    notifyHotkeysChanged();
  };

  const updateOv = async (patch:any) => {
    await invoke('update_overlay_config',{req:patch});
    load();
  };

  const emergency = async () => {
    if(!confirm('紧急停止会结束所有进行中的计时并关闭浮窗，确定？')) return;
    const r = await invoke<any>('emergency_stop_cmd');
    alert(`已停止 ${r.stopped_sessions} 个进行中的时段，浮窗已关闭`);
    load();
  };

  return (
    <div className="st2">
      <div className="af-tabs">
        <button className={tab==='key'?'af-t on':'af-t'} onClick={()=>setTab('key')}>快捷键</button>
        <button className={tab==='hud'?'af-t on':'af-t'} onClick={()=>setTab('hud')}>只读浮窗</button>
      </div>

      {tab==='key' && (
        <>
          <div className="af-warn">
            <b>热键只监听，不回放</b> · 不向任何窗口（含游戏）发送按键 ·
            仅用于触发本应用自身的记账与显示
          </div>
          {err && <div className="cp-hint bad">{err}</div>}
          <div className="af-list">
            {keys.map(k=>(
              <div key={k.id} className={`af-card ${k.enabled?'':'off'}`}>
                <div className="af-hd">
                  <span className="af-sname">{k.label}</span>
                  <span className="bd bd-gray">{k.action}</span>
                  {k.is_global && <span className="bd bd-ok">全局</span>}
                  {!k.enabled && <span className="bd bd-gray">已禁用</span>}
                </div>
                {k.description && <div className="af-note">{k.description}</div>}
                <div className="af-times">
                  {editing===k.action ? (
                    <>
                      <input className="cp-in" value={combo}
                        placeholder="如 Ctrl+Shift+B"
                        onChange={(e)=>setCombo(e.target.value)} />
                      <button className="af-btn" onClick={()=>saveCombo(k.action)}>保存</button>
                      <button className="af-btn ghost" onClick={()=>setEditing(null)}>取消</button>
                    </>
                  ) : (
                    <>
                      <div><span>按键</span><b className="keycap">{k.combo}</b></div>
                      <button className="af-btn sm" onClick={()=>{setEditing(k.action);setCombo(k.combo);}}>改键</button>
                      {k.action!=='emergency_stop' && (
                        <button className="af-btn ghost sm" onClick={()=>toggleKey(k)}>
                          {k.enabled?'禁用':'启用'}
                        </button>
                      )}
                    </>
                  )}
                </div>
                {k.action==='emergency_stop' && (
                  <div className="af-acts">
                    <button className="af-btn" onClick={emergency}>立即紧急停止</button>
                  </div>
                )}
              </div>
            ))}
          </div>

          <div className="af-log">
            <div className="af-log-hd">
              最近触发（{log.length}）
              <span className="af-log-tip">
                热键没反应时看这里：有记录说明已触发，是后续动作的问题
              </span>
            </div>
            {log.length === 0 ? (
              <div className="af-log-empty">暂无触发记录</div>
            ) : (
              <div className="af-log-list">
                {log.map((l, i) => (
                  <div key={i} className="af-log-item">
                    <span className="af-log-t">
                      {l.triggered_at ? new Date(l.triggered_at).toLocaleString('zh-CN') : '—'}
                    </span>
                    <span className="af-log-a">{l.action ?? '—'}</span>
                    <span className={/fail|error|失败/i.test(String(l.result ?? '')) ? 'af-log-s bad' : 'af-log-s'}>
                      {l.result ?? '已执行'}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>
        </>
      )}

      {tab==='hud' && ov && (
        <>
          <div className="af-warn">
            <b>浮窗强制鼠标穿透</b> · click-through 恒为开启且不可关闭 ·
            鼠标直接穿透到游戏，浮窗只显示不接收输入
          </div>
          <div className="af-card">
            <div className="af-hd">
              <span className="af-sname">浮窗状态</span>
              <span className={ov.enabled?'bd bd-ok':'bd bd-gray'}>{ov.enabled?'已开启':'已关闭'}</span>
              <button className="af-btn sm" onClick={()=>updateOv({enabled:!ov.enabled})}>
                {ov.enabled?'关闭':'开启'}
              </button>
            </div>
            <div className="af-name">穿透状态：{ov.click_through?'已强制开启 ✓':'异常'}</div>
          </div>

          <div className="af-card">
            <div className="af-hd">
              <span className="af-sname">实时预览</span>
              <span className="bd bd-gray">当前数据</span>
            </div>
            <div className="af-note">这就是浮窗会显示的内容。没数据时显示占位，不会出现假的 0。</div>
            {hud ? (
              <div className="ov-row" style={{ gridTemplateColumns: 'repeat(3,1fr)', marginTop: 8 }}>
                <div className="ov-card" style={{ cursor: 'default' }}>
                  <span className="ov-cv">¥{((hud.income_cents ?? 0)/100).toFixed(2)}</span>
                  <span className="ov-cl">今日收益</span>
                </div>
                <div className="ov-card" style={{ cursor: 'default' }}>
                  <span className="ov-cv">
                    {hud.tasks_total > 0 ? `${hud.tasks_done} / ${hud.tasks_total}` : '—'}
                  </span>
                  <span className="ov-cl">任务进度</span>
                </div>
                <div className="ov-card" style={{ cursor: 'default' }}>
                  <span className="ov-cv">
                    {hud.running ? `${hud.running.elapsed_min} 分钟` : '未开始'}
                  </span>
                  <span className="ov-cl">{hud.running ? hud.running.account : '计时'}</span>
                </div>
              </div>
            ) : (
              <div className="af-note">加载中或暂无数据</div>
            )}
            {hud?.quota && (
              <div className="af-note" style={{ marginTop: 6 }}>
                额度：{hud.quota.account} {Math.round((hud.quota.rate ?? 0) * 100)}%
                （{hud.quota.used} / {hud.quota.limit}）
              </div>
            )}
          </div>

          <div className="af-card">
            <div className="af-hd"><span className="af-sname">显示内容</span></div>
            <div className="bk-tables">
              {[
                ['show_timer','计时'],['show_today_income','今日收益'],
                ['show_next_task','下一个任务'],['show_quota','额度'],['only_in_game','仅游戏中显示'],
              ].map(([key,label])=>(
                <label key={key as string} className="bk-chk">
                  <input type="checkbox" checked={(ov as any)[key as string]}
                    onChange={(e)=>updateOv({[key as string]: e.target.checked})} />
                  {label as string}
                </label>
              ))}
            </div>
          </div>

          <div className="af-card">
            <div className="af-hd"><span className="af-sname">外观</span></div>
            <div className="af-times">
              <label className="cp-f">宽
                <input className="cp-in" type="number" value={ov.width}
                  onChange={(e)=>updateOv({width:Number(e.target.value)})} /></label>
              <label className="cp-f">高
                <input className="cp-in" type="number" value={ov.height}
                  onChange={(e)=>updateOv({height:Number(e.target.value)})} /></label>
              <label className="cp-f">不透明度
                <input className="cp-in" type="number" value={ov.opacity}
                  onChange={(e)=>updateOv({opacity:Number(e.target.value)})} /></label>
              <label className="bk-chk">
                <input type="checkbox" checked={ov.always_on_top}
                  onChange={(e)=>updateOv({always_on_top:e.target.checked})} /> 始终置顶
              </label>
            </div>
            <div className="cp-note">
              宽高与透明度会自动夹取：宽 160–800、高 60–400、不透明度 20–100
              （低于 20 基本看不见，等于没开）。
            </div>
          </div>
        </>
      )}
    </div>
  );
}
