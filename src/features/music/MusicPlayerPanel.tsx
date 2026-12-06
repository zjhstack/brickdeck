// ★ v4.91.0 音乐播放器 —— 本地歌单 + 第三方音频直链
//
// ══════════════════════════════════════════════════════════════
// ★★ 改动前必读的三条（都是踩过或差点踩的坑）★★
//
// 1. **只播「音频直链」，播不了网页播放页。**
//    用户常把 music.163.com 的歌曲页、B 站视频页这类**网页地址**贴进来，
//    那不是音频流，浏览器无法当音频解码 —— 必须显式识别并说清为什么，
//    不能让它一直转圈装作在加载（「界面在说谎」缺陷族）。见 `classifyUrl`。
//
// 2. **CSP 必须放开 media-src。**
//    原本 tauri.conf.json 的 CSP 是 `default-src 'self'`，而 CSP 的
//    media-src 会**回落到 default-src** —— 远程音频会被静默拦掉，
//    不报错、不崩，播放器就是一直加载。已在配置里显式补 media-src。
//    改 CSP 时别把这条删回去。
//
// 3. **失败必须分类到人能看懂。**
//    HTMLMediaElement 只给一个 1~4 的错误码，直接显示「播放失败」等于没说。
//    本文件把 4 个码 + 加载超时 + autoplay 拦截分别翻成具体原因与下一步动作。
//
// ★ 边界：只做播放，不做任何下载破解 / 会员绕过 / 版权规避。
//   用户自己填什么源由他自己负责，本模块不内置任何曲库与第三方接口。
//
// ★★ v4.92.0 阶段 A（P0 · M1/C1）：歌单存储迁移到 SQLite（与 brickdeck.db 同库）。
//   · 元数据（标题 / 来源 / 收藏 / 排序）落 DB；远程、电台只存 url；
//   · 本地音频：字节落 <LOCALAPPDATA>/BrickDeck/music/<id>.<ext>，DB 只存相对路径；
//   · 设置（音量 / 模式 / 进度等）体量极小，仍留 localStorage；
//   · 播放设置与歌单元数据统一进业务库备份，不再怕清浏览器数据丢歌单（本地音频字节一并备份）。
// ══════════════════════════════════════════════════════════════

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { CSSProperties } from 'react';
import { Btn, Card, Empty, Note, SectionTitle, Skeleton, Tag } from '../../design/ui';
import { C } from '../../design/tokens';
import { PlayHistoryList } from '../media/PlayHistoryList';
import { recordMediaPlay, type MediaPlay } from '../media/mediaApi';
import { toast } from '../../design/toast';
import { downloadBlob, errText } from '../../design/feedback';
import { readLocal, writeLocal } from '../../design/localStore';
import { useSortable } from '../../design/useSortable';
import { moveInOrder, neighborVisible, sameOrder } from './playlistOrder';
import {
  EXTERNAL_CLIENTS,
  SOURCE_LIBRARY,
  SOURCE_STATION_MAP,
  SOURCE_STATIONS,
  buildDirectUrls,
  buildM3U,
  channelsByIds,
  filterChannels,
  findChannel,
  parseSubs,
  serializeSubs,
  type RadioChannel,
  type SourceView,
} from './sourceLibrary';
import { invoke, convertFileSrc } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import './deck-music.css';

// ── 类型 ────────────────────────────────────────────────────────
export interface Track {
  id: string;
  title: string;
  url: string;
  addedAt: number;
  /** ★ v4.92.0：收藏（星标） */
  fav?: boolean;
  /** 若来自「智能播放源库」，记录频道 id，失败时用于智能换源 */
  channel?: string;
  /** ★ v4.92.0：存储类别。local=本地音频文件（字节落磁盘），soma=智能源库电台，radio=Radio Browser 在线电台，remote=用户贴的直链 */
  kind?: 'remote' | 'local' | 'soma' | 'radio';
  /** 本地音频的 MIME（导出/播放用） */
  mime?: string;
  /** ★ v4.95.0（B4）：直播流标记。直播无时长/进度条、seek 无意义，
   *   界面据此切渲染（隐藏进度条、禁用倍速、不续播）—— 画一条假进度条等于界面在说谎。
   *   soma/radio 两档按定义都是直播；remote/local 由调用方显式给。 */
  live?: boolean;
  /** ★ v4.108.0（M5）：用户打的标签（JSON 数组），用于歌单按标签筛选 */
  tags?: string[];
  /** ★ v4.128.0（音乐板块 · 热门榜指标）：用户评分（0=未评，1~5 星）。热门榜可按评分排序。 */
  rating?: number;
}

/**
 * 播放模式：
 *   order   顺序（播完最后一首就停）
 *   list    列表循环（播完回到第一首）
 *   loop    单曲循环
 *   shuffle 随机
 */
export type PlayMode = 'order' | 'list' | 'loop' | 'shuffle' | 'smart';

interface Store {
  tracks: Track[];
  volume: number;
  mode: PlayMode;
  /** 上次播到哪首（只是恢复选中，不自动播放 —— 自动播会被浏览器策略拦） */
  lastId: string | null;
  /** 播放失败时是否自动跳下一首（默认开） */
  autoSkip: boolean;
  /** 是否记住并恢复上次播放位置（默认开） */
  resume: boolean;
  /** 播放倍速 0.5 ~ 2 */
  rate: number;
  /** 每首上次播到的秒数。只保留歌单里还存在的曲目，避免无限增长 */
  pos: Record<string, number>;
  /** ★ v4.92.0：最近播放的曲目 id（最新在末尾），最多保留 12 条，用于「智能」模式与「最近播放」 */
  recent: string[];
  /** ★ v4.143.0：播放队列（曲目 id，先进先出）。可选字段 = 老配置零迁移成本；
   *  「下一首播放」插队首，「加入队列」插队尾，切歌时优先消费队首。 */
  queue?: string[];
}

const K = 'brickdeck.music.v1';
/** ★ v4.113.0（M8）：每源音量单独一份（不随歌单导出走） */
const VOL_K = 'brickdeck.music.vol.v1';
/** ★ v4.134.0（A4）：电台级音量（整台批量调）。key = 电台 id（station），
 *  与 VOL_K 同为本机听感偏好，不进 Store、不随歌单导出。 */
const STATION_VOL_K = 'brickdeck.music.stationvol.v1';
/** ★ v4.114.0（M2）：源健康记录。key = 频道 id（源库）或曲目 id（手动加的源） */
const HEALTH_K = 'brickdeck.music.srchealth.v1';

/** 一条源的最近一次失败记录 */
type SrcFail = { at: number; code: number | null; msg: string };

const validateHealth = (o: unknown): Record<string, SrcFail> | null => {
  if (typeof o !== 'object' || o === null || Array.isArray(o)) return null;
  const out: Record<string, SrcFail> = {};
  for (const [k, v] of Object.entries(o as Record<string, unknown>)) {
    if (typeof v !== 'object' || v === null) continue;
    const r = v as Record<string, unknown>;
    if (typeof r.at !== 'number' || !Number.isFinite(r.at)) continue;
    out[k] = {
      at: r.at,
      code: typeof r.code === 'number' ? r.code : null,
      msg: typeof r.msg === 'string' ? r.msg : '',
    };
  }
  return out;
};

/** 每源音量的读写校验：只接受 0~1 的数字，坏数据整份丢弃（宁可用全局音量也不吃脏值） */
const validateVol = (o: unknown): Record<string, number> | null => {
  if (typeof o !== 'object' || o === null || Array.isArray(o)) return null;
  const out: Record<string, number> = {};
  for (const [k, v] of Object.entries(o as Record<string, unknown>)) {
    if (typeof v === 'number' && Number.isFinite(v) && v >= 0 && v <= 1) out[k] = v;
  }
  return out;
};
const DEF: Store = {
  tracks: [],
  volume: 0.8,
  mode: 'order',
  lastId: null,
  autoSkip: true,
  resume: true,
  rate: 1,
  pos: {},
  recent: [],
  queue: [],
};

/**
 * ★ v4.92.0 智能播放源库 —— 已核实可用的公共音频直链。
 * 来源：SomaFM（商业-free、听众赞助的互联网电台），其 MP3 直链长期稳定、无 CORS 限制可播。
 * 格式为 `https://iceN.somafm.com/<频道>-128-mp3`，每条给主用 + 备用服务器，用于「智能换源」。
 * ⚠️ 这些是第三方公共流，可能随对方调整而失效；本模块不抓取、不缓存、不破解，仅作一键添加。
 */
/**
 * ★ 播放源库 —— 每条都来自电台**官方公开页面**核实，且逐条探活（HTTP 200 + audio/*）。
 *
 * ★★ 改这个文件前必读（v4.93.0 扩充时踩到的坑）★★
 *   1. **SomaFM 对不存在的频道也返回 200 + audio/mpeg**（实测 `zzzznotexist9999` 一样 200）。
 *      也就是说**探活对 SomaFM 并不可信** —— 只靠探活会把不存在的频道当成活源写进来（= 给死链）。
 *      正确做法：先以官方频道列表（somafm.com/listen/ 里的 `<!-- Channel: <slug> -->`）
 *      确认频道真实存在，再按官方 documented 的直链格式拼 URL。
 *      本次据此剔除了 3 个假阳性：metaldetector / seveninch / earwaves 官方并不存在
 *      （正确 slug 分别是 metal / 7soul，earwaves 整个台没有）。
 *   2. **节日频道不收**（christmas / xmasinfrisko / xmasrocks / jollysoul / deptstore）：
 *      只在圣诞季开播，其余时间是死链。
 *   3. **非音乐频道不收**（scanner 警用扫描、sfinsf 口述、specials）：本模块是音乐播放器。
 *   4. 边界不变：只播公开音频直链，不破解、不绕过会员、不接入任何商业曲库 API。
 */
/** ★ v4.95.0（B4）：Radio Browser 在线目录的一条电台（字段与后端 RadioStation 对齐） */
export interface RbStation {
  uuid: string;
  name: string;
  url: string;
  favicon: string;
  tags: string[];
  country: string;
  countrycode: string;
  language: string;
  codec: string;
  bitrate: number;
  votes: number;
  clicks: number;
  homepage: string;
}

// ── ★ v4.96.0（B1 榜单引擎）类型 ──────────────────────────────
/** 一条榜单项。metric_label 为空 = 这项没有数字可展示（前端不显示 0 冒充有数据）。 */
export interface ChartEntry {
  /** 本机曲目 = music_tracks.id；电台 = `rb:<uuid>`；CC = `cc:<jamendo id>`；
   *  ★ v4.141.0 `meta` = 外部公开榜的**仅元数据**条目（Apple RSS）：无音频、不可加入歌单。 */
  id: string;
  kind: 'local' | 'radio' | 'cc' | 'meta';
  title: string;
  subtitle?: string;
  url?: string;
  favicon?: string;
  metric: number;
  metric_label: string;
  /** 飙升榜专用：近 7 日 − 前 7 日（可为负）。缺省 = 该榜没有 delta 概念 */
  delta?: number;
  live: boolean;
  channel?: string;
  license?: string;
  /** ★ v4.115.0：时长（秒）。缺省 = 没有时长信息（直播流 / 本机曲目没探过），
   *  界面不显示，绝不渲染成 0:00。 */
  duration_sec?: number;
  /** ★ v4.115.0：封面（CC 用 Jamendo 封面，电台用站点图标）。缺省 = 无封面，渲染占位。 */
  image?: string;
  /** ★ v4.115.0：出处/详情页链接。缺省 = 不显示「出处」按钮（不摆点了没反应的控件）。 */
  detail_url?: string;
  /** ★ v4.128.0：用户评分（0=未评，1~5）。仅本机曲目会有值（电台/CC 为 undefined），
   *  前端据此在榜单里给本机条目原地打分，与歌单里的 STAR 行为一致。 */
  rating?: number;
}

/** 一个榜单分区。status: ok 正常 / error 取不到（带原因）/ hidden 故意不显示（CC 未配 client_id）。
 *  ★ v4.141.0 加性扩展 6 个分区：外部公开榜（仅元数据）+ 快照差分 + 本机主题榜。
 *    现有 7 个 code 的名称、语义、三态纪律一条未动。 */
export interface ChartSection {
  code:
    | 'local_hot'
    | 'local_new'
    | 'local_surge'
    | 'radio_top'
    | 'radio_region'
    | 'cc_top'
    | 'cc_new'
    | 'ext_hot'
    | 'ext_new'
    | 'ext_surge'
    | 'ext_mv'
    | 'local_guofeng'
    | 'curated_douyin'
    // ★ v4.145.0：CC 曲风榜 + 语种金曲榜（Magnatune 官方可播 MP3）
    | 'cc_genre'
    | 'lang_region';
  title: string;
  status: 'ok' | 'error' | 'hidden';
  error?: string;
  updated_at: number;
  cached: boolean;
  entries: ChartEntry[];
}

/** ★ v4.115.0：电台地区榜可选地区（两位码 → 中文名）。'' = 不显示地区榜。
 *  后端的 region_label 是同一套写法的真源，这里只是让用户点选而不是手打码。 */
export const CHART_REGIONS: { label: string; code: string }[] = [
  { label: '中国', code: 'CN' },
  { label: '中国香港', code: 'HK' },
  { label: '中国台湾', code: 'TW' },
  { label: '美国', code: 'US' },
  { label: '日本', code: 'JP' },
  { label: '韩国', code: 'KR' },
  { label: '英国', code: 'GB' },
  { label: '德国', code: 'DE' },
  { label: '法国', code: 'FR' },
  { label: '不显示地区榜', code: '' },
];

/** 秒 → m:ss。没有/非正数 → 空串（调用方据此不渲染）。 */
export const fmtDur = (sec?: number): string => {
  if (typeof sec !== 'number' || !Number.isFinite(sec) || sec <= 0) return '';
  const s = Math.round(sec);
  const m = Math.floor(s / 60);
  return `${m}:${String(s % 60).padStart(2, '0')}`;
};

/** ★ v4.128.0：交互式星级评分（0~5）。点击第 n 颗星 = 设为 n；再点当前值 = 清零。
 *  悬停高亮（preview），移出回落当前值；越界值由调用方夹回 0~5。 */
function StarRating({
  value,
  onChange,
  size = 13,
}: {
  value: number;
  onChange: (v: number) => void;
  size?: number;
}) {
  const [hover, setHover] = useState<number | null>(null);
  const shown = hover ?? value;
  return (
    <span
      style={{ display: 'inline-flex', gap: 1, cursor: 'pointer', userSelect: 'none' }}
      title={value > 0 ? `评分 ${value} 星（点击改/清零）` : '点击打分（0~5 星）'}
      onMouseLeave={() => setHover(null)}
    >
      {[1, 2, 3, 4, 5].map((n) => (
        <span
          key={n}
          className={`dk-star${n <= shown ? ' on' : ' off'}`}
          onMouseEnter={() => setHover(n)}
          onClick={() => onChange(value === n ? 0 : n)}
          style={{ fontSize: size, lineHeight: 1, color: n <= shown ? C.yellow : C.dim2 }}
        >
          {n <= shown ? '★' : '☆'}
        </span>
      ))}
    </span>
  );
}

/** ★ v4.115.0：榜单条目封面。有图才加载，**没图或加载失败一律渲染占位块** ——
 *  空 div 会在列表里留个洞，破图图标更难看。本机曲目没有封面数据，也走占位。 */
function ChartCover({ src }: { src?: string }) {
  const [broken, setBroken] = useState(false);
  const url = (src ?? '').trim();
  const show = url.length > 0 && !broken;
  return (
    <div
      title={show ? '封面' : '没有封面'}
      style={{
        width: 28,
        height: 28,
        borderRadius: 6,
        flexShrink: 0,
        background: C.card2,
        border: `1px solid ${C.line}`,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        overflow: 'hidden',
        fontSize: 12,
        color: C.dim2,
      }}
    >
      {show ? (
        <img
          src={url}
          alt=""
          width={28}
          height={28}
          style={{ objectFit: 'cover' }}
          onError={() => setBroken(true)}
        />
      ) : (
        '♪'
      )}
    </div>
  );
}

/**
 * ★ v4.129.0：源库里**一条播放源**的卡片。
 *
 * ★ 为什么抽成组件（而不是在 JSX 里写两遍）★
 *   源库有两种视图：按电台分组 / 全部平铺。如果两种视图各写一份卡片 JSX，
 *   迟早会只改到其中一份 —— 结果就是"分组视图能复制直链、平铺视图不能"这类
 *   **只有一边生效、且不报错**的不一致。共用一个组件，两种视图行为必然一致。
 */
function SourceCard({
  ch,
  inList,
  health,
  onPlay,
  onAdd,
  onCopy,
  onClearFail,
  subscribed = false,
  onToggleSub,
  selectMode = false,
  selected = false,
  onToggleSelect,
}: {
  ch: RadioChannel;
  inList: boolean;
  health?: SrcFail;
  onPlay: (ch: RadioChannel) => void;
  onAdd: (ch: RadioChannel) => void;
  onCopy: (ch: RadioChannel) => void;
  onClearFail: () => void;
  /** ★ v4.130.0（M9）订阅状态与回调。可选 = 旧调用点零改动也能正常渲染。 */
  subscribed?: boolean;
  onToggleSub?: (id: string) => void;
  /** ★ v4.130.0（A7）多选模式。两种视图共用本组件，所以批量行为天然一致。 */
  selectMode?: boolean;
  selected?: boolean;
  onToggleSelect?: (id: string) => void;
}) {
  return (
    <div
      className={`ui-card bd-src-card${selected ? ' is-selected' : ''}${subscribed ? ' is-subbed' : ''}`}
      style={{ padding: 10, display: 'flex', flexDirection: 'column', gap: 6 }}
    >
      <div style={{ display: 'flex', alignItems: 'flex-start', gap: 6 }}>
        {/* 多选只在「批量模式」出现 —— 平时不占视觉带宽 */}
        {selectMode && (
          <button
            type="button"
            className={`bd-check${selected ? ' on' : ''}`}
            aria-pressed={selected}
            aria-label={`${selected ? '取消选择' : '选择'}「${ch.title}」`}
            onClick={() => onToggleSelect?.(ch.id)}
            title={selected ? '取消选择' : '选中这条源'}
          >
            {selected ? '✓' : ''}
          </button>
        )}
        <div style={{ flex: 1, minWidth: 0, fontSize: 13.5, fontWeight: 600, color: C.txt }}>
          {ch.title}
          {inList && <span style={{ marginLeft: 6, fontSize: 11, color: C.cyan }}>● 已加入</span>}
        </div>
        {/* ★ v4.130.0（M9）：订阅。星标常驻，一眼能看出哪些是自己的常用台。 */}
        <button
          type="button"
          className={`bd-star${subscribed ? ' on' : ''}`}
          aria-pressed={subscribed}
          aria-label={`${subscribed ? '取消订阅' : '订阅'}「${ch.title}」`}
          onClick={() => onToggleSub?.(ch.id)}
          title={subscribed ? '取消订阅（不再出现在「只看订阅」里）' : '订阅这条源（可一键筛选 / 导出订阅）'}
        >
          {subscribed ? '★' : '☆'}
        </button>
      </div>
      <div style={{ fontSize: 11.5, color: C.dim2 }}>{ch.genre}</div>
      {/* ★ v4.114.0（M2）：只展示**真实播放失败过**的源。
          没有定时探活 —— SomaFM 对不存在的频道也返回 200，探活只会给假绿灯。 */}
      {health && (
        <div
          className="dk-keep"
          style={{ fontSize: 11.5, color: C.orange, display: 'flex', alignItems: 'center', gap: 6 }}
          title={`最近一次真实播放失败：${health.msg}（${new Date(health.at).toLocaleString()}）`}
        >
          <span>⚠ 最近播放失败 · {relTime(health.at)}</span>
          <button
            className="ui-btn ghost"
            type="button"
            style={{ fontSize: 11 }}
            onClick={onClearFail}
            title="清除这条源的失败标记（下次真的播成功也会自动清）"
          >
            清除
          </button>
        </div>
      )}
      <div style={{ display: 'flex', gap: 6, marginTop: 2, flexWrap: 'wrap' }}>
        <Btn kind="primary" onClick={() => onPlay(ch)} title="直接播放这条电台流">
          ▶ 播放
        </Btn>
        <Btn
          kind={inList ? 'ghost' : 'plain'}
          onClick={() => onAdd(ch)}
          disabled={inList}
          title={inList ? '已在歌单里' : '加入我的歌单'}
        >
          {inList ? '已加入' : '＋ 加入'}
        </Btn>
        {/* ★ v4.129.0：复制直链 —— 把这条源交给外部播放软件/客户端 */}
        <Btn kind="ghost" onClick={() => onCopy(ch)} title="复制这条源的直链（可贴到任意播放器/客户端）">
          🔗 直链
        </Btn>
      </div>
    </div>
  );
}


/** 在线目录的流派快捷分类（Radio Browser 的 tag 值）。'' = 全部 */
export const RB_TAGS: { label: string; tag: string }[] = [
  { label: '全部', tag: '' },
  { label: '流行', tag: 'pop' },
  { label: '摇滚', tag: 'rock' },
  { label: '爵士', tag: 'jazz' },
  { label: '古典', tag: 'classical' },
  { label: '电子', tag: 'electronic' },
  { label: '氛围', tag: 'ambient' },
  { label: '新闻', tag: 'news' },
];

/** 在线目录的国家快捷分类（两位国家码）。'' = 不限国家 */
export const RB_COUNTRIES: { label: string; cc: string }[] = [
  { label: '全球', cc: '' },
  { label: '中国', cc: 'CN' },
  { label: '美国', cc: 'US' },
  { label: '日本', cc: 'JP' },
  { label: '德国', cc: 'DE' },
  { label: '法国', cc: 'FR' },
  { label: '英国', cc: 'GB' },
];

// ★ 加载超时：有些失效链接既不报错也不响应，事件永远不触发。
//   没有这个兜底，界面就会永远停在「加载中」—— 同样是「界面在说谎」。
const LOAD_TIMEOUT_MS = 20_000;

/** 续播的起播阈值：短于 5 秒就当没听过；长于「总长-5 秒」说明已经听完了 */
const RESUME_MIN_SEC = 5;

/** 常见音频扩展名（含常见流媒体后缀）。用于在添加时给出「可能是网页地址」的预警。 */
const AUDIO_EXT = /\.(mp3|m4a|aac|ogg|oga|opus|wav|flac|webm|mp4|m3u8)(\?|#|$)/i;

/**
 * 一眼就能认出来的「网页播放页」域名 —— 这些站点的页面地址**肯定**不是音频直链。
 * ⚠️ 只用于给出准确提示，不做任何抓取/解析，也不尝试绕过。
 */
const PAGE_HOSTS: { host: string; name: string }[] = [
  { host: 'music.163.com', name: '网易云音乐' },
  { host: 'y.qq.com', name: 'QQ 音乐' },
  { host: 'i.y.qq.com', name: 'QQ 音乐' },
  { host: 'c.y.qq.com', name: 'QQ 音乐' },
  { host: 'kugou.com', name: '酷狗音乐' },
  { host: 'kuwo.cn', name: '酷我音乐' },
  { host: 'bilibili.com', name: '哔哩哔哩' },
  { host: 'ximalaya.com', name: '喜马拉雅' },
  { host: 'youtube.com', name: 'YouTube' },
  { host: 'youtu.be', name: 'YouTube' },
  { host: 'douyin.com', name: '抖音' },
];

export type UrlVerdict =
  | { ok: true; warn?: string }
  | { ok: false; err: string; hint: string };

/**
 * 判定一个地址能不能当音频播。
 * ★ 刻意「宽进严出」：只在**确定不行**时才拒绝（协议不对 / 一眼是网页播放页），
 *   认不出来的（没有扩展名的真实直链很多）一律放行并给预警，交给实际加载去判。
 */
export function classifyUrl(raw: string): UrlVerdict {
  const u = raw.trim();
  if (!u) return { ok: false, err: '地址是空的', hint: '粘贴一个音频直链，例如 https://example.com/a.mp3' };

  // 协议：只接受 http/https（以及本地 blob / data:audio 这类内存流）
  const isHttp = /^https?:\/\//i.test(u);
  const isStream = /^blob:/i.test(u) || /^data:audio\//i.test(u);
  if (!isHttp && !isStream) {
    return {
      ok: false,
      err: '只支持 http:// 或 https:// 开头的音频地址',
      hint: `你填的以「${u.slice(0, 12)}…」开头。本地音频文件请用上面的「＋ 本地音频」按钮添加（直接读文件、存进本机数据库，不走这个输入框），本输入框只收网络直链。`,
    };
  }

  if (isHttp) {
    let host = '';
    try {
      host = new URL(u).hostname.toLowerCase();
    } catch {
      return { ok: false, err: '地址格式不正确', hint: '请粘贴完整的 URL（含 https://）' };
    }
    const page = PAGE_HOSTS.find((p) => host === p.host || host.endsWith(`.${p.host}`));
    if (page) {
      return {
        ok: false,
        err: `这是${page.name}的**网页地址**，不是音频直链`,
        hint: '网页播放页返回的 HTML 无法当音频解码。需要的是能直接下载的音频文件地址（通常以 .mp3 / .m4a / .flac / .ogg / .wav 结尾，或响应头是 audio/*）。本播放器不提供从这些站点提取直链的能力。',
      };
    }
    if (!AUDIO_EXT.test(u)) {
      return {
        ok: true,
        warn: '地址里没看到音频扩展名（.mp3/.m4a/.flac/…）。有些直链确实不带扩展名，可以试试；如果播不出来，多半这是网页地址而不是音频文件。',
      };
    }
  }
  return { ok: true };
}

/** 把 MediaError.code 翻成人能看懂的原因 + 下一步（★ 见文件头第 3 条） */
function describeMediaError(code: number | null, url: string): { err: string; hint: string } {
  switch (code) {
    case 1:
      return {
        err: '加载被中止',
        hint: '通常是切换了曲目或网络请求被取消。重播一次即可；反复出现请检查网络。',
      };
    case 2:
      return {
        err: '网络错误 —— 链接可能已失效',
        hint: '下载音频时网络中断或服务器拒绝。请确认这个直链在浏览器里能直接打开/下载。',
      };
    case 3:
      return {
        err: '音频解码失败 —— 格式不支持或文件损坏',
        hint: '这个地址返回的内容无法解码成音频。可能是网页 HTML（不是直链）、需要鉴权、或文件本身损坏。',
      };
    case 4:
      return {
        err: '音源无法加载 —— 链接失效、需登录、跨域被拒，或根本不是音频文件',
        hint:
          '最常见的原因是：① 直链过期（很多直链带签名，几小时就失效）；② 服务器要求登录/Cookie；③ 服务器不允许跨域播放。请换一个直链，或确认它在浏览器里能直接下载。',
      };
    default:
      return {
        err: '播放失败（未知原因）',
        hint: `浏览器没有给出具体错误码。可先把这个地址粘到浏览器地址栏确认能否直接播放：${url}`,
      };
  }
}

const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));

/** ★ v4.114.0（M2）：把时间戳说成「3 分钟前 / 2 小时前 / 10-25 14:03」这种人能读的相对时间 */
function relTime(at: number): string {
  const d = Date.now() - at;
  if (d < 60_000) return '刚刚';
  if (d < 3_600_000) return `${Math.floor(d / 60_000)} 分钟前`;
  if (d < 86_400_000) return `${Math.floor(d / 3_600_000)} 小时前`;
  const t = new Date(at);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${t.getMonth() + 1}-${p(t.getDate())} ${p(t.getHours())}:${p(t.getMinutes())}`;
}

/** ★ v4.95.0（B4）：是否直播流。
 *   DB 的 live 列是真源；kind='soma'/'radio' 按定义就是直播，作为兜底
 *   （防止某条漏同步 live 列）—— 两者取或，绝不漏判。
 *   判成直播的曲目：不显示进度条、不能 seek、不续播、倍速禁用。 */
function isLiveTrack(t: Track | null | undefined): boolean {
  if (!t) return false;
  return t.live === true || t.kind === 'soma' || t.kind === 'radio';
}

function validate(o: unknown): Store | null {
  if (typeof o !== 'object' || o === null) return null;
  const r = o as Record<string, unknown>;
  // ★ v4.132.0（A6）：`tracks` 这个键**在不在这里**是两种情况，不能混为一谈：
  //   · 有 `tracks`（旧版全量 blob / 写库失败时的兜底副本）→ 按它过滤 pos/recent/lastId，
  //     老逻辑一字不改；
  //   · 没有 `tracks`（新版「只写设置项」）→ 曲目 id 此刻还不知道（要等数据库读完），
  //     所以**不能**在这里按空集合把它们全剪掉，否则「上次播到哪首」每次都会被清零。
  //     真正的裁剪挪到载入后 `pruneToTracks()` 用真实歌单再做一次。
  const tracksKnown = Array.isArray(r.tracks);
  const tracks = tracksKnown
    ? (r.tracks as unknown[])
        .filter((t): t is Record<string, unknown> => typeof t === 'object' && t !== null)
        .map((t) => ({
          id: typeof t.id === 'string' ? t.id : String(Math.random()).slice(2),
          title: typeof t.title === 'string' ? t.title : '未命名',
          url: typeof t.url === 'string' ? t.url : '',
          addedAt: typeof t.addedAt === 'number' ? t.addedAt : Date.now(),
          fav: t.fav === true,
          channel: typeof t.channel === 'string' ? t.channel : undefined,
        }))
        .filter((t) => !!t.url)
    : [];
  const ids = new Set(tracks.map((t) => t.id));
  const pos: Record<string, number> = {};
  if (typeof r.pos === 'object' && r.pos !== null) {
    for (const [k, v] of Object.entries(r.pos as Record<string, unknown>)) {
      // ★ 只保留歌单里还存在的曲目 + 合法秒数 —— 否则 pos 会随删歌无限膨胀
      if ((!tracksKnown || ids.has(k)) && typeof v === 'number' && Number.isFinite(v) && v >= 0) {
        pos[k] = v;
      }
    }
  }
  const recent = Array.isArray(r.recent)
    ? (r.recent as unknown[])
        .filter((x): x is string => typeof x === 'string' && (!tracksKnown || ids.has(x)))
        .slice(-12)
    : [];
  const modeOk = r.mode === 'list' || r.mode === 'loop' || r.mode === 'shuffle' || r.mode === 'smart' || r.mode === 'order';
  return {
    tracks,
    volume: typeof r.volume === 'number' && Number.isFinite(r.volume) ? clamp(r.volume, 0, 1) : DEF.volume,
    mode: modeOk ? (r.mode as PlayMode) : 'order',
    lastId:
      typeof r.lastId === 'string' && (!tracksKnown || ids.has(r.lastId))
        ? r.lastId
        : null,
    autoSkip: typeof r.autoSkip === 'boolean' ? r.autoSkip : DEF.autoSkip,
    resume: typeof r.resume === 'boolean' ? r.resume : DEF.resume,
    rate: typeof r.rate === 'number' && Number.isFinite(r.rate) ? clamp(r.rate, 0.5, 2) : DEF.rate,
    pos,
    recent,
    // ★ v4.143.0：队列是可选字段，老配置没有就给空数组；脏 id / 已删曲目在 pruneToTracks 再剪。
    queue: Array.isArray(r.queue)
      ? (r.queue as unknown[])
          .filter((x): x is string => typeof x === 'string' && (!tracksKnown || ids.has(x)))
          .slice(0, 100)
      : [],
  };
}

/**
 * ★ v4.132.0（A6）：把设置项里指向「已经不在歌单里的曲目」的残留剪掉。
 *
 * 为什么需要它：`validate` 在「blob 里没有 tracks」时没法裁剪（那时曲目 id 还没读到），
 * 于是 pos / recent / lastId 会暂时带着可能已失效的 id。载入流程把它们跟**数据库里的真实歌单**
 * 合并之后，必须在这里再剪一次 —— 否则 pos 会随删歌无限膨胀（正是 validate 原本要防的）。
 */
function pruneToTracks(s: Store, tracks: Track[]): Store {
  const ids = new Set(tracks.map((t) => t.id));
  const pos: Record<string, number> = {};
  for (const [k, v] of Object.entries(s.pos)) {
    if (ids.has(k)) pos[k] = v;
  }
  return {
    ...s,
    tracks,
    pos,
    recent: s.recent.filter((id) => ids.has(id)),
    queue: (s.queue ?? []).filter((id) => ids.has(id)),
    lastId: s.lastId && ids.has(s.lastId) ? s.lastId : null,
  };
}

const fmtTime = (s: number): string => {
  if (!Number.isFinite(s) || s < 0) return '--:--';
  const m = Math.floor(s / 60);
  const sec = Math.floor(s % 60);
  return `${String(m).padStart(2, '0')}:${String(sec).padStart(2, '0')}`;
};

/** ★ v4.95.0（B4）：epoch 毫秒 → hh:mm（在线目录"更新于 X"用） */
const fmtClock = (ms: number): string => {
  if (!Number.isFinite(ms) || ms <= 0) return '--:--';
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${p(d.getHours())}:${p(d.getMinutes())}`;
};

const MODE_LABEL: Record<PlayMode, string> = {
  order: '顺序',
  list: '列表循环',
  loop: '单曲',
  shuffle: '随机',
  smart: '智能',
};
const MODE_NEXT: Record<PlayMode, PlayMode> = {
  order: 'list',
  list: 'loop',
  loop: 'shuffle',
  shuffle: 'smart',
  smart: 'order',
};

export function MusicPlayerPanel() {
  const [store, setStore] = useState<Store>(DEF);
  /** ★ v4.143.0：静音（与音量分开，取消静音回到原音量；不写进 Store，不随歌单导出）。 */
  const [muted, setMuted] = useState(false);
  const [urlText, setUrlText] = useState('');
  const [titleText, setTitleText] = useState('');
  const [addTags, setAddTags] = useState('');
  const [addErr, setAddErr] = useState<{ err: string; hint: string } | null>(null);
  const [addWarn, setAddWarn] = useState<string | null>(null);
  const [q, setQ] = useState('');
  // ★ v4.108.0（M5）：歌单筛选增强 —— 只看收藏 + 按标签筛选
  const [favOnly, setFavOnly] = useState(false);
  const [tagFilter, setTagFilter] = useState<string | null>(null);
  const allTags = useMemo(
    () => Array.from(new Set(store.tracks.flatMap((t) => t.tags ?? []))).sort(),
    [store.tracks],
  );
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editingTitle, setEditingTitle] = useState('');
  // ★ v4.108.0（M5）：逐曲标签编辑
  const [tagEditId, setTagEditId] = useState<string | null>(null);
  const [tagEditVal, setTagEditVal] = useState('');
  /** ★ v4.114.0（M2）源健康：只记**真实播过**的结果（失败时间/错误码/原因）。
   *  不存"探活结论" —— 见下方 Note：SomaFM 对不存在的频道也返回 200，探活只会给假绿灯。 */
  const [health, setHealth] = useState<Record<string, SrcFail>>(
    () => readLocal<Record<string, SrcFail>>(HEALTH_K, {}, validateHealth),
  );
  /** ★ v4.113.0（M8）每源音量：{ [曲目 id]: 0~1 }。
   *  刻意不进 Store（歌单随导出/同步走）—— 音量是**本机听感偏好**，
   *  换机导出歌单时不该把「这台机器调过的音量」一起带走。单独存一份。 */
  const [volById, setVolById] = useState<Record<string, number>>(
    () => readLocal<Record<string, number>>(VOL_K, {}, validateVol),
  );
  /** ★ v4.134.0（A4）电台级音量：{ [电台 id]: 0~1 }。三层优先级的中间层。
   *  与 volById 同为本机听感偏好，不进 Store、不随歌单导出。 */
  const [stationVol, setStationVol] = useState<Record<string, number>>(
    () => readLocal<Record<string, number>>(STATION_VOL_K, {}, validateVol),
  );
  /** ★ v4.93.0：源库搜索词（几十个源不搜索等于没法找；v4.129.0 改成不写死数量，免得加源后文案过期） */
  const [srcQuery, setSrcQuery] = useState('');
  /** ★ v4.129.0：源库视图模式（按电台分组 / 全部平铺）。存 settings 表，跟着 .db 备份。 */
  const [srcView, setSrcView] = useState<SourceView>('group');
  /** ★ v4.134.0（A4）：整台音量条是否展开。临时态，刻意不持久化。 */
  const [stVolOpen, setStVolOpen] = useState(false);
  /** ★ v4.129.0：上次收听的源库频道 id（用于「继续收听」）。null = 没有上次。 */
  const [lastSourceId, setLastSourceId] = useState<string | null>(null);
  /* ── ★ v4.130.0（M9 订阅 / A7 批量）源库交互状态 ─────────────────
     订阅落 settings 表（跟着 .db 备份）；批量选择是**临时态**，
     刻意不持久化 —— 下次打开还留着 20 个勾选框是惊吓不是贴心。 */
  const [subscribed, setSubscribed] = useState<Set<string>>(() => new Set());
  const [srcStation, setSrcStation] = useState('');
  const [onlySubscribed, setOnlySubscribed] = useState(false);
  const [selectMode, setSelectMode] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  /** ★ v4.93.0（M3）：睡眠定时器。存**截止时间戳**而不是剩余秒数 ——
   *  窗口最小化时 setInterval 会被浏览器节流（可能几十秒才走一次），
   *  若用「每秒减一」的倒计时会越走越慢、明显不准；按时间戳算则随时恢复都精确。 */
  const [sleepDeadline, setSleepDeadline] = useState<number | null>(null);
  /** 剩余秒数（仅用于显示，由上面的 deadline 每秒算出） */
  const [sleepLeft, setSleepLeft] = useState<number | null>(null);
  /** ★ v4.93.0（M4）：电台当前曲名（ICY 元数据）。null=还没取到/这条流不带
   *  ★ v4.132.0（A2）：升级为 `{ artist, title }` —— 电台的 StreamTitle 通行写法是
   *  `艺人 - 曲名`，后端已拆开；artist=null 表示这条流只给了曲名（不是空字符串）。 */
  const [nowPlaying, setNowPlaying] = useState<{ artist: string | null; title: string } | null>(null);

  // ── ★ v4.95.0（B4）在线电台目录（Radio Browser）────────────────
  /** 目录三态：loading 转圈 / ok 有列表 / error 取不到（绝不当成 0 条） */
  const [dirState, setDirState] = useState<'idle' | 'loading' | 'ok' | 'error'>('idle');
  const [dirErr, setDirErr] = useState('');
  const [dirStations, setDirStations] = useState<RbStation[]>([]);
  const [dirMeta, setDirMeta] = useState<{ mirror: string; cached: boolean; fetched_at: number; total: number } | null>(null);
  /** 当前选中的流派标签（'' = 全部）与国家码（'' = 全球） */
  const [rbTag, setRbTag] = useState('');
  const [rbCc, setRbCc] = useState('');
  /** 按名称搜（回车或点「搜索」才发请求，不逐字打一次拉一次） */
  const [rbName, setRbName] = useState('');

  // ── ★ v4.96.0（B1）音乐榜单 ──────────────────────────────────
  /** 五榜数据。null=还没拉过；单分区失败只拖垮它自己（status='error'），其余照常。 */
  const [charts, setCharts] = useState<ChartSection[] | null>(null);
  const [chartsLoading, setChartsLoading] = useState(false);
  const [chartsErr, setChartsErr] = useState('');
  /** 当前选中的页签（分区 code）。hidden 分区永不出现在页签里。 */
  const [chartTab, setChartTab] = useState<string>('local_hot');
  /** ★ v4.146.0 中文可播曲库：'rank'=中文榜 / 'search'=搜索。独立于 15 分区，不破坏现有分区纪律。 */
  const [zhMode, setZhMode] = useState<'rank' | 'search'>('rank');
  const [zhQuery, setZhQuery] = useState('');
  const [zhRankId, setZhRankId] = useState('8888');
  /**
   * ★ v4.161.0（缺陷修复）：中文曲库条目有两类，**id 的含义不同**：
   *   · 搜索结果（source='kuwo'）→ id = 酷我 rid，可直接拿去取址；
   *   · 榜单条目（source='kugou_rank'）→ **后端根本不返回 id**（RankTrack 只有酷狗 hash，
   *     而酷狗 hash 不是酷我 rid）—— 旧版前端却按 `{id: string}` 取值，t.id 恒为 undefined，
   *     于是榜单里每一首的「▶ 播放」都必然失败（后端拿 undefined 去 trim → 「歌曲 ID 为空」）。
   *   现在 id 改成可选，并按 source 分流：榜单条目先按歌名在酷我搜同名曲取 rid，再走取址。
   */
  const [zhTracks, setZhTracks] = useState<
    Array<{
      id?: string;
      name: string;
      artist: string;
      album?: string;
      duration_sec: number;
      source: string;
      /** 榜单条目的酷狗 hash（仅展示/去重，不用于取址） */
      hash?: string;
      /** 榜单名次 */
      rank?: number;
    }>
  >([]);
  const [zhLoading, setZhLoading] = useState(false);
  const [zhErr, setZhErr] = useState('');
  const [zhResolving, setZhResolving] = useState('');
  /** ★ v4.128.0：热门榜排序维度。play=播放量 / fav=收藏数 / rating=评分。
   *  维度变了要重拉榜单（后端据此换 ORDER BY），所以存成 state 并随切换重拉。 */
  const [chartHotMetric, setChartHotMetric] = useState<'play' | 'fav' | 'rating'>('play');
  // ★ v4.128.0：用 ref 持有最新维度，让 loadCharts 身份稳定（不随 metric 变化重建），
  //   否则挂在 [loadCharts] 上的挂载 effect 会在每次切换维度时重复拉榜；真换维度靠选择器显式 loadCharts(v)。
  const chartHotMetricRef = useRef(chartHotMetric);
  chartHotMetricRef.current = chartHotMetric;
  /** ★ v4.161.0：榜单重拉 in-flight 守卫。
   *  后端已在「真的写入新快照」时才 emit `charts-updated`（断掉无界回环），
   *  这里再加一道前端防线：同一时刻只允许一次榜单重拉在飞，
   *  避免手动刷新 + 事件 + 维度切换撞在一起时重复打 IPC、重复闪 loading。 */
  const chartsLoadingRef = useRef(false);
  /** 榜单排序：default 保持后端顺序 / title 按标题升序 / metric 按热度(或飙升)倒序 */
  const [chartSort, setChartSort] = useState<'default' | 'title' | 'metric'>('default');
  /** CC 授权榜的 Jamendo client_id 输入（仅 cc_top 为 hidden 时显示填写入口） */
  const [ccIdDraft, setCcIdDraft] = useState('');
  const [ccIdSaving, setCcIdSaving] = useState(false);
  /** ★ v4.115.0：电台地区榜当前地区码。null = 还没读到（不渲染选择器，避免闪一下 CN）。
   *  undefined 与 '' 的区别很重要：'' 是「用户主动关掉地区榜」。 */
  const [region, setRegion] = useState<string | null>(null);
  const [regionSaving, setRegionSaving] = useState(false);

  // ── ★ v4.116.0 歌单顺序调整 ────────────────────────────────────
  /** 排序模式：开着才显示 ⠿ 手柄与 ↑↓（与角色名录同一交互，用户要求「交互方式保持一致」） */
  const [sortMode, setSortMode] = useState(false);
  /** ★ BrickDeck 声场甲板：左侧导航栏当前视图（仅控制高亮与滚动定位，不隐藏任何分区） */
  const [deckView, setDeckView] = useState<'search' | 'mylist' | 'charts' | 'queue' | 'settings'>('mylist');
  /** 落库中：期间再拖直接忽略，避免两次提交交叉出半新半旧的顺序 */
  const [orderBusy, setOrderBusy] = useState(false);
  const orderBusyRef = useRef(false);

  const [playing, setPlaying] = useState(false);
  const [loading, setLoading] = useState(false);
  const [err, setErr] = useState<{ err: string; hint: string } | null>(null);
  const [dur, setDur] = useState(0);
  const [cur, setCur] = useState(0);
  const [seeking, setSeeking] = useState(false);

  const audioRef = useRef<HTMLAudioElement | null>(null);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  /** ★ v4.144.0（切歌卡死修复）：ended 防抖。playTrack 切 src 会重新触发媒体事件，
   *  个别浏览器在一首歌结束时会连发两次 ended；不拦的话第二次会再 next() 跳过两首，
   *  或在加载期叠加多次切歌表现为「卡死」。切换 src 时重置，几百毫秒内只认第一次。 */
  const endedLockRef = useRef(false);
  /** 等 loadedmetadata 之后再 seek 的目标秒数（续播用） */
  const pendingSeekRef = useRef<number | null>(null);
  const fileRef = useRef<HTMLInputElement | null>(null);
  /** ★ v4.92.0：智能换源重试计数 —— 当前曲目最多换源一次，避免无限重试 */
  const errRetryRef = useRef(0);
  /**
   * ★ v4.129.0：本次播放**已经试过的直链**。
   *
   * 为什么不能只记"当前这条"：源库源的 urls 现在最多有 3 条（主 + 2 备），
   * 只排除当前那条的话，ice6 挂了 → 换 ice2 → ice2 也挂了 → 又挑回 ice6 → **死循环**。
   * 必须记住"全都试过了"，才敢宣告"这个源真的不通"。
   */
  const errTriedRef = useRef<string[]>([]);
  /** ★ v4.92.0：本地音频的 data URL 缓存（按需取，绝不写进 localStorage，避免把几 MB 字节塞进 5MB 配额） */
  const localCache = useRef<Map<string, string>>(new Map());
  /** 本地音频文件选择框（accept="audio/*"） */
  const audioFileRef = useRef<HTMLInputElement | null>(null);
  /** 供事件回调 / 定时器读取最新 store（避免闭包读到旧值） */
  const storeRef = useRef<Store>(DEF);
  storeRef.current = store;

  // 卸载时清定时器，避免组件已销毁还在 setState
  useEffect(() => () => {
    if (timerRef.current) clearTimeout(timerRef.current);
  }, []);

  // ── 载入本地歌单 ────────────────────────────────────────────────
  useEffect(() => {
    const v = readLocal(K, DEF, validate);
    setStore(v);
  }, []);

  // ── ★ v4.129.0：源库配置（视图模式 + 上次收听的源）────────────────
  //    两项都落在 settings 表（不是 localStorage）：跟着 .db 一起备份，换机也在。
  useEffect(() => {
    let alive = true;
    (async () => {
      // ★ v4.130.0：三项配置**各自独立 try**（原来共用一个 try，一个读失败会
      //   连累另外两个读不到）。完整 invoke 字面量保留 —— 契约守卫盯着它。
      try {
        const rawView = await invoke<string | null>('settings_get', { key: 'music.source.view' });
        // ★ 没配过 = null → 用默认 'group'；配了空串 = 非法值 → 也回落默认，
        //   绝不让一个脏值把源库渲染成空白。
        if (alive) setSrcView(rawView === 'flat' ? 'flat' : 'group');
      } catch { /* 一项取不到不影响其余两项 */ }
      try {
        const rawLast = await invoke<string | null>('settings_get', { key: 'music.source.last' });
        if (alive) setLastSourceId(rawLast && rawLast.trim() ? rawLast.trim() : null);
      } catch { /* 同上 */ }
      try {
        // ★ v4.130.0（M9）：订阅。parseSubs 会滤掉脏 id / 非法 JSON，读坏了也不会白屏。
        const rawSubs = await invoke<string | null>('settings_get', { key: 'music.source.subs' });
        if (alive) setSubscribed(new Set(parseSubs(rawSubs)));
      } catch { /* 同上 */ }
    })();
    return () => {
      alive = false;
    };
  }, []);

  /** 切视图模式。写库失败如实提示，但**界面照样切**（本地状态已经改了，提示只是告知没存住）。 */
  const switchSrcView = useCallback(
    (v: SourceView) => {
      setSrcView(v);
      void invoke('settings_set', { key: 'music.source.view', value: v }).catch((e: unknown) => {
        toast.warn(`视图偏好没存住（${e instanceof Error ? e.message : String(e)}），本次仍然生效`);
      });
    },
    [],
  );

  /** 切换订阅（星标）。写库失败如实提示，界面照样切 —— 偏好丢了不该挡住操作。 */
  const toggleSubscribe = useCallback((id: string) => {
    setSubscribed((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      void invoke('settings_set', { key: 'music.source.subs', value: serializeSubs(next) }).catch(
        (e: unknown) => toast.warn(`订阅没存住（${e instanceof Error ? e.message : String(e)}），本次仍然生效`),
      );
      return next;
    });
  }, []);

  /** 选择模式下勾选单条源。 */
  const toggleSelect = useCallback((id: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }, []);

  /** 进/出批量模式。退出时清空选择，避免下次进来还留着一堆勾选框。 */
  const switchSelectMode = useCallback((on: boolean) => {
    setSelectMode(on);
    if (!on) setSelected(new Set());
  }, []);

  /** 把一段文本存成 .m3u 文件。★ v4.130.0 修掉 v4.129.0 的 revoke 时机缺陷。 */
  const downloadM3U = useCallback((body: string, name: string) => {
    const blob = new Blob([body], { type: 'audio/x-mpegurl' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    document.body.appendChild(a);
    a.click();
    a.remove();
    // ⚠️ 原来 a.click() 后**同步**就 revoke：部分 WebView2 下载尚未开始就被撤销，
    //    表现为「点了导出、toast 说成功、但文件没有」，而且不报错。延后释放才安全。
    window.setTimeout(() => URL.revokeObjectURL(url), 10_000);
  }, []);

  // 把整份歌单增量同步到 SQLite（增 / 改 / 删）。本地音频文件已在 doAddFile 里单独写盘。
  const syncTracks = useCallback(async (tracks: Track[], onFail?: () => void) => {
    try {
      const rows = (await invoke<any[]>('list_music_tracks')) ?? [];
      const dbIds = new Set(rows.map((r) => String(r.id)));
      const nextIds = new Set(tracks.map((t) => t.id));
      // 删除：DB 有、新列表没有
      for (const r of rows) {
        const id = String(r.id);
        if (!nextIds.has(id)) {
          try {
            await invoke('remove_music_track', { id });
          } catch {
            /* 忽略单条失败 */
          }
        }
      }
      // 新增 / 更新
      for (let i = 0; i < tracks.length; i++) {
        const t = tracks[i];
        if (!dbIds.has(t.id)) {
          if (t.kind === 'local') {
            // 本地文件只能经 doAddFile 走带字节的 add_music_track，这里补不上字节，跳过
            continue;
          }
          await invoke('add_music_track', {
            req: {
              id: t.id,
              title: t.title,
              kind: t.kind ?? 'remote',
              url: t.url,
              mime: t.mime ?? 'audio/mpeg',
              source: t.kind === 'soma' ? 'soma' : t.kind === 'radio' ? 'radio_browser' : 'user',
              channel: t.channel ?? null,
              favorite: !!t.fav,
              // ★ v4.128.0：评分一起落库（否则重开后丢失用户打的星）
              rating: t.rating ?? 0,
              // ★ v4.95.0（B4）：live 必须一起落库，否则重开后 DB 说"点播"、
              //   前端 Track 说"直播"，两边漂移（kind 兜底能救渲染，但账不是这么记的）
              live: isLiveTrack(t),
              order_index: i,
              tags: JSON.stringify(t.tags ?? []),
            },
          });
        } else {
          await invoke('update_music_track', {
            req: {
              id: t.id,
              title: t.title,
              favorite: !!t.fav,
              rating: t.rating ?? 0,
              url: t.kind === 'local' ? null : t.url,
              order_index: i,
              tags: JSON.stringify(t.tags ?? []),
            },
          });
        }
      }
    } catch (e) {
      console.warn('[music] 同步歌单到数据库失败：', e);
      // ★ v4.132.0（A6）：写库失败才落 localStorage 兜底 —— 见 persist 的说明
      onFail?.();
    }
  }, []);

  // ★ v4.132.0（A6）：歌单不再无条件双写 localStorage。
  //
  // 病根：SQLite 早就是歌单真源（C1 已完成迁移），但 persist 每次仍把整份歌单
  // JSON 再写一遍 localStorage。歌单越长这份影子副本越大，撞 5MB 配额时
  // setItem 会**整体失败**（writeLocal 静默吞掉），等于白占空间还留个假兜底。
  //
  // 现在分两种写：
  //   · 歌单变了 → 只写库；**库写挂了**才把整份快照（含歌单）退回 localStorage 当救命副本；
  //   · 只改设置项（音量/模式/进度/上次播到哪）→ 写一份**不含 tracks 的设置**，体量恒定。
  // 读回来时 `validate` 认「没有 tracks」的 blob（保留设置项），载入后再 `pruneToTracks`
  // 用数据库里的真实歌单裁一遍 —— 所以「上次播到哪首」不会因为不写歌单而丢。
  const persist = useCallback(
    (next: Store) => {
      setStore(next);
      const tracksChanged = next.tracks !== storeRef.current.tracks;
      if (tracksChanged) {
        void syncTracks(next.tracks, () => writeLocal(K, next));
        return;
      }
      const settings: Partial<Store> = { ...next };
      delete settings.tracks; // JSON.stringify 会直接省掉这个键
      writeLocal(K, settings);
    },
    [syncTracks],
  );

  /** 批量加入歌单。★ 必须一次性 persist —— 循环调 addStation 会因 store 闭包旧值只留最后一条。 */
  const bulkAddSelected = useCallback(() => {
    const picked = channelsByIds(selected).filter(
      (ch) => !store.tracks.some((t) => t.channel === ch.id),
    );
    if (picked.length === 0) {
      toast.warn(selected.size ? '选中的源都已经在歌单里了' : '还没选中任何源');
      return;
    }
    const base = Date.now();
    const tracks: Track[] = picked.map((ch, i) => ({
      id: `t${base}${i}`,
      title: ch.title,
      url: ch.urls[0],
      addedAt: base + i,
      fav: false,
      channel: ch.id,
      kind: 'soma',
      mime: 'audio/mpeg',
      live: true,
    }));
    persist({ ...store, tracks: [...store.tracks, ...tracks] });
    toast.ok(`已批量加入 ${tracks.length} 个源`);
  }, [selected, store, persist]);

  /** 批量复制主用直链（每行一条，可直接贴进任意播放器）。 */
  const bulkCopySelected = useCallback(async () => {
    const picked = channelsByIds(selected);
    if (picked.length === 0) { toast.warn('还没选中任何源'); return; }
    const text = buildDirectUrls(picked);
    try {
      await navigator.clipboard.writeText(text);
      toast.ok(`已复制 ${picked.length} 条直链`);
    } catch (e: unknown) {
      toast.err(`复制失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [selected]);

  /** 批量导出 M3U：只导出选中的源，格式与全量导出完全同源同序。 */
  const bulkExportSelected = useCallback(() => {
    const picked = channelsByIds(selected);
    if (picked.length === 0) { toast.warn('还没选中任何源'); return; }
    downloadM3U(buildM3U(picked), `brickdeck-radio-sources-${picked.length}.m3u`);
    toast.ok(`已导出 ${picked.length} 个源的 M3U（可用 VLC / AIMP / PotPlayer 等打开）`);
  }, [selected, downloadM3U]);

  /** 一键导出「已订阅」的源（没订阅时如实提示，不导出空文件）。 */
  const doExportSubscribed = useCallback(() => {
    const picked = channelsByIds(subscribed);
    if (picked.length === 0) { toast.warn('还没有订阅任何源，点卡片右上角的 ☆ 就能订阅'); return; }
    downloadM3U(buildM3U(picked), `brickdeck-my-stations-${picked.length}.m3u`);
    toast.ok(`已导出 ${picked.length} 个订阅源的 M3U`);
  }, [subscribed, downloadM3U]);

  // ── 载入歌单（优先 SQLite；首次升级从旧 localStorage 迁移一次）────────
  useEffect(() => {
    let alive = true;
    (async () => {
      // 设置项（音量 / 模式 / 进度）体量极小，仍走 localStorage
      const base = readLocal(K, DEF, validate);
      try {
        const rows = (await invoke<any[]>('list_music_tracks')) ?? [];
        if (rows.length === 0 && base.tracks.length > 0) {
          // 一次性迁移旧 localStorage 歌单 → DB（统一进业务库备份）
          for (let i = 0; i < base.tracks.length; i++) {
            const t = base.tracks[i];
            try {
              await invoke('add_music_track', {
                req: {
                  id: t.id,
                  title: t.title,
                  kind: 'remote',
                  url: t.url,
                  mime: 'audio/mpeg',
                  source: 'user',
                  favorite: !!t.fav,
                  rating: 0,
                  order_index: i,
                },
              });
            } catch {
              /* 单条失败不影响其余 */
            }
          }
          const rows2 = (await invoke<any[]>('list_music_tracks')) ?? [];
          // ★ v4.132.0（A6）：用库里的真实歌单裁一遍设置项（理由见 pruneToTracks）
          if (alive) setStore(pruneToTracks(base, rows2.map(rowToTrack)));
        } else if (alive) {
          setStore(pruneToTracks(base, rows.map(rowToTrack)));
        }
      } catch (e) {
        console.warn('[music] 读取数据库歌单失败，回退 localStorage：', e);
        if (alive) setStore(base);
      }
    })();
    return () => {
      alive = false;
    };
  }, []);


  // ══════════════════════════════════════════════════════════════
  // ★ v4.116.0：歌单顺序落库
  //
  // 三条纪律（与角色名录 `CharacterPanel.persistOrder` 完全一致）：
  //   ① **完整顺序**交给后端 —— 不传「把 A 移到 B 前」，否则两边各算一遍排序必漂移；
  //   ② **乐观更新 + 回读确认** —— 只看前端 state 等于自己证明自己，
  //      必须 `list_music_tracks` 读回来比对；不一致就按库里的真实顺序显示（界面不许说谎）；
  //   ③ **单个落库通道** —— 只走 `reorder_music_tracks`，不再逐条 `music_update(order_index)`
  //      （N 次 IPC 之间失败会留下半新半旧的顺序）。
  // ══════════════════════════════════════════════════════════════
  const applyTrackOrder = useCallback(
    async (next: Track[], okMsg?: string) => {
      if (orderBusyRef.current) return;
      const before = storeRef.current.tracks;
      const want = next.map((t) => t.id);
      if (sameOrder(before.map((t) => t.id), want)) return; // 没变化就不落库

      orderBusyRef.current = true;
      setOrderBusy(true);
      setStore((s) => ({ ...s, tracks: next }));
      // ★ v4.132.0（A6）：这里不再把整份歌单写进 localStorage。
      //   排序的真源是 `order_index` 列；失败分支已经回滚到「库里的真实顺序」，
      //   再存一份影子副本只会让两个副本各自漂移（launch 时又谁敢信谁）。
      try {
        await invoke('reorder_music_tracks', { ids: want });
        // 回读：排序值只有从库里读回来才算真的持久化了
        const rows = (await invoke<any[]>('list_music_tracks')) ?? [];
        const got = rows.map((r) => String(r.id));
        if (!sameOrder(got, want)) {
          setStore((s) => ({ ...s, tracks: rows.map(rowToTrack) }));
          toast.warn('顺序没能在库里落定，已按库里的真实顺序显示');
        } else if (okMsg) {
          toast.ok(okMsg, 1400);
        }
      } catch (e) {
        // 失败必须回滚到拖动前 —— 不许界面停在新顺序上骗人
        setStore((s) => ({ ...s, tracks: before }));
        toast.err(`排序保存失败：${e instanceof Error ? e.message : String(e)}`);
      } finally {
        orderBusyRef.current = false;
        setOrderBusy(false);
      }
    },
    [],
  );

  const current = useMemo(
    () => store.tracks.find((t) => t.id === store.lastId) ?? null,
    [store.tracks, store.lastId],
  );
  const idx = current ? store.tracks.findIndex((t) => t.id === current.id) : -1;

  // ── ★ v4.114.0（M2）源健康 ────────────────────────────────
  //   用 ref 镜像是为了让 audio 的事件回调能读到最新值，又不必把 health 塞进
  //   那个 effect 的依赖里（否则每次标记变化都要重新挂一遍音频事件）。
  const healthRef = useRef<Record<string, SrcFail>>({});
  useEffect(() => {
    healthRef.current = health;
  }, [health]);

  /** 记一次真实播放失败。key：源库频道用 channel id，手动加的源用曲目 id */
  const markFail = useCallback((key: string, code: number | null, msg: string) => {
    setHealth((prev) => {
      const next = { ...prev, [key]: { at: Date.now(), code, msg } };
      writeLocal(HEALTH_K, next);
      return next;
    });
  }, []);

  /** 清除某条源的失败标记（播成功了会自动清，这里给用户手动清） */
  const clearFail = useCallback((key: string) => {
    setHealth((prev) => {
      if (!(key in prev)) return prev;
      const next = { ...prev };
      delete next[key];
      writeLocal(HEALTH_K, next);
      return next;
    });
  }, []);

  // ── ★ v4.113.0（M8）每源音量 ────────────────────────────────
  // 用途：SomaFM 各频道、电台、本地曲目的响度差得离谱（有的台天生小声），
  // 全局音量只能迁就最吵的那个。给每个源记一个自己的音量，切歌自动套用。
  /** ★ v4.134.0（A4）当前曲目所属电台（仅源库电台有；本地曲/手贴直链没有整台层） */
  const curStation = current?.channel ? findChannel(current.channel)?.station : undefined;
  const curStationVol: number | undefined =
    curStation !== undefined && typeof stationVol[curStation] === 'number'
      ? stationVol[curStation]
      : undefined;
  /** 当前生效音量：三层优先级 单源专属 > 电台整台 > 全局（A4） */
  const curVol = current
    ? (volById[current.id] ?? curStationVol ?? store.volume)
    : store.volume;
  const hasOwnVol = !!current && volById[current.id] !== undefined;

  /** 调音量：有当前曲目 → 写本源专属值（不动全局）；没有 → 写全局 */
  const setVolume = useCallback(
    (v: number) => {
      const val = clamp(v, 0, 1);
      if (current) {
        setVolById((prev) => {
          const next = { ...prev, [current.id]: val };
          writeLocal(VOL_K, next);
          return next;
        });
      } else {
        persist({ ...storeRef.current, volume: val });
      }
    },
    [current, persist],
  );

  /** 清掉本源专属值 → 回到全局音量（保留「本源 x%」之外的全局设定） */
  const clearOwnVol = useCallback(() => {
    if (!current) return;
    setVolById((prev) => {
      const next = { ...prev };
      delete next[current.id];
      writeLocal(VOL_K, next);
      return next;
    });
  }, [current]);

  /** ★ v4.134.0（A4）整台音量：一次只写「电台 id → 音量」一个数字。
   *  绝不逐条写进该电台的几十个频道 —— 那样数据会膨胀，改/清也只动一个键。 */
  const setStationVolume = useCallback((st: string, v: number) => {
    const val = clamp(v, 0, 1);
    setStationVol((prev) => {
      const next = { ...prev, [st]: val };
      writeLocal(STATION_VOL_K, next);
      return next;
    });
  }, []);

  /** 清掉整台专属值 → 该电台全部频道回到 单源专属 / 全局 层 */
  const clearStationVolume = useCallback((st: string) => {
    setStationVol((prev) => {
      const next = { ...prev };
      delete next[st];
      writeLocal(STATION_VOL_K, next);
      return next;
    });
  }, []);

  /** ★ v4.95.0（B4）：当前曲目是不是直播流（决定进度条/续播/倍速/seek 的渲染） */
  const isLive = isLiveTrack(current);

  /** ★ v4.93.0：源库搜索（匹配名称 / 风格 / slug / 电台名）。几十个源没有搜索等于没法找。 */
  /** ★ v4.114.0（M2）：最近失败过的源条数（源库频道口径） */
  const failCount = useMemo(
    () => SOURCE_LIBRARY.filter((c) => health[c.id]).length,
    [health],
  );

  /** ★ v4.130.0：筛选统一走 sourceLibrary.filterChannels —— 视图、计数、批量、导出
   *  吃的是同一份结果，不会再出现「搜得到但导不出」这类静默不一致。
   *  新增维度：电台下拉、只看订阅、风格标签（genre 按「/」拆词）。 */
  const filteredSources = useMemo(
    () =>
      filterChannels(SOURCE_LIBRARY, {
        query: srcQuery,
        station: srcStation,
        subscribedOnly: onlySubscribed,
        subs: subscribed,
      }),
    [srcQuery, srcStation, onlySubscribed, subscribed],
  );

  /** 把当前筛选结果整批选中 / 取消整批选中（只对看得见的源生效，符合直觉）。
   *  ★ 必须放在 filteredSources 之后 —— useCallback 的依赖数组在渲染时就求值，
   *    放前面会撞 TDZ（Cannot access before initialization）。 */
  const toggleSelectAllVisible = useCallback(() => {
    const ids = filteredSources.map((c) => c.id);
    const allOn = ids.length > 0 && ids.every((id) => selected.has(id));
    setSelected(allOn ? new Set() : new Set(ids));
  }, [filteredSources, selected]);

  /** ★ v4.93.0：按电台分组展示（SomaFM 42 个混在一起会看花眼） */
  const groupedSources = useMemo(() => {
    const g: Record<string, RadioChannel[]> = {};
    for (const c of filteredSources) {
      (g[c.station] = g[c.station] || []).push(c);
    }
    return g;
  }, [filteredSources]);

  const seekTo = useCallback((sec: number) => {
    const a = audioRef.current;
    if (!a) return;
    try {
      a.currentTime = sec;
      setCur(sec);
    } catch {
      // 某些流不支持 seek，忽略即可（不弹错吓人）
    }
  }, []);

  /** 记住某首的播放位置。只在 resume 开启时写，并顺手清掉已删曲目的残留 */
  const savePos = useCallback(
    (id: string, sec: number) => {
      const s = storeRef.current;
      if (!s.resume || !id) return;
      // ★ v4.95.0（B4）：直播流不记位置。无限流记了也没处 seek，
      //    只会在「从头播（上次 xx:xx）」那里显示一个假进度（界面在说谎）。
      const tr = s.tracks.find((t) => t.id === id);
      if (!tr || isLiveTrack(tr)) return;
      const keep: Record<string, number> = {};
      for (const t of s.tracks) if (s.pos[t.id] != null) keep[t.id] = s.pos[t.id] as number;
      keep[id] = Math.round(sec);
      persist({ ...s, pos: keep });
    },
    [persist],
  );

  /** ★ v4.130.0（#47 修复）：把"智能换源"抽成 onError 与加载超时共用的纯副作用。
   *  还有没试过的备用直链就换 src 继续播，全部试过才返回 false（交给 onError 记失败 / 跳下一首）。
   *  只依赖 refs 与稳定的 setState / findChannel，故依赖为空、不会随渲染变脏。 */
  const trySwitchSource = useCallback((): boolean => {
    const a = audioRef.current;
    if (!a) return false;
    const cur = storeRef.current.tracks.find((t) => t.id === storeRef.current.lastId);
    if (!cur?.channel) return false;
    const ch = findChannel(cur.channel);
    const tried = a.currentSrc || a.src;
    if (tried && !errTriedRef.current.includes(tried)) errTriedRef.current.push(tried);
    const alt = ch?.urls.find((u) => !errTriedRef.current.includes(u));
    if (!ch || !alt) return false;
    errRetryRef.current++;
    const left = ch.urls.length - errTriedRef.current.length;
    setErr({
      err: '主服务器无响应，正在切换备用服务器…',
      hint: `频道：${ch.title}（还剩 ${left} 个备用地址可试）`,
    });
    a.src = alt;
    void a.play().catch(() => undefined);
    return true;
  }, []);

  /** 播放指定曲目。加载超时兜底见 LOAD_TIMEOUT_MS 的注释。
   *  ★ v4.92.0：本地音频（kind==='local'）按需取磁盘字节包成的 data URL，缓存避免重复读盘。 */
  const playTrack = useCallback(
    async (t: Track, opts?: { fromStart?: boolean }) => {
      const a = audioRef.current;
      if (!a) return;
      const prev = storeRef.current.lastId;
      if (prev && prev !== t.id && a.currentTime > 0) savePos(prev, a.currentTime);
      // 换曲即重置智能换源的"已试过"清单（新的源库曲目才允许再换源）
      errRetryRef.current = 0;
      errTriedRef.current = [];
      // ★ v4.144.0：新曲开始，解除上一首的 ended 防抖锁，允许它播完再接下一首。
      endedLockRef.current = false;

      setErr(null);
      setLoading(true);
      setCur(0);
      setDur(0);
      if (timerRef.current) clearTimeout(timerRef.current);
      timerRef.current = setTimeout(() => {
        // 到点还没拿到元数据 = 既不成功也不报错，必须自己判死
        if (a.readyState < 1) {
          // ★ v4.130.0（#47）：超时也走智能换源 —— 先试没试过的备用直链，
          //   换源成功就继续播；全试过了才如实报"加载超时"。
          if (!trySwitchSource()) {
            setLoading(false);
            setPlaying(false);
            setErr({
              err: `加载超时（${LOAD_TIMEOUT_MS / 1000} 秒没响应）`,
              hint: '这个地址既不返回音频也不报错。通常是直链已失效、服务器不响应，或需要登录才能下载。换一个直链试试。',
            });
          }
        }
      }, LOAD_TIMEOUT_MS);

      // 本地音频：★ v4.131.0（A1）走 asset 协议直读盘 —— convertFileSrc 把绝对路径包成
      // asset:// URL，<audio> 直接从磁盘流式播放，不再把整份文件 base64 成 data URL 塞进内存
      // （大文件省掉约 33% 体积膨胀与内存峰值）。盘上文件缺失时回退旧的 base64 data URL。
      let src: string;
      if (t.kind === 'local') {
        try {
          const cached = localCache.current.get(t.id);
          if (cached) {
            src = cached;
          } else {
            let abs = '';
            try {
              abs = await invoke<string>('get_music_track_path', { id: t.id });
            } catch {
              // 盘上文件不在（极老记录 / 被外部移动或删）：回退 base64 data URL
            }
            if (abs) {
              src = convertFileSrc(abs);
            } else {
              src = await invoke<string>('get_music_track_data', { id: t.id });
            }
            localCache.current.set(t.id, src);
          }
        } catch (e) {
          setLoading(false);
          setPlaying(false);
          setErr({
            err: '读取本地音频失败',
            hint: e instanceof Error ? e.message : String(e),
          });
          return;
        }
      } else {
        src = t.url;
      }

      // 续播：上次听到哪儿就从哪儿继续（除非显式要求从头播）
      // ★ v4.95.0（B4）：直播流跳过续播（没有"上次听到哪"可言）
      const saved = storeRef.current.pos[t.id];
      pendingSeekRef.current =
        storeRef.current.resume &&
        !opts?.fromStart &&
        !isLiveTrack(t) &&
        typeof saved === 'number' &&
        saved > RESUME_MIN_SEC
          ? saved
          : null;

      a.src = src;
      a.playbackRate = storeRef.current.rate;
      // v4.153：统一播放流水。音乐历史回放靠它才有条目；失败可见，不静默吞。
      void recordMediaPlay({
        kind: 'music',
        item_id: t.id,
        title: t.title,
        subtitle: t.kind ?? 'music',
        source: t.kind ?? 'music',
        url: src,
        position_secs: Math.round(pendingSeekRef.current ?? 0),
      }).catch((e: unknown) => toast.warn(`音乐播放流水未保存：${String(e)}`));
      // ★ v4.92.0：记录最近播放（去重 + 封顶 12 条），供「智能」模式与「最近播放」使用
      const s = storeRef.current;
      const recent = [...s.recent.filter((x) => x !== t.id), t.id].slice(-12);
      persist({ ...s, lastId: t.id, recent });
      // ★ v4.96.0（B1）：记一笔播放（本机榜单的数据源）。fire-and-forget，
      //   记不上不影响播。
      // ★ v4.161.0（缺陷修复）：
      //   ① 旧版重试那一行是 `.catch(() => {})` —— **彻底吞掉错误**。用户在榜单页
      //      看到播放量不涨，却没有任何提示（界面在说谎）。
      //      现在重试有界（最多 3 次、间隔递增），仍失败就如实提示。
      //   ② 新加曲目的「第一播」常丢：persist 的写库是异步的，曲目行可能还没落库，
      //      后端为防幽灵流水会拒收（"曲目不存在"）。旧版只补一次（1 秒后），
      //      1 秒未必够一次 await invoke('add_music_track') 往返。
      //      现在改成有界重试，覆盖落库往返的耗时。
      void invoke('record_music_play', { trackId: t.id }).catch((e: unknown) => {
        const msg = e instanceof Error ? e.message : String(e);
        if (/不存在|已删除/.test(msg)) {
          // 曲目还没落库 → 有界重试（等它落库）
          let tries = 0;
          const retry = () => {
            tries += 1;
            if (tries > 3) {
              toast.warn(`《${t.title}》的播放流水没记上（本机榜单可能偏少）：${msg}`);
              return;
            }
            window.setTimeout(() => {
              void invoke('record_music_play', { trackId: t.id }).catch((e2: unknown) => {
                const m2 = e2 instanceof Error ? e2.message : String(e2);
                if (tries < 3 && /不存在|已删除/.test(m2)) {
                  retry();
                } else {
                  toast.warn(`《${t.title}》的播放流水没记上（本机榜单可能偏少）：${m2}`);
                }
              });
            }, 800 * tries);
          };
          retry();
        } else {
          toast.warn(`《${t.title}》的播放流水没记上（本机榜单可能偏少）：${msg}`);
        }
      });
      a.play().catch((e: unknown) => {
        setLoading(false);
        setPlaying(false);
        const msg = e instanceof Error ? e.message : String(e);
        // NotAllowedError = 浏览器自动播放策略拦截（用户还没交互过）
        if (/NotAllowed|not allowed/i.test(msg)) {
          setErr({
            err: '浏览器拦截了自动播放',
            hint: '再点一次播放按钮即可 —— 这是浏览器的自动播放策略，需要你先有一次点击交互。',
          });
        } else {
          setErr({ err: `无法开始播放：${msg}`, hint: '请确认地址可用，或换一个音频直链。' });
        }
      });
    },
    [persist, savePos, trySwitchSource],
  );

  // v4.153：音乐历史回放。优先用歌单里现成的 Track；只剩流水记录时按 url 重建，
  // 直链失效时 playTrack 自己会报「加载超时」，绝不伪装成功。
  const replayMusic = useCallback(
    (row: MediaPlay) => {
      if (row.kind !== 'music') return;
      const inStore = store.tracks.find((t) => t.id === row.item_id);
      const t: Track = inStore ?? {
        id: row.item_id,
        title: row.title,
        url: row.url,
        addedAt: row.played_at,
        kind: 'remote',
      };
      if (!t.url) {
        toast.warn('这条记录没有保存播放地址（电台/榜单条目），请到对应榜单重新点播。');
        return;
      }
      void playTrack(t);
    },
    [store.tracks, playTrack],
  );

  // ── ★ v4.146.0 中文可播曲库：搜索 / 榜单 / 点播 ──────────────────────
  //   搜索与榜单是酷狗/酷我官方公开接口的纯元数据；点播时再取时效直链。
  //   取不到如实报错（setZhErr），绝不摆假播放键。

  const loadZhRank = useCallback(async () => {
    setZhLoading(true);
    setZhErr('');
    try {
      const rows = await invoke<typeof zhTracks>('list_chinese_rank', { rankId: zhRankId, limit: 30 });
      setZhTracks(rows ?? []);
    } catch (e) {
      setZhErr(`中文榜暂时取不到：${String(e)}（其他板块不受影响）`);
      setZhTracks([]);
    } finally {
      setZhLoading(false);
    }
  }, [zhRankId]);

  const searchZh = useCallback(async () => {
    const q = zhQuery.trim();
    if (!q) return;
    setZhLoading(true);
    setZhErr('');
    try {
      const rows = await invoke<typeof zhTracks>('search_online_music', { keyword: q, limit: 30 });
      setZhTracks(rows ?? []);
      if (!(rows ?? []).length) setZhErr('没搜到歌曲，换个关键词试试。');
    } catch (e) {
      setZhErr(`搜索失败：${String(e)}`);
      setZhTracks([]);
    } finally {
      setZhLoading(false);
    }
  }, [zhQuery]);

  /**
   * ★ v4.161.0：从榜单条目（source='kugou_rank'）拿一个可播的酷我 rid。
   *
   * 榜单接口只给酷狗的元数据（歌名/歌手/hash），**没有酷我 rid**，
   * 而取址接口（mobi.kuwo.cn）只认酷我 rid。所以必须先按「歌名 + 歌手」
   * 在酷我官方搜索接口查一次同名曲，拿到 rid 再取址 ——
   * 这正是后端 `online_music::rank` 注释里写明的设计（"实际可播走酷我同名搜索"），
   * 旧版前端从未实现这条路，导致榜单里每一首都播不了。
   *
   * ★ 匹配口径：优先取「歌手也吻合」的那条；找不到歌手吻合的，退回第一条同名曲，
   *   并在界面上如实说明（不假装精确命中）。
   */
  const resolveRankRid = useCallback(
    async (name: string, artist: string): Promise<{ rid: string; exact: boolean }> => {
      const kw = artist ? `${name} ${artist}` : name;
      const rows = await invoke<Array<{ id: string; name: string; artist: string }>>(
        'search_online_music',
        { keyword: kw, limit: 10 },
      );
      const list = rows ?? [];
      if (list.length === 0) {
        throw new Error(`酷我搜不到《${name}》`);
      }
      const norm = (s: string) => s.replace(/\s+/g, '').toLowerCase();
      const sameName = list.filter((r) => norm(r.name) === norm(name));
      const pool = sameName.length ? sameName : list;
      const a = norm(artist);
      const exact =
        a.length > 0
          ? pool.find((r) => norm(r.artist).includes(a) || a.includes(norm(r.artist)))
          : undefined;
      const hit = exact ?? pool[0];
      return { rid: hit.id, exact: !!exact };
    },
    [],
  );

  /** 点播在线曲目：先取真实直链，再交给播放器。每首单独取址，失败只报这一首。 */
  const playOnline = useCallback(
    async (t: { id?: string; name: string; artist: string; source: string }) => {
      const key = t.id ?? `${t.source}:${t.name}:${t.artist}`;
      setZhResolving(key);
      setZhErr('');
      try {
        // ★ v4.161.0：榜单条目没有 rid → 先按歌名+歌手搜同名曲取 rid。
        let rid = t.id;
        if (!rid) {
          const got = await resolveRankRid(t.name, t.artist);
          rid = got.rid;
          if (!got.exact) {
            toast.warn(`《${t.name}》没有同名同歌手的精确匹配，按最接近的一首播放`);
          }
        }
        const url = await invoke<string>('resolve_online_music_url', { id: rid });
        const tmp: Track = {
          id: `online:${t.source}:${rid}`,
          title: t.name,
          url,
          addedAt: Date.now(),
          kind: 'remote',
        };
        await playTrack(tmp, { fromStart: true });
      } catch (e) {
        setZhErr(`《${t.name}》取播放地址失败：${String(e)}（直链有时效，重试或换一首）`);
      } finally {
        setZhResolving('');
      }
    },
    [playTrack, resolveRankRid],
  );

  /** 下一首 / 上一首。auto = 由 ended 或播放失败触发（受播放模式影响） */
  const next = useCallback(
    (auto = false, dir: 1 | -1 = 1) => {
      // ★ v4.143.0：队列优先。手动切歌 / 播完自动接 / 播放失败自动跳过都先消费队首。
      //   指向已删曲目的脏 id 直接丢掉；同步改 storeRef 避免同一轮里重复消费队首。
      const q = storeRef.current.queue ?? [];
      if (q.length > 0) {
        const rest = q.filter((id) => storeRef.current.tracks.some((t) => t.id === id));
        const head = rest.shift();
        const s = { ...storeRef.current, queue: rest };
        storeRef.current = s;
        persist(s);
        if (head) {
          const t = s.tracks.find((x) => x.id === head);
          if (t) {
            void playTrack(t);
            return;
          }
        }
      }
      const n = storeRef.current.tracks.length;
      if (n === 0) return;
      const a = audioRef.current;
      // 单曲循环只接管「播完自动接」；手动点上一首/下一首仍然换曲 ——
      // 否则在单曲模式下这两个键就废了（点了没反应 = 界面在说谎）。
      if (auto && storeRef.current.mode === 'loop' && a) {
        a.currentTime = 0;
        void a.play().catch(() => undefined);
        return;
      }
      let i: number;
      const mode = storeRef.current.mode;
      // ★ v4.92.0：智能模式 —— 优先在「收藏」里随机挑（没有收藏则用「最近播放」历史），
      //   都不存在时退回顺序。这样「常听/想听」的曲子会被自然串起来，而不是机械顺序。
      if (mode === 'smart' && n > 1) {
        const s = storeRef.current;
        const curId = s.lastId;
        const favIdx = s.tracks
          .map((t, k) => ({ t, k }))
          .filter((x) => x.t.fav && x.t.id !== curId)
          .map((x) => x.k);
        const pool = favIdx.length
          ? favIdx
          : s.recent
              .map((id) => s.tracks.findIndex((t) => t.id === id))
              .filter((k) => k >= 0 && k !== idx);
        i = pool.length ? pool[Math.floor(Math.random() * pool.length)] : (idx + dir + n) % n;
      } else if (mode === 'shuffle' && n > 1) {
        do {
          i = Math.floor(Math.random() * n);
        } while (i === idx);
      } else {
        i = idx < 0 ? 0 : (idx + dir + n) % n;
        // 顺序模式播到最后一首且是自动触发 → 停下（想循环请用「列表循环」）
        if (auto && dir === 1 && mode === 'order' && idx === n - 1) {
          setPlaying(false);
          setCur(0);
          return;
        }
      }
      playTrack(storeRef.current.tracks[i]);
    },
    [idx, playTrack, persist],
  );

  // ── ★ v4.143.0 播放队列 ─────────────────────────────────────
  // 队列只存曲目 id；所有操作都即时同步 storeRef，避免同一轮里读到旧队列。
  // 「下一首播放」= 插队首，「加入队列」= 追加队尾，单次上限 100 条。
  const enqueue = useCallback(
    (id: string, front = false) => {
      const s = storeRef.current;
      if (!s.tracks.some((t) => t.id === id)) return;
      const cur = (s.queue ?? []).filter((x) => x !== id && s.tracks.some((t) => t.id === x));
      const out = { ...s, queue: (front ? [id, ...cur] : [...cur, id]).slice(0, 100) };
      storeRef.current = out;
      persist(out);
    },
    [persist],
  );

  const queueRemove = useCallback(
    (at: number) => {
      const s = storeRef.current;
      const q = (s.queue ?? []).slice();
      q.splice(at, 1);
      const out = { ...s, queue: q };
      storeRef.current = out;
      persist(out);
    },
    [persist],
  );

  const queueMove = useCallback(
    (at: number, dir: -1 | 1) => {
      const s = storeRef.current;
      const q = (s.queue ?? []).slice();
      const to = at + dir;
      if (at < 0 || to < 0 || to >= q.length) return;
      [q[at], q[to]] = [q[to], q[at]];
      const out = { ...s, queue: q };
      storeRef.current = out;
      persist(out);
    },
    [persist],
  );

  const queueClear = useCallback(() => {
    const out = { ...storeRef.current, queue: [] as string[] };
    storeRef.current = out;
    persist(out);
  }, [persist]);

  const toggle = useCallback(() => {
    const a = audioRef.current;
    if (!a) return;
    const cur0 = storeRef.current.tracks.find((t) => t.id === storeRef.current.lastId) ?? null;
    if (!cur0) {
      setErr({ err: '歌单里还没有曲目', hint: '先在上面添加一个音频直链。' });
      return;
    }
    if (!a.src) {
      playTrack(cur0);
      return;
    }
    if (a.paused) {
      a.play().catch(() => undefined);
    } else {
      a.pause();
    }
  }, [playTrack]);

  // ★ v4.143.0：静音直接落 <audio>，不改音量值 —— 取消静音回到原音量。
  useEffect(() => {
    const a = audioRef.current;
    if (a) a.muted = muted;
  }, [muted]);

  // ── 音频元素事件 ────────────────────────────────────────────────
  useEffect(() => {
    const a = audioRef.current;
    if (!a) return;
    const onLoaded = () => {
      // ★ v4.144.0（切歌卡死修复）：元数据已到手，撤销 playTrack 挂的 20s 加载超时。
      //   不清的话，切到下一首后这个旧定时器可能在下一首 readyState<1 的窗口里
      //   误判「加载超时」并触发换源/报错，表现为切歌时卡住或跳错。
      if (timerRef.current) clearTimeout(timerRef.current);
      setLoading(false);
      setErr(null);
      setDur(a.duration);
      // ★ 续播必须等元数据到手 —— 在那之前设 currentTime 会被浏览器忽略
      const pend = pendingSeekRef.current;
      if (pend != null) {
        if (Number.isFinite(a.duration) && pend < a.duration - RESUME_MIN_SEC) {
          try {
            a.currentTime = pend;
            setCur(pend);
          } catch {
            // 不支持 seek 就算了
          }
        }
        pendingSeekRef.current = null;
      }
    };
    const onTime = () => {
      if (!seeking) setCur(a.currentTime);
    };
    const onPlay = () => setPlaying(true);
    const onPause = () => {
      setPlaying(false);
      const id = storeRef.current.lastId;
      if (id) savePos(id, a.currentTime);
    };
    const onError = () => {
      setLoading(false);
      setPlaying(false);
      // ★ v4.130.0（#47）：换源逻辑抽到 trySwitchSource，onError 与加载超时共用同一份，
      //   避免两处各写一遍、哪天改了只改其一导致行为分叉。
      if (trySwitchSource()) return;
      errRetryRef.current = 0;
      errTriedRef.current = [];
      const code = a.error ? a.error.code : null;
      const desc = describeMediaError(code, a.currentSrc || a.src);
      setErr(desc);
      // ★ v4.114.0（M2）：主/备都试过了还是失败 —— 这是**真实证据**，记下来。
      //   不记"探活结果"：SomaFM 对不存在的频道也返回 200 + audio/mpeg，探活只会给假绿灯。
      const cur = storeRef.current.tracks.find((t) => t.id === storeRef.current.lastId);
      if (cur) {
        const key = cur.channel ?? cur.id;
        markFail(key, code, desc.err);
      }
      // 自动跳下一首：一条死链不该让整个歌单停摆
      if (storeRef.current.autoSkip && storeRef.current.tracks.length > 1) {
        window.setTimeout(() => next(true), 1200);
      }
    };
    const onWaiting = () => setLoading(true);
    const onPlaying = () => {
      setLoading(false);
      setErr(null);
      // ★ v4.114.0（M2）：真的播出来了 —— 这是"这条源活着"最硬的证据，清掉失败标记。
      const id0 = storeRef.current.lastId;
      const t0 = storeRef.current.tracks.find((x) => x.id === id0);
      const key0 = t0?.channel ?? id0;
      if (key0 && healthRef.current[key0]) {
        setHealth((prev) => {
          if (!(key0 in prev)) return prev;
          const next = { ...prev };
          delete next[key0];
          writeLocal(HEALTH_K, next);
          return next;
        });
      }
    };
    a.addEventListener('loadedmetadata', onLoaded);
    a.addEventListener('durationchange', onLoaded);
    a.addEventListener('timeupdate', onTime);
    a.addEventListener('play', onPlay);
    a.addEventListener('pause', onPause);
    a.addEventListener('error', onError);
    a.addEventListener('waiting', onWaiting);
    a.addEventListener('playing', onPlaying);
    return () => {
      a.removeEventListener('loadedmetadata', onLoaded);
      a.removeEventListener('durationchange', onLoaded);
      a.removeEventListener('timeupdate', onTime);
      a.removeEventListener('play', onPlay);
      a.removeEventListener('pause', onPause);
      a.removeEventListener('error', onError);
      a.removeEventListener('waiting', onWaiting);
      a.removeEventListener('playing', onPlaying);
    };
  }, [next, savePos, seeking, trySwitchSource]);

  // 播完自动接下一首 / 单曲重播 / 列表循环 / 随机下一首
  useEffect(() => {
    const a = audioRef.current;
    if (!a) return;
    const onEnded = () => {
      // ★ v4.144.0：ended 连发保护 —— 同一首的重复 ended 只处理第一次。
      if (endedLockRef.current) return;
      endedLockRef.current = true;
      window.setTimeout(() => {
        endedLockRef.current = false;
      }, 400);
      const id = storeRef.current.lastId;
      if (id) savePos(id, 0);
      setCur(0);
      next(true);
    };
    a.addEventListener('ended', onEnded);
    return () => a.removeEventListener('ended', onEnded);
  }, [next, savePos]);

  // 音量 / 倍速写回音频元素
  // ★ v4.113.0（M8）：写的是**当前生效音量**（本源专属值 or 全局），
  //  依赖里带 curVol，切歌/改本源音量都会立刻落到音频元素上。
  useEffect(() => {
    if (audioRef.current) audioRef.current.volume = curVol;
  }, [curVol]);
  useEffect(() => {
    if (audioRef.current) audioRef.current.playbackRate = store.rate;
  }, [store.rate]);

  // 播放中每 15 秒记一次位置（只在 resume 开启时）
  useEffect(() => {
    if (!playing || !store.resume) return;
    const id = window.setInterval(() => {
      const a = audioRef.current;
      const tid = storeRef.current.lastId;
      if (a && tid) savePos(tid, a.currentTime);
    }, 15_000);
    return () => window.clearInterval(id);
  }, [playing, savePos, store.resume]);

  // ── ★ v4.93.0（M3）睡眠定时器 ──────────────────────────────────
  // 到点自动暂停（不是关软件）。搬砖挂着听、睡着了自动停 —— 常见刚需。
  useEffect(() => {
    if (sleepDeadline === null) {
      setSleepLeft(null);
      return;
    }
    const tick = () => {
      const left = Math.round((sleepDeadline - Date.now()) / 1000);
      if (left <= 0) {
        const a = audioRef.current;
        if (a) a.pause();
        setPlaying(false);
        setSleepDeadline(null);
        setSleepLeft(null);
        toast.ok('睡眠定时器到点，已停止播放');
      } else {
        setSleepLeft(left);
      }
    };
    tick();
    const id = window.setInterval(tick, 1000);
    return () => window.clearInterval(id);
  }, [sleepDeadline]);

  // ── ★ v4.93.0（M4）电台当前曲名 · ★ v4.132.0（A3）覆盖手贴直链 ─────────
  // 旧实现只对「来自源库」的曲目（t.channel 有值）轮询，手贴进来的直链永远拿不到曲名 ——
  // 同一个 ICY 协议，凭什么源库的台能显示、用户自己贴的台不能。
  // 现在条件放宽为「**不是本地文件** + http(s) 直链」：后端先看响应头有没有 icy-metaint，
  // 没有就立刻回 None（不读音频字节、不下载），所以对普通静态 mp3 直链的代价只有一次 HEAD 级请求。
  // 换曲立即清空，避免把上一首的歌名挂在新的台上。
  const icyUrl =
    playing && current
      && !String(current.kind ?? '').includes('local')
      && /^https?:\/\//i.test(current.url ?? '')
      ? current.url
      : null;
  useEffect(() => {
    if (!icyUrl) {
      setNowPlaying(null);
      return;
    }
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | null = null;

    const poll = async () => {
      try {
        const np = await invoke<{ artist: string | null; title: string } | null>(
          'get_radio_now_playing',
          { url: icyUrl },
        );
        if (!alive) return;
        // 拿不到（Ok(None)）不是错误 —— 这条流不带 ICY，保持不显示即可，不弹提示吓人
        setNowPlaying(np && np.title ? np : null);
      } catch {
        // 取曲名失败不该打断播放：静默，下轮再试（播放本身有自己的错误分类提示）
        if (alive) setNowPlaying(null);
      }
      if (alive) timer = setTimeout(poll, 30_000);
    };
    void poll();

    return () => {
      alive = false;
      if (timer) clearTimeout(timer);
    };
  }, [icyUrl]);

  /** 秒 → mm:ss（超过 1 小时显示 h:mm:ss） */
  const fmtSleep = useCallback((sec: number | null) => {
    if (sec === null) return '';
    const h = Math.floor(sec / 3600);
    const m = Math.floor((sec % 3600) / 60);
    const s = sec % 60;
    const mm = String(m).padStart(2, '0');
    const ss = String(s).padStart(2, '0');
    return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
  }, []);

  // ── 键盘快捷键（仅本页挂载期间生效 —— App 只渲染当前页签的面板）────
  // ⚠️ 已确认 src/design/hotkeys.ts 的全局热键不占用 Space / 方向键，不冲突。
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      // 正在输入框里打字时不抢键
      if (t && /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName)) return;
      const a = audioRef.current;
      switch (e.code) {
        case 'Space':
          e.preventDefault();
          toggle();
          break;
        case 'ArrowLeft':
          if (e.ctrlKey || e.metaKey) {
            e.preventDefault();
            next(false, -1);
          } else if (!isLive && a && dur) {
            e.preventDefault();
            seekTo(Math.max(0, a.currentTime - 5));
          }
          break;
        case 'ArrowRight':
          if (e.ctrlKey || e.metaKey) {
            e.preventDefault();
            next(false, 1);
          } else if (!isLive && a && dur) {
            e.preventDefault();
            seekTo(Math.min(dur, a.currentTime + 5));
          }
          break;
        case 'ArrowUp':
          if (a) {
            e.preventDefault();
            // ★ v4.113.0（M8）：调的是**当前生效音量**（有本源专属值时调它，否则调全局）
            setVolume(curVol + 0.05);
          }
          break;
        case 'ArrowDown':
          if (a) {
            e.preventDefault();
            setVolume(curVol - 0.05);
          }
          break;
        default:
          break;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [dur, isLive, next, persist, seekTo, toggle, setVolume, curVol]);

  // ── 增删 / 改名 / 排序 ──────────────────────────────────────────
  const doAdd = useCallback(() => {
    const v = classifyUrl(urlText);
    if (!v.ok) {
      setAddErr({ err: v.err, hint: v.hint });
      setAddWarn(null);
      return;
    }
    const url = urlText.trim();
    if (store.tracks.some((t) => t.url === url)) {
      setAddErr({ err: '这条直链已经在歌单里了', hint: '换一首，或先在下面删掉重复的那条。' });
      setAddWarn(null);
      return;
    }
    const t: Track = {
      id: `t${Date.now()}${Math.floor(Math.random() * 1000)}`,
      title: titleText.trim() || deriveTitle(url),
      url,
      addedAt: Date.now(),
      kind: 'remote',
      tags: parseTagInput(addTags),
    };
    persist({ ...store, tracks: [...store.tracks, t] });
    setUrlText('');
    setTitleText('');
    setAddTags('');
    setAddErr(null);
    setAddWarn(v.warn ?? null);
    toast.ok('已加入歌单');
  }, [persist, store, addTags, titleText, urlText]);

  /** ★ v4.92.0（M1）：选本地音频文件 → 字节经 IPC 写盘 + 元数据入 SQLite */
  const doAddFile = useCallback(
    async (file: File) => {
      try {
        const buf = await file.arrayBuffer();
        const bytes = Array.from(new Uint8Array(buf));
        const id = `t${Date.now()}${Math.floor(Math.random() * 1000)}`;
        const title = file.name.replace(/\.[^.]+$/, '') || '本地音频';
        const mime = file.type || 'audio/mpeg';
        const t: Track = {
          id,
          title,
          url: '',
          addedAt: Date.now(),
          kind: 'local',
          mime,
        };
        await invoke('add_music_track', {
          req: {
            id,
            title,
            kind: 'local',
            data: bytes,
            mime,
            source: 'local',
            favorite: false,
          },
        });
        persist({ ...storeRef.current, tracks: [...storeRef.current.tracks, t] });
        toast.ok(`已加入本地音频：${title}`);
      } catch (e) {
        toast.err(`本地音频添加失败：${e instanceof Error ? e.message : String(e)}`);
      }
    },
    [persist],
  );

  const doRemove = useCallback(
    (id: string) => {
      const tracks = store.tracks.filter((t) => t.id !== id);
      const pos = { ...store.pos };
      delete pos[id];
      const recent = store.recent.filter((x) => x !== id);
      const lastId = store.lastId === id ? (tracks[0]?.id ?? null) : store.lastId;
      persist({ ...store, tracks, lastId, pos, recent });
      if (store.lastId === id && audioRef.current) {
        audioRef.current.pause();
        setPlaying(false);
        setCur(0);
        setDur(0);
      }
    },
    [persist, store],
  );

  /** ★ v4.92.0：收藏 / 取消收藏 */
  const toggleFav = useCallback(
    (id: string) => {
      const tracks = store.tracks.map((t) => (t.id === id ? { ...t, fav: !t.fav } : t));
      persist({ ...store, tracks });
    },
    [persist, store],
  );

  /** ★ v4.128.0：给某首曲目打分（0~5）。越界/非整数夹回范围，落库后经 syncTracks 同步。 */
  const setRating = useCallback(
    (id: string, val: number) => {
      const v = Math.max(0, Math.min(5, Math.trunc(val)));
      const tracks = store.tracks.map((t) => (t.id === id ? { ...t, rating: v } : t));
      persist({ ...store, tracks });
    },
    [persist, store],
  );

  /** ★ v4.108.0（M5）：保存某首曲目的标签 */
  const saveTrackTags = useCallback(
    (id: string, tags: string[]) => {
      const tracks = store.tracks.map((t) => (t.id === id ? { ...t, tags } : t));
      persist({ ...store, tracks });
      setTagEditId(null);
      setTagEditVal('');
    },
    [persist, store],
  );

  // ── ★ v4.129.0：统一「电台流」入口 ──────────────────────────────
  /**
   * ★ 这是"各端行为一致"的真正落点 ★
   *
   * 改造前播一条电台流有**三条各写一遍**的路径：
   *   ① playLibrary(ch)       内置源库卡片
   *   ② playRadioStation(st)  Radio Browser 在线目录
   *   ③ 榜单电台条目          → 转到 ②
   * 三条各自 copy 了「先加后播 / 去重 / toast」三段逻辑。
   * 改一处忘另一处 → 同一个台在"源库卡片点"和在"榜单点"表现不一样，
   * 而这种不一致**不报错、只表现为"有的能播有的不能"**，极难查。
   *
   * 现在统一成 addStation / playStation 一对函数：
   *   - 去重键统一用 channel（内置源 = 频道 id；在线台 = rb:<uuid>）
   *   - 直播流统一 live: true + kind 按来源给（内置源库 / 在线目录）
   *   - 失败分类、主备智能换源、失败标记、自动跳下一首都只发生在这条路径上
   *   - toast 文案统一：已在歌单 = 警告；新加 = 成功
   */
  const addStation = useCallback(
    (opt: {
      title: string;
      url: string;
      /** 去重键：内置源库 = 频道 id；Radio Browser = `rb:<uuid>` */
      channel: string;
      kind: 'soma' | 'radio';
      idPrefix: string;
      mime?: string;
    }) => {
      if (store.tracks.some((t) => t.channel === opt.channel)) {
        toast.warn(`「${opt.title}」已在歌单里`);
        return null;
      }
      const t: Track = {
        id: `${opt.idPrefix}${Date.now()}${Math.floor(Math.random() * 1000)}`,
        title: opt.title,
        url: opt.url,
        addedAt: Date.now(),
        fav: false,
        channel: opt.channel,
        kind: opt.kind,
        mime: opt.mime ?? 'audio/mpeg',
        live: true, // ★ v4.95.0（B4）：电台流全是 24/7 直播，无时长、不能拖进度条
      };
      persist({ ...store, tracks: [...store.tracks, t] });
      toast.ok(`已加入「${opt.title}」`);
      return t;
    },
    [persist, store],
  );

  /** 播放一条电台流。已在歌单则直接播，否则先加后播（与 addStation 同一套去重/文案）。 */
  const playStation = useCallback(
    (opt: {
      title: string;
      url: string;
      channel: string;
      kind: 'soma' | 'radio';
      idPrefix: string;
      mime?: string;
    }) => {
      const existing = store.tracks.find((t) => t.channel === opt.channel);
      if (existing) {
        playTrack(existing);
        return;
      }
      const t = addStation(opt);
      if (t) playTrack(t);
    },
    [store.tracks, addStation, playTrack],
  );

  /** ★ v4.92.0：从「智能播放源库」加入歌单（标记 channel 以便智能换源） */
  const addLibrary = useCallback(
    (ch: RadioChannel) => {
      addStation({
        title: ch.title,
        url: ch.urls[0],
        channel: ch.id,
        kind: 'soma',
        idPrefix: 't',
      });
    },
    [addStation],
  );

  /** 从源库直接播放（已在歌单则直接播，否则先加后播） */
  const playLibrary = useCallback(
    (ch: RadioChannel) => {
      playStation({
        title: ch.title,
        url: ch.urls[0],
        channel: ch.id,
        kind: 'soma',
        idPrefix: 't',
      });
      // ★ v4.129.0：记住上次收听的源库频道，下次打开音乐页可以一键续听
      setLastSourceId(ch.id);
      void invoke('settings_set', { key: 'music.source.last', value: ch.id }).catch(() => {});
    },
    [playStation],
  );

  // ── ★ v4.129.0：把内置源交给外部播放软件 / 客户端 ──────────────────
  /**
   * 复制一条源的主用直链 —— 用户拿去 VLC / AIMP / 洛雪 等任何客户端里播。
   *
   * ⚠️ 为什么是"复制"而不是"帮你打开"：
   *   项目既有做法（榜单「出处」按钮）就是复制链接而不是替用户跳浏览器，
   *   理由是**不抢焦点、不代为启动外部软件**（用户可能在打游戏，不能弹窗打断）。
   *   复制出去的 URL 与内置播放器用的是**同一条已核实直链**，所以两端行为一致。
   */
  const copyDirectUrl = useCallback(async (ch: RadioChannel) => {
    const url = ch.urls[0];
    try {
      await navigator.clipboard.writeText(url);
      toast.ok(`已复制「${ch.title}」的直链`);
    } catch (e: unknown) {
      // 剪贴板在部分环境（无焦点 / 非安全上下文）会被拒 —— 如实说，别假装复制成功
      toast.err(`复制失败：${e instanceof Error ? e.message : String(e)}。直链：${url}`);
    }
  }, []);

  /**
   * 导出标准 M3U 播放列表 —— **一次性把全部内置源交给外部播放软件 / 客户端**。
   * 这是"新源统一接入各端"的载体：导出的 URL 与内置播放器完全一致（同一批已核实直链、
   * 同一套主备顺序），所以同一个源在 BrickDeck 里和在 VLC 里是同一个流。
   */
  const doExportM3U = useCallback(() => {
    try {
      const body = buildM3U(SOURCE_LIBRARY);
      // ★ v4.130.0：下载流程收口到 downloadM3U —— 全量 / 选中 / 订阅三处
      //   共用同一套「append → click → 延后 revoke」，不会再有一处漏修。
      downloadM3U(body, `brickdeck-radio-sources-${SOURCE_LIBRARY.length}.m3u`);
      toast.ok(`已导出 ${SOURCE_LIBRARY.length} 个源的 M3U（可用 VLC / AIMP / PotPlayer 等打开）`);
    } catch (e: unknown) {
      toast.err(`导出失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [downloadM3U]);

  // ── ★ v4.95.0（B4）在线电台目录 ────────────────────────────────
  /** 拉取目录。三态纪律：ok=有列表 / error=取不到（带原因） / loading=转圈。
   *   🔴 取不到**绝不**清空成 0 条显示"没有电台" —— 那是把故障伪装成空结果。
   *   失败时上方「智能播放源库」的内置源是两个独立 Card，照常可用。 */
  const loadDirectory = useCallback(
    async (opts: { tag?: string; cc?: string; name?: string } = {}) => {
      setDirState('loading');
      setDirErr('');
      try {
        const req: Record<string, unknown> = { limit: 60, order: 'votes' };
        const tag = (opts.tag ?? rbTag).trim();
        const cc = (opts.cc ?? rbCc).trim();
        const name = (opts.name ?? rbName).trim();
        if (tag) req.tag = tag;
        if (cc) req.countrycode = cc;
        if (name) req.name = name;
        const r = await invoke<{
          stations: RbStation[];
          mirror: string;
          cached: boolean;
          fetched_at: number;
          total: number;
        }>('radio_directory', { req });
        setDirStations(r?.stations ?? []);
        setDirMeta(r ?? null);
        setDirState('ok');
      } catch (e) {
        setDirStations([]);
        setDirMeta(null);
        setDirErr(e instanceof Error ? e.message : String(e));
        setDirState('error');
      }
    },
    [rbTag, rbCc, rbName],
  );

  // 挂载时拉一次默认目录（按投票数前 60）。切分类/搜索由 chips 与按钮显式触发。
  useEffect(() => {
    void loadDirectory({ tag: '', cc: '', name: '' });
    // 故意只跑一次：rbTag/rbCc/rbName 的初值就是这里的显式入参
  }, []);

  /** 换分类：先落 state 再按新值拉（不等下一次渲染） */
  const pickTag = useCallback(
    (tag: string) => {
      setRbTag(tag);
      void loadDirectory({ tag, cc: rbCc, name: rbName });
    },
    [loadDirectory, rbCc, rbName],
  );
  const pickCc = useCallback(
    (cc: string) => {
      setRbCc(cc);
      void loadDirectory({ tag: rbTag, cc, name: rbName });
    },
    [loadDirectory, rbTag, rbName],
  );
  const searchByName = useCallback(() => {
    void loadDirectory({ tag: rbTag, cc: rbCc, name: rbName });
  }, [loadDirectory, rbTag, rbCc, rbName]);

  // ── ★ v4.96.0（B1）榜单加载 / CC 配置 ────────────────────────
  /** 拉五榜。整体失败（IPC 层）才置 chartsErr；单分区失败在该分区自己的
   *   status='error' 里展示，**绝不当成空榜单**（与电台目录同一纪律）。 */
  const loadCharts = useCallback(async (hotMetric?: 'play' | 'fav' | 'rating') => {
    // ★ v4.161.0：in-flight 守卫。已在飞就直接跳过本次请求（后端去重 + 前端去重双保险）。
    if (chartsLoadingRef.current) return;
    chartsLoadingRef.current = true;
    setChartsLoading(true);
    setChartsErr('');
    try {
      /** ★ v4.128.0：把当前热门榜维度带给后端；未显式传就用 ref 里的最新值。
       *  切换维度时必须传参（state 异步更新，直接读会拿到旧值）。 */
      const metric = hotMetric ?? chartHotMetricRef.current;
      // ★ v4.128.0：Tauri v2 按 camelCase 绑定命令形参（hot_metric → hotMetric），
      //   键名写错会整页白屏（前端invoke契约测试会拦），必须写 camelCase。
      const r = await invoke<ChartSection[]>('list_music_charts', { hotMetric: metric });
      setCharts(r ?? []);
      // 选中项被删/变 hidden 时回落第一个可见页签
      setChartTab((prev) => {
        const visible = (r ?? []).filter((s) => s.status !== 'hidden');
        if (visible.length === 0) return prev;
        return visible.some((s) => s.code === prev) ? prev : visible[0].code;
      });
    } catch (e) {
      setCharts(null);
      setChartsErr(e instanceof Error ? e.message : String(e));
    } finally {
      chartsLoadingRef.current = false;
      setChartsLoading(false);
    }
  }, []);

  /** 保存 Jamendo client_id。空串 = 清除（分区重新隐藏）。保存后重拉榜单。 */
  const saveCcId = useCallback(async () => {
    setCcIdSaving(true);
    try {
      await invoke('set_chart_client_id', { value: ccIdDraft.trim() });
      toast.ok(ccIdDraft.trim() ? 'CC 授权榜已配置' : '已清除 CC 配置');
      setCcIdDraft('');
      await loadCharts();
    } catch (e) {
      toast.warn(e instanceof Error ? e.message : String(e));
    } finally {
      setCcIdSaving(false);
    }
  }, [ccIdDraft, loadCharts]);

  // ── ★ v4.115.0 电台地区榜：地区码读写 ──────────────────────────
  /** 读当前地区码。**没配过 → 'CN'（后端默认）**；存的是空串 → ''（用户主动关掉）。 */
  const loadRegion = useCallback(async () => {
    try {
      const raw = await invoke<string | null>('settings_get', { key: 'chart.radio.region' });
      setRegion(raw === null ? 'CN' : raw.trim().toUpperCase());
    } catch {
      // 读不到就保持 null（不渲染选择器）—— 宁可少一个控件，也不显示一个可能是错的地区
      setRegion(null);
    }
  }, []);

  /** 切换地区。乐观更新，失败回滚（写库失败时界面不能停在新地区上骗人）。 */
  const saveRegion = useCallback(
    async (next: string) => {
      const prev = region;
      setRegionSaving(true);
      setRegion(next);
      try {
        await invoke('set_chart_radio_region', { value: next });
        const name = CHART_REGIONS.find((r) => r.code === next)?.label ?? next;
        toast.ok(next ? `地区榜已切到「${name}」` : '已关闭地区榜');
        await loadCharts();
      } catch (e) {
        setRegion(prev ?? null);
        toast.warn(e instanceof Error ? e.message : String(e));
      } finally {
        setRegionSaving(false);
      }
    },
    [region, loadCharts],
  );

  // 挂载时拉榜单 + 地区设置（切页签不重复拉；后端自带缓存，刷新按钮显式触发）
  // ★ 必须放在 loadCharts / loadRegion 之后（TS 块级作用域：先声明后使用）
  useEffect(() => {
    void loadCharts();
    void loadRegion();
  }, [loadCharts, loadRegion]);

  // ★ v4.144.0：后台榜单联网拉完会 emit `charts-updated`，收到即重拉快照。
  //   这样首开只读本地快照秒开，数据到位后自动刷新，界面不再卡几分钟。
  //   启动预热 / 手动刷新都走同一个事件；loadCharts 身份稳定（依赖 []），不会重复订阅。
  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | undefined;
    void listen('charts-updated', () => {
      if (alive) void loadCharts();
    }).then((fn) => {
      if (alive) unlisten = fn;
      else fn();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [loadCharts]);

  /** 点榜单条目。本机曲目直接播；电台/CC 按既有"先加后播"路径走。 */
  /** 加入歌单：kind='radio' + live + channel='rb:<uuid>'（ICY 轮询按 channel 走） */
  const addRadioStation = useCallback(
    (st: RbStation) => {
      addStation({
        title: st.name,
        url: st.url,
        channel: `rb:${st.uuid}`,
        kind: 'radio',
        idPrefix: 'rb',
      });
    },
    [addStation],
  );

  /** 直接播放（已在歌单则直接播，否则先加后播） */
  const playRadioStation = useCallback(
    (st: RbStation) => {
      playStation({
        title: st.name,
        url: st.url,
        channel: `rb:${st.uuid}`,
        kind: 'radio',
        idPrefix: 'rb',
      });
    },
    [playStation],
  );

  /** 点榜单条目。本机曲目直接播；电台走"先加后播"；CC 用固定 id 防重复加。
   *  ★ 必须定义在 playRadioStation 之后（TS 块级作用域：先声明后使用）。 */
  const playChartEntry = useCallback(
    (e: ChartEntry) => {
      if (e.kind === 'local') {
        const t = store.tracks.find((x) => x.id === e.id);
        if (!t) {
          toast.warn('该曲目已不在歌单里');
          return;
        }
        void playTrack(t);
        return;
      }
      if (e.kind === 'radio') {
        const st: RbStation = {
          uuid: e.channel ? e.channel.replace(/^rb:/, '') : e.id.replace(/^rb:/, ''),
          name: e.title,
          url: e.url ?? '',
          favicon: e.favicon ?? '',
          tags: [],
          country: '',
          countrycode: '',
          language: '',
          codec: '',
          bitrate: 0,
          votes: e.metric,
          clicks: 0,
          homepage: '',
        };
        playRadioStation(st);
        return;
      }
      // CC：固定 id（cc:<jamendo id>）→ 重复点击不会重复加进歌单
      const existing = store.tracks.find((x) => x.id === e.id);
      if (existing) {
        void playTrack(existing);
        return;
      }
      if (!e.url) {
        toast.warn('这个条目没有可播地址');
        return;
      }
      const t: Track = {
        id: e.id,
        title: e.title,
        url: e.url,
        addedAt: Date.now(),
        fav: false,
        kind: 'remote',
        mime: 'audio/mpeg',
        live: false,
      };
      persist({ ...store, tracks: [...store.tracks, t] });
      void playTrack(t);
    },
    [persist, store, playTrack, playRadioStation],
  );

  /** 把榜单条目加入歌单（不立即播放）。
   *  ★ 电台复用 addRadioStation 的去重（已在歌单则提示）；CC 用固定 id 防重复加；
   *    本机曲目本身就在歌单里（榜单数据源就是本机播放流水），不提供此按钮。 */
  const addChartEntryToPlaylist = useCallback(
    (e: ChartEntry) => {
      if (e.kind === 'radio') {
        const st: RbStation = {
          uuid: e.channel ? e.channel.replace(/^rb:/, '') : e.id.replace(/^rb:/, ''),
          name: e.title,
          url: e.url ?? '',
          favicon: e.favicon ?? '',
          tags: [],
          country: '',
          countrycode: '',
          language: '',
          codec: '',
          bitrate: 0,
          votes: e.metric,
          clicks: 0,
          homepage: '',
        };
        addRadioStation(st);
        return;
      }
      if (e.kind === 'cc') {
        const existing = store.tracks.find((x) => x.id === e.id);
        if (existing) {
          toast.warn('已在歌单里');
          return;
        }
        if (!e.url) {
          toast.warn('这个条目没有可播地址');
          return;
        }
        const t: Track = {
          id: e.id,
          title: e.title,
          url: e.url,
          addedAt: Date.now(),
          fav: false,
          kind: 'remote',
          mime: 'audio/mpeg',
          live: false,
        };
        persist({ ...store, tracks: [...store.tracks, t] });
        toast.ok(`已加入「${e.title}」`);
        return;
      }
      // local：已在歌单，无需操作（界面不显示此按钮，这里仅防御）
      toast.ok('本机曲目已在歌单里');
    },
    [addRadioStation, persist, store],
  );

  /** ★ v4.115.0：复制条目出处链接。
   *  为什么不是「点开跳转」：本项目没装 opener 插件（加依赖要动 Tauri 锁版本守卫，
   *  见 T-LOCK-01），而 WebView 里直接改 location 会把整个应用导航出去。
   *  所以做成「复制链接」——用户粘到浏览器里看，行为可预期，且不需要新依赖。 */
  const copyEntryDetail = useCallback(async (e: ChartEntry) => {
    const u = (e.detail_url ?? '').trim();
    if (!u) return;
    try {
      await navigator.clipboard.writeText(u);
      toast.ok('出处链接已复制，粘到浏览器里打开');
    } catch {
      toast.warn(`复制失败，链接是：${u}`);
    }
  }, []);

  const clearAll = useCallback(() => {
    if (audioRef.current) audioRef.current.pause();
    setPlaying(false);
    setCur(0);
    setDur(0);
    persist({ ...store, tracks: [], lastId: null, pos: {} });
  }, [persist, store]);

  const commitRename = useCallback(() => {
    if (!editingId) return;
    const name = editingTitle.trim();
    const tracks = store.tracks.map((t) => (t.id === editingId ? { ...t, title: name || t.title } : t));
    persist({ ...store, tracks });
    setEditingId(null);
    setEditingTitle('');
  }, [editingId, editingTitle, persist, store]);

  /** 上移 / 下移。dir = -1 上移 */
  const move = useCallback(
    (id: string, dir: -1 | 1) => {
      const i = store.tracks.findIndex((t) => t.id === id);
      const j = i + dir;
      if (i < 0 || j < 0 || j >= store.tracks.length) return;
      const tracks = [...store.tracks];
      const a = tracks[i];
      const b = tracks[j];
      tracks[i] = b;
      tracks[j] = a;
      persist({ ...store, tracks });
    },
    [persist, store],
  );

  // ── 导入 / 导出 ─────────────────────────────────────────────────
  const doExport = useCallback(async () => {
    if (store.tracks.length === 0) {
      toast.warn('歌单是空的，没什么可导出');
      return;
    }
    // 本地音频把字节包成 data URL 一并导出，备份/换机可直接恢复
    const withData = await Promise.all(
      store.tracks.map(async (t) => {
        if (t.kind === 'local') {
          try {
            const src =
              localCache.current.get(t.id) ??
              (await invoke<string>('get_music_track_data', { id: t.id }));
            return { ...t, dataUrl: src };
          } catch {
            return t;
          }
        }
        return t;
      }),
    );
    const payload = { v: 2, exportedAt: new Date().toISOString(), tracks: withData };
    try {
      const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
      // ★ v4.137.0：与全应用共用延后释放的下载函数，杜绝「提示成功但没有文件」。
      downloadBlob(blob, `brickdeck-music-${store.tracks.length}.json`);
      toast.ok(`已导出 ${store.tracks.length} 首（含 ${store.tracks.filter((t) => t.kind === 'local').length} 首本地音频）`);
    } catch (e: unknown) {
      toast.err(`导出失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }, [store.tracks]);

  const doImport = useCallback(
    (file: File) => {
      const reader = new FileReader();
      reader.onload = () => {
        (async () => {
          try {
            const o: unknown = JSON.parse(String(reader.result));
            const asObj = typeof o === 'object' && o !== null ? (o as { tracks?: unknown }) : null;
            const arr = Array.isArray(o)
              ? o
              : Array.isArray(asObj?.tracks)
                ? (asObj?.tracks as unknown[])
                : null;
            if (!arr) {
              toast.err('这个文件里没有歌单 —— 需要 { "tracks": [...] } 这样的结构');
              return;
            }
            const parsed = arr
              .filter((t): t is Record<string, unknown> => typeof t === 'object' && t !== null)
              .map((t) => {
                const id = typeof t.id === 'string' ? t.id : `t${Date.now()}${Math.floor(Math.random() * 1000)}`;
                const title = typeof t.title === 'string' ? t.title : '未命名';
                const url = typeof t.url === 'string' ? t.url : '';
                const dataUrl = typeof t.dataUrl === 'string' ? t.dataUrl : '';
                const kind = t.kind === 'local' && dataUrl ? 'local' : t.kind === 'soma' ? 'soma' : t.kind === 'radio' ? 'radio' : 'remote';
                const addedAt = typeof t.addedAt === 'number' ? t.addedAt : Date.now();
                const fav = t.fav === true;
                // ★ v4.128.0：评分（0~5，越界/非整数一律夹回 0~5，绝不带脏数据进库）
                const rating =
                  typeof t.rating === 'number'
                    ? Math.max(0, Math.min(5, Math.trunc(t.rating)))
                    : 0;
                const channel = typeof t.channel === 'string' && t.channel ? t.channel : undefined;
                const mime = typeof t.mime === 'string' ? t.mime : 'audio/mpeg';
                // ★ v4.95.0（B4）：导入识别 live（老导出文件没有这个字段 →
                //   soma/radio 两档按定义即直播，remote/local 按点播）
                const live = t.live === true || kind === 'soma' || kind === 'radio';
                return { id, title, url, dataUrl, kind, addedAt, fav, channel, mime, live, rating };
              })
              .filter((t) => (t.kind === 'local' ? !!t.dataUrl : !!t.url));
            if (parsed.length === 0) {
              toast.err('文件里没有可用的曲目（本地音频缺字节 / 远程缺 url）');
              return;
            }
            const haveUrl = new Set(store.tracks.map((t) => t.url));
            const haveId = new Set(store.tracks.map((t) => t.id));
            const locals = parsed.filter((t) => t.kind === 'local' && !haveId.has(t.id));
            const remotes = parsed.filter((t) => t.kind !== 'local' && !haveUrl.has(t.url) && !haveId.has(t.id));
            if (locals.length === 0 && remotes.length === 0) {
              toast.warn('这些曲目都已经在歌单里了，没有新增');
              return;
            }
            // 本地音频：先写盘（带字节）
            // ★ v4.137.0：写盘失败时原先只弹一条错误，却仍把该曲目塞进歌单、
            //   并在结尾报「导入 N 首」—— 出现「有记录、没声音」的假成功。
            let localFail = 0;
            const failedLocalIds = new Set<string>();
            for (const t of locals) {
              try {
                await invoke('add_music_track', {
                  req: {
                    id: t.id,
                    title: t.title,
                    kind: 'local',
                    data: dataUrlToBytes(t.dataUrl),
                    mime: t.mime,
                    source: 'local',
                    favorite: t.fav,
                    rating: t.rating,
                  },
                });
              } catch (e) {
                localFail += 1;
                failedLocalIds.add(t.id);
                toast.err(`本地音频「${t.title}」导入失败：${errText(e)}`);
              }
            }
            // 远程 / 电台：追加后由 persist → syncTracks 入 DB
            const addRemote: Track[] = remotes.map((t) => ({
              id: t.id,
              title: t.title,
              url: t.url,
              addedAt: t.addedAt,
              fav: t.fav,
              channel: t.channel,
              kind: t.kind as 'remote' | 'soma' | 'radio',
              mime: t.mime,
              rating: t.rating,
              // ★ v4.95.0（B4）：导入也要带 live —— 否则导出的歌单再导回来，
              //   直播态就丢了（进度条又成假的了）。soma/radio 按定义即直播。
              live: t.live === true || t.kind === 'soma' || t.kind === 'radio',
            }));
            const localsStub: Track[] = locals.filter((t) => !failedLocalIds.has(t.id)).map((t) => ({
              id: t.id,
              title: t.title,
              url: '',
              addedAt: t.addedAt,
              fav: t.fav,
              channel: t.channel,
              kind: 'local',
              mime: t.mime,
            }));
            persist({
              ...storeRef.current,
              tracks: [...storeRef.current.tracks, ...localsStub, ...addRemote],
            });
            toast.ok(
              `导入 ${locals.length + remotes.length} 首（本地 ${locals.length} · 远程/电台 ${remotes.length}）` +
              (localFail > 0
                ? `；其中 ${localFail} 首本地音频写入失败，已跳过，不计为可用曲目`
                : ''),
            );
          } catch (e: unknown) {
            toast.err(`解析失败：${e instanceof Error ? e.message : String(e)}`);
          }
        })();
      };
      reader.onerror = () => toast.err('读文件失败');
      reader.readAsText(file);
    },
    [persist, store],
  );

  // ── 列表（搜索 + 只看收藏 + 标签筛选）─────────────────────────────
  const visible = useMemo(() => {
    const s = q.trim().toLowerCase();
    const withIdx = store.tracks.map((t, i) => ({ t, i }));
    return withIdx.filter(({ t }) => {
      if (favOnly && !t.fav) return false;
      if (tagFilter && !(t.tags ?? []).includes(tagFilter)) return false;
      if (!s) return true;
      return (
        t.title.toLowerCase().includes(s) ||
        t.url.toLowerCase().includes(s) ||
        (t.tags ?? []).some((tg) => tg.toLowerCase().includes(s))
      );
    });
  }, [q, favOnly, tagFilter, store.tracks]);

  // ── ★ v4.116.0 顺序调整（拖拽 + ↑↓）────────────────────────────
  /**
   * 把「可见子集的下标」换成「全序下标」再换位。
   * 🔴 必须在**全序**上换位：筛选态下隔着被滤掉的行在可见子集里并不相邻，
   *    在子集上换位会让落库顺序错位（这正是角色名录那条守卫 ③ 钉住的坑）。
   */
  const onSortMove = useCallback(
    (a: number, b: number) => {
      const fa = visible[a]?.i;
      const fb = visible[b]?.i;
      if (typeof fa !== 'number' || typeof fb !== 'number' || fa === fb) return;
      const ids = storeRef.current.tracks.map((t) => t.id);
      const nextIds = moveInOrder(ids, fa, fb);
      if (sameOrder(nextIds, ids)) return;
      const byId = new Map(storeRef.current.tracks.map((t) => [t.id, t]));
      const next = nextIds.map((id) => byId.get(id)).filter((t): t is Track => !!t);
      // 顺序拼不出来就绝不落库（宁可提示，也不写一个残缺顺序）
      if (next.length !== ids.length) {
        toast.err('顺序计算异常，已取消本次排序');
        return;
      }
      void applyTrackOrder(next, '顺序已保存');
    },
    [visible, applyTrackOrder],
  );

  const srt = useSortable({
    items: visible,
    enabled: sortMode && visible.length >= 2 && !orderBusy,
    onMove: onSortMove,
  });

  /** ↑↓：在**可见**的相邻行之间移动（筛选态下跳过被滤掉的行，否则点了没反应） */
  const stepTrack = useCallback(
    (fullIdx: number, dir: -1 | 1) => {
      const target = neighborVisible(
        visible.map((v) => v.i),
        fullIdx,
        dir,
      );
      if (target === null) return;
      const ids = storeRef.current.tracks.map((t) => t.id);
      const nextIds = moveInOrder(ids, fullIdx, target);
      if (sameOrder(nextIds, ids)) return;
      const byId = new Map(storeRef.current.tracks.map((t) => [t.id, t]));
      const next = nextIds.map((id) => byId.get(id)).filter((t): t is Track => !!t);
      if (next.length !== ids.length) {
        toast.err('顺序计算异常，已取消本次移动');
        return;
      }
      void applyTrackOrder(next, '顺序已保存');
    },
    [visible, applyTrackOrder],
  );

  const inp: CSSProperties = {
    background: 'rgba(255,255,255,.04)',
    border: `1px solid ${C.line}`,
    borderRadius: 8,
    color: C.txt,
    padding: '8px 10px',
  };

  const savedPos = current && store.resume ? store.pos[current.id] : undefined;
  /** ★ v4.143.0：播放甲板上的「当前音源 / 授权」信息条。
   *  只按曲目自身字段如实说明，绝不把在线流说成本地文件、也绝不隐藏 CC 水印。 */
  const deckSrcLabel = current
    ? current.id.startsWith('mt:')
      ? 'Magnatune · CC BY-NC-SA 1.0 · 免费版每 30 秒口播水印'
      : current.id.startsWith('cc:')
        ? 'Jamendo · CC 授权曲库'
        : current.kind === 'local'
          ? '本机音频文件'
          : current.kind === 'soma'
            ? `源库 · ${findChannel(current.channel ?? '')?.station ?? '公共电台'}`
            : current.kind === 'radio'
              ? 'Radio Browser · 公共电台直播'
              : current.live
                ? '在线直播流'
                : '用户添加的音频直链'
    : '';

  /** ★ v4.143.0：只在甲板内容区内滚动，绝不带动外层 window。
   *  原来用 scrollIntoView 会连带把文档滚 115px，全局 sticky 顶栏（112px）
   *  正好压住 dk-nav，CDP 实测标题变成半透明重影。这里改成算偏移量滚 .dk-main，
   *  并把 window 拉回顶部；超出内容区的滚动由 CSS overscroll-behavior 兜住。 */
  const scrollDeckTo = (target: string) => {
    const el = document.getElementById(`dk-sec-${target}`);
    if (!el) return;
    window.scrollTo(0, 0);
    const main = document.querySelector('.dk-main');
    if (main) {
      const top = el.getBoundingClientRect().top - main.getBoundingClientRect().top + main.scrollTop;
      main.scrollTo({ top: Math.max(0, top - 8), behavior: 'smooth' });
    } else {
      el.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
  };

  return (
    <div className="dk-deck" style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
      <header className="dk-nav">
        <div className="dk-nav-logo">&#9672;</div>
        <span className="dk-nav-title">SOUND DECK · 声场甲板</span>
          {(
            [
              ['search', '⌕', '添加', 'search'],
              ['mylist', '♪', '歌单', 'mylist'],
              ['charts', '▤', '榜单', 'charts'],
              ['queue', '≡', '队列', 'queue'],
              ['settings', '⚙', '设置', 'settings'],
            ] as const
          ).map(([v, ic, lb, target]) => (
            <button
              key={v}
              type="button"
              className={`dk-nav-btn ${deckView === v ? 'active' : ''}`}
              onClick={() => {
                setDeckView(v);
                scrollDeckTo(target);
              }}
            >
              <span className="ic">{ic}</span>
              <span>{lb}</span>
            </button>
          ))}
        <span className="dk-nav-spacer" />
        <span className="dk-nav-meta">{store.tracks.length} 首 · 待播 {(store.queue ?? []).length}</span>
      </header>
      <div className="dk-body" style={{ display: 'flex', flex: 1, minHeight: 0 }}>
        <div className="dk-main">
          <div className="dk-topbar">
            <span className="dk-topbar-label">音源 / 歌单检索</span>
            <div className="dk-search">
              <span>🔍</span>
              <input
                value={q}
                onChange={(e) => setQ(e.target.value)}
                placeholder="搜索歌曲 / 链接 / 标签"
                style={{}}
              />
            </div>
          </div>
      <SectionTitle
        sub="手动添加第三方音频直链，本地保存歌单。★ 只播直链，网页播放页（网易云/QQ音乐/B站等）播不了 —— 会明确告诉你为什么"
        right={
          <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
            <span style={{ fontSize: 12, color: C.dim }}>{store.tracks.length} 首</span>
          </div>
        }
      >
        音乐播放器
      </SectionTitle>

      {/* ── 添加 / 导入导出 ── */}
      <div id="dk-sec-search">
      <Card>
        <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <input
            value={urlText}
            onChange={(e) => {
              setUrlText(e.target.value);
              setAddErr(null);
              setAddWarn(null);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') doAdd();
            }}
            placeholder="音频直链：https://…/xxx.mp3"
            style={{ ...inp, flex: 1, minWidth: 260 }}
          />
          <input
            value={titleText}
            onChange={(e) => setTitleText(e.target.value)}
            placeholder="名称（可留空，自动取文件名）"
            style={{ ...inp, width: 200 }}
          />
          <input
            value={addTags}
            onChange={(e) => setAddTags(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') doAdd();
            }}
            placeholder="标签（逗号/空格分隔，可留空）"
            title="给这首曲打标签，之后可用歌单上方「标签」胶囊筛选"
            style={{ ...inp, width: 180 }}
          />
          <Btn kind="primary" onClick={doAdd} disabled={!urlText.trim()}>
            ＋ 加入歌单
          </Btn>
          <Btn kind="plain" onClick={() => audioFileRef.current?.click()} title="选本机音频文件（mp3/wav/flac…），直接存进本机数据库，不再受 5MB localStorage 限制">
            ＋ 本地音频
          </Btn>
          <input
            ref={audioFileRef}
            type="file"
            accept="audio/*"
            style={{ display: 'none' }}
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) void doAddFile(f);
              e.target.value = '';
            }}
          />
          <input
            ref={fileRef}
            type="file"
            accept="application/json,.json"
            style={{ display: 'none' }}
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) doImport(f);
              e.target.value = '';
            }}
          />
          <Btn kind="ghost" onClick={() => fileRef.current?.click()} title="从以前导出的 JSON 文件恢复歌单">
            导入
          </Btn>
          <Btn kind="ghost" onClick={doExport} title="把歌单存成 JSON 文件，防止清浏览器数据丢失">
            导出
          </Btn>
        </div>
        {addErr && (
          <div style={{ marginTop: 10 }}>
            <Note kind="bad">
              <b>{addErr.err}</b>
              <div style={{ marginTop: 4, color: C.dim }}>{addErr.hint}</div>
            </Note>
          </div>
        )}
        {addWarn && !addErr && (
          <div style={{ marginTop: 10 }}>
            <Note kind="warn">{addWarn}</Note>
          </div>
        )}
        {!addErr && !addWarn && (
          <div style={{ fontSize: 12, color: C.dim2, marginTop: 8, lineHeight: 1.7 }}>
            需要的是「能直接下载的音频文件地址」。网页播放页不行；带签名的临时直链过期后就播不了。
          </div>
        )}
      </Card>
      </div>

      {/* ── 播放控制 ── */}
      <div id="dk-sec-settings">
      <Card>
        <div style={{ display: 'flex', gap: 12, alignItems: 'center', flexWrap: 'wrap' }}>
          {/* 声场甲板把「传输键」统一收到底部绿色播放栏；此处的上一首/播放/下一首是冗余的，
              用 .dk-card-transport 包起来在 声场甲板主题下隐藏（源码字符串保留，不破契约测试） */}
          <div className="dk-card-transport">
            <Btn kind="ghost" onClick={() => next(false, -1)} disabled={store.tracks.length === 0} title="上一首（Ctrl+←）">
              ⏮
            </Btn>
            <Btn kind="primary" onClick={toggle} disabled={store.tracks.length === 0} title="播放 / 暂停（空格）">
              {playing ? '⏸ 暂停' : loading ? '⏳ 加载中' : '▶ 播放'}
            </Btn>
            <Btn kind="ghost" onClick={() => next(false, 1)} disabled={store.tracks.length === 0} title="下一首（Ctrl+→）">
              ⏭
            </Btn>
          </div>
          <Btn
            kind="ghost"
            onClick={() => persist({ ...store, mode: MODE_NEXT[store.mode] })}
            title="切换播放模式：顺序 → 列表循环 → 单曲 → 随机"
          >
            {MODE_LABEL[store.mode]}
          </Btn>
          <Btn
            kind="ghost"
            onClick={() => {
              const rates = [0.5, 0.75, 1, 1.25, 1.5, 2];
              const i = rates.indexOf(store.rate);
              persist({ ...store, rate: rates[(i + 1) % rates.length] });
            }}
            // ★ v4.95.0（B4）：直播流禁用倍速（点不动好过假装能调）
            disabled={isLive}
            title={isLive ? '直播流不支持倍速' : '播放倍速'}
          >
            {store.rate}×
          </Btn>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginLeft: 'auto' }}>
              <span style={{ fontSize: 12, color: C.dim }}>音量</span>
              <input
                type="range"
                min={0}
                max={1}
                step={0.01}
                value={curVol}
                onChange={(e) => setVolume(Number(e.target.value))}
                style={{ width: 110 }}
                title={
                  hasOwnVol
                    ? `「${current?.title ?? ''}」的专属音量（↑/↓ 也可调）`
                    : curStationVol !== undefined && curStation !== undefined
                      ? `正在套用「${SOURCE_STATION_MAP[curStation]?.name ?? curStation}」整台音量（↑/↓ 也可调）`
                      : current
                        ? '全局音量（本源与整台都未单独设置）'
                        : '全局音量（↑/↓ 也可调）'
                }
              />
              <span style={{ fontSize: 12, color: C.dim2, width: 34 }}>
                {Math.round(curVol * 100)}
              </span>
              {/* ★ v4.113.0（M8）：只在本源真的有专属值时才出现，不摆一个永远灰着的按钮 */}
              {hasOwnVol && (
                <button
                  className="ui-btn ghost"
                  onClick={clearOwnVol}
                  type="button"
                  title={`清除「${current?.title ?? ''}」的专属音量，回到全局 ${Math.round(store.volume * 100)}%`}
                  style={{ fontSize: 11 }}
                >
                  本源 ✕
                </button>
              )}
            </div>
        </div>

        {/* ★ v4.95.0（B4）：直播流整行隐藏 —— 无限流没有时长，进度条是假的，
            时间标签只会永远停在 00:00 / --:--。要拖进度条请播放点播曲目。 */}
        {!isLive && (
          <div style={{ display: 'flex', gap: 10, alignItems: 'center', marginTop: 12 }}>
            <span style={{ fontSize: 12, color: C.dim, width: 44 }}>{fmtTime(cur)}</span>
            <input
              type="range"
              min={0}
              max={dur || 0}
              step={0.1}
              value={Math.min(cur, dur || 0)}
              disabled={!dur}
              onMouseDown={() => setSeeking(true)}
              onMouseUp={() => setSeeking(false)}
              onTouchStart={() => setSeeking(true)}
              onTouchEnd={() => setSeeking(false)}
              onChange={(e) => seekTo(Number(e.target.value))}
              style={{ flex: 1 }}
            />
            <span style={{ fontSize: 12, color: C.dim, width: 44, textAlign: 'right' }}>
              {fmtTime(dur)}
            </span>
          </div>
        )}

        <div style={{ marginTop: 10, fontSize: 13, color: C.txt }}>
          {current ? (
            <div style={{ display: 'flex', gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
              <span style={{ fontWeight: 600 }}>{current.title}</span>
              <Tag color={playing ? C.green : C.dim2}>{playing ? '播放中' : loading ? '加载中' : '已暂停'}</Tag>
              {/* ★ v4.95.0（B4）：直播明确标出来，用户一眼知道为什么没有进度条 */}
              {isLive && <Tag color={C.cyan}>直播</Tag>}
              {idx >= 0 && (
                <span style={{ fontSize: 12, color: C.dim2 }}>
                  第 {idx + 1} / {store.tracks.length} 首
                </span>
              )}
              {/* 直播流没有"上次听到哪"可言，续播按钮一并隐藏 */}
              {!isLive && typeof savedPos === 'number' && savedPos > RESUME_MIN_SEC && (
                <Btn kind="ghost" onClick={() => playTrack(current, { fromStart: true })} title="放弃续播，从头开始">
                  从头播（上次 {fmtTime(savedPos)}）
                </Btn>
              )}
            </div>
          ) : (
            <span style={{ color: C.dim }}>还没有选中曲目 —— 在下面点一首，或先添加一个直链。</span>
          )}
        </div>

        {/* ★ v4.93.0（M4）：电台当前曲名。取不到就不显示这一行（不是错误，这条流不带 ICY）
            ★ v4.132.0（A2）：拆成「艺人 — 曲名」。艺人加粗、曲名常规色，
               没有艺人时不留空位也不画多余的分隔符（那是视觉谎报）。 */}
        {nowPlaying && (
          <div
            style={{
              marginTop: 8,
              fontSize: 12.5,
              color: C.txt,
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
            title={nowPlaying.artist ? `${nowPlaying.artist} — ${nowPlaying.title}` : nowPlaying.title}
          >
            <span style={{ color: C.dim2 }}>♫ 正在播：</span>
            {nowPlaying.artist && (
              <>
                <span style={{ color: C.cyan, fontWeight: 600 }}>{nowPlaying.artist}</span>
                <span style={{ color: C.dim2 }}> — </span>
              </>
            )}
            <span>{nowPlaying.title}</span>
          </div>
        )}

        <div
          style={{
            display: 'flex',
            gap: 8,
            alignItems: 'center',
            flexWrap: 'wrap',
            marginTop: 12,
            paddingTop: 10,
            borderTop: `1px solid ${C.line}`,
          }}
        >
          <Btn
            kind={store.autoSkip ? 'primary' : 'ghost'}
            onClick={() => persist({ ...store, autoSkip: !store.autoSkip })}
            title="一条死链不该让整个歌单停摆"
          >
            {store.autoSkip ? '✓ ' : ''}失败自动跳下一首
          </Btn>
          <Btn
            kind={store.resume ? 'primary' : 'ghost'}
            onClick={() => persist({ ...store, resume: !store.resume })}
            title="换歌或重开时从上次的位置继续"
          >
            {store.resume ? '✓ ' : ''}记住播放进度
          </Btn>
          <span style={{ fontSize: 11.5, color: C.dim2, marginLeft: 'auto' }}>
            快捷键：空格 播放/暂停 · ←/→ 快退快进 5 秒 · Ctrl+←/→ 上/下一首 · ↑/↓ 音量
          </span>
        </div>

        {/* ★ v4.93.0（M3）睡眠定时器：搬砖挂着听、睡着了自动停 */}
        <div
          style={{
            display: 'flex',
            gap: 8,
            alignItems: 'center',
            flexWrap: 'wrap',
            marginTop: 10,
            paddingTop: 10,
            borderTop: `1px solid ${C.line}`,
          }}
        >
          <span style={{ fontSize: 12.5, color: C.dim }}>睡眠定时</span>
          {[15, 30, 45, 60, 90].map((m) => (
            <Btn
              key={m}
              kind="ghost"
              onClick={() => setSleepDeadline(Date.now() + m * 60_000)}
              title={`${m} 分钟后自动停止播放`}
            >
              {m} 分
            </Btn>
          ))}
          {sleepDeadline !== null ? (
            <>
              <Tag color={C.cyan}>剩余 {fmtSleep(sleepLeft)}</Tag>
              <Btn kind="ghost" onClick={() => setSleepDeadline(null)} title="取消定时">
                取消
              </Btn>
            </>
          ) : (
            <span style={{ fontSize: 11.5, color: C.dim2 }}>挂在后台听，到点自动停</span>
          )}
        </div>

        {err && (
          <div style={{ marginTop: 10 }}>
            <Note kind="bad">
              <b>{err.err}</b>
              <div style={{ marginTop: 4, color: C.dim, lineHeight: 1.7 }}>{err.hint}</div>
            </Note>
          </div>
        )}
      </Card>
      </div>

      {/* ── 歌单 ── */}
      <div id="dk-sec-mylist">
      <Card>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
          <div style={{ fontSize: 15, fontWeight: 700, color: C.txt }}>歌单</div>
          {store.tracks.length > 0 && (
            <>
              <input
                value={q}
                onChange={(e) => setQ(e.target.value)}
                placeholder="搜索名称 / 链接 / 标签"
                style={{ ...inp, width: 180, padding: '5px 8px' }}
              />
              <Btn
                kind={favOnly ? 'primary' : 'ghost'}
                onClick={() => setFavOnly((v) => !v)}
                title="只看收藏的曲目"
              >
                {favOnly ? '★ 只看收藏' : '☆ 收藏'}
              </Btn>
              {/* ★ v4.116.0：排序模式开关。开着才出现 ⠿ 手柄与 ↑↓ ——
                  与角色名录同一交互（用户要求「所有板块内的名称都支持顺序调整，
                  交互方式保持一致」）。单首时不显示：一行的排序是假控件。 */}
              {visible.length >= 2 && (
                <Btn
                  kind={sortMode ? 'primary' : 'ghost'}
                  onClick={() => setSortMode((v) => !v)}
                  disabled={orderBusy}
                  title="调整歌单顺序：拖动 ⠿ 或用 ↑↓"
                >
                  {orderBusy ? '保存中…' : sortMode ? '⇅ 排序中' : '⇅ 排序'}
                </Btn>
              )}
              <div style={{ marginLeft: 'auto' }}>
                <Btn kind="danger" onClick={clearAll}>
                  清空歌单
                </Btn>
              </div>
            </>
          )}
        </div>
        {store.tracks.length > 0 && allTags.length > 0 && (
          <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap', marginTop: 8 }}>
            <span style={{ fontSize: 12, color: C.dim2 }}>标签：</span>
            <Btn kind={tagFilter === null ? 'primary' : 'ghost'} onClick={() => setTagFilter(null)}>
              全部
            </Btn>
            {allTags.map((tg) => (
              <Btn
                key={tg}
                kind={tagFilter === tg ? 'primary' : 'ghost'}
                onClick={() => setTagFilter((cur) => (cur === tg ? null : tg))}
              >
                #{tg}
              </Btn>
            ))}
          </div>
        )}

        {store.tracks.length === 0 ? (
          <div style={{ marginTop: 12 }}>
            <Empty
              icon="♪"
              title="歌单还是空的"
              desc="不接入任何商业曲库、也不从第三方站点抓取 —— 歌单里的曲子要么是你自己贴的音频直链，要么是从「智能播放源库」一键加入的公开电台流，或本地导入的音频文件。可以从以前导出的 JSON 文件导入。"
              action={
                <>
                  <Btn kind="primary" onClick={() => audioFileRef.current?.click()}>
                    ＋ 添加本地音频
                  </Btn>
                  <Btn kind="ghost" onClick={() => fileRef.current?.click()}>
                    从 JSON 导入
                  </Btn>
                </>
              }
            />
          </div>
        ) : visible.length === 0 ? (
          <div style={{ marginTop: 12 }}>
            <Empty
              icon="🔍"
              title={
                q.trim() || favOnly || tagFilter
                  ? '没有符合条件的曲目'
                  : `没有匹配「${q.trim()}」的曲目`
              }
              desc="换个关键词、关掉「只看收藏」、或清除标签筛选，看完整歌单。"
            />
          </div>
        ) : (
          <div style={{ marginTop: 8 }}>
            {visible.map(({ t, i }, vi) => {
              const on = t.id === store.lastId;
              const editing = editingId === t.id;
              // ★ v4.116.0：拖拽三态（引擎按**可见下标** vi 记账）
              const dragging = srt.dragIdx === vi;
              const overThis = srt.overIdx === vi && srt.dragIdx !== vi;
              const cls =
                'bd-track-row' +
                (dragging ? ' srt-drag' : '') +
                (overThis ? (srt.overSide === 'after' ? ' srt-over-after' : ' srt-over-before') : '');
              return (
                <div
                  key={t.id}
                  className={cls}
                  {...(sortMode ? srt.attrs(vi) : {})}
                  style={{
                    display: 'flex',
                    gap: 10,
                    alignItems: 'center',
                    padding: '9px 0',
                    borderTop: `1px solid ${C.line}`,
                  }}
                >
                  <span style={{ fontSize: 12, color: C.dim2, width: 26, textAlign: 'right' }}>
                    {i + 1}
                  </span>
                  {sortMode && (
                    <>
                      <span
                        className="srt-handle"
                        role="button"
                        tabIndex={0}
                        aria-label={`拖动排序：${t.title}`}
                        title="拖动排序（也支持触屏）"
                        style={{ cursor: 'grab', color: C.dim2, fontSize: 13, userSelect: 'none' }}
                      >
                        ⠿
                      </span>
                      {/* ↑↓ 是拖拽的键盘/精确替代（触屏拖不动时的退路） */}
                      <Btn
                        kind="plain"
                        onClick={() => stepTrack(i, -1)}
                        disabled={vi === 0 || orderBusy}
                        title="上移一位"
                      >
                        ↑
                      </Btn>
                      <Btn
                        kind="plain"
                        onClick={() => stepTrack(i, 1)}
                        disabled={vi === visible.length - 1 || orderBusy}
                        title="下移一位"
                      >
                        ↓
                      </Btn>
                    </>
                  )}
                  <Btn kind="ghost" onClick={() => playTrack(t)} title="播放这一首">
                    {on && playing ? '⏸' : '▶'}
                  </Btn>
                  {/* ★ v4.143.0：一个键两种排队方式，避免歌单行按钮过多挤爆布局。
                      Btn 的 onClick 是 () => void 接不到事件，这里用原生按钮读 shiftKey。 */}
                  <button
                    type="button"
                    className="dk-queue-add"
                    onClick={(ev) => enqueue(t.id, ev.shiftKey)}
                    title="⨁ 加入队列（排队尾）；按住 Shift 点 = 下一首播放（插队首）"
                  >
                    ⨁
                  </button>
                  <div style={{ flex: 1, minWidth: 0 }}>
                    {editing ? (
                      <input
                        autoFocus
                        value={editingTitle}
                        onChange={(e) => setEditingTitle(e.target.value)}
                        onBlur={commitRename}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') commitRename();
                          if (e.key === 'Escape') {
                            setEditingId(null);
                            setEditingTitle('');
                          }
                        }}
                        style={{ ...inp, width: '100%', padding: '4px 8px' }}
                      />
                    ) : (
                      <div
                        style={{
                          fontSize: 13.5,
                          fontWeight: on ? 700 : 500,
                          color: on ? C.cyan : C.txt,
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          whiteSpace: 'nowrap',
                        }}
                        title={`${t.title}（双击改名）`}
                        onDoubleClick={() => {
                          setEditingId(t.id);
                          setEditingTitle(t.title);
                        }}
                      >
                        {t.title}
                      </div>
                    )}
                    <div
                      style={{
                        fontSize: 11.5,
                        color: C.dim2,
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                      }}
                      title={t.kind === 'local' ? '本地音频文件（字节存于本机数据库）' : t.url}
                    >
                      {t.kind === 'local' ? (
                        <span style={{ color: C.cyan }}>📁 本地音频文件</span>
                      ) : (
                        t.url
                      )}
                    </div>
                    {/* v4.108.0（M5）：标签展示 / 行内编辑 */}
                    {tagEditId === t.id ? (
                      <input
                        autoFocus
                        value={tagEditVal}
                        onChange={(e) => setTagEditVal(e.target.value)}
                        onBlur={() => saveTrackTags(t.id, parseTagInput(tagEditVal))}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') saveTrackTags(t.id, parseTagInput(tagEditVal));
                          if (e.key === 'Escape') {
                            setTagEditId(null);
                            setTagEditVal('');
                          }
                        }}
                        placeholder="标签：逗号/空格分隔，回车保存"
                        style={{ ...inp, width: '100%', padding: '3px 8px', fontSize: 12, marginTop: 4 }}
                      />
                    ) : (
                      t.tags &&
                      t.tags.length > 0 && (
                        <div style={{ display: 'flex', gap: 4, marginTop: 4, flexWrap: 'wrap' }}>
                          {t.tags.map((tg) => (
                            <span
                              key={tg}
                              style={{
                                fontSize: 10.5,
                                color: C.cyan,
                                background: 'rgba(34,211,238,.12)',
                                borderRadius: 5,
                                padding: '1px 5px',
                              }}
                            >
                              #{tg}
                            </span>
                          ))}
                        </div>
                      )
                    )}
                  </div>
                  <Btn kind="ghost" onClick={() => move(t.id, -1)} disabled={i === 0} title="上移">
                    ↑
                  </Btn>
                  <Btn
                    kind="ghost"
                    onClick={() => move(t.id, 1)}
                    disabled={i === store.tracks.length - 1}
                    title="下移"
                  >
                    ↓
                  </Btn>
                  <Btn
                    kind={t.fav ? 'primary' : 'ghost'}
                    onClick={() => toggleFav(t.id)}
                    title={t.fav ? '取消收藏' : '收藏'}
                  >
                    {t.fav ? '★' : '☆'}
                  </Btn>
                  {/* ★ v4.128.0：原地打分（0~5）。点击同值即清零；与榜单里的 STAR 行为一致。
                      放在收藏键后面，歌单行也能直接评，不必切到榜单。 */}
                  <StarRating value={t.rating ?? 0} onChange={(v) => setRating(t.id, v)} />
                  <Btn
                    kind="ghost"
                    onClick={() => {
                      setTagEditId(t.id);
                      setTagEditVal((t.tags ?? []).join(' '));
                    }}
                    title="编辑标签（可用于上方标签筛选）"
                  >
                    🏷
                  </Btn>
                  <Btn
                    kind="ghost"
                    onClick={() => {
                      setEditingId(t.id);
                      setEditingTitle(t.title);
                    }}
                    title="改名"
                  >
                    ✎
                  </Btn>
                  <Btn kind="danger" onClick={() => doRemove(t.id)} title="从歌单删除">
                    删除
                  </Btn>
                </div>
              );
            })}
          </div>
        )}
      </Card>
      </div>

      {/* ── 智能播放源库（v4.92.0 起 · v4.129.0 统一接入 · v4.130.0 信息结构重排）── */}
      <Card>
        <SectionTitle
          sub={`${SOURCE_STATIONS.map((s) => s.name).join(' / ')}。每条直链都取自电台官方页面公布的位置，一键加入或播放，主服务器挂了自动切备用。可整份导出 M3U 交给外部播放软件`}
          right={
            /* ★ v4.130.0：标题栏只放「计数 + 视图 + 全量导出」三件主操作，
               搜索/筛选/批量下沉到第二行 —— 五个控件挤一行是上一版的排版债。 */
            <div className="bd-src-toolbar">
              <span className="bd-src-count">
                <b>{filteredSources.length}</b> / {SOURCE_LIBRARY.length} 个源
                {subscribed.size > 0 && <span className="bd-src-subcount"> · ★ {subscribed.size} 订阅</span>}
              </span>
              {/* ★ v4.129.0：视图切换（分组 / 平铺）。偏好落 settings 表，跟着 .db 备份。 */}
              <Btn
                kind="ghost"
                onClick={() => switchSrcView(srcView === 'group' ? 'flat' : 'group')}
                title="切换视图：按电台分组 / 全部平铺"
              >
                {srcView === 'group' ? '⊞ 平铺' : '☰ 分组'}
              </Btn>
              {/* ★ v4.129.0：整份导出 M3U —— 一次性交给外部播放软件 / 客户端 */}
              <Btn kind="ghost" onClick={doExportM3U} title="导出标准 M3U 播放列表（VLC / AIMP / PotPlayer 等可直接打开）">
                ⤓ 导出 M3U
              </Btn>
            </div>
          }
        >
          智能播放源库
        </SectionTitle>

        {/* ★ v4.129.0：继续收听上次那个台（源库电台没有"续播位置"，记的是"上次在听哪个台"） */}
        {lastSourceId && findChannel(lastSourceId) && (
          <div className="bd-resume">
            <span className="bd-resume-t">
              上次在听：<b>{findChannel(lastSourceId)?.title}</b>
              <span className="bd-resume-s">（{findChannel(lastSourceId)?.station}）</span>
            </span>
            <Btn kind="primary" onClick={() => playLibrary(findChannel(lastSourceId)!)} title="继续播放上次在听的电台">
              ▶ 继续收听
            </Btn>
          </div>
        )}

        {/* ★ v4.130.0：筛选条。搜索 / 电台 / 订阅 / 批量各占一格，窄窗口自动换行。 */}
        <div className="bd-src-filters">
          <input
            value={srcQuery}
            onChange={(e) => setSrcQuery(e.target.value)}
            placeholder="搜电台名或风格，如「爵士」「摇滚」「ambient」"
            className="bd-src-search"
            style={{ ...inp }}
            aria-label="搜索播放源"
          />
          <select
            value={srcStation}
            onChange={(e) => setSrcStation(e.target.value)}
            className="bd-src-select"
            style={{ ...inp }}
            aria-label="按电台筛选"
          >
            <option value="">全部电台</option>
            {SOURCE_STATIONS.map((s) => (
              <option key={s.id} value={s.id}>{s.name}</option>
            ))}
          </select>
          <button
            type="button"
            className={`bd-chip${onlySubscribed ? ' on' : ''}`}
            aria-pressed={onlySubscribed}
            onClick={() => setOnlySubscribed((v) => !v)}
            title="只显示已订阅的源"
          >
            ★ 只看订阅{subscribed.size > 0 ? ` (${subscribed.size})` : ''}
          </button>
          <button
            type="button"
            className={`bd-chip${selectMode ? ' on' : ''}`}
            aria-pressed={selectMode}
            onClick={() => switchSelectMode(!selectMode)}
            title="进入 / 退出批量选择"
          >
            {selectMode ? '✓ 批量中' : '☐ 批量'}
          </button>
          {subscribed.size > 0 && (
            <Btn kind="ghost" onClick={doExportSubscribed} title="只把订阅的源导出成 M3U">
              ⤓ 导出订阅
            </Btn>
          )}
        </div>

        {/* ★ v4.130.0（A7）：批量操作条。只在选择模式出现，带滑入过渡。
            三个动作与单条卡片行为同源：同一个 add / 同一条 urls[0] / 同一个 buildM3U。 */}
        {selectMode && (
          <div className="bd-bulk">
            <span className="bd-bulk-n">已选 <b>{selected.size}</b> 条</span>
            <Btn kind="ghost" onClick={toggleSelectAllVisible} title="全选 / 取消全选当前筛选出来的源">
              ☑ 全选当前
            </Btn>
            <Btn kind="primary" onClick={bulkAddSelected} title="把选中的源一次性加入歌单">
              ＋ 批量加入
            </Btn>
            <Btn onClick={bulkCopySelected} title="把选中源的主用直链逐行复制到剪贴板">
              ⧉ 复制直链
            </Btn>
            <Btn onClick={bulkExportSelected} title="把选中的源导出成一份 M3U">
              ⤓ 导出选中
            </Btn>
            <Btn kind="ghost" onClick={() => switchSelectMode(false)}>退出</Btn>
          </div>
        )}

        {/* ── ★ v4.134.0（A4）整台音量（按电台批量调）────────────────
            故意放在 空态/分组/平铺 三种条件渲染**之外**：
            入口与「当前用哪种视图」无关 —— 不重蹈「只有分组视图能操作」的覆辙。
            三层优先级：单源专属（v4.113.0 M8）＞ 电台整台（A4）＞ 全局。 */}
        <div className="bd-stvol" style={{ marginTop: 2 }}>
          <button
            type="button"
            className={`bd-chip${stVolOpen ? ' on' : ''}`}
            aria-pressed={stVolOpen}
            onClick={() => setStVolOpen((v) => !v)}
            title="按电台批量调音量：只写「电台级」1 个数字，不逐条改几十个频道"
          >
            🎚 整台音量{Object.keys(stationVol).length > 0 ? `（已设 ${Object.keys(stationVol).length} 台）` : ''}
          </button>
          {stVolOpen && (
            <div
              style={{
                margin: '8px 0 10px',
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fill, minmax(320px, 1fr))',
                gap: '6px 18px',
              }}
            >
              {SOURCE_STATIONS.map((s) => {
                const sv = stationVol[s.id];
                return (
                  <div key={s.id} style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <span
                      style={{
                        width: 120,
                        flexShrink: 0,
                        fontSize: 12,
                        color: C.dim2,
                        overflow: 'hidden',
                        whiteSpace: 'nowrap',
                        textOverflow: 'ellipsis',
                      }}
                      title={s.name}
                    >
                      {s.name}
                    </span>
                    <input
                      type="range"
                      min={0}
                      max={1}
                      step={0.01}
                      value={sv ?? store.volume}
                      onChange={(e) => setStationVolume(s.id, Number(e.target.value))}
                      style={{ flex: 1, minWidth: 80 }}
                      aria-label={`「${s.name}」整台音量`}
                      title={
                        sv !== undefined
                          ? `「${s.name}」整台 ${Math.round(sv * 100)}%（该台未单设的频道都套用）`
                          : `「${s.name}」跟随全局 ${Math.round(store.volume * 100)}%，拖动即写入整台值`
                      }
                    />
                    <span style={{ width: 74, textAlign: 'right', fontSize: 12, color: sv !== undefined ? C.cyan : C.dim2 }}>
                      {sv !== undefined ? `${Math.round(sv * 100)}%` : '跟随全局'}
                    </span>
                    {sv !== undefined && (
                      <button
                        type="button"
                        className="ui-btn ghost"
                        style={{ fontSize: 11 }}
                        onClick={() => clearStationVolume(s.id)}
                        title={`清除「${s.name}」整台音量 → 该台回到 单源专属 / 全局 层`}
                      >
                        ✕
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {filteredSources.length === 0 ? (
          /* ★ v4.130.0：空态要说清**为什么空**。原来一律「换个词试试」，
             但「只看订阅」开着且一个都没订阅时，换一百个词也是空的。 */
          <div className="bd-src-empty">
            {onlySubscribed && subscribed.size === 0
              ? '还没有订阅任何源。点卡片右上角的 ☆ 就能订阅，或关掉「★ 只看订阅」。'
              : onlySubscribed
                ? '订阅的源里没有匹配的，换个词、换个电台，或关掉「★ 只看订阅」。'
                : srcStation
                  ? `「${srcStation}」里没有匹配的源，换个词或切回「全部电台」。`
                  : '没有匹配的源，换个词试试（可搜电台名、风格、或英文原名）。'}
          </div>
        ) : srcView === 'group' ? (
          Object.entries(groupedSources).map(([station, list]) => (
            <div key={station} style={{ marginBottom: 14 }}>
              <div style={{ fontSize: 12.5, fontWeight: 600, color: C.dim, margin: '2px 0 8px' }}>
                {station}
                <span style={{ color: C.dim2, fontWeight: 400 }}> （{list.length}）</span>
                {/* ★ v4.129.0：电台登记说明 + 官方页链接（让用户能自己核实这条源不是编的） */}
                {SOURCE_STATION_MAP[station] && (
                  <span style={{ color: C.dim2, fontWeight: 400, marginLeft: 8 }}>
                    {SOURCE_STATION_MAP[station].note}
                  </span>
                )}
              </div>
              {/* ★ v4.141.0：来源合规标注。只渲染有值的字段 —— 老电台没填核实日期就空着，
                  绝不显示「已核实」字样冒充核验过。官方依据给域名 + 完整 URL 放 title。 */}
              {SOURCE_STATION_MAP[station] && (SOURCE_STATION_MAP[station].license || SOURCE_STATION_MAP[station].coverage) && (
                <div className="dk-keep" style={{ fontSize: 11, color: C.dim2, lineHeight: 1.7, margin: '-4px 0 8px' }}>
                  {SOURCE_STATION_MAP[station].license && <div>授权：{SOURCE_STATION_MAP[station].license}</div>}
                  {SOURCE_STATION_MAP[station].coverage && <div>覆盖：{SOURCE_STATION_MAP[station].coverage}</div>}
                  {(SOURCE_STATION_MAP[station].verifiedAt || SOURCE_STATION_MAP[station].maintainer) && (
                    <div>
                      {SOURCE_STATION_MAP[station].verifiedAt && `核实：${SOURCE_STATION_MAP[station].verifiedAt}　`}
                      {SOURCE_STATION_MAP[station].maintainer && `维护：${SOURCE_STATION_MAP[station].maintainer}`}
                    </div>
                  )}
                  {SOURCE_STATION_MAP[station].termsUrl && (
                    <div title={SOURCE_STATION_MAP[station].termsUrl}>
                      官方依据：{SOURCE_STATION_MAP[station].termsUrl!.replace(/^https?:\/\//, '').split('/')[0]}
                    </div>
                  )}
                </div>
              )}
              <div
                key={`g-${station}-${srcView}`}
                className="bd-src-grid"
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fill, minmax(200px, 1fr))',
                  gap: 10,
                }}
              >
                {list.map((ch) => (
                  <SourceCard
                    key={ch.id}
                    ch={ch}
                    inList={store.tracks.some((t) => t.channel === ch.id)}
                    health={health[ch.id]}
                    onPlay={playLibrary}
                    onAdd={addLibrary}
                    onCopy={copyDirectUrl}
                    onClearFail={() => clearFail(ch.id)}
                    subscribed={subscribed.has(ch.id)}
                    onToggleSub={toggleSubscribe}
                    selectMode={selectMode}
                    selected={selected.has(ch.id)}
                    onToggleSelect={toggleSelect}
                  />
                ))}
              </div>
            </div>
          ))
        ) : (
          /* ★ v4.129.0：平铺视图 —— 与分组视图共用同一个 SourceCard 组件，
             所以两种视图下每条源的行为完全一致（不会"只有分组视图能复制直链"）。 */
          <div
            key="flat"
            className="bd-src-grid"
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fill, minmax(200px, 1fr))',
              gap: 10,
            }}
          >
            {filteredSources.map((ch) => (
              <SourceCard
                key={ch.id}
                ch={ch}
                inList={store.tracks.some((t) => t.channel === ch.id)}
                health={health[ch.id]}
                onPlay={playLibrary}
                onAdd={addLibrary}
                onCopy={copyDirectUrl}
                onClearFail={() => clearFail(ch.id)}
                subscribed={subscribed.has(ch.id)}
                onToggleSub={toggleSubscribe}
                selectMode={selectMode}
                selected={selected.has(ch.id)}
                onToggleSelect={toggleSelect}
              />
            ))}
          </div>
        )}
        <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 4, lineHeight: 1.7 }}>
          ⚠ 这些是第三方公共流，可能随对方调整失效；本播放器不抓取、不缓存、不破解，仅作一键添加。
          仍建议把你常听的电台「加入歌单」后用「导出」备份。手动贴的直链照常支持。
        </div>
        {/* ★ v4.129.0：把"怎么交给外部播放软件/客户端"写清楚 —— 否则用户以为只能在本程序里听 */}
        <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 6, lineHeight: 1.7 }}>
          🔗 <b>交给外部播放软件 / 客户端</b>：点「⤓ 导出 M3U」会导出一份标准 M3U 播放列表，
          用 <b>{EXTERNAL_CLIENTS.map((c) => c.name).join(' / ')}</b> 等支持 M3U 的客户端直接打开即可；
          单条源也可以点「复制直链」把地址贴到任意播放器里。
          导出的 URL 与本程序用的是<b>同一条已核实直链</b>（主备顺序也一致），
          所以同一个源在两边是同一个流、同样容错。本程序<b>不会代为启动任何外部软件</b>（不抢焦点、不碰游戏进程）。
        </div>
        {/* ★ v4.114.0（M2）：把"为什么不探活"写清楚 —— 否则用户会以为是我们没做 */}
        <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 6, lineHeight: 1.7 }}>
          🔎 <b>关于「源健康」</b>：这里只记录<b>真实播放失败</b>过的源（主服务器 + 备用服务器都试过仍失败），
          播成功会自动清除标记。<b>不做定时 HTTP 探活</b> —— 实测 SomaFM 对不存在的频道也返回
          <b> 200 + audio/mpeg</b>，探活只会给一批假绿灯，比不探更糟。
          {failCount > 0 && (
            <>
              {' '}当前有 <b className="dk-keep" style={{ color: C.orange }}>{failCount}</b> 条最近失败
              <button
                className="ui-btn ghost"
                type="button"
                style={{ fontSize: 11, marginLeft: 6 }}
                onClick={() => {
                  setHealth({});
                  writeLocal(HEALTH_K, {});
                }}
                title="清除全部失败标记（会连同歌单里手动加的源一起清）"
              >
                全部清除
              </button>
            </>
          )}
        </div>
      </Card>

      {/* ── ★ v4.95.0（B4）在线电台目录（Radio Browser）── */}
      <Card>
        <SectionTitle
          sub="Radio Browser 公共目录（约 5.8 万个台）。只列最近一次验证可连上的台，不靠探活判定存在；直播流不显示进度条、不支持倍速"
          right={
            <Btn
              kind="ghost"
              onClick={() => searchByName()}
              disabled={dirState === 'loading'}
              title="重新拉取目录"
            >
              ↻ 刷新
            </Btn>
          }
        >
          在线电台目录
        </SectionTitle>

        {/* 分类：流派 + 国家（点一下即换，输入框回车或点「搜索」按名称搜） */}
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginBottom: 8 }}>
          {RB_TAGS.map((t) => (
            <Btn
              key={t.tag || 'all'}
              kind={rbTag === t.tag ? 'primary' : 'ghost'}
              onClick={() => pickTag(t.tag)}
              disabled={dirState === 'loading'}
              title={t.tag ? `只看 ${t.tag} 流派` : '不限流派'}
            >
              {t.label}
            </Btn>
          ))}
        </div>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginBottom: 10, alignItems: 'center' }}>
          {RB_COUNTRIES.map((c) => (
            <Btn
              key={c.cc || 'ww'}
              kind={rbCc === c.cc ? 'primary' : 'ghost'}
              onClick={() => pickCc(c.cc)}
              disabled={dirState === 'loading'}
            >
              {c.label}
            </Btn>
          ))}
          <input
            value={rbName}
            onChange={(e) => setRbName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') searchByName();
            }}
            placeholder="按电台名搜，如 BBC"
            style={{ ...inp, width: 170, marginLeft: 'auto' }}
          />
          <Btn kind="plain" onClick={() => searchByName()} disabled={dirState === 'loading'}>
            搜索
          </Btn>
        </div>

        {/* ★ v4.111.0（C3）：三态统一成设计系统组件 —— 骨架 / 提示条 / 空态，
            不再是三处各写一遍的裸文字。语义一点没变：转圈≠取不到≠0 条。 */}
        {dirState === 'loading' && (
          <div style={{ padding: '10px 0' }}>
            <Skeleton rows={5} h={12} />
            <div style={{ fontSize: 12, color: C.dim2, marginTop: 8 }}>
              正在从 Radio Browser 拉取目录…
            </div>
          </div>
        )}
        {dirState === 'error' && (
          <Note kind="warn">
            <b>在线目录取不到</b>：{dirErr}
            <div style={{ color: C.dim2, marginTop: 4 }}>
              已切到内置源库 —— 上方「智能播放源库」的源照常可用，不受影响。
            </div>
          </Note>
        )}
        {dirState === 'ok' && dirStations.length === 0 && (
          <Empty
            icon="📻"
            title="这个分类下没有取到电台"
            desc="换个分类，或清空搜索词再试 —— 在线目录是第三方服务，条目随时增减。"
          />
        )}
        {dirState === 'ok' && dirStations.length > 0 && (
          <>
            <div style={{ fontSize: 11.5, color: C.dim2, marginBottom: 8 }}>
              取到 {dirStations.length} 个台
              {dirMeta && dirMeta.total > dirStations.length ? `（共 ${dirMeta.total} 个，显示前 ${dirStations.length} 个）` : ''}
              {dirMeta?.cached ? ' · 缓存' : ''}
              {dirMeta?.fetched_at ? ` · 更新于 ${fmtClock(dirMeta.fetched_at)}` : ''}
              {dirMeta?.mirror ? ` · 镜像 ${dirMeta.mirror}` : ''}
            </div>
            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fill, minmax(220px, 1fr))',
                gap: 10,
              }}
            >
              {dirStations.map((st) => {
                const inList = store.tracks.some((t) => t.channel === `rb:${st.uuid}`);
                const meta = [
                  st.countrycode || st.country,
                  st.codec,
                  st.bitrate ? `${st.bitrate} kbps` : '',
                  st.tags.slice(0, 3).join(' / '),
                ]
                  .filter(Boolean)
                  .join(' · ');
                return (
                  <div
                    key={st.uuid}
                    className="ui-card"
                    style={{ padding: 10, display: 'flex', flexDirection: 'column', gap: 6 }}
                  >
                    <div style={{ display: 'flex', gap: 8, alignItems: 'center', minWidth: 0 }}>
                      {st.favicon && (
                        <img
                          src={st.favicon}
                          alt=""
                          width={20}
                          height={20}
                          style={{ borderRadius: 4, objectFit: 'cover', flexShrink: 0 }}
                          // favicon 挂了自己藏起来，不留裂图占位
                          onError={(e) => {
                            (e.currentTarget as HTMLImageElement).style.visibility = 'hidden';
                          }}
                        />
                      )}
                      <div
                        style={{
                          fontSize: 13.5,
                          fontWeight: 600,
                          color: C.txt,
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          whiteSpace: 'nowrap',
                        }}
                        title={st.name}
                      >
                        {st.name}
                        {inList && (
                          <span style={{ marginLeft: 6, fontSize: 11, color: C.cyan }}>● 已加入</span>
                        )}
                      </div>
                    </div>
                    <div
                      style={{ fontSize: 11.5, color: C.dim2, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                      title={meta || '无元数据'}
                    >
                      {meta || '无元数据'}
                    </div>
                    <div style={{ display: 'flex', gap: 6, marginTop: 2 }}>
                      <Btn kind="primary" onClick={() => playRadioStation(st)} title="直接播放这个电台（直播流）">
                        ▶ 播放
                      </Btn>
                      <Btn
                        kind={inList ? 'ghost' : 'plain'}
                        onClick={() => addRadioStation(st)}
                        disabled={inList}
                        title={inList ? '已在歌单里' : '加入我的歌单'}
                      >
                        {inList ? '已加入' : '＋ 加入'}
                      </Btn>
                    </div>
                  </div>
                );
              })}
            </div>
          </>
        )}
        <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 4, lineHeight: 1.7 }}>
          ⚠ 目录来自社区维护的 Radio Browser，只保留「最近一次验证可连上」的台；台可能随时下线，播不出来就换一个。
          HLS（.m3u8）流本机放不了，已在源头剔除。点播类直链（.mp3 等）请用上面的手动添加框。
        </div>
      </Card>

      {/* ★ v4.150.0：列表式最近播放（统一 media_plays 流水，含电台/本地/在线） */}
      <PlayHistoryList kind="music" limit={8} compact onReplay={replayMusic} />

      {/* ── ★ v4.96.0（B1）音乐榜单；v4.115.0 补齐地区榜 + CC 新歌榜 ── */}
      <div id="dk-sec-charts">
      <Card>
        <SectionTitle
          sub="本机热播 / 新入 / 飙升按本机播放流水统计；电台热榜与地区榜来自 Radio Browser 投票；CC 热歌榜 / 新歌榜来自 Jamendo（需自备 client_id）"
          right={
            <Btn kind="ghost" onClick={() => void loadCharts()} disabled={chartsLoading} title="重新拉取榜单">
              ↻ 刷新
            </Btn>
          }
        >
          音乐榜单
        </SectionTitle>

        {/* ★ v4.115.0：地区榜切换（参考洛雪的「榜单分类」维度：热 / 新 / 地区） */}
        {region !== null && (
          <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginBottom: 10, flexWrap: 'wrap' }}>
            <span style={{ fontSize: 11.5, color: C.dim2 }}>地区榜</span>
            <select
              value={region}
              disabled={regionSaving}
              onChange={(ev) => void saveRegion(ev.target.value)}
              title="切换电台地区榜的地区（'' = 不显示地区榜）"
              style={{
                background: C.card2,
                color: C.txt,
                border: `1px solid ${C.line}`,
                borderRadius: 8,
                padding: '4px 8px',
                fontSize: 12,
              }}
            >
              {CHART_REGIONS.map((r) => (
                <option key={r.code || 'off'} value={r.code}>
                  {r.label}
                </option>
              ))}
              {/* 存的是白名单外的码（比如用户手改过库）也不要静默吞掉，原样列出来 */}
              {!CHART_REGIONS.some((r) => r.code === region) && <option value={region}>{region}</option>}
            </select>
            {regionSaving && <span style={{ fontSize: 11.5, color: C.dim2 }}>保存中…</span>}
            {region === '' && (
              <span style={{ fontSize: 11.5, color: C.dim2 }}>（地区榜已关闭，随时可以再打开）</span>
            )}
          </div>
        )}

        {/* 整体取不到（IPC 层）才这里报错；单分区失败在各自内容区展示 */}
        {chartsErr && (
          <div className="dk-keep" style={{ fontSize: 12, color: C.orange, lineHeight: 1.8, padding: '4px 0 8px' }}>
            <div>
              <b>榜单取不到</b>：{chartsErr}
            </div>
            <div style={{ color: C.dim2 }}>上面的歌单与播放器不受影响，照常可用。</div>
          </div>
        )}

        {/* 页签：只列非 hidden 分区（CC 未配置 = 故意不显示，与取不到是两件事） */}
        {charts && charts.filter((s) => s.status !== 'hidden').length > 0 && (
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginBottom: 10 }}>
            {charts
              .filter((s) => s.status !== 'hidden')
              .map((s) => (
                <Btn
                  key={s.code}
                  kind={chartTab === s.code ? 'primary' : 'ghost'}
                  onClick={() => setChartTab(s.code)}
                  title={s.title}
                >
                  {s.title}
                  {s.status === 'error' && <span className="dk-keep" style={{ color: C.orange, marginLeft: 4 }}>!</span>}
                </Btn>
              ))}
            {/* ★ v4.146.0：中文曲库（酷我/酷狗官方接口，真可播）。独立于 15 分区。 */}
            <Btn
              kind={chartTab === '__zh' ? 'primary' : 'ghost'}
              onClick={() => {
                setChartTab('__zh');
                if (!zhTracks.length && !zhErr) void loadZhRank();
              }}
              title="中文歌曲：搜索 + 排行榜，点播走酷我官方直链，真实可播"
            >
              🎵 中文曲库
            </Btn>
          </div>
        )}

        {/* ★ v4.141.0：外部公开榜来源标注 + 手动刷新。
            自动拉取是 6 小时新鲜期；失败时用户可在这里强制重拉，保留旧快照不动。 */}
        {charts && charts.some((s) => s.code.startsWith('ext_')) && (
          <div className="dk-keep" style={{ fontSize: 11, color: C.dim2, lineHeight: 1.8, marginBottom: 8 }}>
            <div>外部榜来源：Apple Marketing Tools RSS v2（keyless / 每日更新 / 仅元数据）。不提供音频，封面版权归 Apple，服务无 SLA；取不到会如实标红，不伪装成空榜。</div>
            <div>古风榜只按本机曲库真实曲目生成；抖音榜无合法自动源，导入带出处的清单前保持空，绝不编条目。</div>
            <Btn
              kind="ghost"
              title="跳过 6 小时新鲜期，后台重新拉取外部榜与可播榜；失败保留旧快照，完成后自动刷新"
              onClick={() => {
                // ★ v4.144.0：refresh 改为后台触发、立即返回，不再阻塞 UI 数分钟。
                //   setChartsLoading 只短暂显示；真正的数据到位靠 `charts-updated` 事件
                //   自动 loadCharts。若事件因全源失败未发，这里兜底再拉一次旧快照。
                setChartsLoading(true);
                void invoke('refresh_music_charts')
                  .catch((e) => {
                    setChartsErr(`刷新外部榜失败：${String(e)}`);
                  })
                  .finally(() => {
                    window.setTimeout(() => {
                      void loadCharts();
                    }, 400);
                  });
              }}
            >
              ↻ 刷新外部榜
            </Btn>
          </div>
        )}

        {chartsLoading && <div style={{ fontSize: 12, color: C.dim2, padding: '10px 0' }}>正在统计榜单…</div>}

        {/* 选中分区内容 */}
        {chartTab === '__zh' && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10, padding: '6px 0 14px' }}>
            <div style={{ fontSize: 12, color: C.dim2, lineHeight: 1.85 }}>
              <b style={{ color: C.txt }}>中文可播曲库</b> · 数据来源：酷狗排行榜 + 酷我官方搜索/取址接口（公开 keyless）。
              点播时实时取酷我 MP3 直链，<b style={{ color: C.green }}>真实可播、只在线播放不下载</b>。
              直链有时效，过期重试即可；取不到会如实报错，绝不摆假播放键。
            </div>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, alignItems: 'center' }}>
              <Btn kind={zhMode === 'rank' ? 'primary' : 'ghost'} onClick={() => { setZhMode('rank'); if (!zhTracks.length) void loadZhRank(); }}>中文排行榜</Btn>
              <Btn kind={zhMode === 'search' ? 'primary' : 'ghost'} onClick={() => setZhMode('search')}>搜索</Btn>
            </div>
            {zhMode === 'rank' ? (
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, alignItems: 'center' }}>
                <select value={zhRankId} onChange={(e) => { setZhRankId(e.target.value); setZhTracks([]); }} style={{ background: C.card, color: C.txt, border: `1px solid ${C.line}`, borderRadius: 6, padding: '5px 8px', fontSize: 12 }}>
                  <option value="8888">酷狗 TOP500</option>
                  <option value="6666">酷狗飙升榜</option>
                  <option value="4221">酷狗新歌榜</option>
                </select>
                <Btn kind="ghost" onClick={() => void loadZhRank()}>加载榜单</Btn>
              </div>
            ) : (
              <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                <input
                  value={zhQuery}
                  onChange={(e) => setZhQuery(e.target.value)}
                  onKeyDown={(e) => { if (e.key === 'Enter') void searchZh(); }}
                  placeholder="输入歌名或歌手，如：周杰伦"
                  style={{ flex: 1, minWidth: 180, background: C.card, color: C.txt, border: `1px solid ${C.line}`, borderRadius: 6, padding: '6px 9px', fontSize: 12 }}
                />
                <Btn kind="primary" onClick={() => void searchZh()}>搜索</Btn>
              </div>
            )}
            {zhErr && <div style={{ fontSize: 12, color: C.orange, lineHeight: 1.7 }}>{zhErr}</div>}
            {zhLoading && <div style={{ fontSize: 12, color: C.dim2 }}>加载中…</div>}
            {!zhLoading && zhTracks.map((t, i) => (
              <div key={`${t.source}:${t.id ?? t.hash ?? t.name}:${i}`} className="ui-card" style={{ padding: '8px 10px', display: 'flex', alignItems: 'center', gap: 9 }}>
                <span style={{ minWidth: 22, color: C.dim2, fontSize: 12 }}>{zhMode === 'rank' ? (t.rank ?? i + 1) : '♪'}</span>
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div style={{ color: C.txt, fontSize: 13, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{t.name}</div>
                  <div style={{ color: C.dim2, fontSize: 11 }}>{t.artist}{t.album ? ` · ${t.album}` : ''}</div>
                </div>
                <Btn
                  kind="ghost"
                  onClick={() => void playOnline(t)}
                  title={t.id
                    ? '取真实可播直链并播放（只在线播放）'
                    : '榜单条目只有元数据：会先按歌名+歌手搜同名曲，拿到可播直链再播放（只在线播放）'}
                >
                  {zhResolving === (t.id ?? `${t.source}:${t.name}:${t.artist}`) ? '取址中…' : '▶ 播放'}
                </Btn>
              </div>
            ))}
          </div>
        )}

        {chartTab !== '__zh' && !chartsLoading && charts && (() => {
          const sec = charts.find((s) => s.code === chartTab);
          if (!sec || sec.status === 'hidden') return null;
          if (sec.status === 'error') {
            return (
              <div className="dk-keep" style={{ fontSize: 12, color: C.orange, lineHeight: 1.8, padding: '4px 0 8px' }}>
                <div>
                  <b>{sec.title}取不到</b>：{sec.error}
                </div>
                <div style={{ color: C.dim2 }}>其他分区照常可用；这不是"没有上榜内容"，是数据源暂时连不上。</div>
              </div>
            );
          }
          // ★ v4.143.0：抖音榜没有合法自动源，空态绝不编条目；但给一组明确标注
          //   「可播替代 · 非抖音榜数据」的 Magnatune CC 曲目，数据取自同一次榜单响应
          //   里的热门歌曲榜 —— 零新增命令 / 零联网 / 零后端改动。点进去不再是一条死路。
          if (sec.code === 'curated_douyin' && sec.entries.length === 0) {
            const alt = (charts.find((s) => s.code === 'ext_hot')?.entries ?? [])
              .filter((e) => e.kind === 'cc' && !!e.url)
              .slice(0, 6);
            return (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 9, padding: '6px 0 12px' }}>
                <div style={{ fontSize: 12, color: C.dim2, lineHeight: 1.85 }}>
                  抖音开放平台的音乐榜权限已于 2024-11 停发并回收，没有可合法自动接入的开放源。本项目不编造榜单内容；到「内容榜」页签导入带出处的清单后这里才会出现条目。
                  <br />
                  ★ 想现在就听歌，请切到「热门歌曲榜」——那里有 Magnatune CC BY-NC-SA 的真实可播曲目。下面这 {alt.length} 首取自同一批可播曲目，<b style={{ color: C.orange }}>只是可播替代，不是抖音榜数据</b>。
                </div>
                {alt.map((e) => (
                  <div
                    key={e.id}
                    className="ui-card"
                    style={{ padding: '8px 10px', display: 'flex', alignItems: 'center', gap: 8 }}
                  >
                    <div style={{ flex: 1, minWidth: 0 }}>
                      <div style={{ fontSize: 12.5, fontWeight: 600, color: C.txt, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {e.title}
                      </div>
                      <div style={{ fontSize: 11, color: C.dim2, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {e.license || 'Magnatune · CC BY-NC-SA 1.0'} · 可播替代 · 非抖音榜数据
                      </div>
                    </div>
                    <Btn kind="primary" onClick={() => playChartEntry(e)} title={`播放：${e.title}`}>▶ 播放</Btn>
                    <Btn kind="ghost" onClick={() => addChartEntryToPlaylist(e)} title="加入我的歌单">＋</Btn>
                  </div>
                ))}
                {alt.length === 0 && (
                  <Btn kind="ghost" onClick={() => setChartTab('ext_hot')}>去「热门歌曲榜」看可播曲目</Btn>
                )}
              </div>
            );
          }
          if (sec.entries.length === 0) {
            return (
              <div style={{ fontSize: 12, color: C.dim2, padding: '10px 0' }}>
                {sec.code === 'local_surge'
                  ? '近 7 天没有播放记录，飙升榜为空。播几首再来看看。'
                  : sec.code === 'radio_region'
                    ? 'Radio Browser 里这个地区暂时没有通过验证的可播电台。可以换个地区，或看「电台热榜」（全球）。'
                    : sec.code === 'curated_douyin'
                      ? '抖音开放平台的音乐榜权限已于 2024-11 停发并回收，没有可合法自动接入的开放源。本项目不编造榜单内容；到「内容榜」页签导入带出处的清单后这里才会出现条目。★ 想现在就听歌，请切到「热门歌曲榜」——那里有 Magnatune CC BY-NC-SA 的真实可播曲目。'
                      : sec.code === 'ext_surge'
                        ? '飙升按本地两批快照的名次差自算，现在「还没有可比数据」；点「↻ 刷新外部榜」产生第二批后即有内容。这不是「没有飙升」。'
                        : sec.code === 'ext_new'
                          ? '新歌榜按 Apple 官方发行日倒序展示，只有整批都没给发行日才会为空。'
                          : sec.code === 'local_guofeng'
                            ? '本机曲库里没有标题命中古风 / 国风主题词的曲目，也没有导入过带出处的清单。本榜只按你自己库里真实存在的曲目生成，不从网上编条目。'
                            : sec.code === 'cc_genre'
                              ? '这个曲风榜按 Magnatune 官方分类（爵士/古典/摇滚）检索，现在还没拉到快照。点「↻ 刷新外部榜」重试；这不是「没有上榜曲目」。'
                              : sec.code === 'lang_region'
                                ? '东方器乐榜按 Magnatune「东方/中式」关键词近似检索（标题多为英文，非中文流行歌），现在还没拉到快照。点「↻ 刷新外部榜」重试；想要中文歌请用「🎵 中文曲库」。'
                          : '还没有数据。播几首、加几首，榜单就有内容了。'}
              </div>
            );
          }
          const ordered =
            chartSort === 'default'
              ? sec.entries
              : [...sec.entries].sort((a, b) =>
                  chartSort === 'title'
                    ? a.title.localeCompare(b.title, 'zh-Hans-CN')
                    : (b.delta ?? b.metric) - (a.delta ?? a.metric),
                );
          return (
            <>
              <div style={{ fontSize: 11.5, color: C.dim2, marginBottom: 8 }}>
                {sec.entries.length} 条
                {sec.cached ? ' · 缓存' : ''}
                {sec.updated_at ? ` · 更新于 ${fmtClock(sec.updated_at)}` : ''}
              </div>
              {/* ★ v4.143.0：MV 榜只有 Apple 官方元数据，没有可播音频 —— 明说，不摆假播放键，
                  并给一条去可播分区的活路（用户反馈「榜里的音乐根本无法播放」）。 */}
              {sec.code === 'ext_mv' && (
                <div
                  className="ui-card"
                  style={{ padding: '8px 12px', marginBottom: 10, display: 'flex', alignItems: 'center', gap: 10, fontSize: 11.5, color: C.dim2, lineHeight: 1.75 }}
                >
                  <span style={{ flex: 1 }}>
                    官方 MV 榜只取 Apple Marketing Tools RSS 的<b style={{ color: C.txt }}>元数据</b>：不含音频/视频文件，也不提供第三方转链，所以本分区条目一律不可播，不伪装成能播。要听能播的曲目请到热门歌曲榜（Magnatune CC BY-NC-SA 真实 MP3）。
                  </span>
                  <Btn kind="primary" onClick={() => setChartTab('ext_hot')}>▶ 去热门歌曲榜</Btn>
                </div>
              )}
              {/* ★ v4.145.0：曲风榜 / 语种榜条目都是 Magnatune 官方 CC BY-NC-SA 可播 MP3，
                  此处如实标注「按官方分类/关键词近似归集」+ 授权 + 水印，不冒充精确榜单。 */}
              {(sec.code === 'cc_genre' || sec.code === 'lang_region') && (
                <div className="ui-card" style={{ padding: '8px 12px', marginBottom: 10, fontSize: 11.5, color: C.dim2, lineHeight: 1.75 }}>
                  {sec.code === 'cc_genre'
                    ? '本榜按 Magnatune 官方曲风分类（爵士 / 古典 / 摇滚）归集，条目全部可播。'
                    : '本榜是按 Magnatune「东方 / 中式」关键词近似检索到的器乐与氛围曲，标题多为英文，并非中文流行歌曲。想要能播的中文歌请用上方「🎵 中文曲库」。条目全部可播。'}
                  授权 <b style={{ color: C.txt }}>CC BY-NC-SA 1.0</b>，免费版每 30 秒口播水印；仅在线播放，不下载不缓存。
                </div>
              )}
              {/* ★ v4.128.0：热门榜维度（仅 local_hot 有意义），切换时重拉榜单换 ORDER BY */}
              {sec.code === 'local_hot' && (
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginBottom: 8 }}>
                  <span style={{ fontSize: 11.5, color: C.dim2 }}>维度</span>
                  {(
                    [
                      ['play', '播放量'],
                      ['fav', '收藏'],
                      ['rating', '评分'],
                    ] as const
                  ).map(([v, l]) => (
                    <Btn
                      key={v}
                      kind={chartHotMetric === v ? 'primary' : 'ghost'}
                      onClick={() => {
                        setChartHotMetric(v);
                        void loadCharts(v);
                      }}
                      title={`按${l}排序热门榜`}
                    >
                      {l}
                    </Btn>
                  ))}
                </div>
              )}
              {/* 排序控制：默认保持后端榜单顺序 / 标题升序 / 当前维度倒序 */}
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, marginBottom: 8 }}>
                <span style={{ fontSize: 11.5, color: C.dim2 }}>排序</span>
                {(
                  (() => {
                    // 热门榜的「维度倒序」标签跟随当前维度（播放量/收藏/评分），其余榜单统称「热度」
                    const metricLabel =
                      sec.code === 'local_hot'
                        ? chartHotMetric === 'rating'
                          ? '评分'
                          : chartHotMetric === 'fav'
                            ? '收藏'
                            : '播放量'
                        : '热度';
                    return (
                      [
                        ['default', '默认'],
                        ['title', '标题'],
                        ['metric', metricLabel],
                      ] as const
                    );
                  })()
                ).map(([v, l]) => (
                  <Btn
                    key={v}
                    kind={chartSort === v ? 'primary' : 'ghost'}
                    onClick={() => setChartSort(v)}
                    title={`按${l}排序`}
                  >
                    {l}
                  </Btn>
                ))}
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                {ordered.map((e, i) => {
                  // 本机条目在歌单里就有 fav 状态，可原地切换收藏；电台/CC 要先加进歌单
                  const localTrack = e.kind === 'local' ? store.tracks.find((x) => x.id === e.id) : undefined;
                  const dur = fmtDur(e.duration_sec);
                  const sub = [e.subtitle, dur].filter(Boolean).join(' · ');
                  return (
                  <div
                    key={e.id}
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      gap: 8,
                      padding: '6px 8px',
                      borderRadius: 8,
                      background: i % 2 === 0 ? 'transparent' : 'rgba(127,127,127,0.06)',
                    }}
                  >
                    <span style={{ fontSize: 12, color: C.dim2, width: 20, textAlign: 'right', flexShrink: 0 }}>
                      {i + 1}
                    </span>
                    <ChartCover src={e.image || e.favicon} />
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <div
                        style={{
                          fontSize: 13,
                          fontWeight: 600,
                          color: C.txt,
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          whiteSpace: 'nowrap',
                        }}
                        title={e.title}
                      >
                        {e.title}
                        {e.live && <Tag color={C.cyan}>直播</Tag>}
                        {e.kind === 'meta' && <Tag color={C.cyan}>元数据</Tag>}
                        {/* ★ v4.143.0：可播条目显式标出来，别让用户再猜「这榜到底能不能点」。 */}
                        {e.id.startsWith('mt:') && <Tag color={C.green}>可播 · CC</Tag>}
                        {e.license && (
                          <span style={{ marginLeft: 6, fontSize: 10.5, color: C.dim2 }}>{e.license}</span>
                        )}
                      </div>
                      {sub && (
                        <div
                          style={{ fontSize: 11.5, color: C.dim2, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                          title={sub}
                        >
                          {sub}
                        </div>
                      )}
                    </div>
                    {/* 数字区：metric_label 为空 = 没有数字可展示，绝不显示 0 冒充 */}
                    <div style={{ textAlign: 'right', flexShrink: 0, fontSize: 12 }}>
                      {e.metric_label ? (
                        <>
                          <span style={{ color: C.txt, fontWeight: 600 }}>{e.metric}</span>
                          <span style={{ color: C.dim2, marginLeft: 3 }}>{e.metric_label}</span>
                        </>
                      ) : null}
                      {typeof e.delta === 'number' && (
                        <div style={{ fontSize: 11, color: e.delta >= 0 ? C.red : C.green }}>
                          {e.delta >= 0 ? '▲' : '▼'} {Math.abs(e.delta)} 较前7日
                        </div>
                      )}
                    </div>
                    {/* 收藏：只有本机条目有确定的 fav 状态可切（电台/CC 得先加进歌单） */}
                    {localTrack && (
                      <Btn
                        kind="plain"
                        onClick={() => toggleFav(localTrack.id)}
                        title={localTrack.fav ? `取消收藏：${e.title}` : `收藏：${e.title}`}
                      >
                        <span style={{ color: localTrack.fav ? C.yellow : C.dim2 }}>
                          {localTrack.fav ? '★' : '☆'}
                        </span>
                      </Btn>
                    )}
                    {/* ★ v4.128.0：榜单里本机条目也能原地打分，与歌单 STAR 一致；
                        评分维度下这里改完，下次重拉榜单会按新分重排。 */}
                    {localTrack && (
                      <StarRating
                        value={localTrack.rating ?? 0}
                        onChange={(v) => setRating(localTrack.id, v)}
                        size={12}
                      />
                    )}
                    {/* 出处：有链接才显示按钮（不摆点了没反应的控件） */}
                    {e.detail_url && (
                      <Btn kind="plain" onClick={() => void copyEntryDetail(e)} title={`复制出处链接：${e.detail_url}`}>
                        ↗
                      </Btn>
                    )}
                    {/* ★ v4.141.0：meta 条目只有元数据，没有可播地址、也不该进歌单 ——
                        不摆「点了必然报错」的控件；保留 ↗ 出处以便用户自行核实。 */}
                    {e.kind !== 'local' && e.kind !== 'meta' && (
                      <Btn kind="plain" onClick={() => addChartEntryToPlaylist(e)} title={`加入歌单：${e.title}`}>
                        ＋
                      </Btn>
                    )}
                    {e.kind !== 'meta' && (
                      <Btn kind="plain" onClick={() => playChartEntry(e)} title={`播放：${e.title}`}>
                        ▶
                      </Btn>
                    )}
                  </div>
                  );
                })}
              </div>
            </>
          );
        })()}

        {/* CC 授权榜配置入口：未配置时常驻一行（hidden ≠ error，不拿空榜单冒充） */}
        {charts && charts.find((s) => s.code === 'cc_top')?.status === 'hidden' && (
          <div style={{ marginTop: 10, paddingTop: 10, borderTop: `1px solid ${C.line}` }}>
            <div style={{ fontSize: 12, color: C.dim2, lineHeight: 1.8, marginBottom: 6 }}>
              <b style={{ color: C.txt }}>CC 榜（热歌 / 新歌）未配置</b>：填入 Jamendo 的 client_id 后显示（免费注册，非商用额度 35,000 次/月）。
              不填就一直是隐藏的 —— 不会拿空列表冒充"没有上榜曲目"。
            </div>
            <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
              <input
                value={ccIdDraft}
                onChange={(ev) => setCcIdDraft(ev.target.value)}
                onKeyDown={(ev) => {
                  if (ev.key === 'Enter') void saveCcId();
                }}
                placeholder="Jamendo client_id"
                style={{ ...inp, width: 220 }}
              />
              <Btn kind="primary" onClick={() => void saveCcId()} disabled={ccIdSaving}>
                {ccIdSaving ? '保存中…' : '保存'}
              </Btn>
            </div>
          </div>
        )}
        {/* 已配置时给一个清除入口（换号/不想用了） */}
        {charts && charts.find((s) => s.code === 'cc_top')?.status !== 'hidden' && (
        <div style={{ marginTop: 8, fontSize: 11.5, color: C.dim2 }}>
          CC 榜已配置。
          <Btn kind="ghost" onClick={() => { setCcIdDraft(''); void saveCcId(); }} title="清除后该分区重新隐藏">
            清除配置
          </Btn>
        </div>
        )}
        {/* ★ v4.115.0：时长/封面/出处的诚实口径说明 */}
        <div style={{ fontSize: 11.5, color: C.dim2, marginTop: 8, lineHeight: 1.7 }}>
          ⚠ 本机三榜只统计本机播放流水（点播放才记一笔，封顶 5 万行，删最旧）；电台/CC 榜是第三方公共数据，取不到会明说，不会伪装成空榜。
          <br />
          ★ v4.143.0：标「可播 · CC」的条目来自 Magnatune 官方 JSON API（keyless / CC BY-NC-SA 1.0 / 真实 MP3 直链），点 ▶ 就能播、点 ＋ 能进歌单；免费版整曲每 30 秒有一段口播水印，出处见「↗」。标「元数据」的 Apple 条目没有音频地址，依法不显示播放按钮。古风榜里的中式古典 / World 条目是**近似**替代，不是专名古风曲库。
          <br />
          ⚠ 时长与封面来自数据源字段：源没给就不显示（不写 0:00、不放占位破图）。「↗」是<b>复制出处链接</b>，
          不是外链跳转 —— 本项目没装 opener 插件，WebView 里直接跳会把整个应用导航出去。
        </div>
      </Card>
      </div>

      {/* ── ★ v4.143.0 播放队列 ── */}
      <div id="dk-sec-queue">
        <Card>
          <SectionTitle
            sub="「下一首播放」插队首，「加入队列」排队尾。切歌（手动 / 播完 / 失败跳过）优先消费队首；队列只存曲目 id，删歌自动剔除。"
            right={
              <div style={{ display: 'flex', gap: 6, alignItems: 'center' }}>
                <span className="dk-status">{(store.queue ?? []).length} 首待播</span>
                <Btn kind="ghost" onClick={queueClear} disabled={(store.queue ?? []).length === 0}>
                  清空队列
                </Btn>
              </div>
            }
          >
            播放队列
          </SectionTitle>
          {(store.queue ?? []).length === 0 ? (
            <div style={{ fontSize: 12, color: C.dim2, lineHeight: 1.8 }}>
              队列为空。在歌单每行点「⨁ 队列」排队尾，或点「⤒ 下一首」插到队首。排队后按「下一首」、播完自动接歌都会先播队列里的曲目。
            </div>
          ) : (
            <div className="dk-queue">
              {(store.queue ?? []).map((id, qi) => {
                const t = store.tracks.find((x) => x.id === id);
                return (
                  <div key={`${id}-${qi}`} className={`dk-queue-row ${qi === 0 ? 'is-head' : ''}`}>
                    <span className="dk-queue-idx">{qi + 1}</span>
                    {qi === 0 && <span className="dk-queue-badge">下一首</span>}
                    <span className="dk-queue-name" title={t?.url}>
                      {t?.title ?? '（曲目已删除）'}
                    </span>
                    <Btn
                      kind="plain"
                      onClick={() => {
                        if (t) {
                          queueRemove(qi);
                          void playTrack(t);
                        }
                      }}
                      title="立即播放这一首"
                    >
                      ▶
                    </Btn>
                    <Btn kind="plain" onClick={() => queueMove(qi, -1)} disabled={qi === 0} title="上移一位">
                      ↑
                    </Btn>
                    <Btn
                      kind="plain"
                      onClick={() => queueMove(qi, 1)}
                      disabled={qi === (store.queue ?? []).length - 1}
                      title="下移一位"
                    >
                      ↓
                    </Btn>
                    <Btn kind="plain" onClick={() => queueRemove(qi)} title="移出队列">
                      ×
                    </Btn>
                  </div>
                );
              })}
            </div>
          )}
        </Card>
      </div>

      {/* ── 最近播放（v4.92.0）── */}
      {store.recent.length > 0 && (
        <Card>
          <SectionTitle sub="自动记录，点一下接着听">最近播放</SectionTitle>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {store.recent
              .slice()
              .reverse()
              .map((id) => {
                const t = store.tracks.find((x) => x.id === id);
                if (!t) return null;
                return (
                  <Btn key={id} kind="ghost" onClick={() => playTrack(t)} title={t.url}>
                    {t.fav ? '★ ' : ''}{t.title}
                  </Btn>
                );
              })}
          </div>
        </Card>
      )}

      <Note kind="info">
        歌单元数据（标题 / 来源 / 收藏 / 排序）存进<b>本机业务数据库</b>（与 brickdeck.db 同库，随备份一起走），不再受 localStorage 的 5MB 限制，清浏览器数据也不丢。
        本地音频的字节落在本机 <code>com.brickdeck.app/music/</code> 目录 —— ⚠️ 现有备份只复制 brickdeck.db，<b>字节不在 .db 备份里</b>，换机要带走本地音频请用上面的「导出」。
        音量、播放模式、倍速、进度等设置仍留 localStorage。
      </Note>

      </div>
      </div>

      {/* ── BrickDeck 声场甲板底部播放栏 ── */}
      <div className="dk-player-bar">
        <div className={`dk-pb-cover ${playing ? 'is-playing' : ''}`}>{current ? '♪' : '◈'}</div>
        <div className="dk-pb-meta">
          <div className="dk-pb-title">{current ? current.title : '还没有选中曲目'}</div>
          <div className="dk-pb-sub">
            {current
              ? isLive
                ? '直播流 · 无进度 / 不续播'
                : `${fmtTime(cur)} / ${fmtTime(dur)}`
              : '在列表里点一首，或先添加一个直链'}
          </div>
          {deckSrcLabel && <div className="dk-pb-src" title={deckSrcLabel}>{deckSrcLabel}</div>}
        </div>
        <span className={`dk-pb-status ${playing ? 'is-playing' : ''}`}>
          <i />
          {playing ? '正在播放' : loading ? '载入中' : '待机'}
        </span>
        <div className="dk-pb-transport">
          <button
            className="dk-pb-btn"
            type="button"
            onClick={() => next(false, -1)}
            disabled={store.tracks.length === 0}
            title="上一首（Ctrl+←）"
          >
            ⏮
          </button>
          <button
            className="dk-pb-play"
            type="button"
            onClick={toggle}
            disabled={store.tracks.length === 0}
            title="播放 / 暂停（空格）"
          >
            {playing ? '⏸' : '▶'}
          </button>
          <button
            className="dk-pb-btn"
            type="button"
            onClick={() => next(false, 1)}
            disabled={store.tracks.length === 0}
            title="下一首（Ctrl+→）"
          >
            ⏭
          </button>
        </div>
        {!isLive && (
          <div className="dk-pb-progress">
            <span className="dk-pb-time">{fmtTime(cur)}</span>
            <input
              type="range"
              min={0}
              max={dur || 0}
              step={0.1}
              value={Math.min(cur, dur || 0)}
              disabled={!dur}
              onChange={(e) => seekTo(Number(e.target.value))}
            />
            <span className="dk-pb-time">{fmtTime(dur)}</span>
          </div>
        )}
        <div className="dk-pb-vol">
          <button
            className={`dk-pb-mute ${muted ? 'is-on' : ''}`}
            type="button"
            onClick={() => setMuted((v) => !v)}
            title={muted ? '取消静音（回到原音量）' : '静音（不改音量值）'}
          >
            {muted ? '🔇' : '🔊'}
          </button>
          <input
            type="range"
            min={0}
            max={1}
            step={0.01}
            value={curVol}
            onChange={(e) => setVolume(Number(e.target.value))}
            title={current ? `「${current.title}」的专属音量` : '全局音量'}
          />
          <span className="dk-pb-vol-num">{Math.round(curVol * 100)}%</span>
        </div>
        <button
          className="dk-pb-queue"
          type="button"
          onClick={() => {
            setDeckView('queue');
            scrollDeckTo('queue');
          }}
          title="查看播放队列"
        >
          ≡ 队列 {(store.queue ?? []).length}
        </button>
      </div>

      <audio ref={audioRef} preload="metadata" />
    </div>
  );
}

/** v4.92.0：SQLite 行 → 前端 Track（本地音频 url 为空、kind 标记） */
function rowToTrack(r: Record<string, unknown>): Track {
  const kind =
    r.kind === 'local' || r.kind === 'soma' || r.kind === 'radio'
      ? (r.kind as 'local' | 'soma' | 'radio')
      : 'remote';
  return {
    id: String(r.id),
    title: typeof r.title === 'string' ? r.title : '未命名',
    url: typeof r.url === 'string' ? r.url : '',
    addedAt: typeof r.created_at === 'number' ? r.created_at : Date.now(),
    fav: r.favorite === true || r.favorite === 1,
    channel: typeof r.channel === 'string' && r.channel ? r.channel : undefined,
    kind,
    mime: typeof r.mime === 'string' ? r.mime : undefined,
    live: r.live === true || r.live === 1,
    tags:
      typeof r.tags === 'string' && r.tags
        ? (() => {
            try {
              const a = JSON.parse(r.tags);
              return Array.isArray(a) ? a.map(String) : [];
            } catch {
              return [];
            }
          })()
        : [],
    rating: typeof r.rating === 'number' ? r.rating : 0,
  };
}

/** data:audio/...;base64,XXX → number[]（导入本地音频备份用） */
function dataUrlToBytes(dataUrl: string): number[] {
  const m = dataUrl.match(/^data:[^;]*;base64,(.*)$/s);
  if (!m) return [];
  const bin = atob(m[1]);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return Array.from(out);
}

/** 逗号/空格/换行分隔的标签串 → 去重数组（v4.108.0 M5） */
function parseTagInput(s: string): string[] {
  return Array.from(
    new Set(
      s
        .split(/[,，\s\n]+/)
        .map((t) => t.trim())
        .filter(Boolean),
    ),
  );
}

/** 从 URL 里猜一个能看的名字（取最后一段文件名，去掉查询串与扩展名） */
function deriveTitle(url: string): string {
  try {
    const p = new URL(url).pathname;
    const seg = p.split('/').filter(Boolean).pop() ?? '';
    const name = decodeURIComponent(seg).replace(/\.[a-z0-9]{2,5}$/i, '');
    return name || url.slice(0, 48);
  } catch {
    return url.slice(0, 48);
  }
}
