# Turnraft

按项目查看和迁移编程助手的本地会话，统计 Token 用量，切换或恢复原生 API 配置。桌面版和命令行共用 Rust 迁移核心，当前主要验证 macOS。

![Turnraft 项目视图，示例会话来自隔离目录](docs/project-overview.png)

上图展示 Turnraft 前端，使用临时目录里的虚构对话，通过命令行读取。未使用个人会话。

## 工作区与项目

在「项目」里点击文件夹即可展开或收起会话，可以同时展开多个项目。点击会话在右侧查看原文。每个项目先显示最近 8 条，点击「显示更多会话」继续浏览。按 ⌘ K 搜索会话标题、标识或项目路径。点击左栏「全部 Agent」选择来源，再点「全部项目」。项目列表和数量只统计所选 Agent 下符合当前搜索的会话。切换 Agent 时自动清空原来的项目筛选。选「全部 Agent」可跨来源查看同一项目。工作区取项目目录的直接上级，点工作区可查看下属项目。相同名称的目录按完整路径区分。列表只包含已发现会话的目录，不扫描或复制项目源文件。

![使用虚构会话演示工作区、项目和会话数量](docs/projects.png)

## 支持范围

| 工具 | 命令行标识 | 读取 | 写入 | 使用说明 |
| --- | --- | --- | --- | --- |
| Claude Code | `claude` | ✓ | ✓ | `claude --resume UUID` |
| Codex | `codex` | ✓ | ✓ | `codex resume UUID` |
| Qoder CLI | `qoder-cli` | ✓ | ✓ | 读取新旧 JSONL，按当前格式写入。使用 `qodercli --resume UUID` |
| New Qoder | `new-qoder` | ✓ | 实验性 | 直接写入本地桌面数据库。重新打开对应项目查看 |
| OpenCode | `opencode` | ✓ | 实验性 | 仅 SQLite 版本。使用 `opencode --session ID`，必要时重新选择模型 |
| TRAE | `trae` | 工作区缓存 | — | 仅识别本机工作区缓存中已完成的文字，可能缺少部分消息和会话 |
| Cursor | `cursor` | 本地记录 | — | 读取主对话 JSONL。无法唯一匹配项目路径时仅可预览 |

已识别的工具不一定能作为目标。目标应用需先完成本地初始化。TRAE 和 Cursor 暂无可靠的写入方式。New Qoder 与 Qoder CLI 分别使用独立的存储，迁移不经过中转应用或页面导入。

## 迁移整个项目的会话

1. 在「项目」里选择 Agent 和文件夹，点击会话右上角「批量迁移」，也可以使用文件夹右侧的批量按钮。
2. [勾选会话](docs/batch.png)。列表包含当前 Agent 范围内该项目的全部会话。搜索时只预选命中的会话，点「全选」可以包含同一项目中其余会话。点击会话查看原文，再点「批量迁移」可继续之前的选择。
3. 点击「迁移项目」或「迁移所选」，再[选择目标 Agent](docs/project-migrate.png)。确认前核对副本数、跳过的内容和无法迁移的会话。来源已是目标 Agent 的会话自动排除。
4. 每次只写入一条会话并单独校验，原目录和原文件保留。失败不会回滚成功的副本。关闭结果窗口后，仅勾选本次失败项，方便重试。重新发起整批迁移不会自动识别之前的副本。

## 迁移单条会话

![按来源和项目筛选单条会话](docs/preview.png)

1. 在左栏展开项目，点击要迁移的会话。
2. 在右栏核对项目、消息正文和将跳过的内容。只有通过预检的目标才可选。
3. 点击右下角「迁移」，在弹窗中选择目标应用。只有一个可用目标时会自动选中。
4. 核对[目标和跳过项](docs/confirm.png)，点击「创建副本」。完成后可在 Turnraft 查看副本，或在原项目目录运行恢复命令。New Qoder 副本请在桌面应用中查看。

每次确认都使用新 ID，源会话不变。重复迁移会生成独立副本，不持续同步。**向 New Qoder 或 OpenCode 写入前，请先退出目标应用并备份它的本地数据库。** 两者都使用本地内部格式，客户端升级可能改变兼容性。

## Token 用量

![隔离环境中的合成 Token 数据](docs/usage.png)

进入「用量」，按 Agent 和项目筛选。时间范围按本机时区计算，可选今天、近 7 天、近 30 天或全部。图表按天或月汇总，指向色柱可看明细。表格支持按模型、来源 Agent、项目或日期分组。点刷新可重新读取日志。命令行运行 `turnraft usage --json` 可取得按天、Agent、完整项目路径和模型汇总的记录。

- Codex 按累计量的差值统计，输入扣除缓存读取，输出已包含推理。Claude Code 和 Qoder CLI 合并重复的消息记录。Qoder CLI 按当前自定义供应商的协议判断输入是否包含缓存。
- OpenCode 从 SQLite 消息中读取用量。New Qoder 仅统计本地明确记录的每轮总量，计入「未细分」。TRAE 和 Cursor 暂无可靠的用量来源。
- 合计为输入、输出、缓存读写和未细分之和。缓存命中率为缓存读取除以输入与缓存读写之和。未细分的记录不参与命中率计算。迁移生成的副本不带原始用量。
- 结果只覆盖本机可读、带计数的日志。删除、截断、未落盘的记录及部分子会话可能缺失。请以服务商的账单为准。截图中的数字、会话和 API 配置均为隔离目录中的测试数据。

## 预估费用与静态价表

「用量」显示筛选范围内的美元估算，图表悬浮提示和各维度明细同步更新。「模型价表」支持按厂商切换和按模型标识搜索。单价来自 [OpenAI](https://developers.openai.com/api/docs/pricing.md)、[Anthropic](https://platform.claude.com/docs/en/about-claude/pricing.md)、[Google](https://ai.google.dev/gemini-api/docs/pricing) 和 [DeepSeek](https://api-docs.deepseek.com/quick_start/pricing/)。部分较早的 Codex 型号使用各自的官方模型页面，具体来源保存在[静态价表](pricing.json)。

![按厂商和模型查看公开价格](docs/prices.png)

- 采用 2026-12-19 核对的标准文本 API 单价，单位为美元 / 百万 Token。价表随应用编译，运行时离线计算。所有历史记录统一套用这份快照。订阅额度、代理加价、批量或优先处理、区域折扣、工具调用和缓存存储费用均未计入。
- 逐条计算普通输入、输出、缓存读取和写入，再汇总。长上下文按每次记录的输入总量（含缓存）选档。Claude 明确标注的 1 小时缓存按长时写入价计算，未指定时长按短时写入价估算。DeepSeek 高峰按 UTC 周一至周五 01–04 时和 06–10 时计算，未校正中国法定节假日。
- 未知模型、未细分的 Token、缺少单价的类别单独标为「未计价」。星号表示该行只汇总了可计价部分。没有可用单价时，JSON 中的 `cost_usd` 为 `null`。可通过 `unpriced_tokens` 核对缺失量。
- `turnraft prices` 输出静态价表，`turnraft usage --json` 输出总费用、分组明细和所用价表。金额用于比较用量，请以服务商实际结算为准。

## API 配置

![隔离环境中的原生配置切换](docs/api.png)

1. 在「API 配置」选择 Agent，点击「添加供应商」。从[内置预设](docs/providers.png)选择地址和协议，或手动配置自定义服务。各 Agent 仅展示适用选项。使用本地预设前请先启动对应服务。
2. 在[编辑窗口](docs/provider-editor.png)填写名称、密钥和默认模型。可选填备注。Codex 可选推理强度，Claude Code 可映射 Haiku、Sonnet 和 Opus，Qoder CLI 和 OpenCode 可添加多个模型。
3. 可手动输入模型，也可点击「获取模型」。此操作会使用密钥向填写的服务发送一次模型列表请求，不发送会话内容，不请求推理，不跟随重定向。支持 HTTPS 和本机回环 HTTP。如接口不提供模型列表，可手动填写。
4. 「保存」只更新 Turnraft 本地记录。「保存并切换」会先保存，再展示写入预览。取消预览会保留已保存的供应商。修改使用中的配置后，点「应用更改」才会写入客户端。
5. 切换前检查地址、模型、原生文件和备份位置。确认后重启客户端并核对实际模型。项目配置、环境变量或登录状态可能影响生效结果。
6. 直接搜索、编辑或复制供应商。拖动左侧手柄排序，也可以聚焦手柄后按上下方向键。地址未变时，编辑和复制可留空复用密钥，换地址后必须重新输入。使用中的配置须先切换或恢复才能删除。
7. 点击「恢复原配置」回到首次切换前的文件内容。原来没有文件时，恢复会移除由 Turnraft 新建的文件。可在不同配置间连续切换，最初的备份会保留到恢复完成。

| Agent | 默认写入位置 | 写入内容 |
| --- | --- | --- |
| Codex | `~/.codex/config.toml` | Responses 供应商、模型与 Bearer 密钥，保留 `auth.json` |
| Claude Code | `~/.claude/settings.json` | 模型、Base URL、API Key 或 Bearer Token |
| Qoder CLI | `~/.qoder/settings.json` | 自定义供应商与默认模型，使用前可能需要登录 |
| OpenCode | `~/.config/opencode/opencode.json` | OpenAI 兼容或 Anthropic 供应商与默认模型 |

OpenCode 遵循 `OPENCODE_CONFIG`、`XDG_CONFIG_HOME`。目前只改写标准 JSON 或 TOML。含注释的 JSONC、符号链接、已有同名 `turnraft` 供应商、文件冲突会阻止写入。New Qoder、TRAE 和 Cursor 尚未接入 API 切换。

**密钥与原文件备份以明文保存在本机 `~/.turnraft/<Agent 标识>.json`。** macOS 上文件权限为 `0600`，新建目录权限为 `0700`。请勿上传或共享这些文件。切换时也会把密钥写入原生配置。若外部程序改过配置，Turnraft 会暂停切换与恢复以保护改动。先另存外部改动，核对备份中的 `backup.original`，手动恢复原文后刷新。若原文为 `null`，表示当时没有该文件。

隔离测试使用假密钥和回环端点，确认 Codex、Claude Code、OpenCode 发往预期地址的请求包含测试密钥，端点随后拒绝生成。Qoder CLI 已验证文件切换与恢复，未登录时无法验证请求。

## 命令行

运行 `turnraft list`，从第一列复制完整会话标识，替换下方示例中的 `codex:UUID`。工作区和项目参数使用列表中对应的绝对路径。

```sh
turnraft list
turnraft usage --json
turnraft list --workspace "$HOME/Projects"
turnraft list --project "$HOME/Projects/bookstore" --agent qoder-cli
turnraft preview codex:UUID
turnraft migrate codex:UUID --to new-qoder --dry-run
turnraft migrate codex:UUID --to new-qoder
turnraft migrate codex:UUID --to opencode
turnraft migrate-project "$HOME/Projects/bookstore" --from codex --to claude --dry-run
turnraft migrate-project "$HOME/Projects/bookstore" --from codex --to claude
```

批量迁移要求项目绝对路径完全匹配。省略 `--from` 时会检查这个目录下的所有来源。命令会分别报告已创建、已跳过和失败的会话。执行中有失败项时返回非零退出码，已创建的副本会保留。

所有命令支持 `--json`。预演只读，去掉 `--dry-run` 会立即创建副本。成功后返回目标、新 ID、位置、消息数和可用的恢复命令。预览输出含对话正文，请勿将其复制到公开日志。

## 存储位置

| 工具 | macOS 默认位置 | 覆盖变量 |
| --- | --- | --- |
| Claude Code | `~/.claude` | `CLAUDE_CONFIG_DIR` |
| Codex | `~/.codex` | `CODEX_HOME` |
| Qoder CLI | `~/.qoder` | `TURNRAFT_QODER_HOME` 或 `QODER_CONFIG_DIR` |
| New Qoder | `~/Library/Application Support/com.qoder.app.stable/main.sqlite` | `TURNRAFT_NEW_QODER_DB` |
| OpenCode | `~/.local/share/opencode/opencode.db` | `TURNRAFT_OPENCODE_DB`，也遵循 `XDG_DATA_HOME` |
| TRAE | `~/Library/Application Support/Trae/User/workspaceStorage` | `TURNRAFT_TRAE_STORAGE` |
| Cursor | 主目录下的 `.cursor/projects` 和 `Library/Application Support/Cursor/User/workspaceStorage` | `TURNRAFT_CURSOR_HOME` 指向两者共同所在的用户主目录 |

通过 Finder 启动的应用可能不会继承终端环境变量。

## 迁移与隐私

- 按顺序复制识别出的用户和助手文字，保留角色和项目目录。多段文本以换行拼接。缺失或冲突的时间戳可能被调整。
- 工具调用和结果、推理块、附件、已识别的环境说明等会被跳过。数量按可解析的记录或内容块计算。请在写入前核对预览，尤其是包含特殊标签或缓存不全的会话。
- 主要支持本机主会话。Claude Code 和 Qoder CLI 按最后可见消息的父链读取，较旧的线性记录按文件顺序读取。Codex 优先使用消息记录，缺少消息记录时回退到显示事件。已回滚的 Codex 会话会停止迁移。单个 JSONL 文件上限为 256 MiB。
- 预览后会重新核对源会话。JSONL 使用临时文件和不覆盖写入，数据库写入在事务中进行。发布前核对角色、顺序、正文和项目，失败则中止。无法还原已删除或压缩掉的记录。客户端侧栏索引可能延迟刷新。
- Turnraft 在本地处理会话，不调用模型，不执行历史命令。**在目标应用继续对话时，历史正文可能会发给目标模型服务商。** 正文中的密钥、路径和代码不会自动脱敏。

## 从源码构建

需要 Rust stable、macOS 命令行开发工具。生成应用包还需要 Tauri CLI 2。前端为本地静态文件，构建无需 Node.js。筛选逻辑的单元测试使用 Node.js 18 或更高版本。

```sh
cargo build --release --locked
./target/release/turnraft --help

cargo install tauri-cli --version '^2' --locked
cargo build --release --workspace --locked --features turnraft-desktop/custom-protocol
cargo tauri bundle --bundles app --ci --no-sign
codesign --force --sign - target/release/bundle/macos/Turnraft.app
open target/release/bundle/macos/Turnraft.app
```

以上流程生成本地开发者自用的应用包，未进行 Apple 开发者签名或公证。

## 验证与扩展

```sh
node --test tests/filters.test.cjs
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

可选的原生客户端检查需要 macOS、Python 3 和两个已安装的 CLI。在构建后运行 `python3 scripts/check_clients.py target/release/turnraft`。脚本创建临时配置目录，用两轮虚构对话检查 Codex 的读取与恢复，并让 Claude Code 将恢复请求发给本机测试端点。端点在收到历史后主动返回错误，不生成模型回复。

在 Apple Silicon 上，Codex CLI 0.177.4 和 Claude Code 2.1.86 已通过上述恢复检查。另用隔离示例验证了 Qoder CLI 1.0.18 的会话列表、Qoder SDK 1.0.63 的消息读取和 OpenCode 1.3.3 的原生导出。New Qoder 已在使用本机表结构的空库中验证写入、回读和完整性，尚未在该版本桌面端验证续聊。所有验证均使用合成会话。

欢迎按[贡献指南](CONTRIBUTING.md)扩展适配器。

[MIT 许可证](LICENSE)

Agent 和供应商图标来自 [Lobe Icons](https://github.com/lobehub/lobe-icons) 的 `@lobehub/icons-static-svg` 1.107.0，随附[图标许可声明](ui/icons/LICENSE.txt)。图标仅用于标识对应的第三方应用。
