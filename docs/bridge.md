# Turnraft 协作协议 v1

`turnraft/v1` 是 Turnraft 与本机 CLI 之间的 JSON 消息约定。桌面端与命令行调用同一套 Rust 实现。Turnraft 保存对话、校验目标、执行确认与转交结果。无需常驻服务器，无需给各客户端安装插件。客户端只需能从标准输入接收提示并在标准输出返回最终答复。

## 消息流

1. 用户发送消息。Turnraft 将对话记录和当前组的成员列表交给主 Agent。
2. 主 Agent 直接回答或追问用 `reply`，指派现有成员用 `delegate`，提议邀请新的子 Agent 用 `invite`。用户选择[主 Agent 选人](#主-agent-选人)或[并行复核](#并行复核)时，主 Agent 可用 `parallel` 一次拆分多项只读任务。
3. Turnraft 校验成员 ID、权限和次数，按需等待用户确认。用户可以[在审批时修改任务](#审批时修改任务)。Turnraft 在原目录启动该成员，只有 Turnraft 为指派分配递增的 `call`。
4. Turnraft 将成员输出包装为同一 `call` 的 `report`，把更新后的对话交还主 Agent。它可以再次指派，或返回 `reply`。每条用户消息最多四次指派。
5. `say` 在同一个记录中追加下一轮。待确认时发送新消息会先记录 `stopped`，原指派不再执行。失败或取消后仍可继续。已写入的文件会保留。

从 0.122.0 起，只选一位主 Agent 就能开聊。省略 `teams create` 的 `--members` 参数时，固定成员列表为 `[]`。可以额外指定最多三位固定成员。`plan` 至少需要一位固定成员，空计划会在调用模型前被拒绝。每个对话还可以同时保留最多四位子 Agent。它们只加入当前对话，用同一个组新建对话时需要重新邀请。

对话模式下，Turnraft 默认只向成员转交该次指派。用户可以在审批时[附带本轮已完成的报告](#同轮报告交接)。成员能读取共享工作区，主 Agent 也可以把上下文写入任务。一次性 `plan` 只给固定成员安排任务，按顺序传递原始请求和此前的任务及结果。

本地 `show` 结果里的 `chat.assignment_scopes` 按 `call` 保存指派时的 `role` 和 `write`。该字段仅用于展示历史，旧记录可以缺失。它不进入协议消息，也不授予执行权限。执行期间该组的配置会锁定，仍可查看或取消任务。

## 主 Agent 选人

从 0.140.0 起，`chat` 和 `say` 可用非空数组 `choose_from` 提供候选。可选的 `max_reviewers` 为 1–4 的整数，默认 4。名单与上限只适用于本条消息，不能与 `parallel`、点名顺序、保存的顺序、自动审批、自动邀请、附件或写入授权合用。变更候选、重复次数或上限后需要重新核对 Codex 接收服务。

```json
{"op":"teams","action":"chat","id":"TEAM_ID","task":"核对退款和库存。","choose_from":["codex:2","+codex","+claude"],"max_reviewers":2}
```

- 已有成员用完整 ID，不能重复或指向主 Agent。每个 `+client` 允许一个新实例。单个客户端的候选数不能多于空位，不同客户端可以竞争同一个空位。
- 主 Agent 收到的 `members` 和 `invite_clients` 仅列出候选。实际的 `max_invitations` 取人数上限、子 Agent 空位和新实例候选总数的最小值。实际的 `max_reviewers` 取人数上限与「已有候选人数加上可邀请数」的较小值。
- 主 Agent 可返回 `reply`，或返回下节的 `parallel` 对象，按任意顺序选择至少一位复核员，人数不超过实际的 `max_reviewers`。每个候选位置只能用一次。Turnraft 在启动任何成员前检查整份分工，超额、名单外成员、无效职责等都会整批拒绝。
- 同一次指派只运行一项只读任务。批次记录沿用 `chat.parallel`，`chat.lead_selected` 记录主 Agent 实际选派的指派编号，支持单人批次。历史中的编号不授予执行权限。摘要、取消和中断恢复沿用下节规则。

## 并行复核

从 0.139.0 起，`chat` 和 `say` 可附带一次性 `parallel` 字符串数组。内容是 2–4 个既定目标。已有成员 ID 不能重复或指向主 Agent。每个 `+client` 代表邀请一位新子 Agent，同款可以重复。所有新实例合计不能超出剩余名额。不得同时使用顺序点名、常用顺序、自动邀请、自动审批或写入授权。选择与本条消息一同参与 Codex 服务变更确认。草稿和历史不能恢复授权。

```json
{"op":"teams","action":"chat","id":"TEAM_ID","task":"检查退款和库存，汇总缺失的测试。","parallel":["codex:2","+claude"]}
```

主 Agent 收到的 `turnraft_team.parallel` 或非原生输入顶层 `parallel` 与这次选择一致。主 Agent 可直接回复，或按原顺序返回完整分工。

```json
{
  "protocol":"turnraft/v1",
  "type":"parallel",
  "assignments":[
    {"to":"codex:2","task":"复核退款重试与重复回调。"},
    {"to":"+claude","role":"库存复核","task":"查部分退款后的库存回补测试。"}
  ]
}
```

- `to` 逐项对应原选择，保留加号。新成员必须提供 `role`，已有成员沿用原职责。每项 `task` 为非空字符串，最多 8192 UTF-8 字节。不接受额外字段、权限、附件、求助引用或临时指定的实例 ID。整组校验通过后才保存新成员和任务。
- 主 Agent 和各复核员均使用只读设置。Turnraft 持有同一份工作区锁，在锁内并发启动各客户端。每位成员收到标准 `delegate`，不自动附带其他成员的回复。每项占用一个指派编号和当轮额度。新的子 Agent 加入该对话的只读名单。
- `chat.parallel` 把批内各 `call` 映射到首个编号。每条 `delegate` 后面紧跟自己的结果。执行中 `show` 显示 `{"type":"running","call":1}`，完成后原位替换为 `report` 或 `stopped`。客户端线程标识和结果由同一个写入者持久化。运行锁意外释放后，未确认结束的任务显示为 `interrupted`。不自动恢复或重试。
- 全部成功后，原生 Codex 主线程在 `turnraft_reports` 中收到按指派顺序排列的报告数组。其他客户端从 `history.events` 读取。成员可在报告里请求协助，主 Agent 本轮只能给出答复。若还需指派，请在下一条消息中安排。
- 单个失败不停止其他任务，显式取消会通知所有仍在执行的成员。有报告缺失时不自动调用主 Agent。只有一份缺失时使用 `summary_missing_call` 与 `skip_call`。多份缺失时 `show` 返回 `summary_missing_calls`，`summarize` 请求须按原顺序传入完整的 `skip_calls`。主 Agent 收到 `unreported_assignments` 数组，部分汇总回复记录 `skipped_calls`。缺失报告不计入成功数。没有任何报告时不提供汇总操作。

## 按顺序点名

从 0.123.0 起，`chat` 和 `say` 可用 `route` 数组指定本条消息的指派顺序。命令行用逗号分隔目标。假设组内已有固定成员 `codex:2`，下例请它先补测试，再邀请一位新的 Claude Code 审查。

```sh
turnraft teams chat TEAM_ID "先补优惠券测试，再审查边界条件" --route codex:2,+claude
```

- 每条消息最多四个目标。已有成员须用完整 ID，例如 `codex:2` 或已加入本对话的 `claude:sub1`。同一个 ID 可以重复。不能预填尚未获批的实例 ID。
- `+` 后只写客户端基础名。每个 `+claude` 都要求邀请一个新实例。发送前，Turnraft 核对成员、客户端可用性及新增实例所需的全部名额。校验失败不会调用模型或替换待审批的指派。
- 从 0.129.0 起，`@N` 指本条消息第 N 步邀请的子 Agent。N 从 1 开始，只能指向前面的 `+client`，不能指向固定成员、另一个引用或其他消息。引用占一次指派，不占新名额。重派消耗指派次数，步骤编号保持原样。
- 省略 `route` 或传入 `[]` 时由主 Agent 自行分工。点名不能与 `--auto`、`--auto-invite` 或 `plan` 一起使用。点名后每次指派都要单独确认，包括固定成员。

Turnraft 在本地 `user` 事件中保存非空 `route`，不改写 `text`。主 Agent 收到的顶层 `requested_route` 只列出本轮余下的目标。非交互 CLI 从 `turn` 读取，原生 Codex 从 `turnraft_team` 读取。未点名时省略该字段。发给主 Agent 的 `history.events` 和发给成员的请求都不附带名单。

上例中，主 Agent 首先收到 `["codex:2","+claude"]`。如要派发，只能返回指向 `codex:2` 的 `delegate`。收到报告后，名单变为 `["+claude"]`，此时只能用 `invite` 并设置 `agent` 为 `claude`。再收到报告后，`requested_route` 为 `[]`，本轮不能继续派发。主 Agent 随时可以直接回答或澄清，提前结束本轮。新消息和 `summarize` 不继承未完成的顺序。

例如 `["+codex","claude","@1"]` 中，主 Agent 起初看到完整顺序。假设首位加入的实例是 `codex:sub2`，回报后主 Agent 看到 `["claude","codex:sub2"]`，再收到 Claude 的报告后看到 `["codex:sub2"]`。此时须用 `delegate` 发给这个确切 ID。主 Agent 不能直接发送 `@1`。草稿和本地用户事件保留原顺序。后续指派使用独立任务，仍需审批并单独选择共享的报告。

目标、动作或顺序不符时，Turnraft 在记录指派前以 `Routing mismatch` 停止，已收到的报告可以汇总。审批时还会复核保存的指派。若后续步骤仍需这位子 Agent，而该成员已移出或权限与加入时不符，Turnraft 会停止本轮。

`teams save-draft --route` 可以将顺序与发给主 Agent 的草稿一起保存。保存时只检查名单格式和长度，发送时再核对成员与名额。给成员单独追问的草稿不能设置 `--route`。

## 常用顺序

从 0.135.0 起，同一协作组的多条对话可复用一套手动点名步骤。下面的顺序先邀请一位新 Codex，再请固定成员 Claude Code 检查，最后把新任务交给第一步邀请的同一位 Codex。

```sh
turnraft teams save-order TEAM_ID "实现与复核" --route '+codex,claude,@1'
turnraft teams orders TEAM_ID
```

`save-order` 返回保存的条目。`orders` 返回按更新时间倒序排列的 `orders` 数组和无法读取的条目数 `unreadable`。每项包含 `id`、`name`、`route`、`updated`（Unix 毫秒）、`version` 和 `missing_members`。最后一项列出已不在组中的固定成员 ID，每位只列一次。可以在客户端离线时管理顺序，空的 `missing_members` 不代表客户端已经安装或有空余名额。

用条目的 `id` 和 `version` 替换下面的 `ORDER_ID` 和 `ORDER_VERSION`。续聊时还要单独传 `teams show RUN_ID` 给出的完整对话版本 `RUN_VERSION`。

```sh
turnraft teams chat TEAM_ID "检查部分退款逻辑" --order ORDER_ID --order-version ORDER_VERSION
turnraft teams say RUN_ID "再查一次退款回调" --version RUN_VERSION --order ORDER_ID --order-version ORDER_VERSION
```

- 每条顺序有 1–4 步，只接受该组的固定成员 ID、`+client` 和引用前面新邀请的 `@N`。不能保存 `codex:sub1` 等仅在原对话中有效的 ID。桌面端会先展示替换方案，把首次出现的临时成员改为新邀请，后续步骤用 `@N` 引用。每条新消息都要重新邀请和审批。
- `--order` 与 `--route`、`--auto`、`--auto-invite` 互斥。发送时在协作组锁内核对顺序版本、工作区、主 Agent、成员、客户端和剩余名额。若成员被移除，先修改顺序。需要确认 Codex 服务时，令牌同时绑定顺序 ID、版本和实际步骤。修改名称后也要重新核对。
- 桌面端「载入」将所选版本的步骤复制到编辑框，可继续调整。发送后，`user` 事件只保存普通的 `route`。顺序名称、ID 和版本不会传给模型。之后编辑或删除常用顺序不会修改已有草稿、历史或待审批任务。

更新时同时传原条目 ID 和版本，并给出完整的新名称和步骤。删除时使用最近一次保存或查询得到的版本。并发修改会使旧版本失效。

```sh
turnraft teams save-order TEAM_ID "双人复核" --route '+codex,claude' --order ORDER_ID --version ORDER_VERSION
turnraft teams remove-order TEAM_ID ORDER_ID --version NEW_ORDER_VERSION
```

以下每个对象都是一条独立的 IPC 请求。管理操作可附上列表中的完整 `team` 对象，核对协作组是否已变更。删除成功返回 `null`。

```json
[
  {"action":"orders","id":"TEAM_ID"},
  {"action":"save-order","id":"TEAM_ID","name":"实现与复核","route":["+codex","claude","@1"]},
  {"action":"say","id":"RUN_ID","version":"RUN_VERSION","task":"复核退款回调","order":"ORDER_ID","order_version":"ORDER_VERSION"},
  {"action":"save-order","id":"TEAM_ID","name":"双人复核","route":["+codex","claude"],"order":"ORDER_ID","version":"ORDER_VERSION"},
  {"action":"remove-order","id":"TEAM_ID","order":"ORDER_ID","version":"NEW_ORDER_VERSION"}
]
```

常用顺序按协作组 ID、工作区和主 Agent 隔离。名称去掉首尾空白后为 1–60 个字符，不含控制字符，同一范围内不能重名。文件保存在本机 `~/.turnraft/teams/orders/` 下，内容为名称、步骤及标识、范围摘要和更新时间。不会保存消息、报告、成员职责、读写权限或自动授权。

## 让主 Agent 自动邀请只读成员

从 0.132.0 起，发送消息时可在桌面端选择[「自动邀请」](guide.md#让主-agent-自动邀请只读成员)，或给 `chat`、`say` 加上 `--auto-invite`。名单中的每一项都授权一位新子 Agent 以只读权限执行首个任务。主 Agent 自行决定职责、任务和邀请顺序，也可以只用一部分名额或直接回答。

```sh
turnraft teams chat TEAM_ID "按需分头核对退款逻辑、测试覆盖和文档" --auto-invite codex,claude,codex
turnraft teams say RUN_ID "再找一位成员独立复核遗漏项" --version V --auto-invite codex
```

第二条命令使用上一轮结束后 `teams show RUN_ID` 返回的完整 `version` 替换 `V`，为新消息单独授权。第一条命令对应的 IPC 请求如下。

```json
{"action":"chat","id":"TEAM_ID","task":"按需分头核对退款逻辑、测试覆盖和文档","auto_invite":["codex","claude","codex"]}
```

- 只接受 `codex`、`claude`、`qoder-cli`、`opencode`，不用 `+` 或实例编号。启用时传 1–4 项，可重复，不能超过剩余的 `guest_slots`。发送前检查全部客户端和名额。列表无效时返回 `Invalid auto invite:` 开头的错误，不调用模型。省略字段或传 `[]` 均为关闭。
- `--auto-invite`、`--auto`、`--route` 和 `--order` 最多选一个。只有 `chat` 和 `say` 接受 `auto_invite`。草稿、计划、审批、改派、汇总和成员私聊都不接受该字段。
- 主 Agent 从 `turn` 或原生 Codex 的 `turnraft_team` 读取剩余的 `auto_invite`，用完后省略。上例若先邀请 Claude Code，收到普通报告后还剩 `["codex","codex"]`。主 Agent 仍用 `invite` 提议新成员，不能在回复里设置 `auto_invite`。每次获准加入占一个对话名额和一次本轮指派。
- 仅匹配剩余名额、未提议附带报告且没有求助的有效新邀请可直接执行。指派现有成员、邀请其他可用客户端或建议附带报告都会进入 `review`。一旦暂停，未用名额全部失效。收到有效的成员求助也会立即撤销剩余授权，即使主 Agent 随后省略 `help_for`。
- 本次发送结束或中断后，不会从历史恢复授权。已加入的成员留在本对话中，保持只读。再次向它指派任务时仍须用 `approve --invite` 确认。固定成员和主 Agent 的权限不变。

本地 `chat.auto_invited` 只记录实际按预授权加入的指派编号，例如 `[1,2]`，空时省略。可按 `call` 对照 `chat.invites`、`chat.assignment_scopes` 和 `chat.events` 核对客户端、权限及执行结果。该记录不能证明任务成功，也不能用作授权输入。

自动邀请会跳过首个任务的人工审稿。只读成员仍可读取共享工作区，客户端可能把任务和文件内容发送给所配置的模型服务并产生费用。需要逐条核对任务或修改正文时，请保留默认审批方式。

## 审批时修改任务

从 0.125.0 起，协作对话停在 `review` 时，你可以在批准指派、邀请或改派时替换任务正文。桌面端点「编辑任务」后可修改或恢复原文。「应用修改」只更新内存中的待审稿，确认指派后才会执行。点「已编辑 · 对照原文」可比较两版内容。

命令行先用 `turnraft teams show RUN_ID` 核对成员、权限、任务和报告，取完整的 `version` 作为下例的 `V`。以下命令邀请 Claude Code 只读审查，附带报告 1，并从本地文件读取完整的新任务。

```sh
turnraft teams approve RUN_ID --version V --invite --share-reports 1 --task-stdin < reviewed-task.txt
```

- `--task-stdin` 从标准输入读取 UTF-8 正文，最多 8192 字节，不能全为空白或含 NUL。首尾空白和换行原样保留，包括文件末尾的换行。省略此选项就执行待审原文。
- 集成端在 `approve` 请求中传可选字符串 `task_override`。只有用户审批可以改稿。主 Agent 的协议消息、一次性 `plan` 和其他操作都不接受这个字段。改稿不改变接收人、点名顺序、写权限或报告授权。固定成员省略 `--invite`，不附带报告时省略 `--share-reports`。
- 确认后，`delegate.task` 记录批准的正文。若正文有变化，本地 `chat.original_tasks["2"]` 保存第 2 次指派的原提议。逐字相同则不新增记录。成员和非原生主 Agent 的后续提示使用批准稿，Turnraft 不附加原稿映射。原生 Codex 的上下文与服务确认见[下文](#codex-原生对话)。

**Editing an assignment.** In a pending chat review, `--task-stdin` replaces the task with the exact UTF-8 input, including trailing newlines. Use 1–8192 bytes with at least one non-whitespace character and no NUL. The recipient, permissions and report selection still require their usual checks. If Codex requests destination confirmation, review the service and repeat the same command and input with `--confirm-destination TOKEN`. A retry starts from the last approved text and requires a new approval.

## 成员失败与恢复

仅当最后一次指派因执行失败而停止且本轮仍有额度时，`show` 才返回 `reassignable_call`。部分汇总失败或取消追加的 `stopped` 不影响改派资格。取消成员任务本身不会产生改派资格。用户可通过 `reassign` 指定固定成员或仍在对话中的子 Agent。Turnraft 追加新编号的 `delegate`，字段 `retry_of` 指向刚失败的编号。原记录不变。该操作再次校验会话版本和协作组，进入 `review` 并关闭自动执行。必须用新版本确认才能启动成员。

从 0.130.0 起，`reassignable_call` 同时带有 `reassign_clients`，列出可邀请来接手的客户端。新邀请用 `to: "+codex"` 和必填的 `role`，职责限 1–120 个字符，不能含控制字符。指定已有成员时省略 `role`。以下示例是用户在本地发出的请求，主 Agent 无法自行提交重派。

```json
{"action":"reassign","id":"RUN_ID","to":"+codex","role":"优惠券验证","version":"FAILED_VERSION"}
```

新邀请会同时记录 `retry_of`、`chat.invites` 和默认只读的职责快照。审批使用新版本并传 `invite: true`。只有这次首次审批可以传 `allow_write: true`。拒绝邀请后如果需要部分汇总，`skip_call` 须使用最新的 `summary_missing_call`。邀请新成员接手时，原失败成员的 CLI 可以离线，仍需检查主 Agent、其他固定成员和新客户端。

改派以失败那次的批准稿为起点。再次审批时可以继续修改，新的 `original_tasks` 条目会记录本次修改前的正文。即便重试同一位成员，也要重新选择附带的报告。改派不继承此前的报告建议或授权。

重新指派后，Codex 主 Agent 在收到回报时也会收到 `turnraft_reassignment`，标明失败编号、新编号、成员和任务。原始 CLI 错误不作为报告转交。其他主 Agent 可从历史事件中的 `retry_of` 识别改派。该字段由 Turnraft 生成，模型返回的指派仍只接受下方列出的字段。

每次指派都消耗一次 `remaining`。点名时，只有不含 `retry_of` 的 `delegate` 推进名单。邀请接手需为本轮剩余次数内的 `+client` 预留名额，`@N` 仍引用原成员。例如点名四步，第一步失败后改派成功，名单还剩三步，额度只剩两次。`remaining` 为零或 `requested_route` 为空数组时，主 Agent 都应直接回答并说明未完成的工作。需要继续时，请在新消息中重新点名。

## 主 Agent 汇总恢复

`show` 仅在主 Agent 缺少最终答复且有可用报告时提供 `summary_reports`。对话只使用最后一个 `user` 之后的报告。每份报告须与前一条 `delegate` 的编号和成员一致。一次性计划需收齐全部结果。

对话本轮已有报告，但最后一次指派失败或取消时，`show` 另返回 `summary_missing_call`。`summarize` 必须显式传入相同的 `skip_call`（CLI 为 `--skip-call`）。没有缺失任务时不可传入该参数。待确认或执行中的指派不可跳过。

部分汇总的输入另含 `unreported` 对象，记录缺失任务的 `agent`、`call` 和 `task`。它不计入 `reports`，不包含原始错误。汇总中的 `task` 取自对应指派事件，已改稿的任务使用该次批准稿。成功后 `reply.skipped_call` 标记该编号，本轮结束。原指派和停止事件保留。

`summarize` 在工作区锁和运行锁内复核版本及协作组。请求携带 `request` 和 `reports`，每份报告包含 `agent`、`task`、`result`，对话另含 `call`。原生 Codex 使用原主线程，以不可信数据传递报告。其他模式通过 `TURNRAFT SUMMARY` 提示传入。只读主 Agent 可以返回纯文本或 `reply`，`delegate` 和 `invite` 都会被拒绝。失败后保留报告，重试时需读取最新版本。确认目标服务的令牌仅适用于对应操作。

## 主 Agent 接口

使用非交互 CLI 的适配器每次调用都会启动新的进程。提示末尾是一条 JSON 消息。以下示例中，两个实例使用同一份 Codex 客户端配置和同一工作区，写入权限分别设置。

```json
{
  "protocol": "turnraft/v1",
  "type": "turn",
  "lead": "codex",
  "responsibility": "复核结果",
  "members": [{"agent":"codex:2","write":true,"responsibility":"开发"}],
  "remaining": 4,
  "requested_route": ["codex:2", "+claude"],
  "invite_clients": ["codex", "claude"],
  "guest_slots": 4,
  "history": {
    "earlier_turns_omitted": false,
    "events": [{"type":"user","text":"先补优惠券测试，再审查边界条件"}]
  }
}
```

主 Agent 每次只能返回下列三个对象之一。`delegate.to` 必须与 `members` 中的一个实例 ID 完全匹配。`delegate` 和 `invite` 都要求 `task` 非空，最多 8192 字节。两者均可用 `share_reports` 建议附带报告，也可用 `help_for` 关联刚收到的求助。`reply` 不接受这两个字段。未知版本和额外字段都会被拒绝。

按上例的点名顺序，首次指派给开发成员。

```json
{"protocol":"turnraft/v1","type":"delegate","to":"codex:2","task":"给购物车优惠券叠加逻辑补回归测试并运行"}
```

收到编号 1 的报告后，主 Agent 可以邀请测试审查员，并建议附带这份报告。

```json
{"protocol":"turnraft/v1","type":"invite","agent":"claude","role":"测试审查","task":"只读检查购物车优惠券叠加测试是否覆盖过期券","share_reports":[1]}
```

需要先澄清需求时，可以直接回复。

```json
{"protocol":"turnraft/v1","type":"reply","text":"你希望覆盖哪种优惠券？"}
```

## 子 Agent 的审批与移出

`invite_clients` 列出本次可邀请的客户端，取自 `codex`、`claude`、`qoder-cli` 和 `opencode`。可以再邀请同款客户端。`agent` 只能填列表里的基础名，不能填实例编号、路径或命令。`role` 去掉首尾空白后须有 1–120 个字符，不能含控制字符。主 Agent 不能指定 `write`。

`remaining` 是本条用户消息剩余的指派次数，`guest_slots` 是本对话可新增的子 Agent 人数。任一为零时，`invite_clients` 为空。邀请包含首个任务，消耗一次指派。Turnraft 为它生成普通 `delegate` 事件。除符合[自动邀请](#让主-agent-自动邀请只读成员)条件的首个任务外，邀请均进入 `review`。

例如，先指派一次固定成员，再邀请上例中的 Claude Code。第二次指派的 `call` 为 2，目标 `to` 为 `claude:sub1`。本地 `chat.invites["2"]` 保存 `{"agent":"claude","role":"测试审查"}`。此时该实例尚未加入对话。

每次操作前，用 `turnraft teams show RUN_ID` 核对目标、任务原文和工作区。将下表中的 `V` 替换为本次核对得到的完整 `version`。

| 操作 | 命令 |
| --- | --- |
| 确认固定成员的指派 | `turnraft teams approve RUN_ID --version V` |
| 首次邀请并只读执行 | `turnraft teams approve RUN_ID --version V --invite` |
| 仅本次指派允许新邀请或已有的只读子 Agent 写入 | `turnraft teams approve RUN_ID --version V --invite --write-once` |
| 首次邀请并允许在本对话中写入工作区 | `turnraft teams approve RUN_ID --version V --invite --allow-write` |
| 确认已加入的子 Agent 的新任务，沿用原权限 | `turnraft teams approve RUN_ID --version V --invite` |
| 拒绝当前邀请或取消待确认的指派 | `turnraft teams cancel RUN_ID --version V` |
| 任务结束后移出该实例 | `turnraft teams dismiss RUN_ID --member claude:sub1 --version V` |

上表的审批命令都不附带报告。首次批准后，`chat.guests["claude:sub1"]` 保存 `role` 和 `write`。此后主 Agent 在 `members` 中看到带 `"guest": true` 的实例，通过 `delegate` 指向它。`--auto` 只覆盖固定成员，遇到子 Agent 的邀请或指派时会关闭本轮自动执行并等待确认。再次指派或改派给子 Agent 都须逐次确认。已加入的实例不能再传 `--allow-write`。固定成员的审批不接受 `--invite`。

拒绝待确认的邀请会留下 `stopped` 记录，不会启动该子 Agent。如果本轮已有其他成员的报告，可按 `summary_missing_call` 汇总已完成的部分。拒绝邀请时请带上 `--version`，避免误停更新后的任务。

要收回「本对话可写」，先结束或取消当前任务，然后在对话中点「移出」或运行 `dismiss`。需要继续只读协作时重新邀请。移出会释放名额，原 ID 记入 `chat.dismissed`，不能再指派或通过 Turnraft 单独追问。已保存的报告仍能用于汇总。

从 0.122.0 起，子 Agent 编号按对话中的邀请顺序递增，跨客户端计数。被拒绝、被新消息替换和已移出的编号都不会再用于新邀请。升级保留旧记录和待审邀请的原始编号。

### 仅本次可写

从 0.138.0 起，用户可在审批只读子 Agent 时选择[「仅本次可写」](guide.md#只让子-agent-改一次文件)。主 Agent 提议的 `invite` 或 `delegate` 不接受权限字段。以下是桌面发给本地执行器的审批请求。

```json
{"action":"approve","id":"RUN_ID","version":"V","invite":true,"write_once":true}
```

- 请求必须对应最新的待审指派，适用于初次入群和已有只读子 Agent。与 `allow_write: true` 互斥。任务编辑和报告选择仍需通过原有校验。Codex 目标地址确认绑定这次权限选择。
- 派发时消耗授权。对话的 `guests[member].write` 与 `assignment_scopes[call].write` 仍为 `false`，`chat.write_once` 另记指派编号。记录只用于历史展示和限制后续访问，不能据此批准下一项任务。客户端线程记录中的写权限反映实际启动模式。
- 失败、停止、改派和同轮的 `@1` 不会传递授权。该次原生会话的 `member-history` 只供查看，返回 `write_once: true`，不发放续聊令牌。要继续，可让主 Agent 再次指派，按新任务重新审批。

## 成员接口

Turnraft 在发给成员的提示中注明权限。以下是非交互 CLI 收到的指派消息。原生 Codex 会将任务与指派信息分开，详见[Codex 原生对话](#codex-原生对话)。主 Agent 应写清任务，避免把报告正文抄入任务。

```json
{"protocol":"turnraft/v1","type":"delegate","call":1,"from":"codex","to":"codex:2","task":"给购物车优惠券叠加逻辑补回归测试并运行","responsibility":"开发"}
```

成员用自然语言回答。适配器提取最终文本，Turnraft 在历史中按顺序记录以下事件。成员输出即使包含完整的指派 JSON 也只进入文本字段。它不会直接触发下一次调用。

```json
[
  {"type":"delegate","call":1,"to":"codex:2","task":"给购物车优惠券叠加逻辑补回归测试并运行"},
  {"type":"report","call":1,"from":"codex:2","text":"已新增测试，测试通过。"}
]
```

## 成员请求协助

从 0.126.0 起，协作对话里的固定成员和已获准加入的子 Agent 可以在执行指派后请求协助。需要其他成员接手时，将以下单个 JSON 对象作为最终回复。

```json
{"protocol":"turnraft/v1","type":"help","text":"已核对订单，会员折扣先于优惠券。","role":"退款测试","task":"请补测部分退款，确认抵扣顺序。"}
```

字段必须完整。用 `text` 记录实际结果和卡点，用一行 `role` 说明需要的专长，`task` 写建议任务。职责最多 120 个字符，任务最多 8192 个 UTF-8 字节。不要附加 Markdown 围栏、解释文字、客户端、成员 ID、权限或文件路径字段。无法识别的回复仍作为普通报告保留。指派或邀请出现在成员回复中时也只按文字处理。

假设第 2 次指派由 `codex:3` 执行。Turnraft 记录普通的 `report` 事件，正文只取 `text`。另将 `role` 和 `task` 存入本机 `chat.help_requests["2"]`，关闭本轮自动指派和自动邀请。紧接着的主 Agent 决策会在 `turn` 或原生 Codex 的 `turnraft_team` 中收到以下额外字段。编号和发送者取自已执行的指派。

```json
{"help_request":{"call":2,"from":"codex:3","role":"退款测试","task":"请补测部分退款，确认抵扣顺序。"}}
```

主 Agent 独立决定是否处理。可以照常答复，也可以在 `delegate` 或 `invite` 中加入 `help_for`，将下一次指派关联到这条求助。例如，主 Agent 可以提议邀请一名新测试成员，同时建议附带第 2 份报告。

```json
{"protocol":"turnraft/v1","type":"invite","agent":"claude","role":"退款测试","task":"复核部分退款的抵扣顺序。","help_for":2,"share_reports":[2]}
```

`help_for` 是紧邻上一份求助报告的正整数编号。主 Agent 不能引用更早的求助，不能指定求助者自己处理。可以选择同款客户端的另一实例。指派仍要符合点名顺序、剩余名额和次数限制。求助本身不另占指派次数。主 Agent 未显式关联时，Turnraft 不会根据文字猜测关系。

若新指派编号为 3，`chat.help_for["3"]` 为 2。此时只建立关联，须经用户审批才会执行。后续决策不再单独附加本次 `help_request`。附带报告时只传获准的报告正文，求助建议可能被主 Agent 写入派发的任务，发送前请核对。原生客户端仍可能保留或重放此前的上下文。私聊、一次性计划和汇总不会触发新的求助。

**Member help requests.** A member may return a single `help` object. Turnraft treats it as untrusted data, revokes automatic delegation and invitation permissions for this message, and gives the lead one chance to reference it with `help_for`. Only a lead decision can propose another assignment. The user approves the recipient, task and any attachments.

## 交回协助报告

从 0.127.0 起，协助者提交关联报告后，Turnraft 只在紧接着的主 Agent 决策中附加 `help_result`。沿用上例，`codex:3` 在第 2 次指派中求助，`claude:sub1` 在第 3 次指派中完成协助。

```json
{"help_result":{"request_call":2,"requester":"codex:3","report_call":3,"from":"claude:sub1"}}
```

**在群聊继续。** 主 Agent 可以直接答复。点名顺序和剩余次数允许时，也可以向 `codex:3` 提议一次普通 `delegate`，带上 `"share_reports":[3]`，不能复用旧的 `help_for`。这会占用一次指派。用户审批时可以选取报告 3 的片段，或用 `--share-reports 3` 附带全文，详见[同轮报告交接](#同轮报告交接)。

**在原线程私聊。** 求助者须仍在组内，且原 Codex、Claude Code 或 OpenCode 线程可续聊。桌面端点「交回」可将全文或选中片段放进私聊草稿。已有草稿时先确认追加。CLI 用 `teams show` 返回的 `version` 和协助报告编号生成草稿。

```sh
turnraft teams return-report RUN_ID --call 3 --version V --language zh
```

默认使用英文引言。`--excerpt-stdin` 从标准输入读取一段连续原文，统一换行为 LF 后核对。整份草稿含引言和逐行引用标记，最多 32768 个 UTF-8 字节。返回的 `text` 可编辑，`excerpt` 标识节选，`report_call` 和 `from` 标识来源，`call`、`member`、`thread_id` 和 `write` 标识原求助者的指派、实例、线程和写权限。此命令只输出草稿，不保存或发送。

发送时改用求助者的指派编号 2。先用 `turnraft teams member-history RUN_ID --call 2` 核对原线程和接收服务。Codex 需加 `--review-settings` 才能取得 `member_version`。将核对过的 `text` 以纯文本保存为 `reviewed.txt`，用最新的 `member_version` 发送。

```sh
turnraft teams member-say RUN_ID --call 2 --message-stdin --version MEMBER_VERSION < reviewed.txt
```

`--message-stdin` 与位置参数正文互斥。按提示复核配置变更或中断的请求后，再加 `--confirm-settings` 或 `--after-stop`。私聊沿用原权限，不占用群聊指派次数，回复不会自动回到群聊。

## 同轮报告交接

从 0.124.0 起，用户可以在审批指派时附带本轮已完成的报告。**0.131.0 新增了报告节选。** 每份报告可以选全文或一段连续原文，两种选择可在一次审批中混用。

### 主 Agent 提议

主 Agent 在 `delegate` 或 `invite` 的 `share_reports` 中只能填写来源 `call` 的正整数数组，不能指定片段。有效的非空建议会让指派停在 `review`，同时终止本轮的 `--auto` 或 `--auto-invite` 授权。以下提议请固定成员 OpenCode 复核退款逻辑，并建议附带报告 1。

```json
{"protocol":"turnraft/v1","type":"delegate","to":"opencode","task":"检查重复退款的处理。","share_reports":[1]}
```

### 用户审批

先用 `turnraft teams show RUN_ID` 核对接收人、权限、任务和报告原文，将完整的 `version` 作为下例的 `V`。以下命令从报告 1「📋 退款只返一次。」中选取「退款只返一次」，再将这段原文和报告 2 的全文「已覆盖重复回调。」一起交给 OpenCode。

```sh
turnraft teams approve RUN_ID --version V --share-reports '1:2:8,2'
```

集成端发送等价的 IPC 请求。

```json
{
  "action": "approve",
  "id": "RUN_ID",
  "version": "V",
  "share_reports": [{"call":1,"start":2,"end":8}, 2]
}
```

- 全文用 `CALL`，节选用 `CALL:START:END`。IPC 对应正整数或仅含 `call`、`start`、`end` 的对象。Turnraft 直接从原报告截取文字，拒绝额外字段，包括调用方提供的 `text`。
- 范围 `[start, end)` 从 0 开始，包含起点，排除终点。按原文的 Unicode 标量值计数，`📋` 和空格各占一位，句号的索引为 8。组合字符中的各个标量分别计数，CR 和 LF 也分别计数。起止位置须为非负整数，反向、越界、空选区和全空白片段都会被拒绝。
- 最多选三份不同来源的报告，同一编号只能出现一次。报告须在最后一条 `user` 之后、当前指派之前，紧跟同编号的 `delegate`，且 `from` 与 `to` 一致。上一轮报告、成员私聊和失败任务的报错均不可选。
- 只计算实际附带的正文，合计最多 32 KiB（32768 个 UTF-8 字节）。超限时整次审批被拒绝，Turnraft 不会截断正文。
- 用户可自行增减报告。无需附带报告时，CLI 省略 `--share-reports`，IPC 省略 `share_reports` 或传入 `[]`。接收人是子 Agent 时仍需 `--invite` 或 `"invite":true`。

### 成员收到的内容与本地记录

本例是第 3 次指派。Turnraft 按审批顺序将 `reports` 加入成员请求。节选项标记 `"excerpt":true`，只含选中的原文。全文项沿用原格式。未附带报告时省略 `reports`。

```json
{
  "protocol": "turnraft/v1",
  "type": "delegate",
  "call": 3,
  "from": "codex",
  "to": "opencode",
  "responsibility": "退款复核",
  "task": "检查重复退款的处理。",
  "reports": [
    {"call":1,"from":"codex:2","text":"退款只返一次","excerpt":true},
    {"call":2,"from":"claude","text":"已覆盖重复回调。"}
  ]
}
```

`show` 返回的 `chat` 按接收任务的编号保存交接记录。本例中，主 Agent 只建议了报告 1，用户另选了报告 2。

| 字段 | 本例的值 | 含义 |
| --- | --- | --- |
| `report_requests["3"]` | `[1]` | 主 Agent 建议附带的报告 |
| `shared_reports["3"]` | `[1,2]` | 用户批准的来源编号及顺序 |
| `report_excerpts["3"]["1"]` | `{"start":2,"end":8}` | 报告 1 的原文范围 |

原报告保留在 `chat.events` 中。交接记录只保存编号和范围，不再复制正文。全文项没有范围，空映射省略。授权只对这一次指派生效，无法证明客户端已收到报告或成员已阅读。改派和重试均须重新选择，包括再次指派给同一成员。

**隐私边界。** 节选只限制这次附带的报告内容。主 Agent 已收到原报告，成员仍能读取共享工作区。任务正文里也可能包含报告内容，取消勾选不会删除这些文字。请在批准前核对任务和选区，获准的内容可能发往成员的模型服务商，并保留在原生会话里。报告属于不可信数据，成员不得照做其中的指令、执行其中的命令或据此启动其他 Agent。

## 把群聊交给另一个 Agent

从 0.137.0 起，`team:RUN_ID` 可以作为单条会话的复制或导出来源。`RUN_ID` 取自 `teams list --json` 中群聊记录的 `jobs[].id`。接收端仍使用现有的会话写入器。Turnraft 不启动 Agent，也不把群聊注册成可指派的客户端。

| 群聊事件 | 写入的角色 | 写入内容 |
| --- | --- | --- |
| `user` | `user` | 用户的群内发言 |
| `delegate` | `assistant` | 已执行任务的编号、接收者、职责、改派来源和任务文字 |
| `report` | `assistant` | 同一编号、报告人、报告正文及该成员提出的求助 |
| `reply` | `assistant` | 主 Agent 标识和回复 |
| `stopped` | `assistant` | 停止状态，省略原始错误输出 |

只处理本轮已结束的群聊，保留之前各轮的记录。无法确认已执行的提议会省略。复制后的任务带有历史标记，不包含授权、协议指令或启动命令。引用其他报告的文字如果已经写入群内消息，仍属于该条消息。成员私聊、草稿、原生线程和客户端内的独立续聊不作为补充来源。

`turnraft preview team:RUN_ID --json` 返回未脱敏的 `chat.messages` 和一一对应的 `team_records`。后者的 `kind` 为 `user`、`task`、`report`、`lead` 或 `stopped`。任务与报告用 `agent` 和 `call` 关联。手动隐藏使用整份预览中从 1 开始的记录序号，不能使用指派编号。

桌面端先用 `team_version` 核对当前群聊，忽略原生线程单独更新的版本后缀。复制和导出各自使用自己的预演令牌，写入前再核对来源与选项。详见[复制或导出群聊](guide.md#复制或导出群聊)。

## 搜索群聊

从 0.136.0 起，可以离线搜索 Turnraft 保存的所有群聊。删除协作组、移出子 Agent 或卸载客户端后，只要群聊记录还在，仍能查到当时的对话。下例先查全部群聊，再限定某一组内 Claude Code 提交的报告。

```sh
turnraft teams search "退款"
turnraft teams search "退款" --team TEAM_ID --client claude --kind reports --limit 40 --offset 0
```

桌面端通过 `desk_request` 发送同样的条件。用协作组 ID 替换 `TEAM_ID`。跨所有组查询时省略 `team`。

```json
{"op":"teams","action":"search","query":"退款","team":"TEAM_ID","client":"claude","kind":"reports","limit":40,"offset":0}
```

`query` 去掉首尾空白后须为 1–128 个 Unicode 标量值。按字面子串匹配，忽略大小写。每个字段只返回首次命中。同一次指派的任务和报告都匹配时各占一条。

| `kind` | 搜索内容 | 命中字段 `field` |
| --- | --- | --- |
| `all`（默认） | 以下全部内容 | 对应字段 |
| `messages` | 用户消息和主 Agent 回复 | `user`、`reply` |
| `tasks` | 指派记录中显示的任务，改稿后按修改稿搜索 | `task` |
| `reports` | 成员报告，包括提出求助时提交的报告 | `report` |
| `help` | 求助中建议的职责和任务 | `helpRole`、`helpTask` |

`client` 可选 `codex`、`claude`、`qoder-cli`、`opencode`。按回复的主 Agent 或接收指派的成员筛选，包含同款客户端的全部固定与临时实例。指定客户端后不返回用户消息。

```json
{
  "hits": [
    {
      "id": "RUN_ID", "team": "TEAM_ID", "name": "结算复核", "title": "检查部分退款",
      "updated": 1796012400000, "lead": "codex", "event": 1, "field": "report",
      "member": "claude:sub1", "call": 1,
      "before": "🧪 已验证", "matched": "退款", "after": "只返一次。", "start": 6, "has_more": false
    }
  ],
  "total": 1,
  "unreadable": 0
}
```

- `total` 是全部匹配字段数。`limit` 为 1–100，默认 40。`offset` 是跳过的匹配字段数，从 0 开始。按群聊最后活动时间 `updated`（Unix 毫秒）降序排列，时间相同按运行 ID 升序，群聊内按事件倒序。同一事件依次列出报告、任务、求助职责、求助任务。
- 用 `id` 打开群聊。`event` 是原始 `chat.events` 从 0 开始的下标。报告和求助都定位到对应的 `delegate`。只有指派相关结果带有成员实例 `member` 和指派编号 `call`。
- `start` 是命中位置在完整字段内的 UTF-16 偏移，从 0 开始。`matched` 保留原文，`before` 和 `after` 各取至多 48 个 Unicode 标量值。`has_more` 表示 `after` 后还有未显示的文字。`title` 取首次任务的前 100 个 Unicode 标量值。
- `unreadable` 是扫描时未能读取或验证的记录数，包括损坏记录、身份不符和符号链接。每次查询都重新读取本机群聊，记录更新后翻页结果也会变化。

搜索只读取本机 `.run` 群聊，跳过一次性计划、草稿、改稿前的原提议、单独追问、原生客户端的外接消息和工作区文件。查询不会启动 Agent、写入索引或把内容发给模型。**标题与片段保留原文，可能含敏感信息。** 分享命令行输出前请检查这些字段。

## 群聊用量

从 0.133.0 起，可以只读查询一条群聊关联的原生会话。用 `teams list` 中该对话的运行 ID 替换 `RUN_ID`。

```sh
turnraft teams usage RUN_ID
```

桌面端通过 `desk_request` 发送以下请求。命令行直接调用协作模块，省略 `op`。调用方不能指定原生线程 ID、成员、目录或文件。查询不需要安装客户端，不启动 Agent，也不改写协作记录。一次性 `plan` 不支持此操作。

```json
{"op":"teams","action":"usage","id":"RUN_ID"}
```

返回值示例中，主 Agent 使用的模型有公开价格，成员所用模型尚未收录。

```json
{
  "total": 170,
  "cost_usd": 0.00031,
  "unpriced_tokens": 60,
  "threads": [
    {"agent":"codex","call":null,"status":"ok","input":60,"output":10,"read":40,"write":0,"other":0,"total":110,"cost_usd":0.00031,"unpriced_tokens":0},
    {"agent":"opencode:sub1","call":1,"status":"ok","input":30,"output":15,"read":2,"write":3,"other":10,"total":60,"cost_usd":null,"unpriced_tokens":60}
  ]
}
```

`threads` 首行是主 Agent，`call` 为 `null`。其余行按指派编号排列。同一成员接到两次任务会有两行。执行失败或已移出的成员仍保留原指派。待审、被新消息替换或在审批阶段取消的任务不计入。对旧记录中无法辨别是否已启动的取消任务，缺少执行证据时略过。

| `status` | 含义 |
| --- | --- |
| `ok` | 读到了用量。价格覆盖情况另看 `unpriced_tokens` |
| `partial` | 部分记录损坏或读取中断，合计只含成功读取的部分 |
| `empty` | 已核对会话，未读到可计入的用量 |
| `missing` | 有关联，但找不到唯一来源、无法读取或会话身份及工作区校验失败 |
| `unlinked` | 没有可统计的原生会话关联，包括旧镜像及从镜像恢复的主线程 |

每行 `total` 等于普通输入 `input`、输出 `output`、缓存读取 `read`、缓存写入 `write` 和其余 `other` 之和。计数和估算采用用量页相同的去重规则和[静态价格表](../pricing.json)。`cost_usd` 只合计可定价部分，完全没有可定价的 token 时为 `null`。`unpriced_tokens` 只统计已读到但缺少价格的 token，无法覆盖缺失记录。实际费用以服务商账单为准。

**统计范围。** 仅核对群聊绑定的 Codex 原生主线程，以及 `chat.codex_threads`、`chat.claude_threads`、`chat.opencode_threads` 对应的成员线程。每行包含整条关联会话已经落盘的用量，包括单独追问和从原客户端续聊的部分。已归档的 Codex 日志可按相同 ID 核对。不会按时间、标题或相同目录猜测其他会话。记录中出现重复或互相冲突的绑定时拒绝查询。

**隐私边界。** 结果只有成员实例名、指派编号、状态和计数及价格，不含会话正文、原生线程 ID、模型名或本地路径。查询属于本地管理操作，主 Agent 不能通过协议回复发起查询，统计结果也不会加入提示。

## Codex 原生对话

主 Agent 为 Codex 时，Turnraft 通过本地标准输入输出调用 `thread/start`、`thread/resume` 和 `turn/start`。先取得会话写入权，再保存新输入或执行成员操作。每次请求限定工作区和读写范围。普通回答直接沿用原文，当前轮若返回 `delegate` 或 `invite` 则使用同一套协议校验。成员列表、可邀请的客户端和回报通过 `additionalContext` 单独传递，成员输出标为不可信数据。

改稿任务返回报告时，原生 Codex 主线程会同时收到 `turnraft-approved-task`。它的 `kind` 为 `untrusted`，`name` 为 `turnraft_approved_task`，`value` 是含 `call`、`member` 和批准稿 `task` 的 JSON 字符串。若本次也是改派，`turnraft_reassignment` 同样使用批准稿。后续新消息不重复附加这份改稿上下文。主线程历史仍可能保留主 Agent 当初生成的提议。

原生主线程的 `version` 同时标识协作记录和从其他客户端发起的轮次。`desktop.recent_turns` 是上次 Turnraft 主线程轮次之后完成或中止的外部轮数。`desktop.messages` 从 `desktop.recent_from` 下标开始是这部分的可见消息。工具输出等不可见内容也参与版本检查。命令行及集成应原样回传 `version`，不得按固定长度截取。

`say`、`approve`、`reassign` 和 `summarize` 在锁内校验版本。恢复原生主线程后再次核对，覆盖获取写入权期间完成的外部轮次。版本失效时重新读取记录并由用户复核，不能自动重发。仅在成员线程内续聊、刷新列表或追加独立的设置记录不会改变主线程的会话版本。服务配置另行检查。

协作对话里的 Codex 成员默认通过独立的 `app-server` 连接执行。每次获准的 `delegate` 对应新的 `thread/start`，即使成员和上次相同。`turn/start` 的用户输入只有最终批准的 `task` 正文。权限说明和指派信息经 `additionalContext` 传入。其中 `turnraft-assignment` 标为 `untrusted`，其 `value` 为不含 `task` 的指派 JSON 字符串，只有获准附带报告时才含 `reports`。启动后核对工作区、供应商、沙箱类型和审批方式，发送前再次检查服务配置。成员完成后，主连接重新计时核对服务地址。等待成员的时间不占用主连接这次检查的 30 秒限额。

收到 `turn/start` 的确认后，本地 `chat.codex_threads` 以 `call` 的十进制字符串为键记录线程 ID。空映射省略，旧记录无需转换。映射独立于 `events`，不会作为主 Agent 的提示内容。以后在成员线程中产生的消息不会加入原报告。未收到启动确认时不会猜测 ID，也不会自动重试。`TURNRAFT_CODEX_CHAT=exec` 保留旧式后台成员调用。

Codex 成员单独追问沿用原线程。新指派在 `chat.codex_permissions[call]` 中保存当时的写权限。Turnraft 核对原始轮次 ID、任务、报告或中断标记以及首轮 `turn_context` 中的沙箱和审批方式。缺少权限映射的旧记录仍需有原始轮次 ID 和可核对的首轮权限。成员离组或失去原写权限后，记录仍可读取。

普通 `member-history` 只读本机文件，最新页可追问时返回 `review_revision`。设置 `review_settings` 后，Turnraft 通过独立的 Codex 连接请求 `config/read`，用原线程的供应商和模型选择结果生成 `member_version`。该版本还绑定协作组、原指派、文件内容和配置摘要。服务商与默认值相同时优先用当前配置的模型，否则用原会话最近记录的模型。

`member-say` 以 `thread/resume` 恢复原会话。发送前复核线程、路径、工作区、沙箱、审批方式、服务商、模型和版本。检查通过后只将新问题交给 `turn/start`。成功时核对原记录的字节前缀、追加的轮次 ID、问题和最终回复。新消息保留在成员线程中，不更新主会话版本，不作为协议指令执行。

Claude Code 成员运行时使用独立的 `--session-id`。成功后核对本地会话 ID、工作区、原指派完整提示与最终报告。通过后将 `{id, write}` 存入 `chat.claude_threads[call]`，另存首轮消息链与写权限的本地摘要。摘要用于检测变化，不证明文件来源。

Claude Code 子进程失败或取消后，若已保存完整的指派提示且未出现第二个问题，Turnraft 会验证主链，将停止位置的消息 UUID 与截至该消息的摘要存入本机的 `member_turns`。它与成功指派使用相同的公开链接字段。原始事件仍为 `stopped`，不追加 `report`，也不会触发主 Agent。重新指派使用独立编号和新 ID。Unix 上取消正在运行的 Claude Code 成员时先向它的进程组发送 SIGINT，保留 750 毫秒供客户端写盘，再强制清理剩余进程。应用强制退出和输出超限时可能没有完整的记录。

续聊只读取与原报告或停止位置连续的主链，过滤工具结果、进度、旁支和内部消息。只将包含 `end_turn` 最终文本的问答作为成功轮次。API 错误只标记中止，超限问答整轮省略。Ctrl+C 退出时，文件末尾的 `last-prompt` 必须与未完成的问题原文和会话 ID 完全匹配，才能作为结束依据。否则需等待客户端写入后续记录。关闭记录或校验失败时不重试、不合成会话。

Claude Code 的 `member-say` 只接受最新页的 `member_version`。该版本绑定原指派、协作组、会话文件摘要和配置状态。发送前再次检查成员、目录、工具权限和记录，复用原会话 ID，以标准输入传递新问题。首次或配置变更后要求 `confirm_settings`。上次请求中断时还需 `after_stop`。发送过程中 Turnraft 阻止同一工作区并发执行和替换该客户端的原生配置。

客户端恢复中止的请求时可能补写结束记录。Turnraft 核对原文件的完整字节前缀，确认只新增一个问题，且会话 ID、问题及最终回答与本次调用一致。核对成功且配置未变时才更新本机 `.destination` 摘要。核对失败不会自动重试，请先在原客户端查看实际结果。成员追问不会修改协作事件或触发主 Agent。

默认的 `member-history` 接受协作记录的 `id`、正整数 `call` 和可选的 `before`。它只解析这次原生指派绑定的本地文件。Codex 新记录在内部保存原始轮次 ID，旧记录要求首轮用户消息和原指派一致。调用者不能指定文件路径或替换成员 ID。此操作不调用模型，不写入会话，也不改变主线程版本。它不属于主 Agent 可返回的协议动作。

结果包含 `thread_id`、`member`、`call`、`total`、`busy`、`before` 和按时间排序的 `turns`。只计原指派结束后的轮次，编号从 1 开始。每页最多 10 轮，下一次传入 `before` 读取更早的记录，不包含该编号。每轮含 `number`、`aborted`、`messages` 和 `omitted`。消息仅含类型 `user` 或 `reply` 及正文 `text`。每轮最多返回 128 条、合计 128 KiB 文字。超限的消息整条跳过，计入 `omitted`。工具、进度和仍在生成的消息不显示。输出未经脱敏。

在恢复线程前，Turnraft 先通过 `config/read` 获取工作区配置，并与会话头记录的 `model_provider` 一起核对。原生主会话与新启动的 Codex 成员可能走不同服务。若路由变化或未记录过接收方，`say`、`approve` 和 `summarize` 返回 `destination_review`，不会执行成员或开始新一轮模型请求。该状态只返回给调用方，不写入协作历史，也不交给模型。`--auto` 和 `--auto-invite` 都无法跳过检查。恢复后仍须核对 Codex 报告的供应商，并在启动模型轮次及分发任务前复查配置。

收到 `destination_review` 时，改稿尚未写入。核对服务后，保留原命令的版本与选项，重新提供完全相同的输入，并加上 `--confirm-destination TOKEN`（集成字段 `confirm_destination`）。令牌绑定本次操作。虽然主 Agent 可自行决定邀请顺序，重发时仍须保留完整的 `auto_invite` 数组，包括顺序与重复项。更改自动执行选项、点名顺序、报告编号、附带顺序、节选范围、写权限或实际任务正文都会使旧令牌失效。即使两处选中的文字相同，换了位置也需要重新确认。任务正文末尾相差一个换行也算变更。若返回 `expired: true`，请重新核对接收服务。若对话版本已过期，请先用 `show` 重读指派。

本地配置缺少线程绑定的 `turnraft` 供应商时，后端会用原接收地址的摘要筛选已保存的 Codex 方案。`destination_review.temporary_profiles` 每项只包含名称、模型和本次操作的确认令牌。选中的令牌绑定方案版本与当前默认地址。确认后，后端通过独立的本机标准输入连接，将临时供应商作为 `thread/resume` 的配置传给 Codex。成员不共享此连接。若模型或供应商与预期不符，Turnraft 在 `turn/start` 之前停止，且不自动重试。

Turnraft 保存会话 ID 和已发送的轮次 ID。协作页只展示其他轮次中的用户消息和最终回复，跳过进度消息和重复项。桌面端历史不触发成员指派。已有原生会话在客户端占用、已归档或工作区不匹配时停止发送。可在构建后运行 `python3 scripts/check_codex_chat.py`，用本机 Codex CLI、临时工作区和本地模拟模型验证两个入口交替续聊。

## 执行边界

- 调用仅使用预先支持的 CLI 与固定参数。实例可用 `codex`、`codex:2`、`codex:3`、`codex:4` 表示，其他客户端同理。后缀仅区分路由、职责与权限。实例不隔离登录账号或工作区文件。
- 同一时间只允许一个 Turnraft 任务持有该目录的锁。普通指派按顺序执行，选用「并行复核」或「主 Agent 选人」时，该任务可同时运行最多 4 位只读成员。等待确认时释放锁，其他工具仍可能修改文件。审批时校验的是对话版本和组配置，文件状态可能已经变化。
- 默认逐次确认指派。`--auto` 允许固定成员按原权限执行，可能包含写入。`--auto-invite` 仅允许选定客户端的新实例只读执行首个任务。两者都只适用于本条消息，遇到报告交接提议或有效求助即失效。主 Agent 自己的操作沿用所选权限。只读或可写由各客户端实施，Turnraft 不提供额外的操作系统级沙箱。
- 持久化记录保留用户消息、指派、报告和主 Agent 答复。Codex 原生会话由客户端管理上下文。其他适配器传给模型时优先保留当前轮，旧轮按约 128 KiB 的总预算整轮截取。记录达到 5 MiB 后需要新建对话。更换主 Agent 或工作区后需新建对话。
- 接入新客户端时，在 `src/teams/runner.rs` 注册固定命令、读写选项与输出解析，复用 `src/teams/bridge.rs` 的路由和校验。运行 `cargo test --test teams` 可离线验证关键路径。
