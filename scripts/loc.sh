#!/usr/bin/env bash
# 统计 src 的 Rust 代码行数，不含单元测试（*_tests.rs、tests.rs 和 #[cfg(test)] 模块）。
# shortcut: 依赖 rustfmt 风格（测试模块顶格、以顶格 } 结尾），且只识别 // 注释；不满足时改用 cargo-warloc（需能编译它的 rustc）。
set -euo pipefail
cd "$(dirname "$0")/../src"

find . -name '*.rs' ! -name '*_tests.rs' ! -name 'tests.rs' -exec cat {} + | awk '
  /^#\[cfg\(test\)\]/ { skip = 1 }
  skip { if (/^}/ || /^[a-z].*;[ \t]*$/) skip = 0; next }
  /^[ \t]*$/    { blank++; next }
  /^[ \t]*\/\// { comment++; next }
  { code++ }
  END { printf "代码: %d\n注释: %d\n空行: %d\n总计: %d\n", code, comment, blank, code + comment + blank }
'
