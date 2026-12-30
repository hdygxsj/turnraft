# 贡献指南

## 准备开发环境

在 macOS 上安装 Xcode 命令行工具、Rust stable、Node.js 22 和 Python 3.11 或更高版本。先在仓库根目录运行下列检查。测试使用合成数据，不需要登录任何模型服务。

```sh
rustup component add rustfmt clippy
python3 scripts/check_source.py
python3 -m unittest discover -s tests -p 'test_*.py'
node --test tests/*.test.cjs
cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --locked --features turnraft-desktop/custom-protocol
```

运行 `cargo run --locked -p turnraft -- demo --language zh` 可以离线走完一次会话复制。修改示例时运行 `cargo test --locked --test demo`，再运行下方的 `check_discovery.cjs`，检查中英文、交换方向、工具字段、失败重试和清理。打包脚本会用解压出来的 CLI 复测两个方向。

GitHub Actions 的 Check 工作流分开运行源码、macOS 桌面端和 Linux CLI 检查。源码任务在 Ubuntu 上校验锁文件、链接、打包输入、格式及前端和 Python 单元测试。桌面任务还会用系统 WKWebView 验证最小窗口。自动检查和默认打包使用 Apple Silicon。如 GitHub 提示未分配到 macOS 运行器，可在 Actions 页面选择 Check → Run workflow，选择同一分支和 `intel`。这会重新运行完整检查。Intel 通过只说明该架构通过，请另行确认 Apple Silicon 的结果。Package 也支持选择架构，Intel 生成的 macOS ZIP 文件名包含 `x86_64`。

桌面开发用 `cargo run --locked -p turnraft-desktop`。前端文件位于 `ui/`。UI 改动请检查浅色与深色、中英文、键盘操作及 820 × 540 最小窗口。下拉菜单沿用 `ui/picker.js`。

验证热力图时，构建 CLI 后运行 `npm ci --prefix scripts --ignore-scripts` 和 `node scripts/check_activity.cjs target/debug/turnraft`。可用 `CHROME_BIN` 指定 Chromium。脚本在临时主目录中生成 Claude Code 会话，复制到 Codex 并追加调用。检查两种语言下的副本筛选、跨会话定位、键盘返回和过期版本提示。截图输出到 `target/activity-*.png`。macOS 可另用 `swift scripts/check_webkit.swift` 在最小窗口下检查 WebKit。

用量回归用 `cargo test --locked --test pricing` 和 `node scripts/check_usage.cjs target/debug/turnraft`。浏览器检查通过临时主目录中的合成会话读取真实 CLI 汇总，覆盖价格未知、按日期和模型组合筛选、返回原文、列表分批加载和源文件变化。截图输出到 `target/usage-detail-*.png` 和 `target/usage-source-*.png`。同时检查子 Agent 重放、日志来源筛选和归档条目不能误开旧标题。运行 `cargo test --locked --test stores copy_chain` 验证连续复制到五种目标后，原始用量只计一次，OpenCode 新增请求计到副本。

运行 `cargo test --locked --test mcp --test workbench` 验证 MCP 命令发现、原生确认与配置变化。运行 `node scripts/check_mcp.cjs target/debug/turnraft`，用临时配置和真实 CLI 检查桌面版中英文的批量结果、单项复查、菜单、页面切换和过期提示。系统确认框用模拟的取消响应。示例截图生成在 `target/mcp-check-*.png`。

OpenCode MCP 兼容性用 `cargo test --locked --test workbench opencode` 和 `cargo test --locked --test mcp` 检查。安装 OpenCode 1.3.3 后可另运行 `cargo test --locked --test workbench native_opencode_mcp -- --ignored --exact`。测试通过临时主目录把 Claude Code 服务复制给 OpenCode，调用本机 `opencode mcp list` 连接临时 stdio 脚本，检查停用期间没有启动脚本，重新启用后能读到目标变量。分组格式测试要求使用独立的断网 Linux 容器，提供 OpenCode 2.6.7、Rust 和离线依赖，在容器内运行 `TURNRAFT_ISOLATED_CONTAINER=1 cargo test --locked --test workbench native_opencode_v2_mcp -- --ignored --exact`。该测试会停止容器内的 OpenCode 后台服务，不能在日常工作环境运行。浏览器脚本 `scripts/check_mcp.cjs` 验证文件选择、刷新、格式选择、取消及自动沿用。

运行 `cargo test --locked --test resume` 可用临时目录中的替身客户端核对四种续聊命令和失效确认。macOS 上的桌面单元测试通过 AppleScript 生成命令，交给隔离的 zsh 核对参数，不控制终端窗口。`node scripts/check_resume.cjs target/release/turnraft` 检查中英文右键入口、取消、目录缺失和重新核对。OpenCode 用临时 SQLite 库验证会话指定模型和默认模型的区别、配置脱敏、同主机路径变更、配置不可读和模型未知。用 `RESUME_SCREENSHOTS=1` 可生成 `target/resume-opencode-*.png`。

验证旧版副本目录时，下面的 Claude Code 长路径测试和 Qoder CLI 列表测试都会先在临时目录构造放错位置的副本，再通过 `--misplaced-only` 预览、确认并检查新 ID。Claude Code 需要能显示两轮消息，Qoder CLI 需要在原生列表中显示新 ID。

长路径兼容性可用 `python3 scripts/check_resume_terminal.py target/release/turnraft --agent claude --long-project` 检查 Claude Code npm 版的终端回显。另可运行 `python3 scripts/check_qoder_list.py target/release/turnraft`，使用临时配置核对 Qoder CLI 的会话列表、符号链接、表情和 200、201、260 个 UTF-16 单元的路径。后者会调用已安装的 `qodercli --list-sessions`，不发送提示词，也不验证在线续聊。

可选的 `python3 scripts/check_resume_terminal.py target/release/turnraft --agent all` 需要安装 Codex CLI、Claude Code 和 OpenCode 1.x。只检查一个客户端时可用 `--agent codex`（默认）、`--agent claude` 或 `--agent opencode`。脚本为每个客户端创建独立的临时主目录、自定义会话目录和带空格的中文项目路径，复制示例记录后通过伪终端核对两轮问答。Codex 还会切换临时目录中的默认服务商，通过命名配置打开同一副本。只响应光标位置查询，不输入消息或回答登录、权限提示。若客户端要求交互，测试会超时退出。另运行 `python3 scripts/check_clients.py target/release/turnraft`，用两个本机模拟服务验证 Codex 0.177.4 仅向选定服务发送历史和追问。

运行 `python3 scripts/check_opencode.py target/release/turnraft` 可用本机模拟服务检查续聊请求中的问答、图片和工具结果。脚本不给客户端传入模型参数，OpenCode 1.x 还会在空数据库里验证首个副本使用项目默认模型。OpenCode 2.6.7 测试请在独立的断网容器内运行。

## 源码打包

在 Git 仓库根目录用 Python 3.11 或更高版本运行。默认打包当前提交。若要在提交前验证已暂存的文件，先检查 `git diff --cached`，再用 `python3 scripts/package_source.py --index`。两种模式都只读取选定 Git 树的文件内容，输出在 `target/dist/`。同版本的源码包会被替换。

```sh
python3 scripts/package_source.py
(cd target/dist && shasum -a 256 -c Turnraft-*-source.zip.sha256)
```

脚本检查归档中的文件名、内容、执行权限和文档链接。固定 ZIP 元数据后，同一个 Git 树可生成相同的源码包。未跟踪的文件不会打包。符号链接、子模块、Git LFS 指针和常见的私有数据文件会使打包失败。仍需人工核对已纳入版本控制的代码、图片和示例，避免泄露真实数据。

从 0.109 开始，在 Git 仓库根目录运行 `python3 scripts/package_source.py --native`，可用同一份源码生成源码包和本机安装包。默认使用当前提交。要验证暂存版本，先检查 `git diff --cached`，再加 `--index`。脚本会在独立目录内还原选定版本的文件内容和执行权限，未暂存的界面文件不会进入应用。根目录的 `BUILD.json` 保留给打包脚本生成。请在可信的仓库和构建环境中运行，脚本仍会使用本机工具链和 Cargo 缓存。

手动运行 [Package 工作流](https://github.com/hdygxsj/turnraft/actions/workflows/package.yml) 后，源码任务先计算源码包 SHA-256。macOS 和 Linux 任务各自从同一提交还原源码，确认生成的源码包与第一步逐字节一致后再构建。工作流只上传构建产物。它不会创建标签或发布 Release。

## 离线核对安装包

从可信的 [Package 构建记录](https://github.com/hdygxsj/turnraft/actions/workflows/package.yml) 确认提交、平台和架构。解开 Actions 下载的外层 ZIP，保留里面的 macOS ZIP 或 Linux `.tar.gz`。在可信的 Turnraft 源码目录，用 Python 3.11 或更高版本运行下面的命令。把 `PATH_TO_PACKAGE` 换成安装包路径，把 `PACKAGE_SHA256` 换成构建摘要里的 **安装包** SHA-256，共 64 位。源码包有独立的摘要。

```sh
python3 scripts/verify_package.py PATH_TO_PACKAGE --sha256 PACKAGE_SHA256
```

脚本先比较文件摘要，匹配后再读取包内信息，不联网、不解压到磁盘、不运行包内程序。默认检查当前平台、可执行文件架构和版本信息。macOS 还会比对应用内外的 CLI。校验失败请勿安装。

- 同时下载了同一构建的源码 ZIP 时，加 `--source PATH_TO_SOURCE_ZIP` 比对源码文件名和完整摘要。
- 当前仓库已切换到构建提交时，加 `--git-tree "$(git rev-parse 'HEAD^{tree}')"` 比对 Git 树。未提供这两项时，对应信息只标记为 `declared`，表示来自安装包的声明。
- 从其他机器检查时，用 `--target` 显式指定构建目标。运行 `python3 scripts/verify_package.py --help` 查看支持的目标。

同一下载中的校验文件无法单独证明发布者身份。校验通过也不代表二进制能在不同工具链下逐字节重现。没有 Python 时，可按下节手动核对。

## 核对安装包

1. 选中可信的 Package 运行记录，核对提交、平台和架构。运行 `uname -m` 查看本机架构。macOS 产物包含应用和命令行，Linux 产物只有命令行。没有可用构建时请按下方步骤自行打包。
2. 解开 Actions 下载的外层 ZIP，在包含安装包和校验文件的独立目录运行下面对应的命令。将输出与运行摘要中的校验值核对。校验文件只帮助发现传输损坏，单凭同一下载中的文件无法验证发布者身份。文件名或校验值不一致时不要运行。

```sh
# macOS
shasum -a 256 Turnraft-*-macos-*.zip
shasum -a 256 -c Turnraft-*-macos-*.zip.sha256

# Linux
sha256sum Turnraft-*-linux-*.tar.gz
sha256sum -c Turnraft-*-linux-*.tar.gz.sha256
```

3. 解压已核对的安装包。在解压目录中查看 `BUILD.json`，其中 `sha256` 对应 **源码 ZIP**。在同一提交的 Git 仓库中，`git rev-parse 'HEAD^{tree}'` 应与 `git_tree` 一致。运行 `python3 scripts/package_source.py --expect-sha256 SHA256` 可重新生成并核对源码 ZIP，把 `SHA256` 换成源码校验值。源码一致并不保证不同工具链生成的二进制逐字节相同。
4. 进入解压目录，运行 `./turnraft demo --language zh` 做离线验证。macOS 的 `Turnraft.app` 使用临时签名。如果系统阻止启动，请从可信源码本地构建。

5. 从 0.111 起，macOS 打包脚本在签名应用前，先将同版本 CLI 签名并放入 `Turnraft.app/Contents/Helpers/turnraft`。解压后会把应用单独移到含空格与单引号的目录，验证签名、比对内外两份 CLI 的字节，再用空主目录运行离线示例。只有按上述脚本打包的应用才会提供[终端试用入口](docs/guide.md#在终端试用-turnraft-cli)。直接运行 `cargo run` 不会打包此文件。

## 升级检查

```sh
cargo test --locked -p turnraft --test upgrade
```

`tests/fixtures/turnraft-0.6.json` 来自公开提交 `ec7c78e`。使用临时主目录和虚构密钥，通过 0.6.0 的 `Config::save` 和 `Config::change` 切换四个客户端，用 `migrate` 把一条 Codex 会话复制给 Claude Code。配置路径改为相对路径，工作区用 `{PROJECT}` 代替。测试检查原配置逐字节恢复、旧版 OpenCode 的独立字段恢复、旧命令参数和会话回读。请保留旧样本，避免用当前写入逻辑覆盖历史格式。

## Linux 命令行

使用 Git、Python 3.11 或更高版本、Rust stable、C 编译工具链、Bash、GNU tar 和 coreutils。在仓库根目录运行以下命令。CI 在 Ubuntu 上检查命令行，测试数据来自临时目录。桌面版和实际客户端的验证仍在 macOS 上进行。

```sh
cargo test --locked -p turnraft
cargo clippy --locked -p turnraft --all-targets -- -D warnings
bash scripts/package_linux.sh
(cd target/dist && sha256sum -c Turnraft-*.tar.gz.sha256)
```

脚本在 Git 仓库中默认打包当前提交。打包后用空主目录运行诊断，检查版本和 SHA-256。默认输出目录为 `target/dist/`。设置 `CARGO_TARGET_DIR` 后，原生安装包写入其 `dist/`，源码包仍放在仓库的 `target/dist/`。请在与目标系统兼容的 glibc 环境构建。从解压后的源码而非 Git 仓库直接运行平台脚本时，使用解压目录中的文件，包内不附带 Git 来源记录。

## macOS 打包

```sh
cargo install tauri-cli --version '=2.10.1' --locked
python3 scripts/package_macos.py
(cd target/dist && shasum -a 256 -c Turnraft-*.zip.sha256)
```

脚本按当前架构生成 ZIP 和校验文件，解压后核对签名、应用版本、CLI 版本、文档链接和空主目录诊断。若二进制仍包含构建用户的主目录路径，打包会失败。默认输出目录为 `target/dist/`，同版本同架构的构建会替换之前的产物。临时签名仅供本地验证。手动触发 GitHub Actions 的 Package 工作流可下载构建产物，不会发布 Release。

## 原生客户端验证

运行 `python3 scripts/check_opencode_teams.py target/release/turnraft` 检查 OpenCode 协作。1.3.3 和 2.6.7 分别运行。测试用临时主目录、项目和本机模型端点，项目默认 Agent 允许 Shell 和编辑。检查独立角色实际收到的工具、确认前无写入、成员写文件、拒绝目录外写入、主 Agent 读回文件、过滤中间说明和后续追问。还检查成员原会话连续两轮追问、历史翻页、主对话隔离、旧令牌与撤销权限。测试还在等待模型时尝试并发发送，按 Ctrl+C 中断，验证没有自动重试，确认后使用同一 ID 继续两轮。切换同一主机的路径和内联配置时，检查过期确认不会产生模型请求，重新确认后只发送一次。发送期间还会尝试写入隔离的 API 配置。OpenCode 2 额外检查会话单独指定的模型。桌面测试 `scripts/check_opencode_member.cjs` 用临时 SQLite 和模拟 CLI 检查发送确认、引用、中止后清空输入框、再次确认、版本探测期间改地址、保留草稿、隐藏密钥和归档状态。设置 `MEMBER_SCREENSHOTS=1` 可生成中英文示例。不要使用真实凭据。

用 `python3 scripts/check_opencode_profiles.py target/release/turnraft` 检查 OpenCode 1.3.3 或 2.6.7 的供应商切换。脚本在临时目录中用假密钥切换方案，启动原生 CLI，检查默认模型、附加模型、请求路径和认证头。本机端点返回 400 以终止请求，最后检查 JSONC 是否逐字节恢复。

安装 OpenCode 后可运行 `python3 scripts/check_opencode.py target/release/turnraft`。脚本使用临时目录与本机测试端点，让 OpenCode 的 read 工具读取样例图片，删除样例文件后完成 OpenCode → Codex → OpenCode 复制并续聊。每次在 OpenCode 续聊后还会检查副本的原有内容保持完整，并且新增了两条消息。另一个样例验证两轮并行调用中重复 ID 和特殊字符 ID 的转换，以及导出、工具结果与图文顺序恢复。已在 macOS 的 OpenCode 1.3.3 和隔离 Linux arm64 容器的 OpenCode 2.6.7 上验证。后者使用 `--standalone` 和本机回环模型，额外检查原生列表、用户图片、读文件失败后的续聊，以及分支历史不会重复计入用量。测试 2.6.7 时，在装有 Python 3、OpenCode 和 Linux 版 Turnraft 的断网容器中执行同一脚本，确保 `opencode` 在 PATH 中。普通测试 `cargo test --locked --test stores opencode_v2` 使用模拟的升级数据库，覆盖两代会话并存、项目重名和写入失败回滚。

验证工具失败状态时，运行 `cargo test --locked --test migration codex_completion` 和 `cargo test --locked --test migration failed_image_only`。本机安装了 Codex CLI 后，运行 `python3 scripts/check_codex_outcomes.py target/debug/turnraft`。它使用临时主目录、回环模型和脚本自带的只读 MCP 服务，让 Codex 实际生成一条成功和一条失败结果。核对 Claude Code 和 Codex 往返副本的图文顺序、状态、图片数及原始日志字节。使用 Codex CLI 0.177.4 验证过。

可选的原生客户端检查需要 macOS、Python 3 和两个已安装的 CLI。在构建后运行 `python3 scripts/check_clients.py target/release/turnraft`。脚本创建临时配置目录，用两轮虚构对话和两组并行工具调用检查 Codex 的读取与恢复，再让 Codex 和 Claude Code 将续聊请求发给本机测试端点。每轮结果按调用的逆序返回，第二轮复用第一轮的一个 ID，另一个 ID 带冒号和点号。脚本核对副本中四个调用 ID 互不重复、结果配对、两张内嵌 PNG 原始内容及前后文字。还会核对 Codex 打开与恢复后，原有复制记录是否仍然生效，以及 `copy-check --require-intact` 能否验证两个副本。端点在收到历史后主动返回错误，不生成模型回复。脚本另在临时副本写入合成计数并调用 Codex 的 `thread/archive`，检查归档前后的总量、费用和日志来源。另一个合成样例从 Claude Code 复制到 Codex 再复制回 Claude Code，检查两个 CLI 请求里的服务端搜索结果、工具引用与 MCP 图片，并断言没有传入加密字段。MCP 样例分别验证成功、图文失败和纯图片失败，比较副本文件与续聊请求，确认本地标记不会进入模型请求，纯图片失败在 Claude Code 中保留文字说明。

在 Apple Silicon 上，Codex CLI 0.177.4 和 Claude Code 2.1.86 已通过上述恢复检查。另用隔离示例验证了 Qoder CLI 1.0.18 的会话列表、Qoder SDK 1.0.63 的消息读取和 OpenCode 1.3.3 的原生导出。New Qoder 已在使用本机表结构的空库中验证写入、回读和完整性，尚未在该版本桌面端验证续聊。所有验证均使用合成会话。

### 验证协作、点名与临时邀请

修改[跨群聊搜索](docs/guide.md#跨群聊搜索)后，运行 `cargo test --locked -p turnraft --test team_search` 和 `node --test tests/team-search.test.cjs`。用 `GROUP_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/debug/turnraft team_search` 生成 `target/team-search*.png`，核对已删除的协作组、筛选与翻页、原文变化和返回位置。搜索应当只读取 Turnraft 群聊事件，不启动 Agent。

修改[群聊复制或导出](docs/guide.md#复制或导出群聊)后，运行 `cargo test --locked -p turnraft --test team_copy` 和 `GROUP_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/debug/turnraft team_transfer`。检查 `target/team-transfer-*.png` 中的指派编号和记录序号、隐藏的凭据以及中英文布局。原生 Codex 回环还会核对两位受邀成员的报告、索引刷新和副本中的独立续聊。

修改[主 Agent 选人](docs/bridge.md#主-agent-选人)或[并行复核](docs/bridge.md#并行复核)后，运行 `cargo test --locked -p turnraft --test team_parallel` 和 `GROUP_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/debug/turnraft parallel`。前者让四个临时客户端相互等待并反序返回，检查权限、取消、中断恢复和部分汇总。后者使用真实 CLI 和模拟客户端，检查中英文进度、缺失报告确认与最小窗口。选人测试还验证候选数可多于实际名额、接收服务确认包含人数限制、取消后草稿不会恢复授权。截图为 `target/lead-choice-{zh,en}.png`。用 `python3 scripts/check_codex_chat.py target/debug/turnraft` 核对真实 Codex 并发、线程隔离和汇总。模型请求由本机回环服务处理。

修改[子 Agent 的单次写权限](docs/guide.md#只让子-agent-改一次文件)后，运行 `cargo test --locked -p turnraft --test team_write_once` 和 `GROUP_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/debug/turnraft write_once group_chat inbox teams`。核对 `target/write-once-*.png` 和 `target/guest-invite-*.png`。浏览器使用模拟客户端检查任务编辑、取消确认、历史筛选和同轮再次指派。原生回环使用本机 CLI，核对 Codex 沙箱、Claude Code 工具权限、OpenCode 工作区写入和后续只读行为。

修改[指派记录](docs/guide.md#按成员查看指派记录)时，运行 `node --test tests/team-assignments.test.cjs` 和 `node scripts/run_ui.cjs --cli target/debug/turnraft team_assignments team_history`。核对任务状态、原线程归属、已移出成员、跨页定位，以及面板开着时的任务更新。设置 `TEAM_ASSIGNMENT_SCREENSHOTS=1` 可在临时目录保存中英文测试截图。列表在点开具体会话前不能读取私聊。

修改[群聊用量](docs/bridge.md#群聊用量)后，运行 `cargo test --locked -p turnraft --test team_usage` 和 `GROUP_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/debug/turnraft team_usage`。检查桌面与 CLI 的参数校验、同工作区无关会话隔离、重复与缺失关联、部分日志、未计价模型和跨页跳转。中英文模拟截图写入 `target/team-usage*.png`。原生客户端回环脚本还核对续聊带来的用量变化。

修改[成员求助](docs/bridge.md#成员请求协助)后，运行 `cargo test --locked -p turnraft --test teams help_requests` 和 `node --test tests/team-history.test.cjs`。核对求助者身份、主 Agent 的接单关联、逐次确认和报告隔离。界面测试 `group_chat`、`team_history` 和 `inbox` 涵盖双向跳转、引用、查找和提醒。启用 `GROUP_SCREENSHOTS=1` 可生成 `target/team-help-{zh,en}.png` 及小窗口版本。

验证[交回协助报告](docs/bridge.md#交回协助报告)时，`help_requests` 还会检查 `help_result` 只出现一次、群聊审批、节选与大小限制、离组和版本过期。运行 `node scripts/run_ui.cjs --cli target/release/turnraft claude_member`，核对生成或追加草稿时没有发送，确认后只有求助者的原线程收到私信。

改动[审批时修改任务](docs/bridge.md#审批时修改任务)时，运行 `cargo test --locked -p turnraft --test teams task_edits` 和 `node --test tests/team-task-edit.test.cjs`。确认成员和汇总收到实际批准稿，原提议保留在本地。界面测试 `group_chat` 覆盖改稿、撤销、对照原文、邀请及报告选择，`team_destination` 检查外部续聊后保留改稿、旧审批失效和接收服务复核。

改动[报告交接](docs/bridge.md#同轮报告交接)时，先确认主 Agent 建议的编号与用户实际勾选的编号可以不同。检查成员收到的请求正文，不能只看协作记录。

- `cargo test --locked -p turnraft --test teams report_sharing` 覆盖自动暂停、拒绝共享、顺序、32 KiB 边界、伪造或过期编号、改派以及私聊隔离。用 `node --test tests/team-reports.test.cjs` 检查界面可选范围和 UTF-8 计数。
- 下方 `group_chat` 同时检查节选与全文混发、取消勾选、临时成员独立写权限、超长文本、历史授权记录以及普通文本的安全展示。打开截图选项会生成 `target/team-excerpt-{zh,en}.png`、`target/team-reports-{zh,en}.png` 及小窗口深色版本。每个测试使用临时目录和模拟回复。macOS 上运行 `swift scripts/check_webkit.swift` 可检查表情和 CRLF 的选区换算。
- 本机 Codex 回环脚本检查接收地址确认与所选报告绑定，交换顺序、改选另一处相同文字或清空选择后旧确认失效。`scripts/check_opencode_teams.py` 还会让只读成员回报，再邀请新的 OpenCode 子 Agent，核对两个原生会话的编号、接收内容和权限。

修改[自动邀请](docs/guide.md#让主-agent-自动邀请只读成员)后，运行 `cargo test --locked -p turnraft --test teams auto_invite`。核对客户端、同款实例数量与只读启动参数。遇到求助、附件建议、暂停和失败时，剩余名额必须失效。用 `GROUP_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/release/turnraft auto_invite` 检查中英文窗口、取消授权、正常发送和历史标记。截图保存在 `target/auto-invite*.png`。本机 Codex 回环脚本还核对接收服务确认与本条消息的完整客户端列表绑定。

修改 [指派顺序](docs/guide.md#按顺序点名) 时，请同时覆盖两种对话。普通正文由主 Agent 自行分工。带 `--route` 的消息只允许按指定顺序逐次提议，主 Agent 也可以提前答复或提问。测试使用临时工作区。

修改[输入框点名](docs/guide.md#在输入框里点名)后，运行 `node --test tests/team-mention-model.test.cjs` 和 `GROUP_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/debug/turnraft team_mentions group_chat`。检查中文输入法、全角字符、光标位置、私聊、四步限制、自动审批取消和菜单缩放。中英文截图写入 `target/team-mention*.png`。`group_chat` 用实际 CLI 和模拟客户端核对正文与指派顺序，macOS 上还可运行 `swift scripts/check_webkit.swift`。

修改[常用顺序](docs/guide.md#保存和载入常用顺序)后，运行 `cargo test --locked -p turnraft --test team_orders` 和 `node --test tests/team-orders.test.cjs`，检查临时成员复用、版本冲突和权限隔离。`GROUP_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/debug/turnraft team_orders` 使用模拟群聊和本机 CLI 核对保存、载入、编辑和删除操作。截图写入 `target/team-order*.png`。

- `cargo test --locked -p turnraft --test teams` 检查四个 Codex 实例的两轮对话、固定成员上限、改组前后的指派记录、私聊隔离与运行期间的改组保护。
- `cargo test --locked -p turnraft --test teams guest_invites` 使用模拟客户端，覆盖只有主 Agent 的组、拒绝空计划、主 Agent 与三名固定成员再邀请四位子 Agent、审批过期、移出、中断和拒绝后的汇总。只测点名可用过滤器 `guest_invites::route_`，检查重复邀请与复用实例、错序和多派拦截、审批前复核、重派计入四次上限且不跳过下一步。
- `node --test tests/team-route.test.cjs` 检查客户端、实例编号、指派上限和名额。调换同款邀请后，`@N` 仍应指向原来的成员。`team_destination` 检查草稿重启和名单变动，`group_chat` 检查「再指派」、逐步审批和实际成员编号。开启下方截图选项可生成 `target/route-reuse-{zh,en}.png`。
- `GROUP_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/release/turnraft group_chat inbox` 在中英文界面检查建组、编辑顺序、清除点名、保留正文、关闭自动执行、三次逐步审批及报告进度。另测临时成员授权和移出、按职责查找、最小窗口布局、审批提醒和过期处理。使用模拟客户端和通知，不发送系统通知。截图写入 `target/`，包括 `route-edit-zh.png` 和 `route-draft-zh.png`。

安装 Codex CLI 和 Python 3.14 后，运行 `python3.14 -B scripts/check_codex_chat.py target/release/turnraft`。脚本在临时主目录中启动本机 `codex app-server` 和回环模拟服务，不使用真实凭据。检查以下行为。

- 四实例按 Codex 4、2、3 的顺序回报，再在同一对话中邀请四位子 Agent。重启服务后读回八条独立的原生线程，核对七份报告和每次授权，检查第九位成员被拒绝、私聊确认不能跨成员使用。只有主 Agent 时，可在一条消息内连续邀请两人，逐次确认权限，移出后沿用原主线程。
- 点名 `codex:2,+codex` 后，检查每次请求中最新的 `turnraft_team.requested_route`。它依次为完整列表、仅剩的新邀请和空列表。下一条未点名消息省略该字段。另测提前提问、成员收不到点名列表、错误目标与类型、多派、调换顺序后服务地址确认失效。
- 原生续聊覆盖并发写保护、失败改派、旧记录恢复、中断和私聊隔离。两个回环服务分别核对主线程、成员指派和私聊的目标地址，验证供应商恢复、临时方案、密钥轮换和原配置未变。用 `DESTINATION_SCREENSHOTS=1 node scripts/check_team_destination.cjs target/release/turnraft` 生成中英文方案选择截图。

在回环脚本后加 `--slow-member`，模拟成员耗时 31 秒。检查主 Agent 在原线程只总结一次、成员 ID 进入项目列表、独立续聊保持隔离，以及中途取消后仍能读到中断状态。

### 验证 New Qoder 并行调用

在 macOS 上可用本机 New Qoder 的 SQLite 表结构做兼容性检查。脚本以只读方式查询库结构，在临时目录重建空库，使用两轮合成会话验证 6 对工具调用、乱序返回、失败结果、搜索记录、外键和回读。需要支持 FTS5 的 SQLite。请只使用可信的本机安装生成的数据库。

```sh
python3 scripts/check_new_qoder.py target/release/turnraft \
  --schema-from "$HOME/Library/Application Support/com.qoder.app.stable/main.sqlite" \
  --check-claude
```

可选参数 `--check-claude` 会启动本机 Claude Code，恢复经 New Qoder 复制回来的测试会话。脚本禁用工具并用回环端点检查请求，拒绝生成。省略此参数只验证 Turnraft 的数据库读写和会话转换。两种方式都不启动 New Qoder 窗口，无法验证其界面渲染和在线续聊。

## 长会话与性能检查

安装下方的浏览器测试依赖后，运行 `node scripts/check_large_project.cjs target/release/turnraft`。脚本在临时目录生成 5,000 条 Codex 会话，测试滚动、键盘连选、筛选、打开原文、刷新和待处理标记，再通过 CLI 复制开头、中间和末尾的会话到 Claude Code，回读副本并逐个比对源文件。输出的打开、筛选、清空耗时只包含浏览器同步事件处理和布局，不含文件扫描、绘制和写入。CI 校验列表节点上限和操作结果，不使用受机器负载影响的耗时作为通过条件。

运行 `python3 scripts/bench_library.py target/release/turnraft --runs 5`。也可依次指定两个版本的 CLI 路径，共用同一批临时数据。默认生成 500 条 Codex 会话和 150 条 Cursor 会话，其中一条含 8,000 条消息。脚本验证输出后，报告列表、预览、搜索和批量预检的耗时中位数。计时包括进程启动与 JSON 输出，不包含文件生成或真实写入。比较 0.73 及以后的版本时可加 `--pages`，核实高频词按用户消息筛选后的总数和末页内容，并测量带 `--snapshot` 的翻页耗时。

在 macOS 或 Linux 上运行 `python3 scripts/bench_search.py target/release/turnraft`，测量 Codex 长会话搜索的耗时中位数和进程峰值内存。默认在临时目录生成 96 MiB 工具输出，每条约 512 KiB。脚本检查零命中、只命中末条和每条输出均命中三种情况。传入多个 CLI 路径可对比包含翻页快照在内的完整结果。用 `--mib` 调整数据量，用 `--max-rss-mib` 设置峰值上限。搜索逐行解析，单条超长记录仍可能占用较多内存。

检查已有副本的项目预览时，运行 `python3 scripts/bench_copies.py target/release/turnraft`。脚本会在临时主目录中创建 60 条各含 80 对工具调用的 Codex 会话，分别复制到 Claude Code 和 Qoder CLI。样例还包含一个未列出的副本和一条经中转丢失图片的会话。脚本核对预演结果、确认预演未改动复制记录，再报告多次运行的中位数。

对比 0.63 及以上的两个版本时，依次传入两个程序的路径，脚本会交替运行并比较结果。默认用最后一个程序创建副本。加上 `--seed 旧版程序路径` 可检查旧版记录的兼容性。

`check_clients.py` 还会在临时目录中为默认配置与命名配置分别启动回环端点，直接复制到指定配置后按服务商查询 Codex 列表，并检查续聊请求只抵达选中的端点。`cargo test --locked --test resume` 覆盖单条及批量确认失效、写入前配置变化和跨配置去重。

`check_clients.py` 会在另一个 Codex app-server 保持打开时复制会话，再核对同一 ID 能否在项目和账号筛选下列出、原文件字节是否保持不变。单独运行 `NATIVE_CODEX_LIST=1 node scripts/check_codex_list.cjs target/release/turnraft` 可在隔离目录中使用已安装的 Codex CLI 测试复制结果和右键入口。默认模式使用模拟客户端，还会检查归档、账号与供应商筛选、冲突及不支持过滤的响应。

`python3 scripts/check_codex_project.py target/release/turnraft` 用本机 Codex CLI 验证 115 条会话的分页、指定 ID 刷新、重复检查、嵌套项目排除和文件字节不变。`NATIVE_CODEX_LIST=1 node scripts/check_codex_batch.cjs target/release/turnraft` 验证桌面端批量流程。省略环境变量可用模拟客户端验证乱序分页、游标重复和部分读取失败。单条与批量脚本均模拟 macOS 打开请求，覆盖状态变化和请求参数，不会将测试链接发送到桌面应用。

已安装 Claude Code 时，可运行 `python3 scripts/check_claude_member.py target/release/turnraft`。测试在临时工作区使用真实 CLI 和本机模拟模型，验证两个 Claude 实例的指派、文件读取、原生续聊、应用内单独追问和主对话隔离。还会模拟 API 失败、取消和中断，核对原会话 ID、版本过期、并发发送与权限撤销。运行 `node scripts/run_ui.cjs --cli target/release/turnraft claude_member` 可检查中英文界面与配置变更拦截。界面测试使用合成会话和模拟客户端，终端入口由桩函数接收。

在 macOS 上运行 `swift scripts/check_webkit.swift`，用系统 WKWebView 在 820 × 540 的离屏窗口中检查导航、长会话首尾跳转、⌘ F、嵌套工具记录滚动、Markdown 高亮、搜索类型筛选、跨页跳转后的焦点恢复，以及协作报告的定位和节选引用。脚本使用内存中的模拟会话与临时 WebKit 存储，不读取本机的会话目录。如需生成查找截图，可运行 `READER_SCREENSHOTS=1 node scripts/check_reader.cjs target/release/turnraft`。

`cargo test --test migration interrupt_project_cli` 在 Unix 上用临时 SQLite 写锁控制复制进度，收到首条进度后向测试子进程发送 SIGINT，检查未开始清单和再次复制的结果。`scripts/check_project_stop.cjs` 在临时主目录中用真实 CLI 复制会话，用模拟进度通道控制停止时机，验证重载后的选择、暂时缺失的会话、来源变化、图片排除和清除记录。另用 `scripts/check_privacy.cjs` 检查重试会沿用隐藏选项，敏感会话仍需手动勾选。`scripts/check_pending.cjs` 使用虚构目录和内存中的会话列表，检查同名项目、归档、刷新、失效来源和损坏的本地记录。设置 `BATCH_STOP_SCREENSHOTS=1` 可生成中英文截图。

## 界面回归

安装带有内置 `node:sqlite` 的 Node.js 22（已验证 22.22.2）和 Chrome 后，在仓库根目录运行以下命令。未安装 Chrome 时，可在安装依赖后运行 `scripts/node_modules/.bin/playwright-core install chromium`。也可以把 `CHROME_BIN` 设为现有 Chrome 或 Chromium 的可执行文件路径。

```sh
cargo build --release --locked -p turnraft
npm ci --prefix scripts --ignore-scripts --no-audit --no-fund
node scripts/run_ui.cjs
```

用 `node --test tests/journal.test.cjs tests/pet-behavior.test.cjs` 检查跨天收集、角色隔离、自主玩耍、学习和打断。用 `node scripts/run_ui.cjs --cli target/release/turnraft journal toybox pet_reply` 检查 18 件玩具、浮窗玩具箱、成长记录、拖放、跨页定位和单条已读。使用内置角色、合成会话和隔离浏览器，亮色中文与紧凑深色英文都应通过。手测时还需检查开着桌宠收到单条回复，点击气泡后是否只读这一条，并确认失效会话不会打开其他会话。

用 `cargo test --test notices` 检查命令行消息的排队、权限和并发写入。运行 `node scripts/run_ui.cjs --cli target/release/turnraft app_alerts star_catch`，在临时主目录和模拟桌面桥中检查来源偏好、免打扰、回执丢失、存储失败和小游戏。用 `node --test tests/star-catch.test.cjs` 检查成绩和奖励。macOS 手测时用临时账号开启后台运行，关窗后发一条测试消息，检查重新打开后只有一条未读消息，再从菜单栏退出。

用 `node scripts/run_ui.cjs --cli target/release/turnraft pet_inbox` 检查应用消息、免打扰、活动到期后重载、集章和气泡跳转。浏览器使用内置角色和模拟通知桥，截图写入 `target/`。用 `cargo test --lib desk::replies` 检查临时数据库和 JSONL，用 `node --test tests/wishes.test.cjs` 检查按日进度与去重。

本地和 CI 共用这个入口，按文件名顺序运行 `scripts/check_*.cjs`。每项启动独立进程，默认限时 120 秒。较慢的机器可用 `node scripts/run_ui.cjs --timeout-ms 240000` 调整。单项超时会显示 `TIMEOUT`。超时或失败后会继续运行其余项目，最后列出失败项并返回非零退出码。手动取消会停止后续检查。GitHub 运行摘要列出名称、结果和耗时。诊断输出留在任务日志里，测试只能用虚构数据。

```sh
# 只查看可选名称，无需浏览器
node scripts/run_ui.cjs --list
# 重跑指定项目，或改用解压后的 CLI
node scripts/run_ui.cjs discovery reader usage
node scripts/run_ui.cjs --cli /path/to/turnraft brand
```

新增浏览器检查请使用小写字母、数字和下划线命名，接收第一个参数作为 CLI 路径，支持 `CHROME_BIN`，失败时返回非零退出码。只在单独运行对应脚本时启用 `NATIVE_CODEX_LIST=1`，统一入口始终使用模拟客户端。

其余界面测试使用 Chrome 和锁定版本的 Playwright Core。协作查找脚本用 8,000 条合成消息检查分页、成员筛选、折叠指派、草稿和来自 Codex 的续聊。设置 `TEAM_HISTORY_SCREENSHOTS=1` 可以生成查找及跳转截图。

用 `cargo test --test stores isolation` 验证损坏的工作区、缓存块、会话头和重复 ID 不会覆盖正常记录。`node scripts/check_discovery.cjs target/release/turnraft` 使用模拟会话和独立主目录检查批量确认时的来源范围，输出 `target/project-scan-zh.png` 和 `target/project-scan-en.png`。

用 `cargo test --test teams partial_summary` 检查缺失任务确认、改派和只读限制。`SUMMARY_SCREENSHOTS=1 node scripts/check_teams.cjs target/release/turnraft` 生成完整和部分汇总的中英文截图。`swift scripts/check_webkit.swift` 检查最小窗口的费用提示与取消操作。`scripts/check_codex_chat.py` 用本机 Codex 和回环模型验证部分汇总及追问沿用原主线程，成员未被重复调用。

修改[邀请接手](docs/guide.md#邀请新成员接手失败的任务)时，用 `cargo test --locked --test teams replacements` 检查新成员权限、报告授权、名额预留和原成员绑定。`TEAM_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/release/turnraft teams` 使用临时目录和模拟客户端检查移出后的重派和草稿保留，生成 `target/team-replacement-{zh,en}.png`。Codex 回环脚本另测原成员失败后，新成员以只读权限向原主线程回报。

`cargo test --locked --test teams local_drafts` 检查草稿隔离、文件权限、外部编辑、版本冲突和删除协作组后的读取。确认 `save-draft --route` 与正文共用草稿版本，默认列表隐藏正文和顺序，成员追问拒绝点名。用 `MEMBER_SCREENSHOTS=1 node scripts/run_ui.cjs --cli target/release/turnraft team_destination` 验证新对话、主对话和成员追问分别保存，刷新后能恢复正文和原顺序。只改顺序也要识别为修改，旧目标失效时应保留草稿并阻止发送。脚本使用临时目录、真实的 Turnraft CLI 和模拟的 Codex 服务，检查草稿操作没有触发模型请求或更新协作记录。

协作测试在临时主目录以模拟客户端复现模型不可用、切换页面、恢复草稿、改派和确认。成员后续对话测试在本地模拟 12 轮追问，检查分页、文件消失、草稿引用和自动执行重置。`scripts/check_codex_chat.py` 另用本机 Codex CLI 和回环模型核验真实成员线程可读取、主会话版本不变且没有额外请求。协作列表测试使用真实的 Turnraft CLI 和模拟的 Codex 客户端，验证仅刷新选中的成员、拒绝打开账号不可见的主会话，并模拟向 macOS 发送打开请求。用 `MEMBER_SCREENSHOTS=1 node scripts/check_team_destination.cjs target/release/turnraft` 生成中英文截图。测试通过 CLI 驱动静态前端，在独立主目录验证中英文、浅深色、最小窗口、搜索范围、命中跳转、双向分页和协作线程标识。单条复制会模拟延迟返回、另一进程同时写入、副本续聊、未列出和往返定位。批量复制检查覆盖往返复制、同源去重、原会话定位、逐条重试、预览后副本消失、目标变化、结果跳转和归档定位。API 测试使用假密钥，检查切换、原文恢复、保留外部改动、拒绝过期确认和备份跳转。快照测试会在临时主目录生成重复版本，覆盖取消、策略选择、失效预览、部分删除以及整份恢复。可用 `CHROME_BIN` 指定 Chrome 路径。

安装 Codex CLI 后可运行 `python3 scripts/check_provider_history.py target/release/turnraft`。脚本在临时主目录创建两个回环配置，核对默认列表、切换和快照预览、恢复结果及文件字节。它会显式续聊一次，检查新地址收到的两轮测试消息，随后由本地服务拒绝生成。

## 添加会话格式

复制流程由来源读取器、通用会话和目标写入器组成。每个适配器只处理自己的格式。JSONL 实现位于 `src/adapters/`。数据库与工作区存储实现在 `src/stores/`。

1. JSONL 格式实现 `Adapter` 和 `Reader`。结构化存储实现 `Store`，支持可靠写入时再实现 `Writer`。限定允许扫描的目录和文件，拒绝无法可靠判定的分支。
2. 用 `Reader::accept` 读取记录，在 `finish` 生成 `Chat`。保留项目、角色和顺序。用 `Message.detail` 区分普通文字、调用、结果、推理摘要和附件。不要解析加密内容或读取附件路径指向的文件。为跳过的记录分类计数，禁止将整个原始 JSON 作为助手或用户消息。
3. 实现目标路径、`encode` 和恢复命令。写入器只接收公共会话及目标所需的参数。不要在读取器或写入器中判断另一端的产品名。
4. 在 `ADAPTERS` 或 `STORES` 注册并配置本地根目录，在桌面端添加显示名和图标。通过 `Format` 声明目标支持的工具记录结构和图片能力，预览与写入都走 `src/history.rs` 的同一套配对规则。界面从预览结果中的 `targets` 生成操作按钮。
5. 用临时目录和合成数据补充往返测试，覆盖重复事件、工具输出、源文件变化、空消息和损坏数据。检查目标客户端能恢复顺序正确的对话，记录客户端版本和仍有限制的场景。

## 更新模型单价

在根目录 `pricing.json` 维护厂商官网链接、核对日期和美元单价。每组模型共享标准单价，按每百万 Token 填入 `input`、`output`、`read`、`write`、`extended_write`。没有公开单价的字段留空或省略，禁止用 0 占位。超过 `above` 后整条记录使用 `long` 这一档，`peak` 为 DeepSeek 的高峰价。新增计价规则时同步更新 `src/usage/pricing.rs`、价表界面与测试。现有精度为每百万 Token 0.001 美元。更新后重新构建应用，运行 `cargo test --workspace --locked`，检查未知模型、档位边界、缓存和分组费用。

## 提交前检查

运行本页列出的源码检查、测试和 Clippy。涉及新存储格式时，在隔离目录中验证目标客户端。请勿提交真实会话、个人目录、访问凭据或包含这些信息的截图。报告问题时请提供最小化的虚构样例。
