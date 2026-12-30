<div align="center">
  <img src="assets/icon.svg" width="76" height="76" alt="">
  <h1>生图映射 · CPR Image Mapping</h1>
  <p>在 Codex Proxy RS 里调整图片尺寸、质量和背景，按需映射模型。</p>

  [![Release](https://img.shields.io/github/v/release/hqw567/cpr-image-mapping?label=Release)](https://github.com/hqw567/cpr-image-mapping/releases/latest)
  [![CI](https://github.com/hqw567/cpr-image-mapping/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/hqw567/cpr-image-mapping/actions/workflows/ci.yml)
  [![CPR](https://img.shields.io/badge/CPR-3.70.x-5561dd)](https://github.com/zyycn/codex-proxy-rs/releases/tag/v3.70.0)
  [![MIT](https://img.shields.io/badge/license-MIT-16836a)](LICENSE)
</div>

## 通过 GitHub 安装

在 CPR 的 **插件管理 → 安装插件 → GitHub** 中填写仓库名

```text
hqw567/cpr-image-mapping
```

1. 标签留空可查询最新稳定版。选择与运行 CPR 的 Linux 容器匹配的 `.tar.gz`。Intel、AMD 服务器一般选 `x86_64`，ARM64 选 `aarch64`。可在容器里运行 `uname -m` 确认。文件名中的 `unknown` 是编译目标的厂商占位符。
2. 核对插件 ID `hqw567.image-mapping`、版本、平台和 [SHA-256](https://github.com/hqw567/cpr-image-mapping/releases/latest/download/checksums.txt)。CPR 以完整信任运行插件，确认来源可信后安装。
3. 打开 **生图映射 → 设置 → 插件参数**。初次安装默认不改请求。

也可以从 [Releases](https://github.com/hqw567/cpr-image-mapping/releases/latest) 下载对应安装包，直接在 CPR 上传。GitHub 自动生成的 Source code 压缩包仅供阅读和构建源码。

## 先选处理模式

| 需求 | 处理模式 | 操作 |
| --- | --- | --- |
| 只想改尺寸、质量或背景 | 仅参数 | 调整需要的策略。保留原模型，适用模型留空可匹配全部 |
| 只想把模型 A 改成 B | 仅映射 | 在「适用模型」填 A，「映射目标模型」填 B。尺寸、质量、背景沿用客户端请求 |
| 只想给 A 换模型并调整参数 | 同时处理 | 填 A 和 B，再设置参数。直接请求 B 的客户端不受这条规则影响 |

**例子**　只想让 `gpt-image-2` 请求横版 4K，保留原模型、质量和背景。首次安装后，把「尺寸策略」从「保持原样」改为「强制覆盖」并保存即可。默认尺寸为 `3840x2160`，默认适用模型为 `gpt-image-2`。

<details>
<summary>查看 CPR 原生设置截图 · 模型映射与横版 4K 同时生效</summary>

<img src="docs/settings.png" width="576" alt="生图映射设置，处理模式为同时处理，匹配 gpt-image-2，尺寸和质量强制覆盖，背景保持原样">
</details>

## 使用范围

只处理 `POST /v1/images/generations` 和 `POST /v1/images/edits`。支持 JSON 和 multipart 表单。规则对所有 Key 生效。聊天、WebSocket 和 Responses 内嵌生图工具不经过这两条规则。

插件只改请求字段。模型权限和实际生成结果取决于账号、网关与上游。大图、高质量和透明背景可能受模型限制。

[配置与预设](docs/configuration.md) · [构建与发布](CONTRIBUTING.md) · [版本记录](CHANGELOG.md) · [MIT 许可](LICENSE) · [依赖声明](licenses/THIRD_PARTY.txt)
