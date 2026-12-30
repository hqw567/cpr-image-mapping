# 开发与发布

## 本地检查

使用仓库 `rust-toolchain.toml` 指定的 Rust 和已提交的 `Cargo.lock`。SDK 与打包工具均固定到 [CPR v3.70.0](https://github.com/zyycn/codex-proxy-rs/tree/e110812fe1b6726459ce709ec11e7cb4f59c9643) 的源码提交。

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
shellcheck scripts/*.sh
```

修改设置时同步检查 `plugin.json`、`src/model.rs`、`presets/` 和配置文档。新增依赖时更新第三方许可。报告问题请附 CPR 版本、系统架构、请求路径、处理模式与脱敏后的配置，不要附带密钥、Cookie、原始图片或生产日志。

## 打包

在 Linux x86_64 上准备 Bash、jq、GNU tar、Zig 0.15.2 和 Rust。确保 `zig` 和 `cpr-plugin` 在 PATH 中。

```bash
rustup target add aarch64-unknown-linux-gnu
cargo install --locked --git https://github.com/zyycn/codex-proxy-rs.git \
  --rev e110812fe1b6726459ce709ec11e7cb4f59c9643 codex-proxy-plugin-cli
scripts/package.sh
(cd dist && sha256sum --check checksums.txt)
```

打包脚本交叉编译两个 Linux GNU 目标，使用 glibc 2.31 作为链接基线。安装包内含程序、清单、图标及许可文件。使用独立 CPR 实例和模拟上游检查安装、切换模式、保存设置、JSON 生成和 multipart 编辑，再核对未匹配模型、图片文件和未修改参数。

## 维护者发布

1. 同步更新 `Cargo.toml`、`Cargo.lock` 和 `plugin.json` 的版本、`CHANGELOG.md` 与 `release/notes.md`。
2. 确认主分支检查通过，在已验证的提交上创建并推送对应的 `vX.Y.Z` 标签。已公开的版本使用新标签升级，避免替换同版本的二进制文件。
3. 使用 `gh workflow run ci.yml --ref vX.Y.Z` 触发该标签的正式发布。工作流在两个架构上测试，按标签检查版本，构建并校验安装包，最后发布稳定版。普通推送和拉取请求只运行检查。
4. 用 `gh release view vX.Y.Z` 核对附件，从 GitHub 下载并校验摘要，在 CPR 里用空标签查询并验证安装。不要在生产环境试跑未经验证的插件。
