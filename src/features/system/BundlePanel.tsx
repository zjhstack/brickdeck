// 整机迁移包（v4.135.0 · A5）——「跨设备备份」的产品化落点
//
// ★ 与同页 M7「换机包」的区别（别混）：
//   · M7：前端把画廊图 + 歌单字节打成 base64 JSON，走浏览器默认下载目录；
//         不含完整 .db / 视频 / 有声书，没有清单与校验，导入是追加。
//   · 本组件：Rust 侧把 VACUUM INTO 一致性整库快照 + 四类媒体目录按目录树
//         复制到**用户自选位置**，带 manifest.json 校验；导入是整机恢复（覆盖）。
//
// ★ 三条红线（写进界面，也写进契约测试）：
//   ① 不自动上传：只写用户自己选的本机/网盘同步目录，不联网、不调云 API；
//   ② 导入前必须先 inspect，清单校验不过一律禁用导入，绝不「先覆盖再说」；
//   ③ 覆盖前自动做安全备份，旧媒体目录 rename 保留而不是删除，可回滚。

import { useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { clearAsyncCache } from '../../design/useLatestAsync';
import { formatBytes } from '../../design/format';
import { LoadFailed } from '../../design/ui';

interface DirStat { name: string; file_count: number; size_bytes: number }
interface BundleManifest {
  schema: number; app_version: string; created_at: number;
  db_file: string; db_size_bytes: number;
  media: DirStat[]; total_bytes: number; note: string | null;
}
interface InspectResult { manifest: BundleManifest; problems: string[] }
interface ExportResult { path: string; manifest: BundleManifest; total_bytes: number }

const MEDIA_DIRS: { name: string; label: string }[] = [
  { name: 'gallery', label: '画廊图片' },
  { name: 'music', label: '本地音频' },
  { name: 'video', label: '本地视频 / MV' },
  { name: 'audiobook', label: '有声书' },
];

const fmtSize = (b: number) => formatBytes(b);

const fmtTime = (ms: number) => new Date(ms).toLocaleString('zh-CN');

export function BundlePanel() {
  const [outDir, setOutDir] = useState('');
  const [inPath, setInPath] = useState('');
  const [stats, setStats] = useState<DirStat[] | null>(null);
  /** v4.138.0：估算失败要能看见、能重试，不能只留一行 msg 让用户切页签重进 */
  const [estErr, setEstErr] = useState('');
  const [selected, setSelected] = useState<string[]>(MEDIA_DIRS.map((d) => d.name));
  const [inspect, setInspect] = useState<InspectResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState<{ t: 'ok' | 'err'; s: string } | null>(null);
  /** v4.137.0：连着选两次目录时，先发起的慢校验不能覆盖后一次的选择结果 */
  const inspectSeq = useRef(0);

  const loadEstimate = useCallback(async () => {
    try {
      const rows = await invoke<DirStat[]>('bundle_estimate_cmd');
      setStats(rows);
      setEstErr('');
    } catch (e) {
      setStats(null);
      setEstErr(String(e));
      setMsg({ t: 'err', s: `体积估算读取失败：${e}` });
    }
  }, []);
  useEffect(() => { void loadEstimate(); }, [loadEstimate]);

  const pickOutDir = async () => {
    try {
      const picked = await open({ directory: true, multiple: false, title: '选择整机包导出位置（网盘同步目录 / U 盘均可）' });
      if (typeof picked === 'string' && picked) setOutDir(picked);
    } catch (e) { setMsg({ t: 'err', s: `选择目录失败：${e}` }); }
  };

  const pickInPath = async () => {
    // ★ v4.137.0：目录对话框可以连续开两次。前一个包的慢校验后返回时，
    //   会把界面写成旧包的清单，而导入路径已经是新包 —— 有覆盖错库的风险。
    //   每次选择都取一个序号，只认最后一次的结果（成功与失败都拦）。
    const seq = ++inspectSeq.current;
    try {
      const picked = await open({ directory: true, multiple: false, title: '选择要导入的整机包目录（含 manifest.json）' });
      if (typeof picked !== 'string' || !picked) return;
      setInPath(picked);
      setInspect(null);
      setMsg(null);
      const r = await invoke<InspectResult>('inspect_bundle_cmd', { path: picked });
      if (seq !== inspectSeq.current) return;
      setInspect(r);
      if (r.problems.length > 0) {
        setMsg({ t: 'err', s: `整机包校验未通过（${r.problems.length} 项），已禁用导入：${r.problems.join('；')}` });
      }
    } catch (e) {
      if (seq !== inspectSeq.current) return;
      setMsg({ t: 'err', s: `读取整机包失败：${e}` });
    }
  };

  const doExport = async () => {
    if (!outDir) { setMsg({ t: 'err', s: '请先选择导出位置' }); return; }
    setBusy(true); setMsg(null);
    try {
      const r = await invoke<ExportResult>('export_bundle_cmd', {
        req: { dir: outDir, media: selected, note: null },
      });
      const mediaCount = r.manifest.media.reduce((n, m) => n + m.file_count, 0);
      setMsg({
        t: 'ok',
        s: `整机包已导出：${fmtSize(r.total_bytes)}（数据库 ${fmtSize(r.manifest.db_size_bytes)} + ${mediaCount} 个媒体文件）→ ${r.path}`,
      });
      void loadEstimate();
    } catch (e) { setMsg({ t: 'err', s: `导出失败：${e}` }); }
    finally { setBusy(false); }
  };

  const doImport = async () => {
    // 🔴 导入前必须已经 inspect 通过；problems 非空时按钮本身是禁用的，这里再兜一层
    if (!inPath || !inspect || inspect.problems.length > 0) return;
    const m = inspect.manifest;
    const ok = confirm(
      `整机包导入会用包内数据【覆盖当前整库】，并替换勾选的媒体目录。\n\n` +
      `包版本：${m.app_version} · 生成于 ${fmtTime(m.created_at)} · ${fmtSize(m.total_bytes)}\n` +
      `覆盖前会自动做一次安全备份；旧媒体目录会改名保留，不会删除。\n\n` +
      `确定继续吗？`,
    );
    if (!ok) return;
    setBusy(true); setMsg(null);
    try {
      const r = await invoke<{ success: boolean; message: string; renamed: string[]; media: string[] }>('import_bundle_cmd', {
        req: { path: inPath, safety_dir: null },
      });
      // 与恢复备份同口径：跨页签缓存里还压着导入前的数据，不清掉会看到不存在的旧内容
      clearAsyncCache();
      setMsg({
        t: 'ok',
        s: `${r.message}；已恢复 ${r.media.length} 类媒体目录，${r.renamed.length} 个旧目录已改名保留。`,
      });
      void loadEstimate();
    } catch (e) { setMsg({ t: 'err', s: `导入失败（数据未改动或安全备份仍在）：${e}` }); }
    finally { setBusy(false); }
  };

  const selectedBytes = (stats ?? [])
    .filter((s) => selected.includes(s.name))
    .reduce((n, s) => n + s.size_bytes, 0);
  const canImport = !!inspect && inspect.problems.length === 0 && !busy;

  return (
    <div className="bd-bundle" style={{ marginTop: 12 }}>
      <div className="cp-note" style={{ marginBottom: 10 }}>
        <b>整机迁移包（含完整数据库 + 四类媒体字节）</b>：导出为一个目录树，
        可放在网盘同步目录 / U 盘，换机后从这里导入即可整机还原。
        <b>不自动上传</b> —— 本程序只写你选的位置，不联网、不调用任何云服务。
        导入前强制校验 <code>manifest.json</code>（清单缺失 / 数据库不是 SQLite / 文件数或字节数对不上，一律拒绝），
        覆盖前自动做安全备份，旧媒体目录改名保留而不是删除。
        与「备份」同为整库快照：<b>含已加密的凭证密文（仅本机可解密）</b>，请自行保管好导出目录。
      </div>

      {msg && <div className={msg.t === 'ok' ? 'cp-hint' : 'cp-hint bad'} style={{ marginBottom: 10 }}>{msg.s}</div>}
      {estErr && (
        <LoadFailed what="媒体目录体积估算" err={estErr} onRetry={() => void loadEstimate()} />
      )}

      {/* ── 导出 ── */}
      <div className="cp-note" style={{ marginBottom: 10 }}>
        <b>① 导出到自选位置</b>
        <div className="af-acts" style={{ marginTop: 8 }}>
          <button className="af-btn ghost" onClick={() => void pickOutDir()} disabled={busy}>选择导出位置</button>
          <button className="af-btn" onClick={() => void doExport()} disabled={busy || !outDir}>
            {busy ? '处理中…' : '导出整机包'}
          </button>
        </div>
        <div style={{ marginTop: 6, fontSize: 12, color: 'var(--dim, #888)' }}>
          位置：{outDir || '（未选择）'}
        </div>
        <div style={{ marginTop: 8 }}>
          {MEDIA_DIRS.map((d) => {
            const s = (stats ?? []).find((x) => x.name === d.name);
            return (
              <label key={d.name} className="bk-chk" style={{ marginRight: 14 }}>
                <input
                  type="checkbox"
                  checked={selected.includes(d.name)}
                  onChange={(e) => setSelected((prev) =>
                    e.target.checked ? [...prev, d.name] : prev.filter((x) => x !== d.name))}
                />
                {d.label}
                <span style={{ color: 'var(--dim, #888)', fontSize: 11 }}>
                  {s ? `${s.file_count} 个 / ${fmtSize(s.size_bytes)}` : '—'}
                </span>
              </label>
            );
          })}
        </div>
        <div style={{ marginTop: 6, fontSize: 12 }}>
          选中媒体合计：<b>{fmtSize(selectedBytes)}</b>
          {stats === null && <span style={{ color: 'var(--dim, #888)' }}>（体积估算取不到，已如实留空）</span>}
        </div>
      </div>

      {/* ── 导入 ── */}
      <div className="cp-note">
        <b>② 从整机包导入（覆盖当前整库）</b>
        <div className="af-acts" style={{ marginTop: 8 }}>
          <button className="af-btn ghost" onClick={() => void pickInPath()} disabled={busy}>选择整机包目录</button>
          <button className="af-btn" onClick={() => void doImport()} disabled={!canImport}>
            导入并整机恢复
          </button>
        </div>
        <div style={{ marginTop: 6, fontSize: 12, color: 'var(--dim, #888)' }}>
          包目录：{inPath || '（未选择）'}
        </div>
        {inspect && (
          <div style={{ marginTop: 8, fontSize: 12 }}>
            包版本 <b>{inspect.manifest.app_version}</b> · 生成于 {fmtTime(inspect.manifest.created_at)} ·{' '}
            数据库 {fmtSize(inspect.manifest.db_size_bytes)} · 合计 {fmtSize(inspect.manifest.total_bytes)}
            <div>
              {inspect.manifest.media.map((m) => (
                <span key={m.name} style={{ marginRight: 12 }}>
                  {m.name}：{m.file_count} 个 / {fmtSize(m.size_bytes)}
                </span>
              ))}
              {inspect.manifest.media.length === 0 && '（此包不含媒体目录）'}
            </div>
            {inspect.problems.length > 0 && (
              <div style={{ color: 'var(--danger, #c0392b)', marginTop: 4 }}>
                校验问题 {inspect.problems.length} 项，导入已禁用：{inspect.problems.join('；')}
              </div>
            )}
          </div>
        )}
        {!inspect && !inPath && (
          <div style={{ marginTop: 6, fontSize: 12, color: 'var(--dim, #888)' }}>
            先选包目录，程序会读清单并显示影响范围，确认后才允许导入。
          </div>
        )}
      </div>
    </div>
  );
}
