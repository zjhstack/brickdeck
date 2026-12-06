// ★ v4.150.0：影音中心（长视频 / 直播 / 短视频 三个独立板块）
//
// 为什么分三个板块而不是一个列表：
//   · 长视频是「选片 → 播放」的影院式消费；
//   · 直播是「频道 → 一直开着」的播出控制台；
//   · 短视频是「上下滑 → 一条接一条」的信息流。
// 三种交互混在一个列表里会让每种都别扭，所以各自独立视觉与布局，
// 共用同一套播放记录与可用性/回退机制。

import { useState } from 'react';
import { Btn, Modal } from '../../design/ui';
import { C } from '../../design/tokens';
import { PlayHistoryList } from '../media/PlayHistoryList';
import { LongVideoSection } from './LongVideoSection';
import { LiveSection } from './LiveSection';
import { ShortVideoSection } from './ShortVideoSection';
import './mediaHub.css';

type Sec = 'video' | 'live' | 'short';

const SECTIONS: { key: Sec; label: string; sub: string; glyph: string }[] = [
  { key: 'video', label: '长视频', sub: 'NASA 影像库 · 酷狗 MV', glyph: '🎞' },
  { key: 'live', label: '直播', sub: 'Red Bull TV · NHK World-Japan', glyph: '📡' },
  { key: 'short', label: '短视频', sub: '本机短片 · 酷狗 MV', glyph: '⚡' },
];

export function VideoHubPanel() {
  const [sec, setSec] = useState<Sec>('video');
  const [historyOpen, setHistoryOpen] = useState(false);

  return (
    <div className="vdh-root">
      <div className="vdh-head">
        <div className="vdh-title">
          <span className="vdh-logo">▣</span>
          <span>影音中心</span>
          <span className="vdh-ver">官方源 · 本地播放</span>
        </div>
        <div className="vdh-sub">
          真实可用源 · 分辨率切换 · 失败自动回退 · 只在线播放不落盘
        </div>
        <div style={{ flex: 1 }} />
        <Btn onClick={() => setHistoryOpen(true)}>全部播放记录</Btn>
      </div>

      <div className="vdh-nav">
        {SECTIONS.map((s) => (
          <button
            key={s.key}
            type="button"
            className={`vdh-navbtn ${sec === s.key ? 'on' : ''}`}
            onClick={() => setSec(s.key)}
          >
            <span className="vdh-navglyph">{s.glyph}</span>
            <span className="vdh-navtxt">
              <span className="vdh-navlabel">{s.label}</span>
              <span className="vdh-navsub">{s.sub}</span>
            </span>
          </button>
        ))}
      </div>

      <div className="vdh-content">
        {sec === 'video' && <LongVideoSection />}
        {sec === 'live' && <LiveSection />}
        {sec === 'short' && <ShortVideoSection />}
      </div>

      <div className="vdh-foot">
        <span>来源合规：NASA 公共领域 · NHK 公共放送 · 酷狗官方公开接口</span>
        <span>·</span>
        <span>不接入 B 站 / YouTube / 抖音 / 腾讯视频解析</span>
        <span>·</span>
        <span>未集成项与原因见「全部播放记录」面板底部</span>
      </div>

      {historyOpen && (
        <Modal title="全部播放记录" onClose={() => setHistoryOpen(false)} width={720}>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <PlayHistoryList
              kind={null}
              limit={80}
              replayHint="请到对应板块的最近播放里点击条目回放；在线直链可能已失效，会重新取址。"
            />
            <div style={{ fontSize: 11.5, color: C.dim2, lineHeight: 1.7 }}>
              <b style={{ color: C.dim }}>未集成（可查证原因）</b>
              <br />
              · Internet Archive / Wikimedia Commons：本机连接超时（2026-11-23 实测），无法稳定取流。
              <br />
              · Blender 开放电影 / Art Institute / Library of Congress：Cloudflare 403，非授权问题而是本机被拦。
              <br />
              · Smithsonian / Europeana / Pexels / Pixabay：需 API key，未内置凭据。
              <br />
              · B 站 / YouTube / 抖音 / 腾讯视频：平台条款禁止第三方解析，属项目一级红线。
              <br />
              · 电视台/聚合直播站：转播权与授权不明，不接。
              <br />
              · NASA TV 1/2：官方已把线性频道并入 NASA+。ntv1 的 master 仍返 200 但
              master_500/700/2000 三档实测全 404（空壳清单），ntv2 直接 403 —— 条目保留并如实标「已停止分发」。
              <br />
              · Al Jazeera / DW / Bloomberg / CGTN / Tastemade / Fashion TV / France 24：
              2026-11-23 本机网络实测不可达，或 master 引用子列表 4xx，故不收录。直播页现有 Red Bull TV 与
              NHK World-Japan 两条实测可播官流（master / 子列表 / 分片三级验证）；NHK 大阪节点与 PBS 镜像本机超时，只收录东京节点。
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
