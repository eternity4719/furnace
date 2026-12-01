#!/usr/bin/env bash
# 打印 CHANGELOG.md 里 `## <版本号> (日期)` 那一节的正文(到下一个 `## ` 为止)。
# 没有这一节或这一节是空的就报错退出。CI 检查和发版取 Release 说明共用,规则只写这一处。
# 用法:changelog-section.sh 0.1.3
set -euo pipefail
ver="${1:?要给版本号}"
notes=$(awk -v v="$ver" '$1 == "##" { if (found) exit; found = ($2 == v); next } found' CHANGELOG.md)
if [ -z "$(tr -d '[:space:]' <<< "$notes")" ]; then
  echo "::error::CHANGELOG.md 里没有 ## $ver 这一节,或者这一节是空的:发版时 Release 页会没有更新说明" >&2
  exit 1
fi
printf '%s\n' "$notes"
