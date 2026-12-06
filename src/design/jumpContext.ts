// 一次性「跨页签上下文」通道
//
// ★ 为什么需要：
//   打卡做完，结果卡会告诉你「3 项折不出钱：汇率台账里还没有「DNF 点券」的汇率」，
//   旁边一个「去补汇率」按钮。点它要跳到汇率台账页，可原有的跳转只有 `onGo('rate')` ——
//   只传一个页签 key，目标面板根本不知道用户想补的是哪一款游戏 / 哪个币种 / 多少量。
//   `RateLedger` 现在的币种默认值取的是**该游戏的基准通货**（base_currency），
//   而用户要补的是**产出解析出来的币种**，两者常常不是同一个东西 ——
//   照旧逻辑跳过去，会静默录进一笔错汇率，界面一个字都不提示。
//
// ★ 为什么是「模块级内存变量」而不是别的地方：
//     · 不落 localStorage：那是跨会话的界面偏好，而这个便签只活到这一次跳转。
//       localStorage 会残留 —— 下周打开软件还给你"预填"一个上周的币种，那才是 bug。
//     · 不落数据库：界面上下文不是业务数据，不能进备份 / 导出。
//     · 不用 Context：要套 Provider、挂到路由层，为一个一次性按钮加重整棵组件树的依赖不划算。
//   模块级变量天生就是"贴一张便签、用完撕掉"的语义。
//
// ★ 字段名为什么是 snake_case：
//   贴进来的这份数据是从后端 `RateMissing` 原样带过来的（Tauri v2 的出参不做 camelCase 转换，
//   已有 `day_revenue_cents` / `rate_missing` 佐证）。照抄它的拼写，
//   免得在本文件里再造一个"前端自己的命名口径" —— 两处拼写漂移正是本项目最贵的缺陷来源。
//
// ★ 为什么 take 即清：
//   取走就清空。否则面板第二次渲染、或用户来回切页签回来时会再读一次，
//   把「一次性跳转上下文」变成「常态预填」。
//
// ★ ★ v4.55.0 的坑：StrictMode 下 effect 会跑两次（挂载 → 卸载 → 再挂载）。
//   在 effect 里 take 的话，第一次跑就把便签撕了、第二次拿到 null ⇒ **预填静默消失**。
//   所以消费方要用「懒初始化 ref」而不是在 effect 里 take（见 `RateLedger`）。
//   生产构建里 StrictMode 并不双跑 effect，但 `tauri dev` 会 ——
//   不能让一个功能只在 prod 侥幸成立、dev 里无声失效。

export type JumpRateContext = {
  /// 缺汇率的是哪一款游戏。**必须拿它跟顶栏选中的 game_id 比对**，
  /// 不一致就**不许预填**（填错币种会污染整张汇率台账，比不填更糟）
  game_id: number;
  /// 缺的是哪个币种（产出解析出来的，不是游戏的基准通货）
  currency_code: string;
  /// 币种中文名；产出解析时没查到就是 null
  currency_name: string | null;
  /// 缺汇率的是多少量。给一个"就差这一笔"的起点，不替用户拍板
  qty: number;
  /// 从哪儿跳过来的（排障用，不参与界面）
  from: string;
};

let pending: JumpRateContext | null = null;

/** 贴便签。重复贴以最后一次为准 */
export function setJumpRateContext(c: JumpRateContext): void {
  pending = c;
}

/** 取走并撕掉。拿不到就是没有 —— 调用方必须能接受 null */
export function takeJumpRateContext(): JumpRateContext | null {
  const c = pending;
  pending = null;
  return c;
}
