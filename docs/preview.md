# Turnraft 0.140.0 预览

[English](#english) · [使用手册](guide.md)

从 GitHub 上的 0.59.0 升级？独立分支 `preview/0.120.0` 汇集了 0.60.0 至 0.140.0 的改动，尚未作为 GitHub Release 发布。桌面版以 macOS 为主，Linux 仅提供命令行预览。请按你使用的客户端版本核对结果。

## 先试一次离线复制

下载预览分支的源码，准备好 Rust stable 和 C 编译工具链，在仓库根目录运行。首次构建通常需要联网下载依赖。已有对应版本的 CLI 可直接运行 `turnraft demo --language zh`。

```sh
cargo build --locked -p turnraft
./target/debug/turnraft demo --language zh
```

示例在临时目录把两轮对话从 Codex 复制到 Claude Code，回读四条消息和[工具调用及结果](demo-tools-zh.png)，然后清理。加 `--from claude` 可反向试用。示例不读个人会话，不需要安装 Agent 或配置密钥。

## 使用个人数据前

1. **备份再启动。** 退出旧版，备份 `~/.turnraft/`、客户端配置和会话数据。两个版本默认使用相同的数据目录。macOS 可运行 `cargo run --locked -p turnraft-desktop`，先在「环境诊断」核对路径。0.100 起会跳过使用相对路径指定的存储目录，请把 `CODEX_HOME` 等覆盖变量改成绝对路径。
2. **先复制一条。** 检查目标服务商、转成文字的工具记录和截图。复制不会重放工具，续聊时客户端可能把历史发给模型服务。New Qoder 和 OpenCode 写入仍属实验性，请先退出目标应用并备份数据库。TRAE 和 Cursor 仅支持读取。
3. **重新预演脚本。** 升级前的复制确认令牌请弃用。单条复制先运行 `copy --dry-run`，确认时用 `--review TOKEN` 替换 `--dry-run`，保留筛选和图片选项。直接运行 `copy` 仍可立即写入。

## 升级后值得试的操作

- **[主 Agent 选人](guide.md#主-agent-选人)。** 设置候选名单和人数上限。主 Agent 可以直接答复，也可以选派最多四位成员并行复核。本条消息结束后授权失效。
- **[并行复核](guide.md#并行复核)。** 选择 2–4 位已有成员或新子 Agent。主 Agent 拆分任务，所有人本轮只读。某一位失败时，其他成员的报告会保留。
- **[仅本次可写](guide.md#只让子-agent-改一次文件)。** 从 0.138.0 起，自动邀请的复核员也可以在下一条指派中获准修改文件。任务结束后恢复只读。可以在「指派记录」中筛出这些任务。
- **[复制或导出群聊](guide.md#复制或导出群聊)。** 0.137.0 起，等主 Agent 收到报告并回复后，点「复制群聊」。核对每位子 Agent 的任务和报告，复制到新会话或导出文件。成员私聊和在客户端单独续聊的消息不会跟随副本。
- **[跨群聊搜索](guide.md#跨群聊搜索)。** 0.136.0 起，在「协作」左侧点「搜索群聊」，输入关键词，按协作组、Agent 和内容类型筛选。点报告或求助可回到原指派，再点「返回群聊搜索」继续查看。
- **[保存和载入常用顺序](guide.md#保存和载入常用顺序)。** 0.135.0 起，点「指派顺序」旁的「保存」。下次载入后，可以让主 Agent 再邀两位子 Agent，并请本轮第一位回来验收。新成员默认只读，每步单独确认。
- **[在输入框里点名](guide.md#在输入框里点名)。** 0.134.0 起，在主对话输入 `@` 选择成员、邀请新实例或再请前面邀请的帮手。回车只把这一步加入草稿。
- **[查看群聊用量](guide.md#查看群聊用量)。** 0.133.0 起，点群聊顶部「用量」，展开成员查看 Token、费用和每次指派的记录。统计包含关联原生会话里的后续追问。
- **[让主 Agent 自动邀请只读成员](guide.md#让主-agent-自动邀请只读成员)。** 0.132.0 起，在邀请窗口按客户端设置人数上限。主 Agent 按需邀请，每位新成员自动执行一项只读任务。只对这条消息有效。
- **[只附带报告片段](guide.md#只附带报告片段)。** 0.131.0 起，可以选中报告里的几行原文，和另一份完整报告一起交给新邀请的子 Agent。展开历史指派可核对当时的选择。
- **[邀请新成员接手](guide.md#邀请新成员接手失败的任务)。** 0.130.0 起，成员执行失败时可直接邀请新的子 Agent，继续原任务并向同一位主 Agent 回报。
- **[再指派给刚邀请的子 Agent](guide.md#同一轮再请刚邀请的成员)。** 0.129.0 起，在邀请行点「再指派」，一条消息就能安排 Codex 初审、Claude Code 复核、原来的 Codex 验收。每一步单独确认。
- **[按成员查看指派记录](guide.md#按成员查看指派记录)。** 0.128.0 起，点名单中的成员名就能查它负责的任务。用关键词或编号找到报告，跳回原文或打开该次指派的成员会话。

- **[把报告交回求助者](guide.md#把报告交回求助者)。** 0.127.0 起，可在群聊里给原成员指派新任务并附带帮手的报告，也可以把全文或节选放进原会话的私聊草稿，核对后再发。

- **[查看成员求助](guide.md#成员请求协助)。** 0.126.0 起，成员可以向主 Agent 说明卡点和需要的专长。在求助报告与关联的指派间跳转，确认后再交给下一位成员。

- **[派发前修改任务](guide.md#修改待确认的任务)。** 0.125.0 起，待确认的指派、子 Agent 邀请和重派都能改正文。确认前可恢复原文，之后可查看两版内容。命令行用 `teams approve --task-stdin` 读取替换正文。

- **找回旧副本。** Claude Code 或 Qoder CLI 里看不到会话时，先查看[核对副本 → 目录不符](guide.md#客户端找不到旧副本)。旧文件不会自动移动。重新复制会生成独立会话，不会合并旧副本里的续聊。0.59.0 的副本缺少分隔原文与续聊的记录，无法单独导出新增内容。
- **试一次[多 Agent 群聊](../README.md#多-agent-群聊)。** 只选主 Agent 就能开始，随时[邀请子 Agent](guide.md#邀请子-agent)。你可以让主 Agent 自行选人，或[指定顺序](route-edit-zh.png)。0.124.0 起还可以[附带本轮报告](guide.md#给下一位成员附带报告)。例如把前一位的复核结果交给新加入的测试成员。主 Agent 提议附带报告时会暂停等你确认，默认不勾选。
- **接着问成员。** 在协作记录展开已核实的 Codex、Claude Code 或 OpenCode 指派，点「与成员对话」。检查服务商和文件权限再发送。需要主 Agent 知道的内容可「引用到草稿」，共享目录里的改动对其他成员可见。
- **查用量变化。** 在[用量 → Token → 日志来源](usage-source-zh.png)分开查看子 Agent 和 Codex 原生归档。已有日志纳入统计后，历史总量、当天预算和桌宠积分可能变化。
- **让桌宠报信。** 在[消息 → 提醒设置](guide.md#消息与预算)勾选应用。新安装默认不监听，退出后停止。提醒依赖本地记录，可能延迟或遗漏。点单条回复气泡可回到会话。桌宠闲时会自己玩[收藏](oddities-zh.png)，也能右键打开「玩具箱」。

遇到问题请在 [GitHub Issues](https://github.com/hdygxsj/turnraft/issues) 提供分支、提交、系统和客户端版本，以及用虚构数据复现的步骤、预期和实际结果。请勿公开密钥、路径、真实会话、未遮盖的截图、日志或数据库。安全问题请按[私下报告流程](../SECURITY.md#报告问题)处理。

## English

Coming from 0.59.0 on GitHub? The separate `preview/0.120.0` branch collects changes from 0.60.0 through 0.140.0. This preview has no GitHub Release. The desktop app targets macOS. Linux has a CLI preview only. Check the results with your own client versions.

### Try an offline copy first

Download the preview branch and run these commands from the repository root with stable Rust and a C toolchain. The first build usually downloads dependencies. If you already have the matching CLI, run `turnraft demo` directly.

```sh
cargo build --locked -p turnraft
./target/debug/turnraft demo
```

The demo copies two turns from Codex to Claude Code in a temporary directory, verifies four messages and [a tool call with its result](demo-tools-en.png), then cleans up. Add `--from claude` to reverse direction. It runs offline without reading personal chats, installing agents or using an API key.

### Before opening your own data

1. **Back up first.** Quit the old app and back up `~/.turnraft/`, client settings and conversation stores. Both versions use the same data directories by default. On macOS, run `cargo run --locked -p turnraft-desktop` and check **Diagnostics**. Since 0.100, Turnraft skips stores with relative path overrides. Use absolute paths for variables such as `CODEX_HOME`.
2. **Copy one chat.** Review the provider, tools converted to text and screenshots. Copying never replays tools. Resuming may send history to the model provider. Writes to New Qoder and OpenCode are experimental. Quit the target and back up its database first. TRAE and Cursor are read-only.
3. **Refresh scripted previews.** Discard old copy approvals. For one chat, run `copy --dry-run`, then replace `--dry-run` with `--review TOKEN`, keeping the same filters and image options. Running `copy` directly can still write immediately.

### What to try next

- **[Lead picks](../README.en.md#let-the-lead-choose-reviewers).** Offer a pool of reviewers for one message. The lead can answer directly or select up to four people to work in parallel.
- **[Parallel review](../README.en.md#run-a-parallel-review).** Pick two to four reviewers for independent read-only tasks. Reports stay available even if another reviewer fails.
- **[Write for this task](../README.en.md#let-a-subagent-edit-files-for-one-task).** In 0.138.0, let a read-only reviewer make a fix on one approved assignment. The next task starts read-only. Filter **Assignments** to find these grants.
- **[Copy or export a team chat](../README.en.md#copy-or-export-a-team-chat).** In 0.137.0, select **Copy chat** after the lead replies. Review each subagent’s tasks and reports, then create a new session or export a file. Private chats and follow-ups in native clients are excluded.
- **[Search across team chats](../README.en.md#search-across-team-chats).** In 0.136.0, select **Search team chats** in the **Teams** sidebar. Filter by team, agent and content type. Open a report or help request to see the original assignment, then select **Back to chat search**.
- **[Save an assignment order](../README.en.md#saved-orders).** In 0.135.0, select **Save** next to **Assignment order**. Load it again to ask the lead to invite two fresh subagents and bring the first one back for a final check. New helpers start read-only. Approve each step separately.
- **[Type `@` in the lead chat](team-mention-en.png).** In 0.134.0, pick a teammate, invite a new instance with `@+codex`, or reuse a helper with `@#1`. Enter adds a step to the draft. Approval still happens after sending.
- **[Check team chat usage](team-usage-en.png).** In 0.133.0, open **Usage** in a chat to compare members and jump to an assignment. Counts include follow-ups in linked threads. Missing logs and unpriced tokens are flagged separately.
- **[Let the lead invite read-only helpers](auto-invite-en.png).** In 0.132.0, set a limit per client for one message. The lead decides whom to invite. Each new helper can run one read-only assignment.
- **[Share a report excerpt](team-excerpt-en.png).** In 0.131.0, send a new subagent just the failed test case from one report and the full review from another. Open the assignment later to check the approved text.
- **[Invite a replacement](team-replacement-en.png).** In 0.130.0, a new subagent can take over a failed assignment and report back to the same lead. Review the task and choose permissions before running it.
- **[Bring the first reviewer back](route-reuse-en.png).** In 0.129.0, choose **Use again** on an invitation to give that same subagent another task later in the order. Approve each step separately.
- **[Find a member's assignments](team-assignments-en.png).** In 0.128.0, select a teammate in the roster, search by keyword or assignment number, and open the report or the linked member thread.

- **[Hand results back to the requester](team-return-draft-en.png).** In 0.127.0, attach the helper's report to a new assignment or review it in the requester's original private thread. Select an excerpt first to share just that part privately.

- **[Follow a help request](team-help-en.png).** In 0.126.0, a member can ask the lead for help. Jump from the request to the proposed handoff and review it before anyone starts work.

- **[Edit tasks before approval](task-edit-en.png).** In 0.125.0, you can revise pending assignments, invitations and reassignments. Compare the proposal and approved task in the chat history. The CLI reads replacement text with `teams approve --task-stdin`.

- **Find an older copy.** If Claude Code or Qoder CLI can't find a chat, check [Verify copies → Wrong folder](folder-en.png) before copying again. Old files stay in place. A new copy gets a separate ID and won't merge later turns from the old copy. Copies from 0.59.0 lack the information needed to export later turns separately.
- **Try [multi-agent chat](../README.en.md#multi-agent-chat).** Start with just the lead. Let it [invite subagents](solo-helpers-en.png) or [set the order](route-edit-en.png) yourself. In 0.124.0, you can [attach reports from this turn](team-reports-en.png) to a pending task. For example, pass a review to a new tester. Suggestions pause auto-approval and leave every report unchecked.
- **Follow up with a member.** Expand a verified Codex, Claude Code or OpenCode assignment and select **Chat with member**. Check the provider and file permissions before sending. Use **Quote in draft** to share an excerpt with the lead. Other members can see changes to shared files.
- **Explain a usage change.** Open [Usage → Token → Log source](usage-source-en.png) to separate subagent work and native Codex archives. Including existing logs can change historical totals, today's budget calculation and pet points.
- **Get a reply on your desktop.** Pick apps in [Inbox → Alert settings](../README.en.md#app-alerts-and-daily-pet-wishes). A fresh install watches no apps. Quitting stops monitoring. Local records can arrive late or miss a reply. Click a single reply bubble to open its chat. Idle pets play with [collected toys](oddities-en.png). Right-click the pet and choose **Toys** to pick one yourself.

For feedback, open a [GitHub issue](https://github.com/hdygxsj/turnraft/issues) with the branch, commit, OS, client versions, steps using fictional data, expected result and actual outcome. Leave out keys, personal paths, real chats, unredacted screenshots, logs and databases. Report security concerns [privately](../SECURITY.md#报告问题).
