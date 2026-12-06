// v3 I 安全自检面板（只读聚合结果展示 + 合规声明导出）
// 展示环境自检 / 数据库完整性 / 红线承诺三组结论，并可导出合规声明文本。
// 只读，不连接游戏、不读取游戏进程。
import { downloadBlob } from '../../design/feedback';
import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';
import { Note, SectionTitle, Skeleton } from '../../design/ui';

interface CheckItem {
  name: string;
  pass: boolean;
  level: string; // ok | warn | fail | info
  detail: string;
  /** 'check' = 真检测（可显示通过/未通过）；'pledge' = 承诺声明（只显示「承诺」） */
  kind: string;
}

interface Report {
  app_version: string;
  build_profile: string;
  generated_at: number;
  environment: CheckItem[];
  integrity: CheckItem[];
  redline: CheckItem[];
  declaration: string;
}

function Group({ title, items }: { title: string; items: CheckItem[] }) {
  return (
    <div className="sc-group">
      <SectionTitle>{title}</SectionTitle>
      <ul className="sc-list">
        {items.map((c, i) => (
          <li key={i} className="sc-item">
            <span className={`sc-dot sc-${c.level}`} />
            <div className="sc-text">
              <div className="sc-name">{c.name}</div>
              <div className="sc-detail">{c.detail}</div>
            </div>
            {/* ★ v4.40.0：承诺项**绝不**显示绿色「通过」——它没有被检测过，
                显示"通过"会让人以为软件自动验证过（它验证不了）。 */}
            <span className={`sc-state sc-${c.level}`}>
              {c.kind === 'pledge' ? '承诺' : c.pass ? '通过' : '未通过'}
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function SelfCheckPanel() {
  const [rep, setRep] = useState<Report | null>(null);
  const [loading, setLoading] = useState(true);
  const [err, setErr] = useState<string | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setErr(null);
    try {
      const r = await invoke<Report>('selfcheck');
      setRep(r);
    } catch (e) {
      setErr(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const exportDeclaration = () => {
    if (!rep) return;
    const blob = new Blob([rep.declaration], { type: 'text/plain;charset=utf-8' });
    const d = new Date(rep.generated_at);
    const name = `brickdeck-合规声明-${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, '0')}${String(
      d.getDate(),
    ).padStart(2, '0')}.txt`;
    downloadBlob(blob, name);
  };

  if (loading) return <div className="ui-card"><Skeleton rows={8} /></div>;
  if (err) return <div className="ui-card"><Note kind="bad">{err}</Note></div>;
  if (!rep) return null;

  return (
    <div className="ui-card">
      <SectionTitle
        right={<button type="button" className="sc-export" onClick={exportDeclaration}>导出合规声明</button>}
        sub={`版本 ${rep.app_version} · 构建 ${rep.build_profile}`}
      >
        安全自检
      </SectionTitle>
      <Note kind="info">
        本面板只读本地数据库与构建信息，不连接游戏、不读取游戏进程，所有结论可在此逐项核对。
      </Note>
      {/* ★ v4.40.0：把「检测过」和「我保证」分开说清楚，别让承诺冒充检测结果 */}
      <Note kind="info">
        <b>绿色「通过」＝真检测过</b>（有可判定的依据，如表在不在、库能不能查）；
        <b>蓝色「承诺」＝本软件的自我约束声明</b>，这类事情软件无法自动检测
        （总不能自己证明"我没连游戏"），所以只如实标成承诺，不冒充检测结果。
      </Note>
      <Group title="环境自检" items={rep.environment} />
      <Group title="数据库完整性" items={rep.integrity} />
      <Group title="红线承诺（均为承诺项，非自动检测）" items={rep.redline} />
      <Note kind="info">合规声明可一键导出为文本文件留存。</Note>
    </div>
  );
}
