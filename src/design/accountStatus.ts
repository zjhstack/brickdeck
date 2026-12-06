// 账号状态 → 界面中文名（唯一真源）
//
// ★ 为什么单独抽出来：
//   `accounts.status` 有四态（`active|idle|warn|banned`，见迁移 `0001_core.sql`）。
//   「ROI 分析」与「账本快照」都要把状态说成人话 —— 各自维护一份映射表迟早会漂移
//   （改了一处忘了另一处），那正是本项目反复踩的「同一个概念两个说法」。
//
// ★ 兜底纪律（重要）：
//   查不到状态时**原样显示英文值**，绝不要兜底成「在用」。
//   把不认识的状态显示成健康档，就是本项目的经典缺陷类型
//   「`STATUS[a.status] ?? STATUS.ok`」（v4.44.0 在前端修过同一形状的错误）——
//   界面看起来一切正常，实际是在替一个未知状态打包票。

export const ACCOUNT_STATUS_CN: Record<string, string> = {
  active: '在用',
  idle: '闲置',
  warn: '告警',
  banned: '封禁',
};

/** 状态中文名。未知状态原样返回，**不兜底成「在用」**。 */
export function accountStatusCn(status: string): string {
  return ACCOUNT_STATUS_CN[status] ?? status;
}

/** 是否属于「非在用」——金额类统计一律计入它们，但必须在界面上标注出来。 */
export function isNonActive(status: string): boolean {
  return status !== 'active';
}
