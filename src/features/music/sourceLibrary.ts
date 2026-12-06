// ★ v4.129.0 播放源库 —— 内置电台源的**定义与注册**（从 MusicPlayerPanel 抽出）
//
// ★★ 改这个文件前必读（v4.93.0 扩充时踩到的坑，全都是"不报错"的坑）★★
//   1. **SomaFM 对不存在的频道也返回 200 + audio/mpeg**（实测 `zzzznotexist9999` 一样 200）。
//      也就是说**探活对 SomaFM 并不可信** —— 只靠探活会把不存在的频道当成活源写进来（= 给死链）。
//      正确做法：先以官方频道列表（somafm.com/listen/ 里的 `<!-- Channel: <slug> -->`）
//      确认频道真实存在，再按官方 documented 的直链格式拼 URL。
//      v4.93.0 据此剔除了 3 个假阳性：metaldetector / seveninch / earwaves
//      （正确 slug 分别是 metal / 7soul，earwaves 整个台没有）。
//   2. **节日频道不收**（christmas / xmasinfrisko / xmasrocks / jollysoul / deptstore）：
//      只在圣诞季开播，其余时间是死链。
//   3. **非音乐频道不收**（scanner 警用扫描、sfinsf 口述、specials）：本模块是音乐播放器。
//   4. 边界不变：只播公开音频直链，不破解、不绕过会员、不接入任何商业曲库 API。
//
// ★★ v4.129.0 新增的三条硬规矩（守卫测试会逐条检查）★★
//   5. **每个新源必须在 `SOURCE_STATIONS` 登记电台**（否则分组展示会出现无名分组）。
//   6. **urls 至少 1 条，第 1 条是主用直链，其余是备用直链**：
//      智能换源会**按顺序把没试过的都试一遍**，所以给 2~3 条就多几层容错。
//      只有 1 条也可以（有些电台官方就只公布一个流），失败时按普通错误处理、不乱猜。
//   7. **id 全局唯一**：id 是歌单去重键、失败标记键、换源查找键，三处都靠它。
//
// ★★ v4.129.0 实测修订：SomaFM 的服务器改用官方 .pls 公布的那三台 ★★
//   官方每频道 .pls（https://somafm.com/<slug>.pls）里写的是 **ice6 / ice2 / ice5** 三台，
//   **ice1 根本不在官方列表里**。旧版把 ice1 当主用 —— 实测 ice1 对 curl 最早开始返 403，
//   而 ice6/ice2/ice5 都正常。42 条 SomaFM 源已全部改用官方那三台，换源从"1 次"变成"2 次"。
//
// ★ 为什么把源库从 3500 行的面板里抽出来 ★
//   原来 51 条源直接躺在 MusicPlayerPanel.tsx 里，加一条源要在一个巨型组件中间插行，
//   很难审、也很难保证"新源同时被源库卡片 / 榜单 / 外部客户端导出"三处都接上。
//   抽成独立模块后：**新增播放源 = 在本文件加一行 + 登记电台**，三处出口自动全覆盖。

/**
 * 一个内置播放源。字段与 v4.92.0 首次引入时保持一致（**不要随便改名**）：
 *   id     全局唯一键：歌单去重 / 失败标记 / 智能换源查找都靠它
 *   title  界面显示名
 *   genre  风格标签（用于源库搜索）
 *   station 电台名（源库按此分组；同时必须能在 SOURCE_STATIONS 里查到登记信息）
 *   urls   直链列表。**第 1 条是主用，其余是备用**：
 *          播放失败时按顺序逐个试还没试过的（见 MusicPlayerPanel 的 onError），
 *          所以给 2~3 条就多几层容错；只给 1 条也能用（失败即如实报错，不乱猜地址）。
 */
export interface RadioChannel {
  id: string;
  title: string;
  genre: string;
  /** 电台分组（源库按此分组展示） */
  station: string;
  urls: string[];
}

/**
 * 电台登记信息。**新增源必须在这里登记**——
 * 源库分组标题、说明文案、M3U 导出的分组名都从这里取，
 * 避免"加了一条源但界面不知道它属于谁"。
 */
export interface SourceStation {
  /** 与 RadioChannel.station 对应 */
  id: string;
  /** 界面显示名 */
  name: string;
  /** 一句话说明这个电台是什么性质（公开直链 / 听众赞助 / 商业广播） */
  note: string;
  /** 官方页面（用户可自行核实这条源不是我们编的） */
  homepage: string;
  /** ★ v4.141.0：授权 / 合规状态。只写官方公布页能支撑的那句话，不替对方扩大授权。 */
  license?: string;
  /** 授权或条款依据的官方 URL（没有独立条款页时 = 官方公布页） */
  termsUrl?: string;
  /** 覆盖范围：地域 + 语言 + 是否全球可听 */
  coverage?: string;
  /** 最近一次核实日期 YYYY-MM-DD。没有确切记录就留空，**绝不填一个猜测的日期**。 */
  verifiedAt?: string;
  /** 维护方 / 状态公告渠道 */
  maintainer?: string;
}

/** 电台登记表。新增源时先在这里登记，再在 SOURCE_LIBRARY 里加条目。 */
export const SOURCE_STATIONS: SourceStation[] = [
  {
    id: 'SomaFM',
    name: 'SomaFM',
    note: '美国商业免费、听众赞助的互联网电台，MP3 直链长期稳定。频道列表以官网 somafm.com/listen/ 为准',
    homepage: 'https://somafm.com/listen/',
    license: '官方公布的公开网络直播直链；仅在线收听，本项目不缓存、不转存、不再分发',
    termsUrl: 'https://somafm.com/listen/',
    coverage: '全球 · 英语 · 42 个常驻音乐频道',
    maintainer: 'SomaFM（听众赞助）· 频道增减见 somafm.com/listen/',
  },
  {
    id: 'Radio Paradise',
    name: 'Radio Paradise',
    note: '美国非商业电台的四个混音频道 + Beyond，无广告、听众赞助',
    homepage: 'https://radioparadise.com/',
    license: '官方公布的公开网络直播直链；仅在线收听，不缓存、不再分发',
    termsUrl: 'https://radioparadise.com/listen/',
    coverage: '全球 · 英语 · 5 路混音',
    maintainer: 'Radio Paradise（听众赞助）· 流地址见官网 listen 页',
  },
  {
    id: 'KEXP',
    name: 'KEXP',
    note: '西雅图公共电台 KEXP 90.3 FM 的官方网络直播流',
    homepage: 'https://www.kexp.org/',
    license: '公共广播机构官方公布的网络直播流；仅在线收听',
    termsUrl: 'https://www.kexp.org/',
    coverage: '全球 · 英语 · 单频道',
    maintainer: 'KEXP 90.3 FM（非营利）· kexp.org',
  },
  {
    id: 'Jazz Radio',
    name: 'Jazz Radio',
    note: '瑞士 Infomaniak 承载的公共爵士电台',
    homepage: 'https://www.jazzradio.ch/',
    license: '官方公布的公开网络直播直链；仅在线收听',
    termsUrl: 'https://www.jazzradio.ch/',
    coverage: '全球 · 器乐 / 爵士 · 单频道',
    maintainer: 'Jazz Radio（Infomaniak 承载）· jazzradio.ch',
  },
  {
    id: 'Vintage Radio',
    name: 'Vintage Radio',
    note: '瑞士 Infomaniak 承载的老歌/复古电台',
    homepage: 'https://www.vintageradio.ch/',
    license: '官方公布的公开网络直播直链；仅在线收听',
    termsUrl: 'https://www.vintageradio.ch/',
    coverage: '全球 · 老歌 / 复古 · 单频道',
    maintainer: 'Vintage Radio（Infomaniak 承载）· vintageradio.ch',
  },
  {
    id: 'WFMU',
    name: 'WFMU',
    note: '美国新泽西 WFMU 自由电台（listener-funded）。官网直接公布 .pls 播放列表，地址取自该 .pls',
    homepage: 'https://wfmu.org/',
    license: '自由电台官网公布的 .pls 直链；仅在线收听，不缓存、不再分发',
    termsUrl: 'https://wfmu.org/',
    coverage: '全球 · 英语 · 4 路频道',
    maintainer: 'WFMU（听众赞助）· .pls 见 wfmu.org 首页',
  },
  {
    id: 'Deutschlandfunk',
    name: 'Deutschlandfunk',
    note: '德国公共广播。官网公布的自有直链（每个频道只公布一个流地址）',
    homepage: 'https://www.deutschlandfunk.de/',
    license: '德国公共广播官网公布的自有直播直链；仅在线收听',
    termsUrl: 'https://www.deutschlandfunk.de/',
    coverage: '全球 · 德语 · 2 路频道',
    maintainer: 'Deutschlandfunk / Deutschlandradio · deutschlandfunk.de',
  },
  // ── ★ v4.141.0 新增：SRG SSR 两台（全网复核后唯一同时满足四要件的新源）──────
  //   四要件 = 官方逐条公布 URL + 官方公布码率 + 官方明说 worldwide +
  //            官方明说「可自行把 URL 加进播放器」+ 本轮实测 200 且有字节。
  //   依据页：radioswissclassic.ch/en/reception/internet、radioswissjazz.ch/en/reception/internet
  //   ⚠️ 官方每频道公布 3 条（MP3 128 / aacPlus 192 / aacPlus 96），这里 3 条全收，
  //      是**官方真实多流**不是编的备用；第 1 条 MP3 主用（<audio> 兼容性最好）。
  //   ⚠️ 官方页写明「不提供英语播报」，Classic 为德语播报、Jazz 基本无播报，如实写进 coverage。
  {
    id: 'Radio Swiss Classic',
    name: 'Radio Swiss Classic',
    note: '瑞士 SRG SSR 公共广播的古典频道。官网 reception 页逐条公布 MP3 / aacPlus 直链，并明说可自行添加到播放器、全球可听',
    homepage: 'https://www.radioswissclassic.ch/',
    license: '官方 reception 页公布的自有直播直链，原文允许「add our station yourself using one of the following URLs」；仅在线收听，不缓存、不再分发',
    termsUrl: 'https://radioswissclassic.ch/en/reception/internet',
    coverage: '官方称 worldwide · 德语播报（官方说明不提供英语播报）· 古典 · 1 频道 3 条官方流',
    verifiedAt: '2026-11-13',
    maintainer: 'SRG SSR · radioswissclassic.ch / srgssr.ch（无独立状态页）',
  },
  {
    id: 'Radio Swiss Jazz',
    name: 'Radio Swiss Jazz',
    note: '瑞士 SRG SSR 公共广播的爵士频道。官网 reception 页逐条公布直链，全球可听',
    homepage: 'https://www.radioswissjazz.ch/',
    license: '官方 reception 页公布的自有直播直链，允许自行加入网络播放器；仅在线收听，不缓存、不再分发',
    termsUrl: 'https://www.radioswissjazz.ch/en/reception/internet',
    coverage: '官方称 worldwide · 器乐为主、基本无播报 · 爵士 · 1 频道 3 条官方流',
    verifiedAt: '2026-11-13',
    maintainer: 'SRG SSR · radioswissjazz.ch / srgssr.ch（无独立状态页）',
  },
];

export const SOURCE_LIBRARY: RadioChannel[] = [
  { id: 'groovesalad', title: 'Groove Salad', genre: '氛围 / 慢摇', station: 'SomaFM', urls: ['https://ice6.somafm.com/groovesalad-128-mp3', 'https://ice2.somafm.com/groovesalad-128-mp3', 'https://ice5.somafm.com/groovesalad-128-mp3'] },
  { id: 'dronezone', title: 'Drone Zone', genre: '极简 / 空间', station: 'SomaFM', urls: ['https://ice6.somafm.com/dronezone-128-mp3', 'https://ice2.somafm.com/dronezone-128-mp3', 'https://ice5.somafm.com/dronezone-128-mp3'] },
  { id: 'indiepop', title: 'Indie Pop Rocks!', genre: '独立流行', station: 'SomaFM', urls: ['https://ice6.somafm.com/indiepop-128-mp3', 'https://ice2.somafm.com/indiepop-128-mp3', 'https://ice5.somafm.com/indiepop-128-mp3'] },
  { id: 'secretagent', title: 'Secret Agent', genre: '间谍 / 复古', station: 'SomaFM', urls: ['https://ice6.somafm.com/secretagent-128-mp3', 'https://ice2.somafm.com/secretagent-128-mp3', 'https://ice5.somafm.com/secretagent-128-mp3'] },
  { id: 'lush', title: 'Lush', genre: '慵懒女声', station: 'SomaFM', urls: ['https://ice6.somafm.com/lush-128-mp3', 'https://ice2.somafm.com/lush-128-mp3', 'https://ice5.somafm.com/lush-128-mp3'] },
  { id: 'deepspaceone', title: 'Deep Space One', genre: '深空电子', station: 'SomaFM', urls: ['https://ice6.somafm.com/deepspaceone-128-mp3', 'https://ice2.somafm.com/deepspaceone-128-mp3', 'https://ice5.somafm.com/deepspaceone-128-mp3'] },
  { id: 'beatblender', title: 'Beat Blender', genre: 'Deep House', station: 'SomaFM', urls: ['https://ice6.somafm.com/beatblender-128-mp3', 'https://ice2.somafm.com/beatblender-128-mp3', 'https://ice5.somafm.com/beatblender-128-mp3'] },
  { id: 'defcon', title: 'DEF CON Radio', genre: '极客 / 电子', station: 'SomaFM', urls: ['https://ice6.somafm.com/defcon-128-mp3', 'https://ice2.somafm.com/defcon-128-mp3', 'https://ice5.somafm.com/defcon-128-mp3'] },
  { id: 'seventies', title: 'Left Coast 70s', genre: '70 年代摇滚', station: 'SomaFM', urls: ['https://ice6.somafm.com/seventies-128-mp3', 'https://ice2.somafm.com/seventies-128-mp3', 'https://ice5.somafm.com/seventies-128-mp3'] },
  { id: 'fluid', title: 'Fluid', genre: '器乐嘻哈', station: 'SomaFM', urls: ['https://ice6.somafm.com/fluid-128-mp3', 'https://ice2.somafm.com/fluid-128-mp3', 'https://ice5.somafm.com/fluid-128-mp3'] },
  { id: 'gsclassic', title: 'Groove Salad Classic', genre: '氛围 / 电子', station: 'SomaFM', urls: ['https://ice6.somafm.com/gsclassic-128-mp3', 'https://ice2.somafm.com/gsclassic-128-mp3', 'https://ice5.somafm.com/gsclassic-128-mp3'] },
  { id: 'spacestation', title: 'Space Station Soma', genre: '太空电子', station: 'SomaFM', urls: ['https://ice6.somafm.com/spacestation-128-mp3', 'https://ice2.somafm.com/spacestation-128-mp3', 'https://ice5.somafm.com/spacestation-128-mp3'] },
  { id: 'u80s', title: 'Underground 80s', genre: '80 年代地下', station: 'SomaFM', urls: ['https://ice6.somafm.com/u80s-128-mp3', 'https://ice2.somafm.com/u80s-128-mp3', 'https://ice5.somafm.com/u80s-128-mp3'] },
  { id: 'synphaera', title: 'Synphaera Radio', genre: '氛围 / 电子', station: 'SomaFM', urls: ['https://ice6.somafm.com/synphaera-128-mp3', 'https://ice2.somafm.com/synphaera-128-mp3', 'https://ice5.somafm.com/synphaera-128-mp3'] },
  { id: 'groovesalad2', title: 'Groove Salad 2', genre: '氛围 / 慢摇', station: 'SomaFM', urls: ['https://ice6.somafm.com/groovesalad2-128-mp3', 'https://ice2.somafm.com/groovesalad2-128-mp3', 'https://ice5.somafm.com/groovesalad2-128-mp3'] },
  { id: 'folkfwd', title: 'Folk Forward', genre: '民谣 / 另类', station: 'SomaFM', urls: ['https://ice6.somafm.com/folkfwd-128-mp3', 'https://ice2.somafm.com/folkfwd-128-mp3', 'https://ice5.somafm.com/folkfwd-128-mp3'] },
  { id: 'bootliquor', title: 'Boot Liquor', genre: '美式根源', station: 'SomaFM', urls: ['https://ice6.somafm.com/bootliquor-128-mp3', 'https://ice2.somafm.com/bootliquor-128-mp3', 'https://ice5.somafm.com/bootliquor-128-mp3'] },
  { id: 'thistle', title: 'ThistleRadio', genre: '凯尔特 / 世界', station: 'SomaFM', urls: ['https://ice6.somafm.com/thistle-128-mp3', 'https://ice2.somafm.com/thistle-128-mp3', 'https://ice5.somafm.com/thistle-128-mp3'] },
  { id: 'thetrip', title: 'The Trip', genre: '前卫浩室', station: 'SomaFM', urls: ['https://ice6.somafm.com/thetrip-128-mp3', 'https://ice2.somafm.com/thetrip-128-mp3', 'https://ice5.somafm.com/thetrip-128-mp3'] },
  { id: 'reggae', title: 'Heavyweight Reggae', genre: '雷鬼', station: 'SomaFM', urls: ['https://ice6.somafm.com/reggae-128-mp3', 'https://ice2.somafm.com/reggae-128-mp3', 'https://ice5.somafm.com/reggae-128-mp3'] },
  { id: 'poptron', title: 'PopTron', genre: '电子流行', station: 'SomaFM', urls: ['https://ice6.somafm.com/poptron-128-mp3', 'https://ice2.somafm.com/poptron-128-mp3', 'https://ice5.somafm.com/poptron-128-mp3'] },
  { id: 'darkzone', title: 'The Dark Zone', genre: '暗黑氛围', station: 'SomaFM', urls: ['https://ice6.somafm.com/darkzone-128-mp3', 'https://ice2.somafm.com/darkzone-128-mp3', 'https://ice5.somafm.com/darkzone-128-mp3'] },
  { id: 'bossa', title: 'Bossa Beyond', genre: '巴萨诺瓦 / 世界', station: 'SomaFM', urls: ['https://ice6.somafm.com/bossa-128-mp3', 'https://ice2.somafm.com/bossa-128-mp3', 'https://ice5.somafm.com/bossa-128-mp3'] },
  { id: 'sonicuniverse', title: 'Sonic Universe', genre: '爵士', station: 'SomaFM', urls: ['https://ice6.somafm.com/sonicuniverse-128-mp3', 'https://ice2.somafm.com/sonicuniverse-128-mp3', 'https://ice5.somafm.com/sonicuniverse-128-mp3'] },
  { id: 'suburbsofgoa', title: 'Suburbs of Goa', genre: '世界音乐', station: 'SomaFM', urls: ['https://ice6.somafm.com/suburbsofgoa-128-mp3', 'https://ice2.somafm.com/suburbsofgoa-128-mp3', 'https://ice5.somafm.com/suburbsofgoa-128-mp3'] },
  { id: '7soul', title: 'Seven Inch Soul', genre: '老歌 / 灵魂', station: 'SomaFM', urls: ['https://ice6.somafm.com/7soul-128-mp3', 'https://ice2.somafm.com/7soul-128-mp3', 'https://ice5.somafm.com/7soul-128-mp3'] },
  { id: 'illstreet', title: 'Illinois Street Lounge', genre: '复古 Lounge', station: 'SomaFM', urls: ['https://ice6.somafm.com/illstreet-128-mp3', 'https://ice2.somafm.com/illstreet-128-mp3', 'https://ice5.somafm.com/illstreet-128-mp3'] },
  { id: 'dz2', title: 'Drone Zone 2', genre: '极简 / 空间', station: 'SomaFM', urls: ['https://ice6.somafm.com/dz2-128-mp3', 'https://ice2.somafm.com/dz2-128-mp3', 'https://ice5.somafm.com/dz2-128-mp3'] },
  { id: 'vaporwaves', title: 'Vaporwaves', genre: '蒸汽波', station: 'SomaFM', urls: ['https://ice6.somafm.com/vaporwaves-128-mp3', 'https://ice2.somafm.com/vaporwaves-128-mp3', 'https://ice5.somafm.com/vaporwaves-128-mp3'] },
  { id: 'cliqhop', title: 'cliqhop idm', genre: 'IDM / 电子', station: 'SomaFM', urls: ['https://ice6.somafm.com/cliqhop-128-mp3', 'https://ice2.somafm.com/cliqhop-128-mp3', 'https://ice5.somafm.com/cliqhop-128-mp3'] },
  { id: 'digitalis', title: 'Digitalis', genre: '电子 / 另类', station: 'SomaFM', urls: ['https://ice6.somafm.com/digitalis-128-mp3', 'https://ice2.somafm.com/digitalis-128-mp3', 'https://ice5.somafm.com/digitalis-128-mp3'] },
  { id: 'brfm', title: 'Black Rock FM', genre: '折衷', station: 'SomaFM', urls: ['https://ice6.somafm.com/brfm-128-mp3', 'https://ice2.somafm.com/brfm-128-mp3', 'https://ice5.somafm.com/brfm-128-mp3'] },
  { id: 'missioncontrol', title: 'Mission Control', genre: '太空 / 氛围', station: 'SomaFM', urls: ['https://ice6.somafm.com/missioncontrol-128-mp3', 'https://ice2.somafm.com/missioncontrol-128-mp3', 'https://ice5.somafm.com/missioncontrol-128-mp3'] },
  { id: 'metal', title: 'Metal Detector', genre: '金属', station: 'SomaFM', urls: ['https://ice6.somafm.com/metal-128-mp3', 'https://ice2.somafm.com/metal-128-mp3', 'https://ice5.somafm.com/metal-128-mp3'] },
  { id: 'tikitime', title: 'Tiki Time', genre: 'Tiki / 世界', station: 'SomaFM', urls: ['https://ice6.somafm.com/tikitime-128-mp3', 'https://ice2.somafm.com/tikitime-128-mp3', 'https://ice5.somafm.com/tikitime-128-mp3'] },
  { id: 'dubstep', title: 'Dub Step Beyond', genre: '电子 / 低音', station: 'SomaFM', urls: ['https://ice6.somafm.com/dubstep-128-mp3', 'https://ice2.somafm.com/dubstep-128-mp3', 'https://ice5.somafm.com/dubstep-128-mp3'] },
  { id: 'covers', title: 'Covers', genre: '翻唱 / 折衷', station: 'SomaFM', urls: ['https://ice6.somafm.com/covers-128-mp3', 'https://ice2.somafm.com/covers-128-mp3', 'https://ice5.somafm.com/covers-128-mp3'] },
  { id: 'doomed', title: 'Doomed', genre: '氛围 / 工业', station: 'SomaFM', urls: ['https://ice6.somafm.com/doomed-128-mp3', 'https://ice2.somafm.com/doomed-128-mp3', 'https://ice5.somafm.com/doomed-128-mp3'] },
  { id: 'n5md', title: 'n5MD Radio', genre: '实验 / 厂牌', station: 'SomaFM', urls: ['https://ice6.somafm.com/n5md-128-mp3', 'https://ice2.somafm.com/n5md-128-mp3', 'https://ice5.somafm.com/n5md-128-mp3'] },
  { id: 'insound', title: 'The In-Sound', genre: '流行 / 老歌', station: 'SomaFM', urls: ['https://ice6.somafm.com/insound-128-mp3', 'https://ice2.somafm.com/insound-128-mp3', 'https://ice5.somafm.com/insound-128-mp3'] },
  { id: 'sf1033', title: 'SF 10-33', genre: '氛围 / 城市声', station: 'SomaFM', urls: ['https://ice6.somafm.com/sf1033-128-mp3', 'https://ice2.somafm.com/sf1033-128-mp3', 'https://ice5.somafm.com/sf1033-128-mp3'] },
  // ★ v4.129.0 剔除 'live'（SomaFM Live）：官方说明是 "Special Live Events and rebroadcasts of
  //   past live events" —— 属于**活动/特别节目**类，与早就剔除的 'specials' 同类，
  //   不是常驻音乐频道。官网 51 个频道里，音乐台现在是 42 个。
  { id: 'chillits', title: 'Chillits Radio', genre: '慢摇 / 直播', station: 'SomaFM', urls: ['https://ice6.somafm.com/chillits-128-mp3', 'https://ice2.somafm.com/chillits-128-mp3', 'https://ice5.somafm.com/chillits-128-mp3'] },
  { id: 'rp_main', title: 'Radio Paradise 主频道', genre: '折衷摇滚', station: 'Radio Paradise', urls: ['https://stream.radioparadise.com/mp3-192', 'https://stream.radioparadise.com/aac-128'] },
  { id: 'rp_mellow', title: 'Radio Paradise 舒缓', genre: '舒缓', station: 'Radio Paradise', urls: ['https://stream.radioparadise.com/mellow-192', 'https://stream.radioparadise.com/mellow-128'] },
  { id: 'rp_rock', title: 'Radio Paradise 摇滚', genre: '摇滚', station: 'Radio Paradise', urls: ['https://stream.radioparadise.com/rock-192', 'https://stream.radioparadise.com/rock-128'] },
  { id: 'rp_global', title: 'Radio Paradise 世界', genre: '世界音乐', station: 'Radio Paradise', urls: ['https://stream.radioparadise.com/global-192', 'https://stream.radioparadise.com/global-128'] },
  { id: 'rp_eclectic', title: 'Radio Paradise 折衷', genre: '折衷', station: 'Radio Paradise', urls: ['https://stream.radioparadise.com/eclectic-192', 'https://stream.radioparadise.com/eclectic-128'] },
  { id: 'kexp', title: 'KEXP 西雅图', genre: '独立 / 另类', station: 'KEXP', urls: ['https://kexp-mp3-128.streamguys1.com/kexp128.mp3', 'http://live-aacplus-64.kexp.org/kexp64.aac'] },
  { id: 'jazzradio', title: 'Jazz Radio', genre: '爵士', station: 'Jazz Radio', urls: ['https://jazzradio.ice.infomaniak.ch/jazzradio-high.mp3', 'http://jazzradio.ice.infomaniak.ch/jazzradio-high.mp3'] },
  { id: 'vintageradio', title: 'Vintage Radio', genre: '老歌 / 复古', station: 'Vintage Radio', urls: ['https://vintageradio.ice.infomaniak.ch/vintageradio-high.mp3', 'http://vintageradio.ice.infomaniak.ch/vintageradio-high.mp3'] },

  // ── ★ v4.129.0 新增：WFMU（美国新泽西自由电台）────────────────────
  //   依据：官网首页直接挂出 4 个 .pls 播放列表（文件名分别是
  //   wfmu.pls / wfmu_drummer.pls / wfmu_rock.pls / wfmu_sheena.pls），
  //   下列地址**逐条取自那些 .pls 文件本身**（不是从第三方目录抄的）。
  //   ⚠️ .pls 里写的是 http://，实测 https:// 同样通 —— 这里统一用 https。
  //   ⚠️ 每个频道给了 2 台服务器（stream0 / stream2）—— 换源时真能用上。
  //   ⚠️ Freeform 的 .pls 其实列了 4 条（high.aac 与 128k 各两台），
  //   这里 4 条全收：换源顺序 = 同编码优先（high → 128k），再换服务器。
  { id: 'wfmu_freeform', title: 'WFMU Freeform', genre: '自由 / 实验', station: 'WFMU', urls: ['https://stream0.wfmu.org/freeform-high.aac', 'https://stream2.wfmu.org/freeform-high.aac', 'https://stream0.wfmu.org/freeform-128k', 'https://stream2.wfmu.org/freeform-128k'] },
  { id: 'wfmu_drummer', title: "WFMU's Give the Drummer Radio", genre: '鼓 / 放克', station: 'WFMU', urls: ['https://stream0.wfmu.org/drummer', 'https://stream2.wfmu.org/drummer'] },
  { id: 'wfmu_rocknsoul', title: "WFMU's Rock'n'Soul Radio", genre: '摇滚 / 灵魂', station: 'WFMU', urls: ['https://stream0.wfmu.org/rocknsoul', 'https://stream2.wfmu.org/rocknsoul', 'https://stream0.wfmu.org/rocknsoul-live.mp3'] },
  { id: 'wfmu_sheena', title: "Sheena's Jungle Room on WFMU", genre: '复古 / 爵士', station: 'WFMU', urls: ['https://stream0.wfmu.org/sheena', 'https://stream2.wfmu.org/sheena'] },

  // ── ★ v4.129.0 新增：Deutschlandfunk（德国公共广播）───────────────
  //   依据：各自官网页面上公布的流地址（deutschlandfunk.de / deutschlandfunkkultur.de）。
  //   ⚠️ 德国公共广播**每个频道只公布一个流地址**（官方就没有第二台），
  //   所以 urls 只有一条 —— 失败时如实报错，不编一个"备用地址"凑数。
  { id: 'dlf', title: 'Deutschlandfunk', genre: '新闻 / 综合', station: 'Deutschlandfunk', urls: ['https://st01.sslstream.dlf.de/dlf/01/128/mp3/stream.mp3'] },
  { id: 'dlf_kultur', title: 'Deutschlandfunk Kultur', genre: '古典 / 文化', station: 'Deutschlandfunk', urls: ['https://st02.sslstream.dlf.de/dlf/02/128/mp3/stream.mp3'] },

  // ── ★ v4.141.0 新增：Radio Swiss Classic / Radio Swiss Jazz（SRG SSR）────
  //   依据：官方 reception 页逐条公布的 3 条流（MP3 128 / aacPlus 192 / aacPlus 96）。
  //   不是从第三方目录抄的，也没编备用地址；第 1 条 MP3 主用（<audio> 兼容性最好）。
  //   ⚠️ 官方公布页里 MP3 那路是 https、aacPlus 两路是 http —— 这里**照官方原样**写，
  //      不擅自改协议（改了就不是「官方公布的地址」了）。主用第 1 条 https MP3。
  //      2026-11-13 GET 实测：rsc_de/mp3/128(https)、rsc_de/aac/192(http)、
  //      rsj/mp3/128(https)、rsj/aac/96(http) 均 200 且 size_download>0。
  //   ⚠️ 中国大陆可达性未实测：本轮调研环境非大陆出口，不臆断；听不了按普通错误处理。
  { id: 'rsc_classic', title: 'Radio Swiss Classic', genre: '古典 / 器乐', station: 'Radio Swiss Classic', urls: ['https://stream.srg-ssr.ch/srgssr/rsc_de/mp3/128', 'http://stream.srg-ssr.ch/srgssr/rsc_de/aac/192', 'http://stream.srg-ssr.ch/srgssr/rsc_de/aac/96'] },
  { id: 'rsc_jazz', title: 'Radio Swiss Jazz', genre: '爵士 / 器乐', station: 'Radio Swiss Jazz', urls: ['https://stream.srg-ssr.ch/srgssr/rsj/mp3/128', 'http://stream.srg-ssr.ch/srgssr/rsj/aac/192', 'http://stream.srg-ssr.ch/srgssr/rsj/aac/96'] },
];

/** 电台登记表 → id 映射（构造时建一次，运行时 O(1) 查） */
export const SOURCE_STATION_MAP: Record<string, SourceStation> = Object.fromEntries(
  SOURCE_STATIONS.map((s) => [s.id, s]),
);

/** 按 id 找一条源。找不到返回 undefined（**不抛异常**——调用方要区分"没有这条"和"出错了"） */
export function findChannel(id: string): RadioChannel | undefined {
  return SOURCE_LIBRARY.find((c) => c.id === id);
}

/** 取某条源所属电台的登记信息。没登记过返回 undefined（界面据此说"未登记"而不是瞎编） */
export function stationOf(ch: RadioChannel): SourceStation | undefined {
  return SOURCE_STATION_MAP[ch.station];
}

/**
 * 生成标准 M3U 播放列表 —— **这是"把新源统一交给外部播放软件/客户端"的载体**。
 *
 * 为什么用 M3U 而不是自定义 JSON：
 *   M3U 是事实上通行的播放列表标准，VLC / AIMP / PotPlayer / foobar2000 / Winamp /
 *   MediaMonkey 等播放器与客户端都原生支持"打开 .m3u 就播"。
 *   导出的 URL 与内置播放器用的是**同一条已核实直链**，主备顺序也一致，
 *   所以同一个源在 BrickDeck 里和在外部客户端里行为相同（同一个流、同样容错）。
 *
 * 备用直链写成 `#` 注释行：M3U 规范里 `#` 开头是注释，主流播放器会忽略它，
 *   但文件里留着这份信息，用户/脚本仍能直接看到第二路地址。
 */
export function buildM3U(channels: RadioChannel[] = SOURCE_LIBRARY): string {
  const lines: string[] = ['#EXTM3U'];
  for (const ch of channels) {
    const st = SOURCE_STATION_MAP[ch.station];
    if (st) lines.push(`#EXTGRP:${st.name}`);
    lines.push(`#EXTINF:-1,${ch.title} - ${ch.genre}`);
    lines.push(ch.urls[0]);
    // 其余直链写成 `#` 注释行：M3U 规范里 `#` 开头是注释，主流播放器会忽略它，
    // 但文件里留着这份信息，用户/脚本仍能直接看到备用地址（换源时手上有货）。
    for (const alt of ch.urls.slice(1)) lines.push(`#备用直链 ${alt}`);
  }
  return lines.join('\n') + '\n';
}

/**
 * 支持导入 M3U 播放列表的外部播放软件 / 客户端清单。
 *
 * ⚠️ 边界说明（必须写清楚，否则会有人以为我们能代为启动这些软件）：
 *   本项目**只导出播放列表文件**，**不代为启动任何外部软件**（不抢焦点、不碰游戏进程、
 *   不做进程注入）。用户在哪个客户端里打开、用不用，由用户自己决定。
 *   这也和项目既有做法一致 —— 榜单「出处」按钮同样是"复制链接"而不是替你跳浏览器。
 */
export const EXTERNAL_CLIENTS: { name: string }[] = [
  { name: 'VLC media player' },
  { name: 'AIMP' },
  { name: 'PotPlayer' },
  { name: 'foobar2000' },
  { name: 'Winamp' },
  { name: 'MediaMonkey' },
];

/**
 * 源库视图模式：
 *   group 按电台分组（默认）—— 同一家的台放一起，几十条也不看花眼
 *   flat  全部平铺 —— 一屏看完所有源，适合"我就想翻"
 */
export type SourceView = 'group' | 'flat';

/* ═══════════════════════════════════════════════════════════════
   ★ v4.130.0（A7 批量 / M9 订阅）：源库交互的纯函数层
   ═══════════════════════════════════════════════════════════════

   为什么放在源库模块而不是组件里：
     ① 过滤/订阅/批量导出都是「数据」逻辑，与渲染无关，抽出来才能被契约测试直接跑；
     ② 分组视图、平铺视图、批量条、M3U 导出四处都要用同一份结果，
        各写一遍必然出现「搜得到但导不出 / 选了却没导出」这类静默不一致；
     ③ 订阅来自 settings 表（用户可手改、可能被写坏），反序列化必须在一个地方容错。

   ⚠️ 全部为纯函数：不触网、不读写本地存储、不启动外部进程。
   ═══════════════════════════════════════════════════════════════ */

/** 订阅条数上限。脏数据里塞几万个 id 也不能把界面拖死。 */
export const MAX_SUBS = 200;

/**
 * 解析 settings 表里的订阅 JSON。
 *
 * 容错范围：null / 空串 / 非法 JSON / 不是数组 / 数组里混进对象或数字 /
 * 指向已被删掉的源 id / 重复 id / 超长数组 —— 一律得到干净的 id 数组，不抛异常。
 * 「宁可少显示几个订阅，也不能因为一行脏数据让整个音乐页白屏」。
 */
export function parseSubs(
  raw: string | null | undefined,
  channels: readonly RadioChannel[] = SOURCE_LIBRARY,
): string[] {
  if (!raw || !raw.trim()) return [];
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(parsed)) return [];
  const valid = new Set(channels.map((c) => c.id));
  const out: string[] = [];
  for (const item of parsed) {
    if (typeof item !== 'string') continue;
    const id = item.trim();
    if (!id || !valid.has(id) || out.includes(id)) continue;
    out.push(id);
    if (out.length >= MAX_SUBS) break;
  }
  return out;
}

/** 序列化订阅集合。顺序按源库定义顺序固定 —— 避免每次写入都产生无意义的 diff。 */
export function serializeSubs(ids: Iterable<string>, channels: readonly RadioChannel[] = SOURCE_LIBRARY): string {
  const set = new Set(ids);
  return JSON.stringify(channels.filter((c) => set.has(c.id)).map((c) => c.id));
}

/** 从 genre（形如「氛围 / 慢摇」）拆出可筛选的风格标签。 */
export function genreTags(ch: RadioChannel): string[] {
  return ch.genre
    .split(/[\/／、,，]/)
    .map((s) => s.trim())
    .filter(Boolean);
}

/**
 * 源库统一筛选。视图、批量条、导出全部吃这一份结果。
 *
 * query 用 includes 而不是 RegExp —— 用户搜 `(` 之类的字符不能把界面搞崩。
 * station 精确匹配登记名；subscribedOnly 打开时只看已订阅。
 */
export function filterChannels(
  channels: readonly RadioChannel[],
  opts: {
    query?: string;
    station?: string;
    subscribedOnly?: boolean;
    subs?: Iterable<string>;
  } = {},
): RadioChannel[] {
  const q = (opts.query ?? '').trim().toLowerCase();
  const station = (opts.station ?? '').trim();
  const subSet = opts.subscribedOnly ? new Set(opts.subs ?? []) : null;
  return channels.filter((c) => {
    if (station && c.station !== station) return false;
    if (subSet && !subSet.has(c.id)) return false;
    if (!q) return true;
    return (
      c.title.toLowerCase().includes(q) ||
      c.genre.toLowerCase().includes(q) ||
      c.id.toLowerCase().includes(q) ||
      c.station.toLowerCase().includes(q) ||
      genreTags(c).some((g) => g.toLowerCase().includes(q))
    );
  });
}

/**
 * 按 id 取源，顺序按传入的 id 顺序、并去掉不存在的 id。
 * 批量操作的「选了什么」必须以真实存在的源为准，不能把脏 id 带进导出文件。
 */
export function channelsByIds(
  ids: Iterable<string>,
  channels: readonly RadioChannel[] = SOURCE_LIBRARY,
): RadioChannel[] {
  const map = new Map(channels.map((c) => [c.id, c]));
  const out: RadioChannel[] = [];
  const seen = new Set<string>();
  for (const id of ids) {
    const c = map.get(id);
    if (!c || seen.has(c.id)) continue;
    seen.add(c.id);
    out.push(c);
  }
  return out;
}

/** 批量复制直链：每行一条主用 URL，不带注释（贴进任意播放器即可用）。 */
export function buildDirectUrls(channels: readonly RadioChannel[]): string {
  return channels.map((c) => c.urls[0]).filter(Boolean).join('\n');
}
