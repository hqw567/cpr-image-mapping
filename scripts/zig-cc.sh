#!/usr/bin/env bash
# Rust 的 GNU 链接参数中有两项不适用于 Zig 的 LLD。
set -euo pipefail

args=()
for arg in "$@"; do
  case "$arg" in
    -Wl,--fix-cortex-a53-843419|-Wl,-O1) ;;
    *) args+=("$arg") ;;
  esac
done
exec zig cc -target "$CPR_ARCH-linux-gnu.2.31" -Wno-unused-command-line-argument "${args[@]}"
