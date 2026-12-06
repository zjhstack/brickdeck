#!/usr/bin/env bash
# BrickDeck 分区红线扫描
# 用法: bash scripts/redline_check.sh
# 命中任何模式即退出码 1
#
# 分区规则（scripts/redline_zones.conf）:
#   STRICT = GLOBAL 规则 + 输入模拟禁止   （网游模块 / 共享模块）
#   GLOBAL = 全 Zone 禁止                  （含单机模块）

set -uo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
GLOBAL_PAT="$ROOT/scripts/redline_patterns_global.txt"
STRICT_PAT="$ROOT/scripts/redline_patterns_strict.txt"
ZONE_CONF="$ROOT/scripts/redline_zones.conf"
FAILED=0

scan_patterns() {
  # $1 = 规则文件  $2.. = 目标目录
  local patfile="$1"; shift
  while IFS= read -r line; do
    [[ -z "$line" || "$line" =~ ^[[:space:]]*# ]] && continue
    [[ "$line" =~ ^[[:space:]]*## ]] && continue

    for dir in "$@"; do
      [[ -d "$ROOT/$dir" ]] || continue
      local hits
      hits=$(grep -rInE "$line" \
        --include='*.rs' --include='*.ts' --include='*.tsx' --include='*.py' \
        --include='*.sql' --include='*.json' --include='*.toml' \
        "$ROOT/$dir" 2>/dev/null)
      # 排除「注释中的自指说明」：本行以 // 或 # 开头且含「不得/禁止/不允许」等否定表述
      hits=$(echo "$hits" | grep -vE '^[^:]+:[0-9]+:[[:space:]]*(//|#|\*).{0,200}(不得|禁止|不允许|不得出现|严禁)')
      if [[ -n "$hits" ]]; then
        echo ""
        echo "[FAIL][$dir] 命中: $line"
        echo "$hits" | head -3
        FAILED=1
      fi
    done
  done < "$patfile"
}

echo "=========================================="
echo " BrickDeck 分区红线扫描"
echo "=========================================="

# 按分区配置扫描
while IFS='|' read -r dir ruleset; do
  [[ -z "$dir" || "$dir" =~ ^# ]] && continue
  dir="$(echo "$dir" | xargs)"
  ruleset="$(echo "$ruleset" | xargs)"
  echo ""
  echo "── [$dir] 规则集: $ruleset"
  scan_patterns "$GLOBAL_PAT" "$dir"
  if [[ "$ruleset" == "STRICT" ]]; then
    scan_patterns "$STRICT_PAT" "$dir"
  fi
done < "$ZONE_CONF"

echo ""
echo "=========================================="
echo " 附加检查"
echo "=========================================="

echo ""
echo "── 凭证字段检查"
if grep -rInE '(password|token|cookie|session_key|auth_key)[[:space:]]+(TEXT|VARCHAR|INTEGER|BLOB)' \
   "$ROOT/src-shared/data/migrations" "$ROOT/src-tauri/src/data/migrations" 2>/dev/null; then
  echo "[FAIL] 出现凭证类字段"; FAILED=1
else
  echo "[OK] 无凭证类字段"
fi

echo ""
echo "── 标定包 / 脚本动作字段检查"
if grep -rInE '"(click|key|send|macro|press|input|action)"[[:space:]]*:' "$ROOT/adapters" 2>/dev/null; then
  echo "[FAIL] 适配器含动作字段"; FAILED=1
else
  echo "[OK] 标定包无动作字段"
fi

echo ""
echo "── 单机脚本 tier 字段检查"
if [[ -d "$ROOT/src-offline" ]]; then
  no_tier=$(grep -rIL '"tier"' --include='*.json' "$ROOT/src-offline" 2>/dev/null | head -3)
  if [[ -n "$no_tier" ]]; then
    echo "[WARN] 以下脚本文件缺少 tier 字段（上架市场前必须补齐）:"
    echo "$no_tier"
  else
    echo "[OK] 脚本 tier 字段检查通过（或无脚本文件）"
  fi
fi

echo ""
echo "── IPC 命令纯净性检查（网游侧不得有输入类命令）"
if grep -rInE '(send_input|send_key|send_mouse|click_at|press_key|move_mouse|auto_click)' \
   "$ROOT/src-tauri/src/ipc" "$ROOT/src-online" 2>/dev/null; then
  echo "[FAIL] 网游侧 IPC 出现输入类命令"; FAILED=1
else
  echo "[OK] 网游侧 IPC 无输入类命令"
fi

echo ""
echo "=========================================="
if [[ $FAILED -eq 0 ]]; then
  echo "✅ 分区红线扫描全部通过"
else
  echo "❌ 红线扫描失败，禁止合入"
fi
echo "=========================================="
exit $FAILED
