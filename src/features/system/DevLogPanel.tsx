// T-CORE-13 开发日志与版本历史
//
// ★ 这个页面的存在意义：把软件交给任何 AI 时，
//   它打开就能看到「做到哪了、有哪些坑、下一步做什么」。

import { useCallback, useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { LoadFailed } from '../../design/ui';

interface DevEntry {
  task_id: string | null; module: string; title: string;
  status: string; owner: string | null; done_at: number | null;
  files: string[]; notes: string | null; pitfalls: string | null;
}

interface Todo {
  task_id: string | null; title: string; priority: string;
  depends_on: string | null; estimate: string | null;
  rationale: string; needs: string | null; status: string;
}

const STATUS_META: Record<string, { label: string; css: string }> = {
  done:    { label: '已完成', css: 'bd-ok' },
  wip:     { label: '进行中', css: 'bd-warn' },
  todo:    { label: '待做',   css: 'bd-gray' },
  blocked: { label: '阻塞',   css: 'bd-red' },
};

const MODULE_LABEL: Record<string, string> = {
  core: '核心', ui: '界面', data: '数据',
  infra: '工程', docs: '文档',
};

const PRI_CSS: Record<string, string> = { P0: 'bd-red', P1: 'bd-warn', P2: 'bd-gray' };

export function DevLogPanel() {
  const [ver, setVer] = useState<any>(null);
  const [tab, setTab] = useState<'log' | 'todo' | 'ver'>('log');
  const [log, setLog] = useState<DevEntry[]>([]);
  const [todos, setTodos] = useState<Todo[]>([]);
  const [vers, setVers] = useState<any[]>([]);
  const [sum, setSum] = useState<any>(null);
  const [mod, setMod] = useState<string>('all');
  /** ★ v4.60.2：读取失败 ≠ 没有记录。见下方 LoadFailed 分支 */
  const [err, setErr] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [l, t, v, s] = await Promise.all([
        invoke<DevEntry[]>('get_devlog', { module: mod === 'all' ? null : mod }),
        invoke<Todo[]>('get_devlog_todos'),
        invoke<any[]>('get_version_history'),
        invoke<any>('get_devlog_summary'),
      ]);
      setLog(l); setTodos(t); setVers(v); setSum(s);
      const cv = await invoke<any>('current_version').catch(() => null);
      setVer(cv);
      setErr(null);
    } catch (e) {
      console.error(e);
      // ★ 这个页面是「交给任何 AI 都能看懂做到哪了」的入口：
      //   读不出来却显示成空列表，等于让接手的人以为项目没有任何记录。
      setErr(String(e));
    }
  }, [mod]);

  useEffect(() => { load(); }, [load]);

  // 失败必须给出独立错误态 + 重试入口，不能只留一行字让用户去重启软件
  if (err) return <LoadFailed what="开发日志" err={err} onRetry={() => { setErr(null); void load(); }} />;

  return (
    <div className="dl">
      <div className="af-warn">
        <b>这一页是给继续开发的 AI 看的</b> · 包含每个模块的状态、
        踩过的坑与注意事项 · 交给其他 AI 时请让它先读这一页
      </div>

      {ver && (
        <div className="dl-ver">
          <span className="bd bd-ok">当前版本 {ver.version}</span>
          <span className="bd bd-gray">渠道 {ver.channel}</span>
          <span className="dl-ver-t">
            交给其他 AI 时，让它先读本页「待办」与「踩坑」两项
          </span>
        </div>
      )}

      {sum && (
        <div className="bk-stats">
          <div className="bk-s"><b>{sum.done}</b><span>已完成</span></div>
          <div className="bk-s"><b>{sum.wip}</b><span>进行中</span></div>
          <div className="bk-s"><b>{sum.todo}</b><span>待做</span></div>
          <div className="bk-s"><b>{sum.blocked}</b><span>阻塞</span></div>
          <div className="bk-s"><b>{sum.todos_p0}</b><span>P0 待办</span></div>
          <div className="bk-s"><b>v{sum.current_version}</b><span>当前版本</span></div>
        </div>
      )}

      <div className="af-tabs">
        <button className={tab==='log'?'af-t on':'af-t'} onClick={()=>setTab('log')}>开发日志</button>
        <button className={tab==='todo'?'af-t on':'af-t'} onClick={()=>setTab('todo')}>待办清单</button>
        <button className={tab==='ver'?'af-t on':'af-t'} onClick={()=>setTab('ver')}>版本历史</button>
      </div>

      {tab==='log' && (
        <>
          <div className="af-tabs">
            {['all','core','ui','data','infra','docs'].map(m=>(
              <button key={m} className={mod===m?'af-t on':'af-t'} onClick={()=>setMod(m)}>
                {m==='all'?'全部':MODULE_LABEL[m]}
              </button>
            ))}
          </div>
          <div className="af-list">
            {log.map((e,i)=>(
              <div key={i} className={`dl-card ${e.status}`}>
                <div className="af-hd">
                  {e.task_id && <span className="af-v">{e.task_id}</span>}
                  <span className="bd bd-gray">{MODULE_LABEL[e.module] ?? e.module}</span>
                  <span className={`bd ${STATUS_META[e.status]?.css ?? 'bd-gray'}`}>
                    {STATUS_META[e.status]?.label ?? e.status}
                  </span>
                  {e.owner && <span className="af-g">{e.owner}</span>}
                </div>
                <div className="af-name">{e.title}</div>
                {e.files.length > 0 && (
                  <div className="af-match">{e.files.join(' · ')}</div>
                )}
                {e.notes && <div className="dl-note"><b>说明</b>{e.notes}</div>}
                {e.pitfalls && <div className="dl-pit"><b>坑</b>{e.pitfalls}</div>}
              </div>
            ))}
          </div>
        </>
      )}

      {tab==='todo' && (
        <div className="af-list">
          {todos.map((t,i)=>(
            <div key={i} className="dl-card todo">
              <div className="af-hd">
                <span className={`bd ${PRI_CSS[t.priority]}`}>{t.priority}</span>
                {t.task_id && <span className="af-v">{t.task_id}</span>}
                {t.estimate && <span className="bd bd-gray">{t.estimate}</span>}
                {t.needs && <span className="bd bd-cyan">{t.needs}</span>}
              </div>
              <div className="af-name">{t.title}</div>
              <div className="dl-note"><b>为什么</b>{t.rationale}</div>
              {t.depends_on && <div className="af-match">依赖：{t.depends_on}</div>}
            </div>
          ))}
        </div>
      )}

      {tab==='ver' && (
        <div className="af-list">
          {vers.map((v:any,i:number)=>(
            <div key={i} className={`dl-card ${v.is_major?'major':''}`}>
              <div className="af-hd">
                <span className="af-sname">v{v.version}</span>
                <span className="bd bd-gray">{v.channel}</span>
                {v.is_major && <span className="bd bd-ok">重要更新</span>}
                {v.codename && <span className="af-g">{v.codename}</span>}
                <span className="af-v">
                  {new Date(v.released_at).toLocaleDateString('zh-CN')}
                </span>
              </div>
              <div className="af-name">{v.summary}</div>
              {v.upgrade_note && (
                <div className="dl-note"><b>升级注意</b>{v.upgrade_note}</div>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
