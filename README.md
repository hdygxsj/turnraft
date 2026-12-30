![Turnraft](src-tauri/icons/128x128.png)

# Turnraft

在不同编程 Agent 之间复制会话，在同一工作区指挥多个 Agent 协作。桌面应用和命令行共享 Rust 核心，当前主要在 macOS 上验证。

[English](README.en.md) · [从 0.59 升级到预览版](docs/preview.md) · [使用手册](docs/guide.md) · [协作协议](docs/bridge.md) · [环境诊断](docs/guide.md#环境诊断) · [贡献指南](CONTRIBUTING.md) · [安全与隐私](SECURITY.md)

![Turnraft 项目视图，使用隔离目录中的示例会话](docs/project-overview.png)

[快速开始](#快速开始) · [支持的 Agent](#会话支持范围) · [复制第一条会话](#复制第一条会话) · [多 Agent 群聊](#多-agent-群聊) · [从旧版升级](#从-060-升级)

## 快速开始

**已有安装包？** 在 [Package 工作流](https://github.com/hdygxsj/turnraft/actions/workflows/package.yml) 找到对应提交的成功构建，核对系统、架构和校验值。没有可用产物时，请用下方的源码构建步骤。[用一条命令离线核对安装包](CONTRIBUTING.md#离线核对安装包) · [手动核对](CONTRIBUTING.md#核对安装包)

**安装 macOS 版。** 核对安装包后，将 `Turnraft.app` 拖到「应用程序」。从 0.111 开始，应用内置同版本的命令行工具。点击右上角「环境诊断」，展开[在终端试用 Turnraft CLI](docs/bundled-cli-zh.png)，复制命令到终端运行。只用命令行也可以在解压目录运行 `./turnraft demo --language zh`。

**从源码试一次离线复制。** 不需要安装任何 Agent，也不用 API 密钥。安装 Rust stable 和本机编译工具链（macOS 需要 Xcode 命令行工具），在仓库根目录运行以下命令。首次构建需要下载依赖。

```sh
cargo build --release --locked -p turnraft
./target/release/turnraft demo --language zh
```

你会看到书店运费的两轮问答、一次读取记录和返回值。Turnraft 在临时目录中把示例从 Codex 复制到 Claude Code，重新读取副本、核对原文，再清理临时文件。用 `--from claude` 交换方向。[查看工具记录对照](docs/demo-tools-zh.png)

**从源码启动桌面版。** 在 macOS 运行 `cargo run --locked -p turnraft-desktop`。从[首次启动界面](docs/first-launch-zh.png)或「环境诊断」打开「试用示例」，点[复制并校验](docs/demo-copy-zh.png)。[打包 macOS 应用](CONTRIBUTING.md#macos-打包)

**查看本机会话。** 确认要使用的客户端已完成初始化，再检查环境和会话列表。列表会显示真实会话标题和路径，分享前请移除个人信息。

```sh
./target/release/turnraft doctor
./target/release/turnraft list
```

第一次打开没看到会话？在[首次启动界面](docs/first-launch-zh.png)点「环境诊断」，检查客户端的本地存储。在[位置来源](docs/diagnostics.png)一列对照终端与桌面端使用的环境变量。若左下角显示[扫描异常](docs/guide.md#排查会话列表缺失)，点开可按 Agent 查看原因。终端运行 `turnraft list --issues-only` 可只看异常，输出不含会话标题、ID 或路径。

Linux 目前仅提供命令行预览版，已用合成数据验证存储读写。[查看 Linux 打包与检查步骤](CONTRIBUTING.md#linux-命令行)

## 会话支持范围

| 工具 | 命令行标识 | 读取 | 写入 | 使用说明 |
| --- | --- | --- | --- | --- |
| Claude Code | `claude` | ✓ | ✓ | `claude --resume UUID` |
| Codex | `codex` | ✓ | ✓ | `codex resume UUID` |
| Qoder CLI | `qoder-cli` | ✓ | ✓ | 读取新旧 JSONL，按当前格式写入。使用 `qodercli --resume UUID` |
| New Qoder | `new-qoder` | ✓ | 实验性 | 直接写入本地桌面数据库。重新打开对应项目查看 |
| OpenCode | `opencode` | ✓ | 实验性 | 已实测 1.3.3 和 2.6.7 的 SQLite 会话。使用 `opencode --session ID`，必要时重新选择模型 |
| TRAE | `trae` | 工作区缓存 | — | 读取工作区缓存中的已完成消息及可识别的内容块，可能缺少部分历史 |
| Cursor | `cursor` | 本地记录 | — | 读取主对话 JSONL。无法唯一匹配项目路径时仅可预览 |

项目路径较长时，Claude Code 和 Qoder CLI 可能需要先[核对项目目录](docs/guide.md#核对长路径项目)。Qoder CLI 用户可在该目录运行 `qodercli --list-sessions` 后刷新。

**核对结果显示完整，客户端却找不到副本？** 对 Claude Code 和 Qoder CLI，可在「核对副本」筛选[目录不符](docs/guide.md#客户端找不到旧副本)，再从原会话批量另建副本。旧文件和后续对话都会保留。

OpenCode 2 的项目需要先在客户端打开。若复制窗口显示[核对项目](docs/guide.md#复制到-opencode-2)，核对目录后退出 OpenCode，在 Turnraft 刷新再试。

已识别的工具不一定能作为目标。目标应用需先完成本地初始化。TRAE 和 Cursor 暂无可靠的写入方式。New Qoder 与 Qoder CLI 分别使用独立的存储，复制不经过中转应用或页面导入。

## 复制第一条会话

1. 在「项目」按 Agent 筛选，展开项目，点击会话查看原文。
2. 右键选择「复制到…」，选中目标 Agent，核对保留和跳过的内容。已有副本时可以[查看原会话或上次副本](docs/guide.md#复制单条会话)，需要独立副本时再勾选。
3. 确认后创建独立副本，原会话保留。完成后点[核对副本](docs/guide.md#核对副本)，或日后右键目标会话再查。即使原会话已经移走，也能看出历史是否完整、后来增加了多少消息，以及工具结果和图片是否有变化。
4. 在目标 Agent 里续聊后，点[查看新增记录](docs/copy-additions-zh.png)就能单独查找或导出续聊部分。仅在能核实原有内容完整时提供此操作。

**复制前可以检查什么**

- [工具记录](docs/tool-changes-zh.png)。五个可写目标都能保留完整的并行调用批次。遇到中断时仍会保留连续、完整的部分。不同轮次重复使用同一 ID 时，能独立配对的后续调用会在副本中换用新 ID。
- [结构化结果](docs/structured-fields-zh.png)。从 Claude Code 复制时，可核对工具搜索、网页检索、代码执行和 MCP 结果保留了哪些内容，按类型跳回原记录。[支持范围](docs/guide.md#结构化工具结果)
- [历史工具失败](docs/tool-failures-zh.png)。确认复制前可查看失败记录，点「查看原文」核对。Codex 的命令和 MCP 失败状态会随可匹配的结果一起复制。Claude Code 会保存失败截图，续聊时可能只发送文字。[各目标的处理方式](docs/guide.md#工具失败和续聊)
- [内嵌图片](docs/inspect-image.png)。可以逐张查看并[排除敏感截图](docs/exclude-image.png)。Codex、Claude Code 和 OpenCode 支持工具截图。OpenCode 把截图附在结果文字后，复制回来时 Turnraft 可恢复原来的图文顺序。

右键项目打开「批量复制」，可以[按关键词和来源 Agent 分批勾选](docs/guide.md#在项目内分批勾选)。点击「已选」可核对筛选外的会话。检查时可[取消预览](docs/batch-preview-zh.png)，保留当前勾选。默认[跳过已有副本的版本](docs/guide.md#重复复制与重试)，未修改的副本也不会自动写回原 Agent。能多保留工具对或图片时，确认框会显示具体数量。[停止复制](docs/guide.md#停止批量复制)会等当前会话写完，失败和未开始的会话会列在[待处理](docs/pending-list-zh.png)中。重启后可按项目和目标重新核对，也能[单独重试一条会话](docs/guide.md#单独重试一条会话)，沿用同一版本的图片排除选择。

也可以在终端先预演。用列表第一列的完整标识替换 `codex:UUID`。下面的命令会跳过疑似含凭据的会话和已有副本的版本。

```sh
./target/release/turnraft copy codex:UUID --to claude --if-new --skip-sensitive --dry-run
```

看到 `would skip` 表示会跳过，终端会给出原因。需要创建副本时，核对预演结果，把 `--dry-run` 换成末行的 `--review TOKEN`。保留相同的复制选项。升级到 0.108 后请重新预演。直接运行 `copy` 仍可立即写入。

重试时加上 `--if-new`，可以跳过已有复制记录的版本和未修改的回传副本。加上 `--hide-sensitive` 可将疑似含凭据的记录和关联工具调用、结果替换为占位符，同时排除命中会话的全部内嵌图片。规则可能漏报。需要跳过整条会话时用 `--skip-sensitive`。桌面端能[定位到命中记录](docs/guide.md#复制前检查疑似凭据)，批量复制时默认不勾选这些会话。

如果旧副本曾把工具调用转成文字，或中转时丢失了图片，用 `turnraft copy-project "$PWD" --from codex --to claude --improved-only --dry-run --json` 查看能多保留内容的会话。核对 `selected` 后，将 `--dry-run` 换成 `--review TOKEN`，用本次的 `review.token` 确认。执行前若发现范围或选中内容已变，整批不会写入。[筛选条件与重试](docs/guide.md#重复复制与重试)

**脚本兼容性**　从 0.40 起，`copy --dry-run --json` 默认省略 `chat`。依赖正文的脚本需显式加上 `--include-messages`。

**默认复制会保留敏感原文。** 浏览与复制在本机完成，不执行历史命令。继续对话时，目标客户端可能将历史内容发送给模型服务。写入实验性数据库前，请先退出目标客户端并备份。

**平时用指定配置启动 Codex？** 复制单条或整个项目时选 Codex，在[目标配置](docs/guide.md#复制到-codex-时选择服务商)选择已有的 `office.config.toml`。命令行给 `copy` 或 `copy-project` 加 `--to codex --profile office`。只为新副本设置服务商，默认配置保持不变。

**复制后在 Codex 找不到会话？** 在完成窗口点「检查 Codex 列表」，也可以右键 Codex 会话或从协作组进入。若提示尚未收录，点「刷新索引」后再核对同一 ID。macOS 使用默认数据目录时，已收录的会话可以点「在 Codex 中打开」。复制整个项目时，可以[批量检查成功的副本](docs/guide.md#批量检查-codex-会话)，只刷新勾选的会话。[查看检查结果和处理方式](docs/guide.md#检查-codex-列表)

在会话上右键选[「在终端继续」](docs/guide.md#在终端继续)，核对项目、会话存储和启动程序。命令行运行 `turnraft resume codex:UUID` 也能先看这三项。适用于 Codex、Claude Code、Qoder CLI 和 OpenCode。Codex 旧会话找不到原服务商时，可在[本次配置](docs/resume-zh.png)选择已有的命名配置，或用 `turnraft resume codex:UUID --profile office` 核对。默认配置保持不变。

## 多 Agent 群聊

**只选主 Agent 就能开始。** 在「协作 → 新建协作组」里选择工作区和主 Agent。可以再加 0–3 位固定成员，每条对话还能容纳最多 4 位临时子 Agent，合计最多 8 位。主 Agent 在同一工作区分派任务、收取报告并汇总。每条用户消息最多安排 4 次指派，邀请新成员的首项任务也算在内。成员默认只收到自己的指派，能看到共享文件的改动。

**想让主 Agent 挑人并行干活？** 点输入框旁的人形加号，选[「主 Agent 选人」](docs/guide.md#主-agent-选人)。勾选已有成员，或给新子 Agent 留名额，再设定本轮最多派几位。主 Agent 可以直接答复，也可以挑选合适的成员并行复核。本轮全员只读。[查看五选二示例](docs/lead-choice-zh.png)

```sh
turnraft teams chat TEAM_ID "按需找人核对退款重试和优惠叠加，汇总风险。" --choose-from +codex,+codex,+claude --max-reviewers 2
```

**想让几个人同时查？** 点输入框旁的人形加号，选[「并行复核」](docs/guide.md#并行复核)。选 2–4 位已有成员或新子 Agent，主 Agent 会把独立任务分给他们。本轮全员只读。每份报告一到就能查看，全部到齐后主 Agent 再汇总。[查看进行中的三人复核](docs/parallel-running-zh.png)

**让主 Agent 邀请多个子 Agent。** 即使组里只有一位 Codex，也可以直接交代分工。

> 请邀请一位 Claude Code 检查退款重试，再邀请一位 Codex 检查重复返券。收到两份报告后，告诉我哪些情况还缺测试。

默认逐次确认。点「邀请并执行」前可以核对任务、职责和写权限。离开对话后，在「消息 → 需要留意」里点「查看协作」即可回到原对话。[了解邀请和移出](docs/guide.md#邀请子-agent)

**需要看过第一份报告再决定请谁？** 点输入框旁的人形加号，选[「自动邀请」](docs/guide.md#让主-agent-自动邀请只读成员)。例如允许最多两位 Codex 和一位 Claude Code，点「允许并发送」。主 Agent 按需选人，每位新成员可以直接执行一项只读任务。第一次暂停、收到求助或本条消息结束时，未用名额失效。[查看两位成员回报的示例](docs/auto-invite-result-zh.png)

```sh
turnraft teams chat TEAM_ID "请找人分别检查退款重试和优惠券叠加，汇总风险。" --auto-invite codex,codex,claude
```

**成员也能[请求协助](docs/guide.md#成员请求协助)。** 例如，负责复核折扣的成员发现退款测试缺了一项，可以请主 Agent 找人补测。主 Agent 可以指派已有成员、邀请新实例，或直接答复你。点击「查看求助」能回到提出问题的那份报告。接下来的指派需要你确认。

**想让只读成员顺手修一次？** 请主 Agent 把修复任务交回原来的子 Agent。核对任务，选[「仅本次可写」](docs/guide.md#只让子-agent-改一次文件)再确认。它可以在这次指派中编辑文件，下次仍是只读。自动邀请进来的成员也可以这样做。

**补测完，谁接着做？** 主 Agent 可以把复核任务再派给原成员，你在「附带报告」里勾选测试结果。想让它沿用原会话的上下文，就在帮手的报告下点[「交回」](docs/guide.md#把报告交回求助者)。可以只选一段，核对私聊草稿后再发送。支持 Codex、Claude Code 和 OpenCode。

**想找某位成员的报告？** 点名单里的成员名，或打开[「指派记录」](docs/guide.md#按成员查看指派记录)，按实例、状态或关键词筛选。输入 `#8` 直达第 8 次指派，再点「成员会话」打开对应的原线程。

**忘了在哪个群聊里讨论过？** 在「协作」左侧点[「搜索群聊」](docs/guide.md#跨群聊搜索)，输入「退款重试」，按协作组、Agent 和内容类型筛选。点一份报告就能回到原指派，点「返回群聊搜索」继续看其他结果。搜索在本机完成，已删除组保留的历史也能找到。

**想把讨论结果带到 Codex 继续做？** 等本轮结束，在群聊顶部点[「复制群聊」](docs/guide.md#复制或导出群聊)，核对指派和报告，再点「复制到…」创建独立会话。也可以点「导出…」保存一份文档。成员私聊、草稿和未执行的提议都留在原处。

**每位 Agent 用了多少 Token？** 打开群聊顶部的[「用量」](docs/guide.md#查看群聊用量)，按成员查看 Token 占比和预估费用。展开子 Agent，点指派编号就能回到原文。统计包含关联会话里的单独追问和外部续聊。缺失记录和未计价部分会单独标明。

**想指定谁先做？** 在主对话输入 [`@` 点名](docs/guide.md#在输入框里点名)，用方向键选择成员，回车添加一步。输入 `@+codex` 可以邀请新实例，`@#1` 可以再请第一步邀请的成员。顺序显示在正文上方，点「编辑」可以调整。发送后逐次确认，主 Agent 也可以提前答复或追问。顺序只对本条消息生效。

**想让第一位回来验收？** 依次邀请 Codex 和 Claude Code，再点第一行的[「再指派」](docs/guide.md#同一轮再请刚邀请的成员)。第三步交给同一位 Codex。每步都是独立任务，需要看复核结果时，审批时勾选要附带的报告。

**经常按这个顺序分工？** 点「指派顺序」旁的「保存」，取名「退款复核」。下次点人形加号，选[「常用顺序」](docs/guide.md#保存和载入常用顺序) →「载入」→「应用顺序」。这只会更新草稿。发送后，主 Agent 可以按顺序邀请两位新成员，第三步交给本轮第一位。新成员默认只读，每步单独确认。[查看命令行用法](docs/guide.md#在命令行复用顺序)

![给两位子 Agent 安排三项任务。使用临时目录与模拟客户端](docs/route-reuse-zh.png)

**长期一起工作的成员**可以固定在组里。支持混用 Codex、Claude Code、Qoder CLI 和 OpenCode，也可以点行尾的 ＋ [添加同款 Agent](docs/team-edit.png)。例如用四个 Codex，只给负责修复的 Codex 2 勾选「可写」，按 [Codex 2 → Codex 3 → Codex 4](docs/route-edit-zh.png) 点名。命令行里将 `TEAM_ID` 换成协作组 ID。

```sh
turnraft teams chat TEAM_ID "先修复重复扣券，再复核折扣顺序，最后验证退款并汇总。" --route codex:2,codex:3,codex:4
```

用 `--route codex:2,+claude` 可先请已有的 Codex 2 处理，再邀请新的 Claude Code。点名后逐次确认，不能与 `--auto` 同用。每条消息最多指派四次，重复指派和失败后重派都计入次数。协作会调用已安装并登录的 CLI，可能产生费用。

![四个 Codex 实例的协作记录，使用临时工作区和模拟回复](docs/group-chat-zh.png)

**派发前可以改任务。** 主 Agent 想让新来的 Claude Code 跑全套测试，你只想查退款？点[「编辑任务」](docs/guide.md#修改待确认的任务)，改好后核对接收人、权限和附件，再点「邀请并执行」。成员收到修改后的任务，主 Agent 也能看到。展开历史指派可[对照原文](docs/task-compare-zh.png)。

**把复核结果交给新成员。** 在待确认的指派里点[「附带报告」](docs/guide.md#给下一位成员附带报告)。可以勾选全文，也可以点[「选取片段」](docs/guide.md#只附带报告片段)，只把失败的测试用例交给刚邀请的子 Agent。主 Agent 建议附带报告时，自动执行会暂停，默认不勾选。核对接收人、任务和所选原文，确认指派后才会发送。

写到一半可以按 ⌘ S 或 Ctrl S [保存草稿](docs/guide.md#保存和恢复协作草稿)。重启后打开「协作 → 草稿箱」，回到原主对话或成员会话。草稿只在确认保存后写入本机，恢复不会发送消息。

在协作对话中按 ⌘ F 或 Ctrl F [按成员或职责查找任务和报告](docs/guide.md#查找协作记录)。选中一段报告后点「引用到草稿」，可以把节选交给主 Agent 继续处理。发送前可编辑。

协作记录顶部的「检查 Codex 列表」会一起核对主会话和各次指派的 Codex 会话。展开已执行的 Codex 指派，点[与成员对话](docs/guide.md#继续-codex-成员会话)，就能在原会话里单独追问。确认前可核对模型、服务地址和文件权限。也可复制 ID、检查列表，或在 macOS 上点「在 Codex 中打开」。每次指派使用独立线程。

展开 [Claude Code 成员](docs/guide.md#继续-claude-code-成员会话)的指派，点「与成员对话」就能在原会话里单独追问。指派失败或取消后，只要本机记录能核验，也可以接着问。macOS 还可选「在终端继续」。成员的后续回复不会自动发给主 Agent，你可以[引用到草稿](docs/guide.md#查看后续对话)再决定是否分享。

**成员执行失败了？** 可以[重新指派](docs/guide.md#成员执行失败后重新指派)，也可以点[「邀请接手」](docs/guide.md#邀请新成员接手失败的任务)，让新的子 Agent 接着做。先检查工作区已有的改动。新成员默认只读，需要的报告由你重新选择。

成员已交回报告，主 Agent 却没能给出答复？打开原记录，点[仅重新汇总](docs/guide.md#只重新汇总已保存的报告)，核对报告后只调用主 Agent。 如果最后一位成员没交回报告，可以核对缺失的任务，再选择[汇总已有报告](docs/guide.md#汇总已有报告)。

主 Agent 为 Codex 时，可在 Turnraft 和 Codex 中轮流继续同一条原生会话。点击工作区路径旁的会话标识可复制完整线程 ID。仅从 Turnraft 发出的当轮请求能触发成员执行。若在 Codex 里改了要求，先[核对原指派与最新消息](docs/guide.md#在-codex-里改了任务)。恢复全局配置后，可为原线程[临时使用匹配的方案](docs/guide.md#仅本次使用已保存的方案)。更换供应商后，Turnraft 会在续聊和确认指派前[核对接收地址](docs/guide.md#续聊前确认-codex-服务)。[查看协作示例与限制](docs/guide.md#跨-agent-协作)

展开协作组中的 OpenCode 指派，点[「与成员对话」](docs/guide.md#单独追问-opencode-成员)可在原会话单独追问。选中回复后可以引用到主对话草稿。配置变化时，会[提醒核对模型和 API 地址](docs/guide.md#续聊时核对服务商)，旧确认失效，草稿保留。

## 更多功能

- [导出会话](docs/guide.md#导出会话)。保存为 Markdown、JSON 或[离线 HTML](docs/export-file.png)。默认隐藏敏感记录和关联工具。保存前可[搜索并批量隐藏](docs/export-matches.png)客户名、内部地址等所在的整条记录，或[查看隐藏原因](docs/export-withheld.png)。
- [搜索会话和工具记录](docs/guide.md#搜索继续和导出)，按 Agent、项目和记录类型筛选，点击命中即可跳转到原文。
- [管理技能](docs/guide.md#管理技能)、[打包插件](docs/guide.md#把技能打包为插件)、[同步项目环境](docs/guide.md#复制项目环境)。
- [查看 Skill 与 MCP 命中记录](docs/guide.md#skill-与-mcp-热力图)、[统计 Token 与估算费用](docs/guide.md#token-用量)。
- [切换和恢复 API 配置](docs/guide.md#api-配置)，可按项目[预览 Codex 列表变化](docs/guide.md#切换前查看-codex-会话)，支持在[保留 MCP 和权限改动](docs/guide.md#保留外部改动)的同时恢复 API 字段。
- [查看快照恢复对模型和 MCP 的影响](docs/backup-restore-zh.png)、[撤回恢复或清理快照](docs/guide.md#查看与清理快照)。
- [按应用接收本地回复提醒](docs/guide.md#消息与预算)，也可[接入其他应用和快捷指令](docs/guide.md#接入其他应用)，按来源选择提醒方式。
- [定制桌宠](docs/guide.md#桌宠工作室)，打开[寻宝手册](docs/guide.md#寻宝和玩具箱)，让它自己[把玩收藏](docs/find-play-preview.gif)，也可以陪它[接星星](docs/guide.md#接星星)。通过[每日心愿和挂饰](docs/guide.md#每日心愿和挂饰)收集成长纪念，活动完成后可从消息中心回到对应角色。

### 搜索、用量与工具配置

打开会话后按 ⌘ F，可在[当前会话中查找](docs/guide.md#搜索继续和导出)，包括还没滚动到的消息、折叠的工具调用和结果。长会话可用标题旁的箭头直接跳到开头或末尾。按 ⌘ ⇧ F 可跨会话搜索。用调用 ID 找到一组请求和结果，或[按类型筛选并翻页](docs/search-page-zh.png)，只看自己的消息、Agent 回复或工具结果。打开原文后，点[返回搜索结果](docs/search-return.png)回到刚才那一行。

想找出哪次对话消耗最多？打开「用量」，点击趋势图中的某一天，或在表格里选择模型、供应商、Agent 或项目。切到[会话明细](docs/usage-detail-zh.png)后可以按 Token、预估费用或未计价数量排序，点标题查看原文。[命令行与统计口径](docs/guide.md#查看单条会话用量)

在「用量 → Token → 日志来源」分开看常规日志、子 Agent 和 Codex 原生归档。展开[含子 Agent 的会话](docs/usage-source-zh.png)，可以核对各自的 Token 和费用。Claude Code 子 Agent 归入主会话，Codex 原生归档保留用量，归档内容不会重新出现在项目列表。

在「用量」查看 [Skill 与 MCP 热力图](docs/activity-zh.png)。默认排除经核实的副本历史，续聊新增的调用照常统计。点某天的命中记录可打开原文，逐条查看后点「返回热力图」回到同一筛选。终端用 `turnraft activity --history exclude-copied --json` 查看同一统计范围的全部日期。

终端能用的 MCP 命令，在桌面版里却找不到？到「MCP」点[检查全部命令](docs/mcp-check-zh.png)，逐项查看程序来源、文件权限或路径问题。也可以运行 `turnraft mcp-check codex --json`。[检查范围和处理办法](docs/guide.md#检查-mcp-命令)

「MCP」支持在 Codex、Claude Code、Cursor 和 OpenCode 之间复制服务。OpenCode 支持[切换用户和项目配置文件](docs/mcp-files-zh.png)，检查、复制与备份均按文件操作。[第一次写入怎样选择格式](docs/guide.md#opencode-的-mcp-格式)

在「API 配置」里[切换 OpenCode 供应商](docs/guide.md#切换-opencode-供应商)。Turnraft 会识别已有配置的格式。首次设置时，先选版本，再核对文件和将写入的字段。

## 从 0.6.0 升级

建议先备份 `~/.turnraft/` 和客户端配置，退出旧版再启动新版。原会话仍在各客户端目录中。打开「API 配置」核对已启用的方案，无需重新输入密钥。旧版 OpenCode 的配置可按原格式校验。若后来改过主题或权限，先查看[如何保留外部改动](docs/guide.md#保留外部改动)。

旧命令 `migrate`、`migrate-project` 仍可用，对应 `copy` 和 `copy-project`。0.6.0 没有记录副本关系，批量复制前请手动排除已有副本。依赖预演输出的脚本需注意下方的兼容性说明。

## 许可

[MIT 许可证](LICENSE)

Agent 和供应商图标来自 [Lobe Icons](https://github.com/lobehub/lobe-icons) 的 `@lobehub/icons-static-svg` 1.107.0，随附[图标许可声明](ui/icons/LICENSE.txt)。图标仅用于标识对应的第三方应用。
