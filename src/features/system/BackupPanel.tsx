// T-DATA-10 导出 / 备份 / 恢复
//
// ★ 隐私底线写死在界面上：本库从不存储明文账号密码（凭证一律 Windows DPAPI 加密），
//   导出走白名单不含凭证，备份为整库快照（含加密密文，仅本机可解）。

import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { clearAsyncCache } from '../../design/useLatestAsync';
import { BundlePanel } from './BundlePanel';
import { formatBytes } from '../../design/format';
import { isBlank, oneOf } from '../../design/validate';
import { downloadBlob, errText } from '../../design/feedback';

interface Stats { games:number; accounts:number; characters:number; tasks:number;
  completions:number; observations:number; calibrations:number; events:number;
  rates:number; backups:number; }

interface BackupItem {
  id:number; file_path:string; kind:string; size_bytes:number;
  games_count:number; accounts_count:number; tasks_count:number;
  events_count:number; completions_count:number;
  app_version:string|null; note:string|null; created_at:number; exists:boolean;
}

const KIND_LABEL: Record<string,string> = {
  manual:'手动', auto:'自动', pre_migration:'迁移前',
  pre_restore:'恢复前', export:'导出',
};

// ★ v4.137.0：三处体积格式原本各自为政（1 位 / 2 位小数、有无 GB 档），
//   同一个 3.2 MB 在备份页、整机包页、缓存页显示成三种样子。统一委托共享实现。
const fmtSize = (b:number) => formatBytes(b);

const fmtTime = (ms:number) =>
  new Date(ms).toLocaleString('zh-CN',{month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit'});

const EXPORT_TABLES = [
  { key:'tasks', label:'任务模板' },
  { key:'completions', label:'完成记录' },
  { key:'observations', label:'实测样本' },
  { key:'calibrations', label:'校准值' },
  { key:'events', label:'事件' },
  { key:'rates', label:'汇率记录' },
  { key:'costs', label:'成本项' },
  { key:'health', label:'健康快照' },
  { key:'versions', label:'版本记录' },
];

export function BackupPanel() {
  const [tab, setTab] = useState<'backup'|'export'|'restore'|'calib'|'media'|'bundle'>('backup');
  const [stats, setStats] = useState<Stats|null>(null);
  const [backups, setBackups] = useState<BackupItem[]>([]);
  const [dir, setDir] = useState('');
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{t:'ok'|'err'; s:string}|null>(null);
  const [selTables, setSelTables] = useState<string[]>(['tasks','completions','observations']);
  const [format, setFormat] = useState('csv');
  // ★ 校准值导入导出：换机器/重装不丢「用出来的」经验值
  const [calibJson, setCalibJson] = useState('');
  const [calibMsg, setCalibMsg] = useState<string|null>(null);
  // ★ v4.114.0（M7）换机包：画廊 + 歌单（含本地字节）一次导出/导入。
  //   为什么需要它：画廊图与本地音频的**字节在文件系统里**，DB 备份只带元数据 ——
  //   换台机器恢复整库，看到的是「有记录、图全空」。换机包把字节一并带走。
  const [mediaMsg, setMediaMsg] = useState<string|null>(null);
  const mediaFileRef = useRef<HTMLInputElement|null>(null);

  // 导出校准值：导出为 JSON 文本，用户复制到别处或存文件
  const exportCalib = async () => {
    setBusy(true); setCalibMsg(null);
    try {
      const r = await invoke<any>('export_data_cmd', {
        req: { dir: '', format: 'json', scope: 'calibrations', game_id: null, tables: ['calibrations'] },
      });
      // 导出写文件；这里再给一份可直接复制的文本
      const n = await invoke<number>('export_calibrations_text_cmd').catch(() => 0);
      setCalibJson(typeof r === 'string' ? r : JSON.stringify(r, null, 2));
      setCalibMsg(`已导出${n ? ` ${n} 条` : ''}校准值，可复制保存到别处`);
    } catch (e) { setCalibMsg(`导出失败：${e}`); }
    finally { setBusy(false); }
  };

  const importCalib = async () => {
    if (!calibJson.trim()) { setCalibMsg('请先粘贴校准数据'); return; }
    setBusy(true); setCalibMsg(null);
    try {
      const n = await invoke<number>('import_calibrations_cmd', { json: calibJson });
      setCalibMsg(`导入成功：${n} 条校准值`);
      load();
    } catch (e) { setCalibMsg(`导入失败：${e}`); }
    finally { setBusy(false); }
  };

  const load = useCallback(async () => {
    try {
      const [s, b] = await Promise.all([
        invoke<Stats>('data_stats_cmd'),
        invoke<BackupItem[]>('list_backups_cmd'),
      ]);
      setStats(s); setBackups(b);
    } catch(e){
      console.error(e);
      // 统计与备份列表都读不出来时，界面会是一片空白 —— 必须把原因写进面板
      setMsg({ t:'err', s:`备份信息加载失败：${e}` });
    }
  }, []);
  useEffect(()=>{ load(); },[load]);
  // ★ v4.137.0：切页签必须清掉上一个页签的结果提示。
  //   否则「备份」页的成功/报错会一直挂在顶上，切到「导出」后像是这次操作的结果。
  useEffect(()=>{ setMsg(null); },[tab]);

  const doBackup = async () => {
    if (isBlank(dir)) { setMsg({t:'err',s:'请先填备份目录（不能只填空格）'}); return; }
    setBusy(true); setMsg(null);
    try {
      const r = await invoke<any>('create_backup_cmd', { req:{ dir: dir.trim(), kind:'manual', note:null, app_version:null, schema_version:null }});
      setMsg({t:'ok',s:`备份完成：${fmtSize(r.size_bytes)}，含 ${r.tasks_count} 条任务、${r.completions_count} 条完成记录`});
      load();
    } catch(e:any){ setMsg({t:'err',s: errText(e)}); }
    finally { setBusy(false); }
  };

  const doExport = async () => {
    if (isBlank(dir)) { setMsg({t:'err',s:'请先填导出目录（不能只填空格）'}); return; }
    const fmt = oneOf(format, ['csv', 'json'] as const, '导出格式');
    if (!fmt.ok) { setMsg({t:'err',s:fmt.reason}); return; }
    setBusy(true); setMsg(null);
    try {
      const r = await invoke<any>('export_data_cmd', { req:{ dir: dir.trim(), format: fmt.value, scope:'all', game_id:null, tables: selTables }});
      setMsg({t:'ok',s:`导出完成：${r.row_count} 行，${fmtSize(r.size_bytes)}`});
    } catch(e:any){ setMsg({t:'err',s: errText(e)}); }
    finally { setBusy(false); }
  };

  const doRestore = async (id:number) => {
    if (!confirm('恢复会用该备份覆盖当前数据。恢复前会自动再做一次安全备份，确定继续？')) return;
    setBusy(true); setMsg(null);
    try {
      const r = await invoke<any>('restore_backup_cmd', { req:{ backup_id:id, safety_dir: isBlank(dir) ? null : dir.trim() }});
      // ★ v4.89.4：恢复是热切换连接、即时生效，不再要求重启。
      //   但跨页签缓存（TTL 60s）里还压着恢复前的数据，不清掉的话切到别的页签
      //   会看到已经不存在的旧内容 —— 那是比「请重启」更隐蔽的界面说谎。
      clearAsyncCache();
      setMsg({t:'ok',s:r.message});
      load();
    } catch(e:any){ setMsg({t:'err',s: errText(e)}); }
    finally { setBusy(false); }
  };

  const doPrune = async () => {
    setBusy(true);
    try {
      const n = await invoke<number>('prune_backups_cmd', { keep:10 });
      setMsg({t:'ok',s:`已清理 ${n} 个旧备份（保留最近 10 个）`});
      load();
    } catch(e:any){ setMsg({t:'err',s:String(e)}); }
    finally { setBusy(false); }
  };

  // ── ★ v4.114.0（M7）换机包 ────────────────────────────────
  /** data:xxx;base64,YYY → 字节数组（导入时把包里的字节还原给后端） */
  const dataUrlToBytes = (dataUrl: string): number[] => {
    const m = dataUrl.match(/^data:([^;]+);base64,(.*)$/s);
    if (!m) return [];
    const bin = atob(m[2]);
    const out: number[] = new Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i) & 0xff;
    return out;
  };

  const exportMedia = async () => {
    setBusy(true); setMediaMsg(null);
    try {
      const imgs = await invoke<any[]>('list_gallery_images');
      const localIds = (imgs ?? []).filter((i: any) => i.kind === 'local').map((i: any) => i.id);
      const imgData = localIds.length
        ? await invoke<Record<string, string>>('get_gallery_images_data', { ids: localIds })
        : {};
      const tracks = (await invoke<any[]>('list_music_tracks')) ?? [];
      // 本地音频字节逐条取（与音乐面板导出同一条路径）
      const music: any[] = [];
      for (const t of tracks) {
        if (t.kind === 'local') {
          try {
            music.push({ ...t, dataUrl: await invoke<string>('get_music_track_data', { id: t.id }) });
          } catch {
            music.push(t); // 取不到字节也把条目带走，至少链接/标签不丢
          }
        } else {
          music.push(t);
        }
      }
      const payload = {
        v: 1,
        exportedAt: new Date().toISOString(),
        gallery: (imgs ?? []).map((i: any) => ({
          id: i.id, name: i.name, kind: i.kind, source_url: i.source_url,
          tags: i.tags, favorite: i.favorite, author: i.author, origin: i.origin,
          dataUrl: i.kind === 'local' ? (imgData as any)[i.id] : undefined,
        })),
        music,
      };
      const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
      // ★ v4.137.0：同步 revoke 会让 WebView2 还没接管的 blob 下载直接消失，
      //   界面却提示「已导出」。统一走延后释放的共享下载函数。
      downloadBlob(blob, `brickdeck-media-${(imgs ?? []).length}图-${tracks.length}曲.json`);
      const bytes = ((imgs ?? []).filter((i: any) => i.kind === 'local').length);
      setMediaMsg(`换机包已导出：${(imgs ?? []).length} 张图（本地 ${bytes} 张含像素）+ ${tracks.length} 首曲目`);
    } catch (e) {
      setMediaMsg(`导出失败：${errText(e)}`);
    } finally { setBusy(false); }
  };

  const importMedia = async (file: File) => {
    setBusy(true); setMediaMsg(null);
    try {
      const text = await file.text();
      const p = JSON.parse(text);
      const gi = Array.isArray(p.gallery) ? p.gallery : [];
      const mt = Array.isArray(p.music) ? p.music : [];
      let okG = 0, failG = 0, okM = 0, failM = 0;
      for (const g of gi) {
        try {
          await invoke('add_gallery_image', {
            req: {
              id: typeof g.id === 'string' && g.id ? g.id : `g${Date.now()}${Math.floor(Math.random() * 1e4)}`,
              name: String(g.name ?? '未命名'),
              kind: g.kind === 'remote' ? 'remote' : 'local',
              data: g.dataUrl ? dataUrlToBytes(g.dataUrl) : undefined,
              source_url: g.source_url ?? undefined,
              tags: g.tags ?? '[]',
              favorite: !!g.favorite,
              author: g.author ?? null,
              origin: g.origin ?? null,
            },
          });
          okG++;
        } catch { failG++; }
      }
      for (const t of mt) {
        try {
          await invoke('add_music_track', {
            req: {
              id: typeof t.id === 'string' && t.id ? t.id : `m${Date.now()}${Math.floor(Math.random() * 1e4)}`,
              title: String(t.title ?? '未命名'),
              kind: t.kind ?? 'remote',
              url: t.url ?? undefined,
              data: t.dataUrl ? dataUrlToBytes(t.dataUrl) : undefined,
              mime: t.mime ?? 'audio/mpeg',
              source: t.source ?? 'import',
              channel: t.channel ?? undefined,
              favorite: !!t.favorite,
              live: !!t.live,
              tags: t.tags ?? '[]',
            },
          });
          okM++;
        } catch { failM++; }
      }
      // ★ 诚实口径：逐条跳过并如实报失败数，不说「全部导入成功」
      const parts = [`画廊 ${okG} 张`, `曲目 ${okM} 首`];
      if (failG || failM) parts.push(`失败 ${failG + failM} 条（id 冲突或字节损坏，已跳过其余照常导入）`);
      setMediaMsg(`换机包导入完成：${parts.join(' · ')}`);
    } catch (e) {
      setMediaMsg(`导入失败：${e}`);
    } finally { setBusy(false); }
  };

  return (
    <div className="bk">
      <div className="af-warn">
        <b>本库从不存储明文密码</b>（账号凭证一律用 Windows DPAPI 加密） ·
        <b>导出</b>走白名单、不含凭证 ·
        <b>备份</b>为整库快照，含已加密的凭证密文（仅本机可解密） ·
        导出与备份前均会做一次敏感字段扫描，命中即中止
      </div>

      {stats && (
        <div className="bk-stats">
          {[
            ['游戏',stats.games],['账号',stats.accounts],['角色',stats.characters],
            ['任务',stats.tasks],['完成',stats.completions],['实测样本',stats.observations],
            ['校准',stats.calibrations],['事件',stats.events],['汇率',stats.rates],
          ].map(([l,v])=>(
            <div key={l as string} className="bk-s">
              <b>{v as number}</b><span>{l as string}</span>
            </div>
          ))}
        </div>
      )}

      <div className="af-tabs">
        <button className={tab==='backup'?'af-t on':'af-t'} onClick={()=>setTab('backup')}>备份</button>
        <button className={tab==='export'?'af-t on':'af-t'} onClick={()=>setTab('export')}>导出</button>
        <button className={tab==='restore'?'af-t on':'af-t'} onClick={()=>setTab('restore')}>恢复</button>
        <button className={tab==='calib'?'af-t on':'af-t'} onClick={()=>setTab('calib')}>校准迁移</button>
        <button className={tab==='media'?'af-t on':'af-t'} onClick={()=>setTab('media')}>换机包</button>
        <button className={tab==='bundle'?'af-t on':'af-t'} onClick={()=>setTab('bundle')}>整机包</button>
      </div>

      <label className="cp-f">
        目录路径（备份 / 导出 / 恢复前安全备份都用这个）
        <input className="cp-in" style={{minWidth:320}} value={dir}
          placeholder="如 D:\\BrickDeck\\backup"
          onChange={(e)=>setDir(e.target.value)} />
      </label>

      {msg && <div className={msg.t==='ok'?'cp-hint':'cp-hint bad'}>{msg.s}</div>}

      {tab==='backup' && (
        <>
          <div className="af-acts">
            <button className="af-btn" onClick={doBackup} disabled={busy}>
              {busy?'处理中…':'立即备份'}
            </button>
            <button className="af-btn ghost" onClick={doPrune} disabled={busy}>清理旧备份</button>
          </div>
          <div className="cp-note">
            备份用 SQLite 的 <b>VACUUM INTO</b>——在线一致性快照，不用停写，也不会产生半截文件。
          </div>
        </>
      )}

      {tab==='export' && (
        <>
          <div className="bk-tables">
            {EXPORT_TABLES.map(t=>(
              <label key={t.key} className="bk-chk">
                <input type="checkbox" checked={selTables.includes(t.key)}
                  onChange={(e)=>setSelTables(e.target.checked
                    ? [...selTables,t.key] : selTables.filter(x=>x!==t.key))} />
                {t.label}
              </label>
            ))}
          </div>
          <div className="af-acts">
            <select className="cp-in" value={format} onChange={(e)=>setFormat(e.target.value)}>
              <option value="csv">CSV</option>
              <option value="json">JSON</option>
            </select>
            <button className="af-btn" onClick={doExport} disabled={busy}>
              {busy?'导出中…':'导出'}
            </button>
          </div>
        </>
      )}

      {tab==='calib' && (
        <div className="tb-panel">
          <div className="tb-hint" style={{ marginBottom: 10 }}>
            校准值 = 你一次次实测后「用出来的」经验值，是这套系统里最宝贵的数据。
            换机器或重装前先导出，到新机器上粘贴导入即可。
          </div>
          <div className="tb-row">
            <button className="tb-btn primary" onClick={exportCalib} disabled={busy}>
              导出校准值
            </button>
            <button className="tb-btn" onClick={importCalib} disabled={busy || !calibJson.trim()}>
              导入粘贴内容
            </button>
          </div>
          {calibMsg && (
            <div className={calibMsg.includes('失败') ? 'tb-err' : 'imp-done'}>{calibMsg}</div>
          )}
          <textarea
            className="tb-textarea"
            rows={10}
            style={{ marginTop: 10 }}
            placeholder={'粘贴校准数据（JSON 数组），或从上方「导出校准值」生成后复制过来'}
            value={calibJson}
            onChange={(e) => setCalibJson(e.target.value)}
          />
          <div className="tb-hint" style={{ marginTop: 8 }}>
            导入按「任务模板 + 道具」匹配，重复导入是更新而不是新增。
            找不到对应模板的条目会被跳过，不会让整批失败。
          </div>
        </div>
      )}

      {tab==='media' && (
        <div>
          <div className="af-acts">
            <button className="af-btn" onClick={exportMedia} disabled={busy}>
              {busy ? '处理中…' : '导出换机包（画廊 + 歌单）'}
            </button>
            <button className="af-btn ghost" onClick={()=>mediaFileRef.current?.click()} disabled={busy}>
              导入换机包
            </button>
            <input
              ref={mediaFileRef}
              type="file"
              accept="application/json,.json"
              style={{ display:'none' }}
              onChange={(e)=>{
                const f = e.target.files?.[0];
                if (f) void importMedia(f);
                e.target.value = '';
              }}
            />
          </div>
          {mediaMsg && <div className="cp-hint" style={{marginTop:8}}>{mediaMsg}</div>}
          <div className="cp-note">
            <b>为什么要有换机包</b>：画廊图片与本地音频的<b>字节存在文件系统里</b>，
            数据库备份只带元数据 —— 换台机器只恢复整库的话，看到的是「记录都在、图全空」。
            换机包把<b>图片与音频字节一起</b>打成一个 JSON，在新机器上从这里导入即可还原。
            <br />
            网络图 / 电台 / 在线直链只存地址，不占体积；导入是<b>追加</b>不是覆盖，
            重复导入同一份包会产生重复条目（同 id 的那条会失败并被跳过、如实计数）。
          </div>
        </div>
      )}

      {/* ★ v4.135.0（A5）整机包：独立面板，不改动上面 M7 换机包的一行逻辑 */}
      {tab==='bundle' && (
        <div>
          <BundlePanel />
        </div>
      )}

      {tab==='restore' && (
        backups.length===0 ? (
          <div className="tb-empty">
            <div className="tb-empty-icon">◈</div>
            <div className="tb-empty-title">还没有备份</div>
            <div className="tb-empty-desc">先在「备份」页创建一个，之后才能恢复。</div>
          </div>
        ) : (
          <div className="af-list">
            {backups.map(b=>(
              <div key={b.id} className={`af-card ${b.exists?'':'gone'}`}>
                <div className="af-hd">
                  <span className="bd bd-gray">{KIND_LABEL[b.kind]??b.kind}</span>
                  <span className="af-v">{fmtTime(b.created_at)}</span>
                  {!b.exists && <span className="bd bd-red">文件已丢失</span>}
                  <button className="af-btn sm" disabled={!b.exists||busy}
                    onClick={()=>doRestore(b.id)}>恢复</button>
                </div>
                <div className="af-name">{fmtSize(b.size_bytes)}</div>
                <div className="af-match">
                  {b.games_count} 游戏 / {b.accounts_count} 账号 / {b.tasks_count} 任务 / {b.completions_count} 完成
                </div>
                <div className="af-url">{b.file_path}</div>
              </div>
            ))}
          </div>
        )
      )}
    </div>
  );
}
