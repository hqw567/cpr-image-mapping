#!/usr/bin/env bash
# 从仓库根目录运行。需要 Rust、两个 Linux GNU target、Zig、jq 和 cpr-plugin。
set -euo pipefail

version=$(jq -er '.version' plugin.json)
name=$(jq -er '.publisher + "." + .name' plugin.json)
cargo metadata --format-version 1 --locked --no-deps |
  jq -e --arg version "$version" '.packages[0].version == $version and .packages[0].license == "MIT"' >/dev/null

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$PWD/scripts/zig-cc.sh"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER="$PWD/scripts/zig-cc.sh"
export RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$PWD=/src"

for arch in x86_64 aarch64; do
  triple="$arch-unknown-linux-gnu"
  export CPR_ARCH="$arch"
  cargo build --locked --release --target "$triple"
  binary="${CARGO_TARGET_DIR:-target}/$triple/release/cpr-image-mapping"
  cpr-plugin package --manifest plugin.json --binary "$binary" --target "$triple" --output-dir "$out"
  bundle="$name-$version-$triple.tar.gz"
  tar xOf "$out/$bundle" plugin.json | jq -e --arg version "$version" --arg arch "$arch" '
    .version == $version and .package.protocolVersion == 9
    and .package.target == {"os":"linux","architecture":$arch}
    and .license == "MIT" and .contributes.middleware.version == 7' >/dev/null
  tar xOf "$out/$bundle" bin/cpr-image-mapping | cmp "$binary" -
done

(
  cd "$out"
  sha256sum --check ./*.sha256
  sha256sum ./*.tar.gz | sed 's|  \./|  |' > checksums.txt
  sha256sum --check checksums.txt
)
mkdir -p dist
cp "$out/"* dist/
