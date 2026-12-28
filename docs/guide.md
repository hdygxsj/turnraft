# Turnraft 使用手册

[首页](../README.md) · [项目](#工作区与项目) · [复制会话](#复制单条会话) · [协作](#跨-agent-协作) · [技能](#管理技能) · [插件](#把技能打包为插件) · [用量](#token-用量) · [API](#api-配置) · [桌宠](#桌宠工作室) · [环境诊断](#环境诊断) · [命令行](#命令行) · [隐私](#复制与隐私)

## 工作区与项目

在「项目」里点击文件夹即可展开或收起会话，可以同时展开多个项目。点击会话在右侧查看原文。每个项目先显示 8 条，置顶会话排在前面，其余按最近更新时间排序，点击「显示更多会话」继续浏览。按 ⌘ K 搜索会话标题、标识或项目路径。点击左栏「全部 Agent」选择来源，再点「全部项目」。项目列表和数量只统计所选 Agent 下符合当前搜索的会话。切换 Agent 时自动清空原来的项目筛选。选「全部 Agent」可跨来源查看同一项目。工作区取项目目录的直接上级，点工作区可查看下属项目。相同名称的目录按完整路径区分。列表只包含已发现会话的目录，不扫描或复制项目源文件。

![使用虚构会话演示工作区、项目和会话数量](projects.png)

## 跨 Agent 协作

在「协作」新建协作组，或右键项目选择「新建协作组」。选择共享目录、一位主 Agent 和一至三位成员。可填写每个实例的职责。点行尾的 ＋ 能再加一个同款 Agent，例如让只读的 Codex 指挥可写的 Codex 2。支持 Codex、Claude Code、Qoder CLI 和 OpenCode，需要自行安装和登录。

![协作组配置，使用临时目录与模拟客户端](team-edit.png)

### 和主 Agent 对话

1. 输入消息，点「发给 Codex」或按 ⌘ / Ctrl + Enter。主 Agent 可以直接回答、向你提问，或只指派需要的成员。
2. 展开指派，检查目标、权限与任务，点「确认指派」。可以直接发新消息替换待确认的任务。勾选「本轮自动执行指派」仅对本条消息生效。
3. 成员回报后，主 Agent 可以继续派给同一人、换一位成员复核，或给你答复。每条消息最多指派四次。左栏「协作记录」可以继续之前的对话。
4. Turnraft 用 [turnraft/v1](bridge.md) 传递指派和回报。同一客户端的多个实例共用登录配置，职责与可写权限分别设置。

长对话先显示最近 80 条，向上滚动后点「加载更早消息」。每次加载 80 条，一次指派和对应报告放在一起。切换页面时未发送的草稿保留在当前应用进程中。

### 在 Codex 里改了任务

从 Codex 直接续聊主会话后，回到 Turnraft 可在「来自 Codex」下看到新消息。原来的指派仍然保留。例如，主 Agent 最初让成员跑全部测试，你后来在 Codex 里改成只检查订单总价，这时点「核对指派」可以对照两条要求。

![使用模拟客户端核对最近的用户消息、原任务及成员权限](team-review.png)

- 要执行原任务，核对成员和权限后点「确认指派」。要改任务，点「取消」，在 Turnraft 给主 Agent 发送新要求。
- 在你查看期间主会话又有更新，旧确认会失效。Turnraft 刷新记录，保留未发送的草稿，取消勾选本轮自动执行。重新汇总也会显示最近的用户消息，已保存的报告保持原样。
- 在成员自己的 Codex 线程里追问不会改变这里的指派。工作区文件仍然共享。

命令行看到 `Codex conversation changed` 时，运行 `turnraft teams show RUN_ID`，核对 `desktop.messages` 和当前任务，再用返回的完整 `version` 操作。客户端应把版本当作不透明字符串，长度可能变化。

### 继续 Codex 成员会话

在协作记录里展开一条已执行的 Codex 指派，报告下方的「成员会话」对应本次任务。点它可复制完整 ID。macOS 上点同一行的「在 Codex 中打开」可以继续追问这次任务。页面顶部的入口仍然打开主会话。执行中的成员需先结束或取消，避免两个入口同时写入。

![模拟客户端示例，主会话和成员会话各有独立的打开入口](team-member.png)

- 想让主 Agent 继续统筹，请在 Turnraft 发送下一条消息。直接在 Codex 里追问成员，后续消息不会追加到协作记录，也不会自动触发另一轮指派。工作区文件仍然共享。
- 每次指派单独创建线程，包括同一成员再次接单或失败后重试。失败或取消时，已经收到的线程 ID 会保留。没有执行的指派、启动前失败的任务和以前的后台任务没有成员链接。
- 点击任务内的「检查 Codex 列表」可以核对成员 ID。该检查以本机 CLI 的项目和账号为准，桌面端的刷新时机和筛选条件可能不同。
- 此功能适用于协作对话中的 Codex 成员。其他客户端、一次性「生成分工」和 `TURNRAFT_CODEX_CHAT=exec` 模式继续使用原有流程。原生模式失败后不会自动改用另一种方式重跑任务。

### 继续 Claude Code 成员会话

在「协作」中展开已结束的 Claude Code 指派。点「成员会话」可复制 ID。在 macOS 上点「在终端继续」，核对工作区和权限后再打开原会话。只读成员可以读取和搜索文件，可写成员还能自动批准文件编辑。团队撤销写权限或移除成员后，原入口会停止启动该成员。终端可能使用不同的服务配置，发送下一条消息前请核对。

如果成员报错或你取消了正在执行的指派，先检查工作区有没有改动。看到「原会话已保留」后，可以在终端接着问，不会自动重发指派。想把后续结果交给主 Agent，可在「查看后续对话」中选一条回复引用到草稿。原任务仍显示失败或已停止。失败后选择「重新指派」会创建新任务，需要再次确认，不会接着执行旧会话。

![模拟模型不可用时，已保留的 Claude Code 会话和重新指派入口](claude-recovery.png)

每次获准的指派使用一个新的会话 ID。需要支持 `--session-id` 的 Claude Code CLI。关闭历史记录、还未写入指派就取消、文件写入不完整或本机无法核验记录时，没有续聊入口。旧记录不会按时间或标题猜测关联。此功能只适用于协作对话中的成员。

若你在终端按 Ctrl+C 中止了追问，点「刷新」可重新读取本机记录。Turnraft 能识别的中止轮次没有可引用的回复。客户端缺少结束标记时，Turnraft 会保留忙碌状态，请先在 Claude Code 核对原会话。

### 查看后续对话

在成员会话里继续提问后，回到 Turnraft 展开原指派，点「查看后续对话」。这里从本机读取该成员在原任务之后的用户消息和最终回复。默认打开最近 10 轮。点「更早的对话」向前翻页，点「刷新」重新查看最近记录。正在生成的轮次等结束后再显示，可识别的中止轮次有单独标记。Claude Code 只显示可核验的连续问答，分支回退或压缩导致消息链断开时会停止读取。

![从 Codex 2 后续对话中选择要引用的回复，使用合成会话](team-followups.png)

点某条回复下方的「引用到草稿」，Turnraft 会在已有草稿末尾追加这条回复和指派编号，同时关闭本轮自动执行。请检查引用内容和待确认的指派，再决定是否发送。发送新指令会取代待确认指派。草稿超过 32 KiB 时请手动选择需要的片段。已中止的回复、只读历史或无法继续的主会话不提供引用按钮。

查看和引用不会启动 Agent、更新原报告或发送模型请求。成员的后续消息可能含敏感内容。会话被归档、工作区变化、历史回滚或存在重复 ID 时，请在原客户端核对记录。

终端可用 `turnraft teams show RUN_ID` 查看 `chat.codex_threads` 或 `chat.claude_threads`。Claude Code 条目包含会话 `id` 与当时的写权限 `write`。按指派的 `call` 编号找到对应 ID，例如 `"2"` 代表第 2 次指派。仅 Codex 支持用 `turnraft codex-check codex:UUID --json` 核对列表。

```sh
turnraft teams member-history RUN_ID --call 2
turnraft teams member-history RUN_ID --call 2 --before 11
```

第二条命令请求第 11 轮以前的记录。使用上次输出的 `before` 值继续翻页，值为 `null` 时已到开头。命令行输出包含原文，请勿直接分享。

### 成员执行失败后重新指派

如果 Claude Code 报模型不可用，可以检查配置后重试，或改选组内其他成员。先检查工作区，失败的成员可能已改动文件。

1. 在失败记录下方选择成员。列表标出读写权限，默认选中原成员。
2. 点「重新指派」。Turnraft 保留原任务，生成新的待确认指派，此时不会调用模型。
3. 检查任务和权限，点「确认指派」后才执行。回复仍回到原来的主 Agent。若改变主意，可取消或发一条新指令。

![用临时目录和模拟客户端演示失败后改派给 Codex 2](team-reassign.png)

重新指派计入本轮四次上限，并关闭本轮自动指派。修改了协作组成员或权限后，需发送新指令。主 Agent 汇总失败时不会重跑已经返回结果的成员。

命令行先用 `teams show` 查看 `reassignable_call` 和 `version`。第二步会返回新版本号，确认时请使用它。

```sh
turnraft teams show RUN_ID
turnraft teams reassign RUN_ID --to codex:2 --version FAILED_VERSION
turnraft teams approve RUN_ID --version REVIEW_VERSION
```

### 只重新汇总已保存的报告

主 Agent 在收到报告后报错、取消或中断时，打开原协作记录，点「仅重新汇总」。展开成员的任务，核对结果后点「确认汇总」。取消不会调用模型。

![临时工作区和模拟客户端中的汇总确认窗口](team-summary.png)

- 对话只汇总本轮已收到的报告。最后一次指派仍在等待确认或执行失败时，先处理那次指派。一次性计划要等全部成员返回结果才能汇总。
- Turnraft 以只读权限调用原主 Agent 一次，关闭自动指派，不重跑成员，也不会撤销之前的文件改动。确认前请检查报告中是否有敏感内容。调用可能产生费用。
- Codex 原生对话沿用主线程，服务端可能接收到之前的会话历史。地址变化时需要单独确认。协作组或版本已变化时，请先刷新并核对记录。

命令行用 `show` 检查可用报告数 `summary_reports` 和当前 `version`。只有返回了报告数才能重试。将 `VERSION` 替换为本次查到的版本。

```sh
turnraft teams show RUN_ID
turnraft teams summarize RUN_ID --version VERSION
```

### 续聊前确认 Codex 服务

在 Turnraft 里续聊或确认指派时，如果 Codex 原生会话的服务地址或默认供应商变了，先核对接收方。旧版会话没记下原地址时，首次续聊也需要确认。取消不会发送新消息或执行成员，草稿和待确认的指派都会保留。

![核对续聊地址，使用模拟配置和测试工作区](team-destination.png)

- **换了地址**。同一个供应商标识可以指向另一个 API。继续对话可能把历史消息、工具调用和结果发送给新服务。弹窗仅展示协议、主机和端口。若主机相同但配置发生了变化，请检查完整地址和供应商标识。
- **换了默认供应商**。Codex 可能继续用原供应商恢复主会话，单独启动的 Codex 成员则使用当前默认服务。请核对两者。原供应商缺失时，可按下方说明临时使用已保存的方案。无法匹配时，请先恢复原配置或新建对话。
- **确认后仍被拦下**。确认只针对当前会话版本、消息或指派、成员权限、自动执行选项和目标服务。若这些信息或原生会话文件发生了变化，请重新核对。没有自动重发。
- **命令行**。`teams say`、`teams approve` 或 `teams summarize` 返回 `state: "destination_review"` 并以非零状态退出时，检查 `destination_review` 的 `previous`、`current`、`pinned` 和 `default_origin`。确认后在原命令末尾追加 `--confirm-destination TOKEN`，用 `destination_review.token` 替换 `TOKEN`。保留原来的 `--version`。

这些检查仅覆盖从 Turnraft 发起的 Codex 原生协作对话。其他客户端、旧版单向复制模式和独立的一次性计划各自使用其服务配置。

### 仅本次使用已保存的方案

例如，你用 Turnraft 切换到工作用的 API，创建了一条以 Codex 为主 Agent 的协作对话，之后又恢复了个人配置。现在想继续那条工作对话，可以保留个人配置，临时让主 Agent 使用工作方案。

![在原生会话中为主 Agent 选择临时方案，使用测试数据](team-once.png)

1. 在原协作记录里发送下一条消息，或确认待执行的指派。Turnraft 会检查原生线程绑定的供应商。
2. 如果缺少的是 `turnraft`，且有方案与上次记录的完整 API 地址匹配，核对名称、模型、主 Agent 的服务和当前默认服务。多个方案共用地址时需要手动选择。相同主机下的其他路径不会混入候选。
3. 点击「确认并发送」或「确认并指派」。临时方案只供本次主 Agent 操作使用，包括本次自动指派后接收成员报告的轮次。独立 Codex 成员仍按当前默认配置执行。后续发送或单独审批需要再次确认。取消时保留草稿和待审批任务。

此操作不改写全局 `config.toml`，也不会切换 Turnraft 中的活动方案。Codex 仍会保存正常的会话和模型记录。直接在外部客户端打开这条会话时，可能仍需恢复原供应商。若原记录缺少可核实的地址、原方案已被删除或同名供应商仍在配置中，不会尝试覆盖现有配置。

命令行遇到 `destination_review.temporary_profiles` 时，从中选择方案，将该项的 `token` 用于 `--confirm-destination TOKEN`。保留原命令的消息、版本和其他参数。更新方案或轮换密钥后，旧确认会失效。

### 从两个入口继续 Codex 对话

当主 Agent 是 Codex（含 Codex 2 等实例）时，协作对话通过本机 `codex app-server` 创建或恢复原生会话。macOS 上点「在 Codex 中打开」可继续同一条会话。旧版已经关联的对话沿用原 ID。尚未关联的旧记录可点「同步到 Codex」或运行 `turnraft teams codex RUN_ID`。

- 协作页打开时会定期检查本地记录，显示从 Codex 发出的消息和最终回复。下次从 Turnraft 发送时，主 Agent 由 Codex 恢复上下文。只有从 Turnraft 发起的当前请求可以触发指派，历史消息不会自动调用成员。
- 两个入口需要轮流发言。Codex 正在回复时请等它结束。如果 Codex 客户端仍占用会话，请先关闭该会话，回到 Turnraft 再发送。Turnraft 不会自动重新提交请求。取消时会短暂等待 Codex 返回对应轮次的结束事件。若客户端异常退出且仍提示忙碌，请先在 Codex 中确认状态。
- 成员只收到指派和职责。主 Agent 会在同一原生会话中接收回报。完整的分工、成员原文及失败信息可在 Turnraft 查看。
- 一次性「生成分工」沿用原流程。旧版 Codex 客户端可设置 `TURNRAFT_CODEX_CHAT=exec` 为未切换至原生模式的对话启用旧的单向复制流程。

工作区路径旁的标识显示当前会话的来源。点击标识会复制完整的 Codex 线程 ID，可以和 Codex 里的 ID 核对。它只表示线程来源，无法保证客户端侧栏已刷新。`turnraft teams show RUN_ID` 的 JSON 字段 `codex_origin` 也提供相同信息。

| 标识 | 字段值 | 含义 |
| --- | --- | --- |
| Codex 原生会话 | `native` | Codex 创建并管理的线程，后续消息继续使用同一 ID |
| Codex 副本 | `copy` | Turnraft 将历史记录写入独立线程，未重新调用模型 |
| Codex 副本已接续 | `resumed_copy` | 早期记录来自副本，之后由 Codex 原生恢复该 ID |

在同一工作区保留主 Agent 时，修改成员、职责或权限后可以继续原对话。下一条新消息按页面上显示的最新配置执行，旧指派不会自动重试。命令行在 `turnraft teams say` 后加 `--use-current-team` 可采用当前配置。

![在临时工作区实测 Codex 指派另一个 Codex，界面回放两轮真实记录](team-chat.png)

[查看 Codex 指派 OpenCode 的实测记录](team-mixed.png)。OpenCode 在隔离配置中使用本机 Ollama 的 Qwen3 8B 读取测试文件。

需要一次性分配给所有人时，仍可在新任务中点「生成分工」。主 Agent 只读制定计划，每位成员执行一次，再由主 Agent 按所设权限整合结果。[分工示例](team-plan.png) 和 [汇总示例](team-result.png) 使用固定测试回复。

### 检查 Codex 列表

复制到 Codex 后可在完成窗口点「检查 Codex 列表」。已有会话可右键选择同名操作。在协作组里，入口就在 Codex 线程 ID 旁边。点击 ID 可以复制它，方便核对两个客户端里的会话。

![用本机 Codex CLI 在隔离目录里复现未收录的副本](codex-list.png)

检查会启动本机 Codex CLI，只查询指定 ID。若提示「本地文件已找到，索引中还没有这条会话」，点「刷新索引」。Turnraft 让 Codex 读取一次线程元数据，再按当前项目和账号查询列表。读取成功后仍需在列表里找到同一 ID，才会显示已找到。不会调用模型续聊、改写对话正文或创建新副本。

| 结果 | 下一步 |
| --- | --- |
| `listed` | CLI 列表已找到。桌面端仍未显示时，核对账号、项目路径和 `CODEX_HOME`，再重新打开项目 |
| `unindexed` | 刷新索引。若仍未找到，请检查 CLI 版本及本地目录，避免反复复制 |
| `archived` | 在 Codex 中查看归档，按需恢复 |
| `account_filtered`、`provider_filtered` | 核对创建线程时使用的账号或模型供应商 |
| `non_interactive` | 后台线程未列入交互会话列表 |
| `project_mismatch`、`conflict` | 核对项目是否移动、文件头和 ID 是否相符、同一 ID 是否对应多个文件 |
| `unavailable` | 暂时无法核实，请检查 Codex CLI 版本与本地配置，稍后重新检查 |
| `missing`、`cli_missing` | 前者检查本地会话文件和数据目录，后者检查 CLI 安装和 PATH |

命令行也可以检查。请用具体的 Codex 线程 ID 替换 `UUID`，协作任务 ID 与线程 ID 不同。

```sh
turnraft codex-check codex:UUID --json
turnraft codex-check codex:UUID --refresh --json
```

结果中的 `refresh_attempted` 表示是否请求过元数据读取，`custom_home` 表示是否使用自定义数据目录。状态已正常时重复执行不会再次请求刷新。检查依赖本机 Codex 的 `thread/list` 过滤功能，旧版本可能不支持部分筛选。CLI 的列表与桌面端侧栏可能不同步。

### 批量检查 Codex 会话

在项目页勾选会话后点击「检查 Codex 列表」，按钮旁的数字只统计已选的 Codex 会话。如果刚刚完成项目复制，也可以在结果窗口点击该按钮，仅检查本次成功创建的 Codex 副本。打开项目或复制本身不会启动检查。

![在隔离项目中完成一条刷新，另外三条等待刷新](codex-batch.png)

1. 检查窗口按状态分组。只有「待刷新」组可以勾选，首次检查默认选中该组全部会话。点击右侧的短 ID 可复制完整线程 ID。
2. 取消不需要处理的会话，点击「刷新所选索引」。Turnraft 重新核对文件与项目，再让 Codex 读取仍未收录的元数据。它不会改写对话正文、重新调用模型或创建重复副本。
3. 查看更新后的统计。其余会话保留上次的检查结果。单条读取失败时，其他会话可以继续。若列表分页异常，受影响的会话将显示「无法核实」。重新打开检查窗口可以重查整个选择范围。

以下命令分别检查两个指定 ID、当前项目，以及刷新该项目中未收录的会话。项目路径请使用绝对路径。程序按本地会话文件头里的项目目录精确匹配，排除嵌套项目和没有可识别文件头的记录。已移出活动目录的归档会话可按 ID 单独查询。

```sh
turnraft codex-check codex:UUID1 codex:UUID2 --json
turnraft codex-check --project "$PWD" --json
turnraft codex-check --project "$PWD" --refresh --json
```

传入多个 ID 或使用 `--project` 时，JSON 按 `codex:UUID` 列出各条的状态和标志。空项目返回 `{}`。只传一个 ID 时保留原有返回格式。每次检查复用一个 Codex 进程，每批最多查询 100 条，遇到更多会话会自动分批。自动化脚本应逐条核对 `status`，尤其留意 `unavailable`。

### 写入与隐私

- 新建组默认全员只读。勾选「可写」后，主 Agent 在对话中可直接修改文件，指派确认只约束成员的启动。旧组保留已设置的权限。命令行创建时需用 `--write` 指定可写的 Agent。
- Turnraft 通过 CLI 参数或本次进程的配置请求读写权限。Codex 使用 sandbox 选项，Claude Code 和 Qoder CLI 限制内置工具，OpenCode 使用[权限配置](https://opencode.ai/docs/permissions/)。这些限制由客户端执行。Turnraft 不提供独立的操作系统沙箱，客户端的插件、项目配置和钩子仍可能运行。只在可信项目中使用。
- 同一台机器、同一用户下，Turnraft 会锁定正在执行的工作区目录。其他应用、嵌套项目和手动运行的 Agent 不受此锁限制。成员失败时后续步骤停止。单步超时为 15 分钟。可以取消任务，之前写入的文件会保留，重试前请检查实际改动。
- 调用 CLI 可能产生费用，任务文本、文件内容和上游回复可能发送到各自配置的模型服务。组、分工、任务和输出以明文保存在 `~/.turnraft/teams/`。删除协作组会保留任务记录。原生客户端还可能保留各自的会话。请勿在任务中包含密钥。

### 命令行协作

```sh
turnraft teams list
turnraft teams create pair --workspace "$PWD" --lead codex --members codex:2 --write codex:2 --role codex:2=开发
turnraft teams chat TEAM_ID "让第二个 Codex 给购物车补回归测试"
turnraft teams approve RUN_ID --version VERSION
turnraft teams say RUN_ID "再让它复查测试覆盖" --version LATEST_VERSION --auto

turnraft teams create review --workspace "$PWD" --lead codex --members claude,opencode --write codex --role claude=逻辑审查 --role opencode=测试建议
turnraft teams plan TEAM_ID "检查购物车和结算页的折扣计算"
turnraft teams show RUN_ID
turnraft teams approve RUN_ID --version VERSION
turnraft teams cancel RUN_ID
turnraft teams remove TEAM_ID
```

将 `TEAM_ID` 换成创建时返回的 `id`。用 `chat` 或 `plan` 返回的 `id` 作为 RUN_ID。每次继续或确认都要用最近一次返回的 `version`，可通过 `show` 查询。仅在状态为 `review` 时调用 `approve`。在 `plan` 后加 `--auto` 可直接开始执行。运行期间可在另一终端用 `list` 获取任务 ID，使用 `show` 查看进度或 `cancel` 取消。

## 整理会话

右键左栏中的会话或项目，或点击行末的「…」。用键盘时，按 Shift + F10 打开菜单，方向键选择，回车确认，Esc 关闭。

![会话右键菜单，使用隔离目录中的示例数据](context-menu.png)

- **会话**可以重命名、置顶、归档，或复制会话 ID 和项目路径。搜索同时匹配新旧标题。再次打开「重命名会话」可恢复原标题。
- **项目**可以置顶、复制路径或打开「批量复制」。勾选多条会话后也可选择「归档所选」。
- **已归档**入口在左栏会话数量旁。普通列表和批量复制默认排除已归档会话。进入归档列表后，可单独或批量取消归档，也可直接从归档列表创建副本。

重命名、置顶和归档仅保存在 Turnraft 桌面端的本地存储中，不会修改 Agent 的原始记录、项目路径或用量统计。命令行直接读取原始记录，不应用桌面端的别名和归档筛选。

## 复制项目环境

右键项目，选择「复制项目环境」，指定来源和目标。在预览里逐项勾选，核对路径、规则差异、技能文件清单和 MCP 命令。会话保留原工作目录。项目环境只包含下列可识别的记录，不会复制源码、工作树或依赖。

![使用临时项目演示环境复制](environment.png)

- 默认选择当前列表状态下的项目会话、规则和项目技能。环境复制遇到已有规则文件、同名技能或服务器时跳过。不同项目项分别执行，失败后保留已成功的项目项。同一批 MCP 服务会合并写入。
- 「项目记忆」是按项目和 Agent 保存在 Turnraft 本机目录的 Markdown 笔记。可在「规则」选择项目后编辑。不会读取或修改客户端内部记忆库。
- 可选的 API 方案只预填当前启用且协议匹配的名称、模型、端点等公开字段。密钥需在目标编辑器单独输入并保存。客户端的专用扩展字段可能需要手动调整。

## 搜索、继续和导出

在「项目」里打开会话，点标题旁的放大镜或按 ⌘ F（Ctrl F）即可查找当前会话。输入文字后会按原文逐处匹配，忽略大小写。查找范围包含尚未显示的消息、代码、工具名、调用 ID、参数和结果，不检索图片数据。查找词只保留在当前阅读器中。

- 按 Enter 跳到下一处，按 Shift Enter 跳到上一处。到达首尾后会循环。命中工具记录时自动展开对应调用或结果。
- 查找词横跨排版标记时，该条消息临时显示原文。按 Esc 关闭查找，恢复原排版。复制消息始终使用原文。
- 会话超过 80 条消息和记录时，标题旁会出现上下箭头，点击即可跳到首尾。

![在 8,001 条示例消息和 5,000 条工具记录中定位一次工具结果](reader-find.png)

按 ⌘ ⇧ F 打开「搜索」。先选 Agent，再选该 Agent 下的项目。项目按完整目录区分，切换 Agent 时清除项目筛选。留空关键词可查看筛选范围内最近的 100 条会话。

输入关键词并按回车，可搜索消息、代码、工具名、参数、输出和调用 ID。输入同一个调用 ID 可以找到关联的调用和返回结果。搜索按字面内容匹配，忽略大小写。每条消息或记录显示首次匹配，最多显示 500 条。工具名或正文和 ID 同时命中时，优先显示工具名或正文。搜索不保存全文索引。

![按 Codex 和项目筛选，打开同一会话中的三处匹配。使用隔离目录中的虚构记录](scoped-search.png)

点击结果会展开工具记录并高亮匹配文字。顶栏左右箭头按结果列表顺序切换，可以跨会话。点「返回搜索结果」、左侧「搜索」或按 ⌘ [（Alt ←）回到刚查看的那一行。关键词、Agent、项目筛选和滚动位置都会保留。按 ⌘ ⇧ F 则会重新加载搜索页。

![从第 2 条搜索结果定位到工具输出，顶栏可返回或切换结果](search-return.png)

同一会话内切换结果会复用当前预览。重新进入或切换到另一个会话时，Turnraft 会读取原文并核对项目、记录类型、匹配位置和片段。若原文已变化或无法读取，点击该行下方的「重新搜索」更新列表。

如果同一个 Agent 下存在重复会话 ID，Turnraft 会将有冲突的条目计入不可读数量，避免把不同文件中的标题和内容混在一起。请先核对来源和备份，再将重复文件移出扫描目录。

- 在 Codex、Claude Code、Qoder CLI 和 OpenCode 会话上右键选「在终端继续」。macOS 可能要求允许控制终端，需要先安装对应 CLI 并信任项目。
- 「存储」按正文和工具文本大小排序，标出疑似重复和 90 天未更新的会话。JSONL 另列文件大小。数据库会话只统计文本量。归档只改变 Turnraft 中的显示，不释放磁盘空间。

### 导出会话

右键会话，选择「导出会话」。可以保存为 Markdown、[离线 HTML](export-file.png) 或 JSON。HTML 支持深浅色与展开工具详情，所有格式都只保留图片描述，不写入内嵌图片数据。

![导出会话前核对隐藏的记录数与文件大小](export-review.png)

默认把匹配常见凭据格式的整条记录及相同编号的工具调用和结果替换为 `[REDACTED]`。私钥分散在多条记录时，从起始标记隐藏到结束标记，找不到结束标记时隐藏到会话末尾。主目录会缩写成 `~`。JSON 中隐藏的记录只保留原角色、时间和占位符，不含工具名称、编号或参数。统计按记录计数，路径缩写不计入被替换的记录。

关闭隐藏后，需要单独确认导出原文。更换格式或会话有更新时，请重新核对。保存时选择与格式匹配的新文件名。已有文件不会被覆盖。规则可能误报或漏报，分享前请检查文件，尤其是路径、代码、附件引用和未识别的凭据。

## MCP、规则与备份

![MCP 示例服务，使用本机临时配置](mcp.png)

| Agent | MCP 用户配置 | MCP 项目配置 | 规则 |
| --- | --- | --- | --- |
| Codex | `~/.codex/config.toml` | `.codex/config.toml` | 用户及项目的 `AGENTS.md` |
| Claude Code | `~/.claude.json` | `.mcp.json` | 用户及项目的 `CLAUDE.md` |
| Cursor | `~/.cursor/mcp.json` | `.cursor/mcp.json` | 项目 `.cursor/rules/*.mdc` |
| OpenCode | — | — | 用户配置旁的 `AGENTS.md` |

- 添加、停用、重新启用和跨 Agent 复制普通 stdio 或 HTTP 服务。停用时将配置保存在本地快照并从原文件移出。环境变量可单独设置或删除。复制省略变量值，特殊认证和权限配置会被拒绝。检查启动参数和 URL 中的敏感内容，避免将凭据写入版本库。Codex 用户配置有活跃 API 方案时，先恢复原配置再修改 MCP。
- 「检查命令」只检查程序路径。「运行测试」会先弹出原生确认框，确认后执行本地程序并传入其配置的环境变量。只运行信任的服务。HTTP 测试向指定地址发送无凭据的初始化请求。测试不会调用服务提供的工具。测试超时为 8 秒。
- 「规则」可编辑、跨格式复制和查看差异。Cursor 文件头会转换，复制前请复查作用域。项目列表来自已有会话，项目配置是否生效仍取决于目标 Agent 的信任与加载设置。
- 「备份」可以手动创建快照。Turnraft 在切换原生 API 配置、写入规则、项目笔记或 MCP 文件前也会自动保存原文件。选择版本可预览差异，恢复前再次保存当前文件。原生配置只展示变动字段和字节数。快照可能包含明文密钥，保存在本机 `~/.turnraft/`，请勿共享。

### 查看与清理快照

在「备份」中选择 Agent 和文件类型。选择 MCP、规则或项目记忆时，先核对左侧作用域与页面上的路径。Codex 的用户 API 和 MCP 共用同一份配置，两个入口看到的也是同一组快照。

列表显示每个版本的创建原因、时间、编号前八位和快照文件大小。悬停可看完整编号。「与当前文件相同」只比较文件正文。「重复」表示存在更新的版本，且文件正文和关联的 API 恢复状态都相同。统计包含快照内部保存的配置与元数据，跳过不能读取的条目。显示的字节数可能与文件系统实际释放的磁盘空间不同。

![使用临时配置预览快照清理范围](backup-cleanup.png)

1. 点「清理快照」，选择重复版本、30 天前或 90 天前的自动快照。手动快照、停用 MCP 时创建的快照、最近 5 份普通自动快照和无法识别的记录会保留。
2. 默认不勾选任何版本。逐份勾选，或全选后取消要保留的项。删除按钮显示选中数量和总大小。**永久删除无法撤销**。没有后台定时清理。
3. 预览后，如果配置或快照已变更，重新打开清理窗口核对。部分删除失败时，请刷新列表查看保留的版本。

#### 命令行

```sh
turnraft backups list codex --json
turnraft backups create codex
turnraft backups list claude --kind mcp
turnraft backups list codex --kind rules --project "$PWD"
turnraft backups clean codex --policy duplicates
turnraft backups restore codex SNAPSHOT_ID
```

`create` 直接保存一份手动快照。`clean` 和 `restore` 默认预览，确认时在原命令末尾添加 `--version TOKEN`，使用本次预览的 `version`。清理策略还可选 `older-30` 和 `older-90`。**命令行确认清理时默认删除预览中的所有候选项**，可重复添加 `--only SNAPSHOT_ID` 限定范围。请使用完整编号。恢复会先保存当前文件，再用快照替换整个文件。规则和笔记的预览含正文，请勿公开。

## 桌宠工作室

从左侧「桌宠」进入，先选角色，再用画面左上角的「小屋」或「花园」切换场景。工作室会记住场景，桌面上的角色位置保持不变。点击画面里的显示器图标可以预览桌面效果。在左栏选择展示位置，再点「启用桌宠」或「应用更改」。默认不开启。内置纸船猫和原创小团雀。小团雀同时是[制作 Skill](../skills/turnraft-pet/SKILL.md) 的可运行示例。

![桌宠工作室内小团雀正在洗澡，使用示例 Token 统计](pet-care.png)

也可以查看[花园场景](pet-garden.png)与[桌面位置预览](pet-studio.png)。场景、食物和玩具插画均为本地资源。

在「动作预览」中可以免费试播洗澡、吃鱼和吃饭，不改变积分或属性。要实际照顾桌宠，请点击下方的食物、洗澡或陪玩按钮。洗澡时会出现花洒、泡泡和小黄鸭，进食时会分几口吃掉小鱼干或饭团。角色包可提供 `wash` 和 `eat` 动作，只有静态图的角色也会显示道具。开启系统减少动态效果后显示静态画面。

右键桌宠打开[快捷菜单](pet-quick.png)，也可以在工作室照顾当前预览的角色。每只桌宠独立记录饱腹、清洁和心情，基础值每小时分别减少 4、2、3 点，离线时间也会计入。低至 0 不会丢失角色。

### 积分和成长

按本地时间只统计当天用量，每达到一档得 1 分。八档依次为 10 万、50 万、200 万、500 万、1500 万、4000 万、1 亿和 2 亿 Token。每天最多从 Token 获得 8 分，工作每天另得最多 3 分。所有角色共用钱包，余额上限 16 分。达到余额上限时跨过的档位不会在消费后补发。首次使用赠 4 分，旧版用户最多带入 4 分，原账本保留在本机。打开工作室或刷新用量可更新余额，桌宠启用时每 5 分钟同步。

| 操作 | 积分 | 效果 |
| --- | ---: | --- |
| 小鱼干 | 1 | 饱腹 +18，心情 +4 |
| 饭团 | 3 | 饱腹 +60，心情 +8 |
| 洗澡 | 2 | 清洁 +50，心情 +6 |
| 陪玩 | 0 | 心情 +15 |

饱腹或清洁已满时不会扣分。余额不足且相应数值低于 20 时，小鱼干或洗澡免费。每天首次喂食、洗澡、陪玩各增加 1 点亲密度。亲密度达到 3 和 9 分别解锁纸飞机和烟花。吹泡泡和萤火灯可在工作室分别花 6 和 10 分购入，一次购买所有角色共享。

### 学习、工作与旅行

在桌宠工作室选中角色，打开 [学习](pet-study.png) 或 [工作](pet-job.png)。每只角色同时能做一件事，活动持续 30 秒到 3 分钟。退出后按本地时钟继续计时，回来点击「领取」一次结算精力和奖励。中途取消不扣精力，也没有奖励。学习、工作和旅行每只每天合计最多获得 24 XP，和照顾、游戏分别计算。工作是桌宠的模拟活动，不会启动 Agent 或消耗 Token。

| 课程 | 学满 1 课时解锁岗位 | 学满 3 课时解锁旅行 | 纪念品 |
| --- | --- | --- | --- |
| 海图课 | 灯塔值班 | 风帆海角 | 贝壳书签 |
| 自然课 | 花房园丁 | 萤火森林 | 萤光瓶 |
| 音乐课 | 海岸乐手 | 夏夜花会 | 花火明信片 |

新角色可以直接去码头帮工。每次工作赚 1 分。每个岗位单独累计，出勤 3 次晋升熟练，9 次晋升资深，精力消耗从 20 降到 15、10。工资按领取日计入所有角色的共享限额。如果工作期间钱包或今日工资额度已满，可以等有额度后再领，或放弃该次工作。

精力上限 100，离线也会每小时恢复 5 点。上课消耗 15 点，旅行消耗 10 点并恢复 15 点心情。打盹 30 秒恢复 30 点精力，睡觉 90 秒恢复 80 点精力和 10 点心情。

### 等级与属性

在桌宠工作室选择角色，就能在预览旁查看等级和属性。右键桌宠，点击左上角的等级，也能直接回到工作室里的当前角色。每只角色单独升级。旧角色每 1 点亲密度折算 10 XP，保留原有亲密度、玩具和积分。

每天首次喂食、洗澡、陪玩各获得 10 XP。当天手动陪玩的前 3 种不同游戏，每种额外获得 5 XP，照顾和游戏每天合计最多 45 XP。自主玩耍不产生经验。升到 2 级需要 30 XP，之后每升一级所需经验增加 10 XP，最高 16 级。可查看[深色模式下的满级示例](pet-attributes.png)，图中使用模拟数据。

每升一级得 1 个属性点。每项最多分配 5 点。点击加减号立即保存，点击「重置」免费收回当前角色的全部属性点。

| 属性 | 每点效果 | 满点效果 |
| --- | --- | --- |
| 体质 | 饱腹消耗减少 6% | 每小时消耗 2.8 点 |
| 灵巧 | 步行速度提高 6% | 步行速度提高 30% |
| 乐观 | 心情消耗减少 6% | 每小时消耗 2.1 点 |

### 自主玩耍与位置

桌宠会自己拍球、逗蝴蝶、听音乐、看书、打盹，也会使用已解锁的玩具。每次玩约 6 秒，休息 3 至 7 秒再选择活动。心情差时更喜欢拍球或听音乐，饥饿时更常打盹或看书。固定位置、刘海和角标模式都在原地玩耍。自动活动不消费积分，不调用模型。系统减少动态效果时关闭自动活动。

- **贴地散步**是新用户的默认模式。右键选择「贴地散步」，桌宠会沿当前显示器可用区域的底边左右走，到边缘折返，途中停下来玩耍。底部常驻 Dock 时沿其上沿走。
- **自由散步**会在当前显示器可用区域内随机走动和休息。鼠标悬停时暂停移动，打开菜单或收到消息时暂停玩耍。单击互动，双击打开消息，悬停后可点 × 隐藏。
- **窗沿散步**在 macOS 的「贴地散步」中可用。右键点「跳上窗沿」，或把桌宠拖到窗口上方松手。她会落在脚下最近的可见窗沿。窗口上方需留出至少 162 点空间。只在本机计算普通窗口的位置和遮挡，不读取窗口标题或截图。系统开启减少动态效果时直接到达落点。
- **惯性抛掷**在 macOS 上，拖着桌宠往上或斜上方甩，在手还在移动时松开。她会沿松手方向飞出，越过最高点后落在途经的可见窗沿或地面。碰到屏幕边界会回弹，落地后会滑行一小段。停稳再松手可让她自然下落。按住 Shift 拖动可固定，开启「减少动态效果」会跳过抛掷动画。
- **窗口托举**在 macOS「贴地散步」中自动生效。向上拖动脚下的窗口，或让另一扇露出的窗沿从下方经过脚底，桌宠会被托起来。站在地面时可以把窗口标题栏拉到脚边再向上推。横向移走、最小化或顶部空间不足时，桌宠会落向下一个可见窗沿或地面。
- **沿窗攀爬**时，将两个窗口摆成高低错落的台阶，让较高窗口的侧边接到较低窗口的上沿。桌宠在低处沿窗散步，靠近左右两侧的可攀爬边缘时会抓住它，爬上去后继续走。可以连续攀爬多层。被遮挡、隔空或顶部空间不足的窗沿不可攀爬。按住桌宠可打断，Shift 拖动可固定。角色包可选提供面向右方的 `climb` 动作，未提供时复用悬挂或互动动作。
- **沿窗下滑**走到窗口左、右边缘时自动触发，也可以把桌宠拖到窗口侧边外侧松手。滑到下方的窗沿会落脚，滑到窗口底部或窗口移走、被遮挡时会松手下落。远离窗边松手则直接下落。
- **固定位置**按住 Shift 拖到想放的位置，或右键选择「待在这里」。普通拖动松手会切回贴地散步。重启后会尝试恢复上次的固定位置。右键可切回「贴地散步」或「自由散步」。
- **刘海旁**将角色挂在当前屏幕工作区上沿靠近中央偏右的位置。没有刘海的屏幕使用同样位置。可同时勾选「菜单栏显示角色和未读红点」。
- **角标下方**根据 Turnraft 菜单栏图标的实际位置对齐。按住 Shift 拖出悬挂位置即可固定。
- **仅菜单栏**保留头像，隐藏浮窗。收到消息时叠加红点，打开消息页后清除。菜单栏可以切换桌宠显示或打开工作室。

### 让本机 Agent 制作

打开[「用 Agent 制作」](pet-maker.png)，输入外观、动作、悬挂方式，可选择一张有权使用的 PNG 或 WebP 参考图。选择 Codex CLI、Claude Code 或 OpenCode，确认后在 macOS 终端启动。需要已安装并登录对应的 CLI。若终端无法启动，仍可复制工作目录和制作指令，交给其他 Agent。

每次创建独立的 `~/.turnraft/pet-studio/<ID>/` 目录，含需求、参考图副本、Skill 与示例。所选 Agent 可能将这些内容发送给模型服务商并产生费用。工作室打开时会检查最近一次任务的 `output/pet.json` 和图集，完成后展示预览，由用户决定是否启用。工作目录保存在本机，重启后可以刷新重新读取。

### 用 Agent 扩展玩法

在「桌宠 → 扩展」点「查看示例」，可以先预览[星空邮局](pet-gameplay.png)。读完星图后投递两封信，就能追逐彗星并收集尾羽。无需调用模型。

1. 点「用 Agent 扩展」描述新玩法。也可以选中已有玩法包后点「用 Agent 修改」。修改会把当前玩法定义复制为 `base-gameplay.json`，不带角色进度。
2. 选择 Codex CLI、Claude Code、OpenCode，或仅创建工作目录交给其他 Agent。工作目录含[玩法规范](../skills/turnraft-pet/GAMEPLAY.md)及[示例](../skills/turnraft-pet/assets/gameplay.json)。启动 CLI 可能把需求与玩法定义发给模型服务商并产生费用。
3. 制作完成后点「读取作品」，读取最近制作目录的 `output/gameplay.json`。其他目录可点「导入玩法」选择文件。预览确认后才安装或更新。命令行可用 `turnraft pets check-gameplay 文件路径` 检查。
4. 活动可以是学习、工作、旅行、休息或任务，支持前置条件、内置动作、台词、纪念品、精力和奖励。安装后在「扩展」里开始活动，所有角色可用，进度各自保存。积分、经验沿用原上限。只读取声明式 JSON，不执行扩展脚本。
5. 同 ID 的更新需要更高版本号。停用、移除和更新会保留原有进度，重新安装同 ID 包可继续。仍有角色在进行该包的活动时，先领取或取消。

### 自行定制或导入

「导出制作 Skill」会在选定文件夹中创建 `turnraft-pet/`，可交给其他 Agent 或安装到技能目录。内含一个无需安装第三方 npm 包的 Node.js 示例。桌宠包只包含清单与图片。制作脚本供作者编辑，Turnraft 加载角色时不执行脚本。

```sh
turnraft pets kit .
node turnraft-pet/scripts/draw.mjs my-pet
turnraft pets check my-pet
turnraft pets import my-pet
turnraft pets list
```

- **角色包**选择含 `pet.json` 和同目录 PNG / WebP 图集的文件夹。支持 [Codex 常见九行动作包](https://github.com/savanna0425/llm-pet) 与 [十一行图集](https://github.com/xiongxianzhu/chatgpt-pets) 的标准单元格尺寸。读取待机、工作、完成、失败、挥手等动作。未定义的动作回退到待机。不会自动下载第三方角色。
- **单张图片**直接选择 PNG 或 WebP，无需手写清单。静态图只有待机画面。图片最大 20 MiB、4096 × 4096。拒绝越界帧、全透明帧、远程地址、路径穿越与符号链接。
- **来源**导入后只向 `~/.turnraft/pets/` 写入独立副本。工作室也只读发现 `$CODEX_HOME/pets`（默认 `~/.codex/pets`）已有目录。完整的自定义动作清单见[示例 pet.json](../skills/turnraft-pet/assets/example/pet.json)。

## 消息与预算

[「消息」](notifications.png)保留最近 100 条本地通知。可选择只在应用内显示、发送所有桌面提醒或只提醒失败和预算超限。桌面提醒通过 macOS 脚本通知发送，受系统通知权限和专注模式影响。消息不会带上对话正文。

开启回复监听后，应用运行期间每 15 秒检查近期变动的会话末尾，识别 Codex 的 `task_complete` 和 Claude Code 的 `end_turn`。每次轮询同一会话合并为一条。没有对应完成事件时可能收不到提醒。开启每日预算后每 5 分钟按本地日期检查已计价用量，超限提醒不阻止请求。输入 0 关闭预算。

菜单栏还提供最近会话、API 切换和今日用量入口。退出 Turnraft 会停止监听和桌宠。默认不开启桌面通知和回复监听。

## 管理技能

打开「技能」，从左栏选择 Agent，按名称、目录名或描述搜索。点击技能查看 `SKILL.md` 原文和文件清单，点击路径可复制路径。右键或点行尾「…」选择「复制到」，也可勾选多项一起复制。选择目标后，核对目标路径和实际复制数量，再点「确认复制」。

![技能列表，使用临时目录中的示例技能](skills.png)

Turnraft 读取下列用户目录中形如 `<技能文件夹>/SKILL.md` 的技能。左侧选择项目后还会读取该项目的 .agents、.claude、.cursor、.qoder、.opencode 和 .trae 下的 skills 目录。插件缓存暂未纳入。列表按文件所在目录分组，Agent 自行从其他目录加载的技能不会重复列出。

| 来源 | 命令行标识 | 默认路径 |
| --- | --- | --- |
| Codex | `codex` | `~/.codex/skills` |
| Claude Code | `claude` | `~/.claude/skills` |
| Qoder CLI / New Qoder | `qoder-cli` 或 `new-qoder` | `~/.qoder/skills` |
| OpenCode | `opencode` | `~/.config/opencode/skills` |
| Cursor | `cursor` | `~/.cursor/skills` |
| TRAE | `trae` | `~/.trae/skills` |
| 共享目录 | `shared` | `~/.agents/skills` |

- **复制**会保留整个文件夹，包含脚本、参考资料、模板和隐藏文件。请先检查文件清单，避免带入凭据。Turnraft 不执行脚本，也不会安装外部依赖或改写 Agent 专用指令。目标 Agent 可能需要重新加载才能发现副本。
- **冲突**会跳过。目标已安装或已停用的技能占用同一目录或同一技能名时，不会覆盖。批量复制中多个来源的同名项也会跳过。含符号链接、特殊文件或确认前发生变化的技能会被拒绝。
- **停用**会把文件夹移到与 `skills` 同级的 `skills.turnraft-disabled`。可在「已停用」中重新启用。对共享目录的改动会影响所有读取该目录的 Agent。
- **内置**单独展示 Codex 的 `skills/.system` 和 Cursor 的 `skills-cursor`。可查看、复制，不能停用或写入。

![选择目标并确认复制，示例数据来自隔离目录](skill-copy.png)

命令行使用 `来源:文件夹名` 定位技能。`--dry-run` 仅检查目标和文件数量，去掉后才会写入。

```sh
turnraft skills list
turnraft skills show codex:api-review --json
turnraft skills copy codex:api-review --to claude --dry-run
turnraft skills copy codex:api-review --to claude
turnraft skills disable claude:api-review
turnraft skills enable claude:api-review
```

「安装技能」可选择本机文件夹，或填写公开 HTTPS Git 仓库地址和可选的技能子目录。Git 安装需要本机 Git，使用默认分支，预览和确认时各拉取一次。若期间发生变化会中止写入。通过安装入口添加的技能可右键检查来源更新。「同步到其他 Agent」可同时选择多个目标，按文件查看新增、变更和删除。明确确认更新后才会替换同名目录，旧版保留在目标目录旁的隐藏文件夹中，结果页会显示路径。

## 把技能打包为插件

在「技能」中勾选多个技能，点「打包为插件」。可以跨 Agent 选择，切换搜索词会保留勾选。填写插件名、版本、描述和作者，展开文件清单，确认后保存到 `~/.turnraft/plugins/library/`。打包会复制完整目录，包括脚本、资源和隐藏文件。分享前请检查凭据、私有内容和分发许可。

![用三个示例技能创建插件](plugin-create.png)

在「技能 → 插件」中按名称或成员搜索插件，选择版本和目标目录。插件保留打包时的快照，原技能后续的修改不会同步到快照。更新时重新勾选技能，使用相同插件名和新版本号。归档或恢复只移动该版本，不会撤销已经复制的技能。

![整包管理，使用隔离测试目录中的示例技能](plugins.png)

- **复制整包技能**将缺失的成员复制到所选 Agent 的用户或项目技能目录。已有且内容一致的技能保留当前启停状态。发现冲突会停止，不覆盖本地修改。
- **整包启停**在所有成员就绪后可用。操作也会影响目标中原本存在、内容完全相同的技能。请核对确认框中的路径。Turnraft 不会修改客户端的原生插件开关或缓存。
- **导出 ZIP**会创建一个独立的本地插件市场，包含 [Codex 插件清单](https://developers.openai.com/plugins/build/plugins) 和 [Claude Code 插件清单](https://code.claude.com/docs/en/plugins/manifest-reference)。ZIP 不包含 Turnraft 的内部收据。解压后可通过客户端安装，避免和直接复制到同一客户端的技能重复加载。

命令行示例使用两个已有的示例技能。打包、复制及启停支持 `--dry-run` 预览。

```sh
turnraft plugins pack review-kit@1.0.0 codex:api-review claude:doc-writer --author Turnraft --description 'Review code and documentation'
turnraft plugins list
turnraft plugins show review-kit@1.0.0
turnraft plugins install review-kit@1.0.0 --to cursor --dry-run
turnraft plugins install review-kit@1.0.0 --to cursor
turnraft plugins disable review-kit@1.0.0 --to cursor
turnraft plugins enable review-kit@1.0.0 --to cursor
turnraft plugins export review-kit@1.0.0 review-kit.zip
turnraft plugins archive review-kit@1.0.0
turnraft plugins restore review-kit@1.0.0
```

如需注册原生插件，请将 ZIP 解压到稳定位置，按需选择对应客户端的两条命令。使用插件库路径直接注册时，归档会改变该路径。

```sh
unzip review-kit.zip
codex plugin marketplace add "$PWD/review-kit-1.0.0"
codex plugin add review-kit@turnraft-review-kit

claude plugin marketplace add "$PWD/review-kit-1.0.0"
claude plugin install review-kit@turnraft-review-kit
```

## 会话支持范围

| 工具 | 命令行标识 | 读取 | 写入 | 使用说明 |
| --- | --- | --- | --- | --- |
| Claude Code | `claude` | ✓ | ✓ | `claude --resume UUID` |
| Codex | `codex` | ✓ | ✓ | `codex resume UUID` |
| Qoder CLI | `qoder-cli` | ✓ | ✓ | 读取新旧 JSONL，按当前格式写入。使用 `qodercli --resume UUID` |
| New Qoder | `new-qoder` | ✓ | 实验性 | 直接写入本地桌面数据库。重新打开对应项目查看 |
| OpenCode | `opencode` | ✓ | 实验性 | 仅 SQLite 版本。使用 `opencode --session ID`，必要时重新选择模型 |
| TRAE | `trae` | 工作区缓存 | — | 读取工作区缓存中的已完成消息及可识别的内容块，可能缺少部分历史 |
| Cursor | `cursor` | 本地记录 | — | 读取主对话 JSONL。无法唯一匹配项目路径时仅可预览 |

已识别的工具不一定能作为目标。目标应用需先完成本地初始化。TRAE 和 Cursor 暂无可靠的写入方式。New Qoder 与 Qoder CLI 分别使用独立的存储，复制不经过中转应用或页面导入。

## 复制整个项目的会话

1. 在「项目」里选择 Agent 和文件夹，点击会话右上角「批量复制」，也可以右键项目选择「批量复制」。
2. [勾选会话](batch.png)。列表包含当前 Agent 和归档视图范围内该项目的全部会话。搜索时只预选命中的会话，点「全选」可以包含同一项目中其余会话。点击会话查看原文，再点「批量复制」可继续之前的选择。
3. 点击「复制项目」或「复制所选」，再[选择目标 Agent](project-migrate.png)。确认前核对副本数、跳过的内容和无法复制的会话。来源已是目标 Agent 的会话自动排除。
4. 每次只写入一条会话并单独校验，原目录和原文件保留。失败不会回滚成功的副本。关闭结果窗口后，仅勾选本次失败项，方便重试。重新发起整批复制时，默认只复制没有记录的版本。

### 重复复制与重试

从 0.34 版开始，单条复制、批量复制和复制项目环境中的历史会话共用本机记录。批量复制默认跳过已有记录的版本。来源会话 ID、来源版本、项目目录、双方 Agent 和存储位置都要匹配。两条同名甚至正文相同的会话仍分别处理。新版本会生成独立副本，不会向已续聊的目标追加内容。

选择目标后，确认框会按复制记录分组。「首次复制」中未命中凭据检查的会话默认勾选，「再复制」默认不选。数字表示本组已选数和总数。只想补一条时，取消「首次复制」的全选，再勾选要补的那条。切换目标会重置选择。

![在隔离样例中勾选一条首次复制和一条再复制的会话](copy-again.png)

- 「查看副本」定位到上次记录的会话。在 Turnraft 内归档的会话可以点「查看归档」。批量完成后，可以直接从每条成功结果打开对应副本。
- 「未列出」表示在目标项目列表中找不到这个 ID。它可能已移动、在客户端归档、被删除或暂时无法读取。请先去目标端核实。Turnraft 不会自动补写，也不会用同名会话替代。
- 若你确认期间其他进程已经复制了相同版本，操作会跳过这条。来源有更新时需重新预览。

记录只保存在本机的 `~/.turnraft/copies.sqlite`，不追溯旧版本或其他设备的操作。为防止进程中断后重复写入，Turnraft 在回读验证通过后、提交目标前先登记目标 ID。若恰好在这一步退出，也可能显示「未列出」。删除记录文件会失去重复检测依据。

命令行用 `--only` 指定完整来源标识，可重复传入。若任一标识不属于选定项目和来源，整批取消。加上 `--copy-again` 可重做选中的版本，省略 `--only` 则会对项目筛选范围内所有符合条件的会话生效。确认无误后移除 `--dry-run` 写入。

```sh
turnraft copy-project "$PWD" --from codex --to claude --dry-run --json
turnraft copy-project "$PWD" --to claude --only codex:UUID --copy-again --dry-run
```

预演 JSON 的 `items[].copies` 按目标列出上次记录的 ID，`items[].listed` 表示预演时能否在目标项目列表找到该 ID。`previous` 将被跳过的来源标识映射到上次记录的目标 ID，`skipped` 另列不可复制项。全部已有记录时重复执行默认成功返回，不创建副本。

### 在多个 Agent 之间往返复制

从 0.36 开始，Turnraft 在写入时记录副本和来源版本之间的关系。例如，把 Codex 的一条会话复制到 Claude Code 后，再把整个项目复制回 Codex，确认框会显示「来自 Codex 的副本」。点击「查看原会话」可回到 Codex 原记录。需要一个独立的新会话时再勾选。即使原会话未列出，Turnraft 也不会自动写回。

![在模拟项目中查看未修改副本对应的 Codex 原会话](copy-origin.png)

- 原会话和未修改的副本同时选中时，复制到第三个 Agent 默认只创建一份。Turnraft 优先选原会话，其次选转换次数少的副本。展开「未复制」可查看原因。要指定来源，请先筛选 Agent、单独勾选一条或使用 `--only`。
- 副本续聊后，新的消息和工具结果形成独立版本，可以复制回原 Agent。原会话保持不变。仅打开 Codex 并追加设置事件，不会被当作续聊。确认期间文件发生任何变化，仍需重新预览。
- 同名、同内容的独立会话不会合并。旧版生成的副本缺少关联信息，仍按原有单向记录判断。移动存储目录、清除记录或更换设备都可能影响识别。
- 命令行的 `originals` 列出默认跳过的来源及对应原会话 ID，找不到原会话时值为 `null`。`duplicates` 将同一来源版本的多余选项映射到本次采用的来源。`--copy-again` 允许写回，每个来源版本在一批中仍只创建一份。单条 `copy` 可加 `--if-new` 跳过已有记录。

## 复制单条会话

![按来源和项目筛选单条会话](preview.png)

[查看浅色阅读示例](reader.png) · [查看深色小窗口示例](reader-dark.png)（使用虚构对话）

1. 在左栏展开项目，点击要复制的会话。
2. 在右栏核对项目和消息正文。助手回复支持常见的 Markdown 标题、列表、引用、表格和代码块，复制消息会保留原文。展开[工具记录](tool-history.png)可查看参数、输出和已保存的推理摘要。向下滚动可自动加载后续消息。将指针移到消息上可查看时间、复制原文，代码块可单独复制。
3. 右键会话选择「复制到…」，或点击右下角「复制到…」，在弹窗中选择目标应用。只有一个可用目标时会自动选中。
4. 核对[目标](confirm.png)与[原生保留、转为文本和跳过的内容](tool-transfer.png)，点击「创建副本」。副本直接写入目标 Agent 的本地会话记录。点击[「查看副本」](copy-result.png)，Turnraft 会定位到目标 Agent 和对应项目下的新会话。

### 复制前检查疑似凭据

**[查看图片](inspect-image.png)** 可从会话底部、展开的工具结果或复制确认框打开。选定目标后，每张图都会标明是否保留、附在工具结果文字后或跳过。左右方向键翻页，`+` 和 `-` 缩放，`0` 适应窗口，`Esc` 返回。批量复制时可在查看器中「取消勾选此会话」，也可以在列表中重新勾选。切换目标会重新计算可选会话。

在**复制确认框**中点「查看图片」→ [「排除此图」](exclude-image.png)，可单独去掉一张用户图片或工具截图。按「恢复此图」撤销。无法解码或超限的图片也可以排除。只读查看时没有这些按钮。每次出现单独计数，同一张图出现多次需分别排除。选择会在本次切换目标时保留，关闭复制确认框后清空。

用户图片从副本中移除。工具截图在原位置留下 `[Image excluded]`，保留其他文字、调用和结果。图片选择改变后会重新检查重复副本和疑似凭据。若涉及重复或敏感会话，请重新确认。不同图片选择分别记录复制历史，原会话不变。

只有打开查看器才会按需读取单张图片用于显示。预览为静态 PNG，最长边 2880 像素，复制使用原始数据。超过 20 MiB、单边超过 8192 像素或超过 16777216 像素的原图不提供预览。动态图只显示静态画面。图片未经自动脱敏，复制前请核对敏感信息。会话内容变化后需刷新，无法预览的图片请在来源客户端核对。

桌面端选择目标后，如果发现疑似凭据，可以点「工具调用」或「工具结果」等按钮，直接打开对应记录。数字表示记录在完整会话中的位置，从 1 开始，包含折叠的工具记录。返回复制窗口或更换目标后，需要重新确认。选择「按原文复制」会保留疑似密钥或密码。也可以勾选「隐藏命中记录和关联工具，排除全部图片」。

![在虚构会话中定位两条可能含凭据的工具记录](copy-privacy.png)

批量复制时，这些会话单列且默认不勾选，「全选」不会选中它们。「查看原文」定位到该会话的第一条命中记录。复制项目环境时，历史会话也会按相同规则默认排除。检查只针对可读取的文本，包括工具参数、结果、公开摘要和附件引用。图片内容与引用指向的文件不会被检查。常见密钥、认证头、带密码的网址和私钥头都可能触发提示，规则可能误报或漏报。

选择隐藏时，命中的**整条记录**及同一工具调用编号的调用和结果都变为 `[Turnraft · record withheld]`，保留原位置、角色和时间。跨记录的私钥从起始标记隐藏至结束标记，缺少结束标记时隐藏至会话末尾。命中会话的全部内嵌图片都会排除。没有命中的会话按原规则复制。批量复制切换此选项后，需要重新勾选相关会话。此选项适用于单条复制和项目里的批量复制。复制项目环境时仍请跳过敏感会话或单独处理。

命令行预演及写入时都带上 `--hide-sensitive`。预演中查看目标的 `preservation.hidden_records` 和 `excluded_images`，它们分别表示占位符数量和排除的内嵌图片数量。占位符计入消息数，可能多于直接命中数。原文和隐藏副本分别记录复制历史。确认单条复制时保留该参数，并用 `--review TOKEN` 替换 `--dry-run`，填入预演的 `review.token`。不能与跳过、手选图片、排除所有图片或输出原文选项并用。

```sh
turnraft copy codex:UUID --to claude --hide-sensitive --dry-run --json
turnraft copy-project "$PWD" --from codex --to claude --hide-sensitive --dry-run --json
```

命令行也可以在预演和写入时都带上 `--skip-sensitive`。它跳过整条会话，保留其他符合条件的会话，和 `--copy-again` 一起用时也生效。两项均省略时会按原文复制。

```sh
turnraft copy codex:UUID --to claude --skip-sensitive --dry-run --json
turnraft copy-project "$PWD" --from codex --to claude --skip-sensitive --dry-run --json
```

- 单条预演的 `privacy.records` 统计命中的记录数，每条只计一次。`privacy.hits` 最多列出前 32 条的类型和位置。`index` 从 0 开始，对应 `chat.messages`。项目预演在 `items[].privacy` 提供相同信息。
- 因命中而跳过时，单条写入返回 `created: false` 和 `reason: "sensitive"`，项目结果在 `sensitive` 中列出因此跳过的标识。
- 从 0.40 起，`copy --dry-run --json` 和别名 `migrate` 默认不含 `chat`。依赖原文的脚本需额外传入 `--include-messages`。独立的 `preview --json` 也会返回正文。

### 查看已有副本和原会话

在「复制到」中选择目标后，Turnraft 会核对当前项目下的复制记录。选择「查看副本」可以打开该版本上次复制到目标端的会话。把未修改的副本复制回来源时，可以选择「查看原会话」。两者都有时分别列出。打开已有会话不会写入文件，Turnraft 内归档的记录可通过「查看归档」打开。

![在临时项目中识别已续聊的 Claude Code 副本](single-copy.png)

| 提示 | 含义 |
| --- | --- |
| 内容未变 | 当前可复制的记录与创建副本时的版本相符，包括可识别的工具记录 |
| 内容已变化 | 目标端的可复制记录变了，可能已续聊。建议先查看目标会话 |
| 无法核实版本 | 可以定位 ID，但无法验证内容，旧版单向记录也可能如此 |
| 项目中未列出 | 找不到匹配的项目记录，请先在目标客户端核对 |

如果需要另一份独立会话，勾选「保留已有会话，另建一份副本」。更换目标会重置勾选。写入前会复核来源和目标。预览后若会话或记录发生变化，请刷新并重新选择。

命令行直接运行 `copy` 仍会创建新会话。自动化重试时，使用以下命令。即使已有记录的目标暂时无法读取，`--if-new` 也会跳过，避免重复写入。

```sh
turnraft copy codex:UUID --to claude --if-new --dry-run --json
turnraft copy codex:UUID --to claude --if-new --review TOKEN --json
```

第一步的 `would_create` 表示按当前选项是否会新建会话。`review.previous` 和 `review.original` 分别对应上次副本和原会话。预演 JSON 默认省略正文，仍可能包含会话标识，请谨慎分享。第二步请将 `TOKEN` 替换为 `review.token` 并保留相同选项。确认后 `created` 为 `true` 时结果包含新会话 ID，为 `false` 时可查看跳过的记录。只需要按当前状态尝试一次时，可以省略 `--review TOKEN`。

每次确认新建都使用新 ID，源会话不变。重复复制会生成独立副本，不持续同步。**向 New Qoder 或 OpenCode 写入前，请先退出目标应用并备份它的本地数据库。** 两者都使用本地内部格式，客户端升级可能改变兼容性。

## Skill 与 MCP 热力图

打开「用量 → Skill」或「用量 → MCP」。也可以在「技能」或「MCP」页点击「热力图」，或从单个技能的右键菜单、单个 MCP 服务的操作栏直接查看该项。

![用示例会话展示技能命中日期和会话列表](skill-heatmap.png)

- 左栏列出各技能或服务的次数。按 Agent、项目、命中方式或具体 MCP 工具筛选。可查看近 13、26、52 周或全部记录。点亮色格可限定下方的会话列表，再点一次取消。展开会话查看每次命中，点记录可定位到工具调用，没有对应工具行时打开会话。
- Skill 包括显式技能调用、Codex 加载的技能块以及可识别的 `SKILL.md` 读取。读取按父目录名归类，只说明尝试查看说明文件，不能证明 Agent 遵循了它。可筛选「显式调用」。文件清单、普通提及和工具返回文本不计入。
- MCP 按服务名和工具名汇总调用尝试，包含失败请求。支持 `mcp__服务__工具`、结构化 MCP 事件和带服务名的工具调用。只记录普通工具名、无法识别服务时不猜测。相同会话内按调用 ID 去重，副本按独立会话计算。
- 本机时区按天统计。Cursor 缺少精确调用时间时标记「≈」并采用用户发起该轮对话的时间。缺少日期的记录仅在「全部」中列出。全部视图的日历最多显示最近 520 周，列表保留完整范围。
- 点击刷新重新读取本机可解析的会话。命令行运行 `turnraft activity --json` 可查看会话标题、路径、命中方式、时间和消息位置，不返回工具参数、输出或消息正文。未保存的调用和不可读会话无法统计。

## Token 用量

支持按 Agent、模型、项目、供应商和日期汇总。供应商使用日志中的标识，缺失的单独归为未记录。

![隔离环境中的合成 Token 数据](usage.png)

进入「用量」，按 Agent 和项目筛选。时间范围按本机时区计算，可选今天、近 7 天、近 30 天或全部。图表按天或月汇总，指向色柱可看明细。表格支持按模型、来源 Agent、项目或日期分组。点刷新可重新读取日志。命令行运行 `turnraft usage --json` 可取得按天、Agent、完整项目路径和模型汇总的记录。

- Codex 按累计量的差值统计，输入扣除缓存读取，输出已包含推理。Claude Code 和 Qoder CLI 合并重复的消息记录。Qoder CLI 按当前自定义供应商的协议判断输入是否包含缓存。
- OpenCode 从 SQLite 消息中读取用量。New Qoder 仅统计本地明确记录的每轮总量，计入「未细分」。TRAE 和 Cursor 暂无可靠的用量来源。
- 合计为输入、输出、缓存读写和未细分之和。缓存命中率为缓存读取除以输入与缓存读写之和。未细分的记录不参与命中率计算。复制生成的副本不带原始用量。
- 结果只覆盖本机可读、带计数的日志。删除、截断、未落盘的记录及部分子会话可能缺失。请以服务商的账单为准。截图中的数字、会话和 API 配置均为隔离目录中的测试数据。

## 预估费用与静态价表

「用量」显示筛选范围内的美元估算，图表悬浮提示和各维度明细同步更新。「模型价表」支持按厂商切换和按模型标识搜索。单价来自 [OpenAI](https://developers.openai.com/api/docs/pricing.md)、[Anthropic](https://platform.claude.com/docs/en/about-claude/pricing.md)、[Google](https://ai.google.dev/gemini-api/docs/pricing) 和 [DeepSeek](https://api-docs.deepseek.com/quick_start/pricing/)。部分较早的 Codex 型号使用各自的官方模型页面，具体来源保存在[静态价表](../pricing.json)。

![按厂商和模型查看公开价格](prices.png)

- 采用 2026-12-19 核对的标准文本 API 单价，单位为美元 / 百万 Token。价表随应用编译，运行时离线计算。所有历史记录统一套用这份快照。订阅额度、代理加价、批量或优先处理、区域折扣、工具调用和缓存存储费用均未计入。
- 逐条计算普通输入、输出、缓存读取和写入，再汇总。长上下文按每次记录的输入总量（含缓存）选档。Claude 明确标注的 1 小时缓存按长时写入价计算，未指定时长按短时写入价估算。DeepSeek 高峰按 UTC 周一至周五 01–04 时和 06–10 时计算，未校正中国法定节假日。
- 未知模型、未细分的 Token、缺少单价的类别单独标为「未计价」。星号表示该行只汇总了可计价部分。没有可用单价时，JSON 中的 `cost_usd` 为 `null`。可通过 `unpriced_tokens` 核对缺失量。
- `turnraft prices` 输出静态价表，`turnraft usage --json` 输出总费用、分组明细和所用价表。金额用于比较用量，请以服务商实际结算为准。

## API 配置

![隔离环境中的原生配置切换](api.png)

1. 在「API 配置」选择 Agent，点击「添加供应商」。从[内置预设](providers.png)选择地址和协议，或手动配置自定义服务。各 Agent 仅展示适用选项。使用本地预设前请先启动对应服务。
2. 在[编辑窗口](provider-editor.png)填写名称、密钥和默认模型。可选填备注。Codex 可选推理强度，Claude Code 可映射 Haiku、Sonnet 和 Opus，Qoder CLI 和 OpenCode 可添加多个模型。
3. 可手动输入模型，也可点击「获取模型」查看返回状态、模型数和往返耗时。成功列出模型并不保证有推理权限。此操作会使用密钥向填写的服务发送一次模型列表请求，不发送会话内容，不请求推理，不跟随重定向。支持 HTTPS 和本机回环 HTTP。如接口不提供模型列表，可手动填写。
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

OpenCode 遵循 `OPENCODE_CONFIG`、`XDG_CONFIG_HOME`。指定配置路径时只写该文件。否则按 [OpenCode 的全局配置优先级](https://github.com/anomalyco/opencode/blob/v1.3.3/packages/opencode/src/config/config.ts) 选择已有的 `opencode.jsonc`、`opencode.json`、`config.json` 中的第一个，均不存在时新建 `opencode.json`。多个文件可以共存，切换时保留 JSONC 注释和其他文件，恢复时还原目标文件原文。符号链接、无效配置、同名 `turnraft` 供应商或预览后的文件变动会阻止切换。New Qoder、TRAE 和 Cursor 尚未接入 API 切换。

**密钥与原文件备份以明文保存在本机 `~/.turnraft/<Agent 标识>.json`。** macOS 上文件权限为 `0600`，新建目录权限为 `0700`。请勿上传或共享这些文件。切换时也会把密钥写入原生配置。

### 切换前查看 Codex 会话

在「API 配置」点「切换」，展开项目列表可查看每个目录受影响的会话数。恢复原配置、仅恢复 API 字段、从备份恢复全局 Codex 配置时也会检查。

![预览切换后可能隐藏和重新显示的会话，使用测试数据](provider-impact.png)

- **供应商标识变了**。Codex 默认列表可能隐藏原供应商的会话，也可能重新显示目标供应商的会话。切换不改写会话文件。切回原供应商并重启客户端后，可用「检查 Codex 列表」核对。
- **供应商标识相同，地址变了**。不同的 Turnraft 方案可以共用 `turnraft` 标识。旧会话可能仍在列表中，继续对话可能把历史内容发往新地址。请先确认该服务可以接收这些信息。
- 预览只解析本地会话文件头，不启动 Codex。统计按绝对路径分组，排除后台任务，重复、缺少字段或无法读取的记录单独计数。启动配置覆盖供应商时可能无法预估。实际列表还受索引、归档和项目筛选影响。预览后新增会话不会使配置确认令牌失效。

### 保留外部改动

切换后，如果在客户端新增了 MCP 服务或更改了权限，回到「API 配置」并刷新。Turnraft 检查配置路径和上次写入的 API 字段。通过检查后，点「仅恢复 API 配置」核对字段名。确认时会先为当前文件创建快照，再把这些字段还原到首次切换前的值。其他设置保留，原先不存在的文件也会留下以保存新增设置。恢复后重启客户端。

![仅恢复 API 配置的字段预览，使用测试数据](restore-api.png)

- 手动改过模型、供应商、地址或密钥时，自动恢复会暂停。点「查看备份」对比版本。**从备份恢复会替换整个文件**，请先确认哪些改动要保留。
- 如果文件缺失、路径变化、格式不明确，或旧版本的记录不足以验证上次写入，先核对原路径和本机备份。备份中的 `backup.original` 为 `null` 表示最初没有文件。
- 确认前文件再次变化时，关闭弹窗、刷新并重新预览。普通「恢复原配置」只在没有外部改动时可用。

### 从命令行切换和恢复

先在桌面端保存供应商。以下命令分别查看状态、预览切换、预览完整恢复和预览保留外部改动的恢复。将 `PROFILE_ID` 换成状态中的 `profiles[].id`。可将 `codex` 换成 `claude`、`qoder-cli` 或 `opencode`。

```sh
turnraft api status codex --json
turnraft api switch codex PROFILE_ID
turnraft api restore codex
turnraft api restore codex --keep-edits
```

仅当状态中 `recovery` 为 `available` 时可使用 `--keep-edits`。核对预览后，在同一命令末尾追加 `--version TOKEN`，把 `TOKEN` 换成刚才预览的 `version`。可追加 `--json` 查看 `applied`。命令行不接收密钥。预览包含配置路径、公开的供应商信息或恢复字段名。

Codex 切换或恢复预览中的 `codex_history` 默认仅给出统计。用 `turnraft api switch codex PROFILE_ID --projects --json` 查看项目路径。`api restore` 和 `backups restore` 也支持 `--projects`。确认写入时去掉此选项，改用 `--version TOKEN`。`leaving` 和 `returning` 分别表示可能隐藏和重新显示的数量，`rerouted` 表示地址变更涉及的会话数，`unchecked` 表示未核实项。原生文件和本地快照可能包含明文密钥。

隔离测试使用假密钥和回环端点，确认 Codex、Claude Code、OpenCode 发往预期地址的请求包含测试密钥，端点随后拒绝生成。Qoder CLI 已验证文件切换与恢复，未登录时无法验证请求。

## 环境诊断

点击右上角的脉搏图标，或者运行 `turnraft doctor --json`。下图使用临时目录模拟不同状态。

![环境诊断](diagnostics.png)

| 现象 | 下一步 |
| --- | --- |
| 会话存储未找到 | 在相应客户端完成一次对话，检查下方存储位置，再刷新项目。 |
| 存储已找到但没有会话 | 检查来源、项目筛选、读取权限和客户端版本。诊断不会打开数据库验证表结构。 |
| 协作 CLI 未找到 | 确认终端能找到对应的 `codex`、`claude`、`qodercli` 或 `opencode`。比较桌面与终端中的诊断结果。 |
| 发现符号链接或类型不符 | 检查存储根目录是否指向实际目录，数据库路径是否指向普通文件。请勿删除原始文件。 |
| Codex 里找不到协作对话 | 确认主 Agent 是 Codex、模式为 `app-server`，且两个入口使用同一 `CODEX_HOME`。从协作记录点「在 Codex 中打开」。 |
| 已检测到 CLI 但调用失败 | 检查对应客户端的登录状态和模型权限。诊断不会发起推理或验证账号。 |

## 命令行

```sh
turnraft search "release"
turnraft search "release" --agent codex --project "$HOME/Projects/bookstore"
turnraft storage
turnraft export codex:SESSION_ID --format html --dry-run --json
turnraft export codex:SESSION_ID --format html --review TOKEN --output chat.html
```

搜索和存储命令输出 JSON。导出时，第一条命令返回摘要，不打印正文。用摘要里的 `token` 替换第二条命令的 `TOKEN`。预演和写入必须使用相同的会话、格式和脱敏选项。省略 `--dry-run` 与 `--output` 会直接把正文写入标准输出。默认脱敏，显式加上 `--unmasked` 会保留原文。

运行 `turnraft list`，从第一列复制完整会话标识，替换下方示例中的 `codex:UUID`。工作区和项目参数使用列表中对应的绝对路径。

```sh
turnraft list
turnraft usage --json
turnraft activity --json
turnraft list --workspace "$HOME/Projects"
turnraft list --project "$HOME/Projects/bookstore" --agent qoder-cli
turnraft preview codex:UUID
turnraft copy codex:UUID --to new-qoder --dry-run
turnraft copy codex:UUID --to new-qoder
turnraft copy codex:UUID --to opencode
turnraft copy-project "$HOME/Projects/bookstore" --from codex --to claude --dry-run
turnraft copy-project "$HOME/Projects/bookstore" --from codex --to claude
```

`turnraft inspect-image codex:UUID 1 --source-version VERSION --to claude --json` 检查第一张内嵌图片。使用 `preview --json` 的 `version` 值。序号从 1 开始，按出现顺序计入用户图片与工具图片。默认只输出元数据和目标处理方式，不写文件。省略 `--to` 时仅检查来源。加 `--include-preview --json` 才会输出未脱敏的静态 PNG 数据，避免把输出保存到共享日志。

按编号排除时，先用 `--dry-run --json` 核对 `review.preservation`，再用返回的 `review.token` 替换 `TOKEN`。两次命令的编号集合必须一致。不能用 0、重复或越界编号。会话内容或目标副本变化后需重新预演。

```sh
turnraft copy codex:UUID --to claude --exclude-image 1,3 --dry-run --json
turnraft copy codex:UUID --to claude --exclude-image 1,3 --review TOKEN
turnraft copy-project "$HOME/Projects/bookstore" --from codex --to claude --exclude-all-images --dry-run
```

`copy` 和 `copy-project` 都支持 `--exclude-all-images`。项目命令会分别处理每条会话内的图片，去掉 `--dry-run` 才会写入。`excluded_images` 统计主动排除的数量，`omitted_images` 只统计其余图片中目标不支持的数量。内嵌图片之外的普通文字、网址、附件路径和以文本形式出现的 Base64 都会保留。

旧命令 `migrate` 和 `migrate-project` 仍可用。单条和批量复制使用相同的转换规则。用 `--dry-run` 预检，机器可读结果的 `preservation` 按目标列出原生调用对数、转成文本的工具记录数、摘要数、图片数、附件引用数和不能写入的图片数。普通消息与工具记录分开计数，预览 JSON 不包含内嵌图片的二进制数据。

批量复制要求项目绝对路径完全匹配。省略 `--from` 时会检查这个目录下的所有来源。命令会分别报告已创建、已跳过和失败的会话。执行中有失败项时返回非零退出码，已创建的副本会保留。

所有命令支持 `--json`。预演只读，去掉 `--dry-run` 会立即创建副本。成功后显示目标、会话 ID 和消息数。`--json` 为兼容旧脚本保留位置和 `resume` 字段。`preview --json` 和显式添加 `--include-messages` 的单条预演会输出正文，请勿写入公开日志。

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

Linux 命令行按 [XDG 目录规范](https://specifications.freedesktop.org/basedir/latest/) 处理配置与数据路径。仅使用绝对路径，`XDG_CONFIG_HOME` 和 `XDG_DATA_HOME` 的默认值分别为 `~/.config` 和 `~/.local/share`。查找 Cursor 工作区、TRAE 缓存和 New Qoder 数据库时，会把上表的 `~/Library/Application Support` 换成配置目录。显式指定 `TURNRAFT_CURSOR_HOME` 后，只查该主目录内的 `.cursor/projects` 和 `.config/Cursor/User/workspaceStorage`，避免把导入的会话关联到本机同名项目。Linux 路径用合成样例验证，具体客户端可能使用其他位置，可按上表指定。

## 复制与隐私

- 按顺序复制识别出的用户和助手文字，保留角色和项目目录。多段文本以换行拼接。缺失或冲突的时间戳可能被调整。
- 工具调用和结果按 ID、顺序和用户轮次配对。Claude Code、Codex、Qoder CLI、New Qoder 和 OpenCode 都能保留连续的并行调用批次。New Qoder 和 OpenCode 把同一批调用写入一条助手消息，每个工具块按调用 ID 保存对应的结果。缺失配对、重复 ID、非对象参数或目标格式不兼容时，能识别的内容转为带有 `Turnraft history` 标记的历史文本。Codex 的失败结果以 `[Tool error]` 标明。不会执行历史命令。
- 只保留来源明确给出的推理摘要，写成历史文本。原始思考块、加密记录、签名、客户端指令和环境注入信息不移植。部分工具与附件没有统一格式，无法识别的块仍会计入跳过项。
- **New Qoder 的并行记录**。例如同时调用 A、B、C，结果按 C、A、B 返回。New Qoder 会按 A、B、C 展示工具块，失败状态和输出跟随对应的调用。Turnraft 在消息中另存三个结果的位置序号，复制回来时还原 C、A、B 的顺序。若客户端改写消息、移除顺序信息或留下无效序号，Turnraft 按原生工具块的顺序逐对读取。旧副本里已转成普通文字的工具记录不会自动还原。需要原生工具块时，请从原会话重新复制。
- **工具返回的截图**。Codex 和 Claude Code 之间复制时，匹配成功的工具结果可包含内嵌 PNG、JPEG、GIF 或 WebP。仅含图片的结果也保留。并行调用按 ID 关联，结果保留返回顺序。OpenCode 支持已完成工具的内嵌图片。写入 OpenCode 的失败结果、写入不支持工具图片的目标或无法配对的记录会在图片原位标出 `[Image omitted · …]`，保留周围文字。复制前可查看保留和无法复制的图片总数。
- **OpenCode 的附件顺序**。OpenCode 在工具结果文字后附上图片。预览中的 `tool_attachments` 是 `images` 总数的一部分。Turnraft 在工具元数据中记录图文位置和并行结果序号，复制回来时按原顺序还原。若顺序信息被移除或不匹配，会按现有文字、附件和工具记录顺序读取。针对 OpenCode 1.3.3 的本地验证覆盖了原生读图、复制、导出和续聊。
- 复制时检查图片类型和 Base64 编码。查看器按需解码，导出会话只保留图片类型与位置。无法预览的图片仍可能原样复制。客户端可能跳过损坏或超限的图片。续聊时，截图可能随历史发给模型服务。
- Claude Code、Codex 和 OpenCode 可写入用户消息携带的 PNG、JPEG、GIF 和 WebP 内嵌图片。其他目标会显示无法写入的图片数量。文件引用尽量保留名称或路径，不读取外部文件，不下载链接，不复制项目目录。
- 原生记录用于保留历史上下文，目标客户端可能折叠或隐藏工具输出。复制不会让目标 Agent 自动获得来源工具、权限、运行中的进程或旧会话的上下文窗口。
- 主要支持本机主会话。Claude Code 和 Qoder CLI 按最后可见消息的父链读取，较旧的线性记录按文件顺序读取。Codex 优先使用消息记录，缺少消息记录时回退到显示事件。已回滚的 Codex 会话会停止复制。单个 JSONL 文件上限为 256 MiB。
- 预览后会重新核对源会话。JSONL 使用临时文件和不覆盖写入，数据库写入在事务中进行。发布前回读，按目标转换方案核对角色、顺序、正文、工具配对、图片和项目，失败则中止。无法还原已删除或压缩掉的记录。客户端侧栏索引可能延迟刷新。
- 浏览与复制会话在本地处理，不调用模型，不执行历史命令。主动发起协作任务会调用所选 CLI 及其模型服务。**在目标应用继续对话时，历史正文可能会发给目标模型服务商。** 正文、工具参数与输出中的密钥、路径和代码不会自动脱敏。请在复制前检查敏感内容。
