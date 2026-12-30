![Turnraft](src-tauri/icons/128x128.png)

# Turnraft

[简体中文](README.md) · [Preview changes since 0.59](docs/preview.md#english) · [Contributor guide](CONTRIBUTING.md) · [Security](SECURITY.md) · [Team protocol](docs/bridge.md)

Copy coding conversations between agents, or talk to one lead agent and let it delegate work in a shared project. A Rust library powers both the macOS desktop app and the CLI. The Linux CLI is available as a preview.

![Project browser with synthetic conversations](docs/project-overview-en.png)

[Try it](#start-with-a-read-only-check) · [Supported agents](#supported-agents) · [Copy a session](#preview-a-copy) · [Multi-agent chat](#multi-agent-chat) · [Upgrading](#upgrading-from-060)

## Start with a read-only check

**Have a build artifact?** Check the commit and platform in the [Package workflow](https://github.com/hdygxsj/turnraft/actions/workflows/package.yml). If there is no matching build, use the source instructions below. Unzip the outer Actions download only. Take the **package** SHA-256 from the trusted run summary. From a trusted checkout of this branch, run the following with Python 3.11+ and the actual path and digest.

```sh
python3 scripts/verify_package.py PATH_TO_PACKAGE --sha256 PACKAGE_SHA256
```

This reads the macOS ZIP or Linux tarball without extracting or running it. It checks the local OS, CPU, build metadata and bundled CLI. Add `--source PATH_TO_SOURCE_ZIP` to compare the exact source archive and `--git-tree "$(git rev-parse 'HEAD^{tree}')"` to compare a checkout at the build commit. Skip these options and the script only reports the source information declared by the package. A matching checksum from the same download alone cannot establish who built it.

**Without Python**, compare the result of `shasum -a 256 Turnraft-*-macos-*.zip` on macOS or `sha256sum Turnraft-*-linux-*.tar.gz` on Linux to the trusted run summary before extracting the package. The macOS build is ad-hoc signed. If macOS blocks it, build locally. Run `./turnraft demo` from the extracted folder to try an offline copy.

**Install on macOS.** After checking the archive, drag `Turnraft.app` into Applications. Starting with 0.111, the app includes the matching CLI. Open **Diagnostics** at the top right, expand [Try Turnraft CLI in Terminal](docs/bundled-cli-en.png), then copy the command into Terminal. It works without editing your shell profile. If you move the app, reopen it and copy the new command.

**Try an offline copy from source.** Install stable Rust and a C build toolchain (Xcode command line tools on macOS). Run these commands in the repository root. The first build downloads dependencies. The demo runs without an agent installation or API key.

```sh
cargo build --release --locked -p turnraft
./target/release/turnraft demo
```

Turnraft copies a two-turn bookstore example from Codex to Claude Code, verifies four messages and a tool call with its result, then removes the temporary files. Add `--from claude` to reverse the direction. [Compare the tool records](docs/demo-tools-en.png).

**Run the macOS app from source.** Run `cargo run --locked -p turnraft-desktop`. Select **Try a demo** on [first launch](docs/first-launch-en.png) or under **Diagnostics**. Select [Copy and verify](docs/demo-copy-en.png) to inspect the result. Linux supports the [CLI](docs/linux.md).

**Find your own sessions.** After initializing the clients, check local storage and list conversations. The list can contain private titles and paths.

```sh
./target/release/turnraft doctor
./target/release/turnraft list
```

If the [first launch](docs/first-launch-en.png) shows no sessions, choose [Diagnostics](docs/diagnostics-en.png) to compare storage overrides with the terminal. The report shows variable names and omits their values. Set any relative session override to an absolute path and restart Turnraft. Click [Scan issues](docs/scan-issues-en.png) at the bottom of the sidebar to review skipped entries by agent. In the terminal, `turnraft list --issues-only --json` scans local data and prints counts by source and reason without session IDs, titles or paths. Use `--agent codex` to scan only Codex. Diagnostics (`turnraft doctor`) checks metadata only.

## Supported agents

| Client | CLI name | Read | Write |
| --- | --- | --- | --- |
| Codex | `codex` | Yes | Yes |
| Claude Code | `claude` | Yes | Yes |
| Qoder CLI | `qoder-cli` | Yes | Yes |
| New Qoder | `new-qoder` | Yes | Experimental |
| OpenCode | `opencode` | SQLite 1.3.3 and 2.6.7 | Experimental |
| TRAE | `trae` | Cached messages | No |
| Cursor | `cursor` | Local transcripts | No |

For deep projects, Turnraft may ask you to verify the destination folder. Run `qodercli --list-sessions` in the project or start a Claude Code chat there, using the same profile as Turnraft. Refresh before copying. Existing copies stay in place.

## Preview a copy

Initialize the destination client first. Replace `codex:UUID` with a full session ID from the first column of the list.

```sh
./target/release/turnraft copy codex:UUID --to claude --if-new --skip-sensitive --dry-run
```

This skips versions with a previous copy and chats with detected credentials. Check the reason if you see `would skip`. To create a reviewed copy, replace `--dry-run` with the displayed `--review TOKEN` and keep the other options. For JSON, check `would_create`, `reason` when skipped, and `review.options`. Use `review.token` from that single-session preview. Run a fresh preview after upgrading to 0.108.

Choose an agent, expand a project and right-click a session or the entire project to copy it. Review tool calls, results, images and omissions before writing. Select [View images](docs/inspect-image-en.png) to inspect screenshots. [Exclude an image](docs/exclude-image-en.png) to leave it out of this copy or deselect its entire chat from a batch. All five writable clients preserve complete batches of parallel tool calls, including intact groups within an interrupted batch. When a call ID is reused across turns, Turnraft assigns fresh IDs in the copy if each turn has an unambiguous pair. Select [Review tool changes](docs/tool-changes-en.png) to inspect ID changes, [see why other records become text](docs/tool-reasons-en.png) and jump to an example in each affected chat. New Qoder groups each call with its result and retains failed status. Codex, Claude Code and OpenCode also support embedded screenshots in tool results. OpenCode can send images after the result text. Turnraft restores the original order when you copy back.

When copying from Claude Code, [review the fields kept from structured results](docs/structured-fields-en.png). Search titles, links, tool names, plain text from web fetches, and execution output can travel as readable tool history. MCP calls keep the service and tool names, text and supported images. Turnraft skips encrypted payloads and external files. A type mismatch keeps the recognized records as historical text even if their IDs match.

Running `copy` directly can still write immediately. The source is preserved. Calls and results that cannot be paired for the target can be converted to historical text. Turnraft does not replay old commands. Encrypted reasoning and signatures are excluded.

Right-click a session and choose [Resume in Terminal](docs/resume-en.png) to check the project, session storage and executable before opening Codex, Claude Code, Qoder CLI or OpenCode. In a shell, `turnraft resume codex:UUID` previews the same paths. Replace the key with one from `turnraft list`. Run the displayed command with `--review TOKEN` to launch the client. If the source, storage, project or executable changes, review it again. OpenCode requires the local CLI database. Check the provider in the native client before sending your next message.

If you usually run Codex with a named profile, choose it under [Target profile](docs/codex-target-en.png) when copying a session or a project. For the CLI, pass `--to codex --profile office` to `copy` or `copy-project` for `$CODEX_HOME/office.config.toml`. Keep the same flag when confirming with `--review`. Turnraft records the provider ID in each new session and leaves your default settings alone. The default Codex list may filter out other providers. To continue with the same profile, use `turnraft resume codex:UUID --profile office`.

If the Codex session provider is missing, use **Launch profile** to select an existing file such as `$CODEX_HOME/office.config.toml`. The CLI equivalent is `turnraft resume codex:UUID --profile office`. Keep the flag on the confirmation command. Codex applies this profile for one launch. Turnraft leaves both files unchanged. Origins come from current settings. Project trust, system policy, login and shell variables may affect the actual request. Tested with Codex CLI 0.177.4.

[Compare the OpenCode session model with the configured default](docs/resume-opencode-en.png) before opening a conversation. A recorded model describes past activity. The displayed origin comes from local settings and can differ from the actual destination in Terminal. Changes to the session model, settings or referenced environment variables require a new review. Open sessions linked to a separate workspace directly in OpenCode.

New OpenCode 1.3.3 copies use a consistent, literal default model from local settings. Without a default, Turnraft checks native history in the same project and directory only. If the model is ambiguous or unavailable, select one in OpenCode when you see `turnraft/imported`. OpenCode 2.6.7 copies leave the session model unset so the client can choose. Existing copies are unchanged.

[Review historical tool failures](docs/tool-failures-en.png) before copying. Turnraft matches Codex command and MCP completion events to results in the same turn. New Codex copies show a single `[Tool error]` label and retain the local status for a return copy. Claude Code 2.1.86 kept failed screenshots on disk but omitted them from our loopback resume requests. For image-only failures, Turnraft adds a short text note to the Claude Code result so the model has context. Exclude sensitive images before copying, regardless of client behavior.

After copying, select **Verify copy** or right-click the destination session later. The [local check](docs/check-extended-en.png) distinguishes new turns from edits to the copied history, even if the source is gone. Select several destination sessions in a project to [check them together](docs/check-batch-en.png). The CLI equivalent is `turnraft copy-check claude:UUID codex:UUID --json --require-intact`. It returns an array in input order. With `--require-intact`, only `match` and `extended` pass. Older receipts can confirm an exact match only. This check covers the content actually saved, including tool images. It cannot verify excluded content or protect against changes to both the transcript and the local receipt.

If Claude Code or Qoder CLI cannot find a copy, filter **Verify copies** by [Wrong folder](docs/folder-en.png). A copy can be intact and still be in the wrong folder. Check the workspace and profile, then select the original chats and choose **Select only misplaced copies** in the project copy dialog. This skips changed copies, unverified records, indirect sources and possible credentials. Each new copy gets a separate ID. Later turns stay in the old chat.

For a CLI check, use `turnraft copy-check claude:UUID --require-intact --require-project-folder`. The second flag requires a matching folder for every input and accepts only Claude Code and Qoder CLI. It cannot verify client indexing or login. Run `turnraft copy-project "$PWD" --from codex --to claude --misplaced-only --dry-run --json`, check the selected IDs and replace `--dry-run` with `--review TOKEN` using the returned `review.token`.

For a verified copy with new turns, select [View additions](docs/copy-additions-en.png) to search only the new records and inspect their images. **Export additions** saves just this part as Markdown, HTML or JSON. The CLI supports `preview claude:UUID --added-only` (unmasked text) and `export claude:UUID --added-only` (masked by default). This requires an intact history and a receipt from 0.71 or later. Exports omit embedded image data.

In [Batch copy](docs/batch-filters-en.png), press `Cmd F` or `Ctrl F` to filter the current project. Choose **Select only matches** to start a selection. Change the query or source agent and use **Select matches** to add another group. Shift-click to select a range. With a checkbox focused, use the arrow keys, Page Up, Page Down, Home or End to move. Press Space to toggle one session or Shift+Space to extend the selection across screens. Click the selected count to review all checked sessions, including those outside the current results. The sidebar search starts a new selection.

If [Source scan issues](docs/project-scan-en.png) appears before a project copy, review the affected sources. Counts include other projects because skipped entries may lack project information. You can still copy the selected sessions. To include recovered chats, cancel, rescan and select them. The `copy-project` JSON preview and results include `issues` and `unreadable` for all scanned sources, or only the agent specified with `--from`.

Project copies skip recorded versions by default, including sessions previously copied individually. The source ID, its version, the project and both storage locations determine a match. Records start with version 0.34. For a single session, the desktop lets you open the original or the previous copy before creating another one. A changed destination stays intact. Select the checkbox to create a new, independent chat.

When a direct copy can preserve more native tool pairs or images than a verified, unchanged copy, the preview shows the difference. In a project, **Select only improved copies** clears other selections and leaves possible credential matches for individual review. Confirm to create separate chats. The CLI reports the extra counts in `review.gain` for a single session and `items[].improvements[agent].gain` for a project.

![Single-copy review with an original in Codex](docs/single-copy-en.png)

A direct CLI `copy` creates an independent session by default. Add `--if-new` to skip a recorded copy or an unchanged return. With `--json`, this flag reports `created`. The `--dry-run --json` output includes a `review` object. Use `--review TOKEN` with the returned `review.token` to confirm the reviewed version and destination.

In **Copy again**, select individual sessions to repeat. Uncheck **First copy** if you only want to repeat old versions. **Not listed** means Turnraft could not find that ID in the destination project. Check the destination for moved or archived sessions before creating another copy.

![Selective repeat in a sample project](docs/copy-again-en.png)

Use `--only` once per source ID to limit a batch. Without that filter, `--copy-again` includes all eligible sessions in scope.

```sh
./target/release/turnraft copy-project "$PWD" --to claude --only codex:UUID --copy-again --dry-run
```

For a project with older copies, use `--improved-only` to create new chats only where a direct copy preserves more native tool pairs or images. It skips fresh chats, changed or unverifiable copies and suspected credentials. Review images separately, as the credential check only scans text. The dry run lists source IDs in `selected`. To confirm that exact batch, replace `--dry-run` with `--review TOKEN` using the top-level `review.token`. Keep the same CLI version, project, agents and filter options. Without `--review`, a write recalculates the selection.

```sh
turnraft copy-project "$PWD" --from codex --to claude --improved-only --dry-run --json
```

If a newly eligible chat enters the selection or a selected source or repeat destination changes before confirmation, the CLI rejects the batch before writing. Each chat is checked again at write time. A later failure leaves completed copies intact. Preview again before retrying.

### Stop a batch and review the rest

Before selecting a destination, choose [Cancel preview](docs/batch-preview-en.png) or press Esc to stop after the current check. Your filters and selection stay in place. No copies are created.

Choose [Stop copying](docs/batch-progress-en.png) to finish the current session and keep completed copies. [Review remaining](docs/batch-stopped-en.png) opens a new preview for failed and unstarted sessions. Pick the destination and confirm again. After a restart, open [Pending](docs/pending-list-en.png) at the bottom of the Projects sidebar to see all unfinished copies, even when a search or agent filter hides the source. Choose **Review** or **Review archived** for the project and destination you want. Each source counts once per pending destination. Missing sources are counted separately and stay out of the preview.

For a single project, choose [Review](docs/batch-pending-en.png) in its batch view to keep the current agent and archive filters. Refreshing the list keeps your selection and leaves new sessions unchecked. Clear removes the pending entries and image choices for that destination, including hidden entries. It leaves chats and copies intact.

Image exclusions carry over for unchanged sources. A new batch that includes the same sessions combines exclusions across pending destinations. Changed or flagged sessions require individual selection. Turnraft saves pending entries locally once it receives the results. A forced exit before the report may leave no record of unfinished work. Nothing resumes automatically.

To [retry one chat](docs/single-pending-en.png), right-click it and choose **Copy to…**. Turnraft combines image exclusions across pending destinations and keeps the choice to withhold sensitive records. If versions differ or settings are unreadable, check the chat and select images to exclude again. A successful copy clears only that chat’s entry for the chosen destination.

With `copy-project`, add `--progress` to print counts to stderr. The `checked` count covers all selected sources, including skipped chats. The `processed` count covers only the write queue. Progress also works with `--dry-run --json` and leaves the review token unchanged. On macOS and Linux, Ctrl+C during preview exits with a nonzero status and discards the partial plan. During writing, Ctrl+C stops at a session boundary. If any sessions remain unstarted, the command exits with a nonzero status. With `--json`, stdout includes those source IDs in `not_started` and the completed attempts in `results`. Review the remaining IDs with `--only` and `--dry-run` before retrying.

### Leave images out of a copy

In the copy dialog, open **View images** and choose **Exclude image**. **Include image** reverses the choice. Each occurrence is independent. The original chat stays intact. Tool results retain a `[Image excluded]` marker where each removed image appeared.

Use `--exclude-all-images` with `copy` or `copy-project` to omit every recognized embedded image. For individual images, use the one-based positions from `inspect-image` in source order, including images in tool results. Pass the same list with the `review.token` returned by the dry run.

```sh
turnraft copy codex:UUID --to claude --exclude-image 1,3 --dry-run --json
turnraft copy codex:UUID --to claude --exclude-image 1,3 --review TOKEN
```

`excluded_images` counts your choices separately from `omitted_images` for unsupported images. Text, attachment references and repeated occurrences are independent. Image filtering does not redact text. Each selection has a separate copy history.

### Review possible credentials

The desktop checks conversation text, tool calls and results locally. In a single copy, select a flagged record to inspect the original. Confirm explicitly to include it. Batch and project environment copies leave flagged chats unchecked. Choose whether to keep the original text or withhold matching records in the single and batch copy dialogs. These checks can miss secrets and do not inspect images or attachment contents.

![Withholding credential matches in a project copy](docs/copy-privacy-en.png)

**CLI change in 0.40** — `copy --dry-run --json` and its `migrate` alias now omit `chat` by default. Scripts that need the transcript must add `--include-messages`. Both that option and `preview --json` expose message text. The summary includes `privacy.records` and up to 32 zero-based positions in `privacy.hits`. Project previews provide this report in `items[].privacy`.

Use `--skip-sensitive` with `copy` or `copy-project` to skip entire flagged chats. A skipped single copy reports `created: false` and `reason: "sensitive"` in JSON. Batch results list the skipped IDs in `sensitive`. To keep the rest of a chat, pass `--hide-sensitive` to both the dry run and the write. This replaces whole matches and calls and results sharing their tool IDs with placeholders. It excludes all embedded images in flagged chats. A private key spanning records is withheld through its end marker or the end of the chat. Unflagged chats keep their usual settings. Check the target's `hidden_records` and `excluded_images` counts under `preservation`. Placeholders count as messages. Filtered copies have independent copy records. This option conflicts with `--skip-sensitive`, image filters and `--include-messages`. Without either privacy flag, CLI copies preserve flagged text.

```sh
turnraft copy codex:UUID --to claude --hide-sensitive --dry-run --json
turnraft copy-project "$PWD" --from codex --to claude --hide-sensitive --dry-run --json
```

### Find a thread in Codex

Select **Check Codex list** after copying to Codex, from the session context menu, or next to the thread ID in Teams. If the local file is missing from the index, select **Refresh index**. Turnraft asks the installed Codex CLI to read metadata for that ID, then checks the list again. It does not send a new turn or create another copy.

![A successful index refresh using an isolated Codex CLI](docs/codex-list-en.png)

On macOS, select **Open in Codex** for a listed thread, or use the arrow beside its ID in batch results. Turnraft rechecks the thread ID, original folder and current account before asking macOS to open that thread. A sent request does not confirm that the desktop displayed it. Links cannot specify a custom CODEX_HOME, so this action is available only with the default directory.

Run `turnraft codex-check codex:UUID --json` from a shell. For `unindexed`, add `--refresh`. The `listed` result confirms a match in the CLI with project and current-account filters. The desktop may use a different home, account or cached list. Ordinary copies never start Codex automatically.

### Check a batch in Codex

After a project copy, **Check Codex list** checks only successful Codex copies. In the project view, select existing Codex sessions to check them together. Only unindexed rows have a checkbox. Select the ones to refresh and confirm. Copy a thread ID from the right of any row.

![All four copied sessions in the Codex CLI list](docs/codex-batch-en.png)

Run `turnraft codex-check --project "$PWD" --json` for local sessions in an exact project directory, or pass multiple `codex:UUID` keys. These commands return a map keyed by session ID. Add `--refresh` to refresh only unindexed threads. Single-key JSON retains its original shape. A failed lookup reports `unavailable` for affected rows. Older CLIs may lack the required filters.

### Round trips

For copies created since 0.36, a batch skips unchanged copies going back to their original store. **View original** opens the source conversation when available. Select a copy to explicitly send it back as a new session. If you continue the conversation in another agent, the updated version can be copied independently.

![Unchanged copies returning to Codex in a sample project](docs/copy-origin-en.png)

When sending an original and its copies to a third agent, Turnraft chooses the original first, then the copy with the fewest conversions. Use `--only` to choose another source. The CLI reports skipped returns in `originals` and redundant selections in `duplicates`. Each batch creates at most one copy per recorded source version, even with `--copy-again`. Older copies lack this association.

Close the destination client and back up its database before experimental writes. Linux testing covers synthetic stores. Check [storage paths and overrides](docs/guide.md#存储位置) if an agent is missing.

## Search and usage

Press ⌘ F to [find text in the open conversation](docs/reader-find-en.png), including messages outside the current page, collapsed tool calls and results. Enter and Shift Enter cycle through matches. Use the arrows beside the title to jump to either end of a long conversation. Press ⌘ ⇧ F to search across conversations. Search by a tool call ID to find its request and response. [Filter by record type](docs/search-page-en.png) to see just your messages, replies or tool results. Enter a page number to jump past the first 500 matches. The reader arrows also move between pages. Select [Back to results](docs/search-return-en.png) to return to the same row with your filters intact.

From the CLI, `turnraft search "checkout" --agent codex --kind result --page-size 50` returns matching tool results and counts for all record types. Use `--page 2 --snapshot SNAPSHOT` with the same options and the returned `snapshot` to reject changed results. Each page scans the local library again. No search index is stored. Results include unmasked excerpts.

To investigate a spike in **Usage**, select a bar in the chart or a row label in the breakdown. In [Chats](docs/usage-detail-en.png), sort by tokens, estimated cost or unpriced tokens. Expand the amount for input, output and cache details. Open the title to read the chat, then select **Back to usage** to restore your filters. The CLI equivalent is `turnraft usage --by-session --json`. It includes local session IDs, project paths and provider names. Unknown prices remain unpriced.

Choose **Usage → Token → Log source** to isolate subagent work or usage from native Codex archives. Expand [a chat with subagents](docs/usage-source-en.png) to compare tokens and estimated costs. Claude Code child logs count toward the parent chat. An archived Codex chat stays out of Projects. In `usage --by-session --json`, each row also includes a `source` of `standard`, `subagent` or `archived`. Sum all rows with the same session key for the chat total. The default summary omits both fields.

In **Usage**, open the [Skill or MCP heatmap](docs/activity-en.png). The default view excludes verified copied history and counts new calls made after the copy. Filter by day, open a hit and use the arrows to follow calls across chats. **Back to heatmap** restores the filters. Run `turnraft activity --history exclude-copied --json` for the same scope across all dates. The CLI defaults to all hits for compatibility.

## MCP configuration

If a local MCP command works in your shell but fails in the app, open **MCP** and choose [Check all binaries](docs/mcp-check-en.png). **Check binary** checks just one row. The report shows where Turnraft found the launcher or how to fix its path or permissions. Use the row menu for environment variables, activity and disabling a server. Only **Run test** requests approval to launch a local program.

Copy MCP configurations between Codex, Claude Code, Cursor and OpenCode at the same user or project scope. Turnraft edits the displayed file, preserves unrelated JSONC comments and omits environment values on copy. [Choose the OpenCode format](docs/mcp-format-en.png) on first write to an empty MCP section. Use the direct map with `enabled` for OpenCode 1.3.3. OpenCode 2.6.7 and other clients following the [grouped format](https://opencode.ai/docs/mcp-servers/) use `mcp.servers` with `disabled`. Turnraft keeps existing layouts. With several files, [select one](docs/mcp-files-en.png) or list identifiers using `turnraft mcp-check opencode --files`. Use `--file opencode.jsonc --json` to check just that file.

## Export a conversation

Right-click a session and choose **Export chat**. [Check the counts and size](docs/export-review-en.png), then save a new Markdown, JSON or [offline HTML file](docs/export-file-en.png). The default replaces entire records matching credential patterns, paired tool calls and results, and multiline private keys with `[REDACTED]`. Home paths are shortened to `~`. All formats omit embedded image bytes. Review files for missed secrets before sharing.

Choose [Review records…](docs/export-matches-en.png) to search masked text, tool names and IDs, or enter a record number such as `#7`. **Select matches** applies across all pages. **Apply selection** hides whole records and linked tools for this export only. Reopen the list to check the result. To export unmasked text, clear your selection first. The review may still contain sensitive text.

Expand [Why records are hidden](docs/export-withheld-en.png) to see the first 32 affected records by number, type and reason. **View original** closes the dialog and opens the unmasked record in the local reader. If the session has changed, review it again. The CLI includes the same positions in `withheld` for masked exports with matches. Record numbers start at 1 in the full chat, even with `--added-only`. The 32-item display limit does not limit masking.

```sh
turnraft export codex:UUID --format html --dry-run --json
turnraft export codex:UUID --format html --review TOKEN --output chat.html
```

Replace `TOKEN` with the returned `token`. Changing the session, format or masking setting invalidates this review. Existing files are never replaced. Without `--dry-run` or `--output` the command prints the transcript. Use `--unmasked` only when the original text is needed.

For manual masking, use the initial `token` to inspect the records locally and `source_version` to pin the numbering. Substitute the actual record numbers. Repeat the selection at save time and use the **new** token from the second dry run.

```sh
turnraft export codex:UUID --format html --inspect-records TOKEN
turnraft export codex:UUID --format html --source-version VERSION --hide-record 7 --hide-record 8 --dry-run --json
turnraft export codex:UUID --format html --source-version VERSION --hide-record 7 --hide-record 8 --review NEW_TOKEN --output shared.html
```

`--inspect-records` prints the masked record list as JSON. This includes conversation content, unlike the summary. Keep it out of public logs.

## Restore API settings

OpenCode 2 needs a unique local project match. If you see [Check project](docs/opencode-project-en.png), open the exact folder in OpenCode, verify the project and quit the client. Back up its data and refresh Turnraft. With both database layouts present, copies use v2 and older sessions remain readable. Native 2.6.7 CLI checks cover listing, export, resuming with images and tool outcomes, and usage after a fork.

Codex, Claude Code, Qoder CLI and OpenCode support local profiles. For OpenCode, [choose a version](docs/opencode-api-en.png) if the existing files have no format hints. The CLI accepts `turnraft api switch opencode PROFILE_ID --format v2` for 2.6.7 or `--format v1` for 1.3.3. Both support Chat Completions and Anthropic Messages. Responses requires v2. Review the target path and fields before applying. If you added an MCP server or changed permissions after switching, use [Restore API fields](docs/restore-api-en.png) to keep those edits. Turnraft checks the current API fields against the last switch and takes a snapshot before writing. If a credential, endpoint or model has changed, review your backups first.

Run `turnraft api status codex --json` to see saved profile IDs. Preview a switch with `turnraft api switch codex PROFILE_ID` or a restore with `turnraft api restore codex`. Add `--keep-edits` to the restore command when `recovery` is `available`. Repeat the reviewed command with `--version TOKEN` from its preview to apply. Keep the native settings and snapshots private. They may contain plaintext keys.

When switching or restoring Codex settings, expand the preview to see which projects may lose or regain chats in the default list. Local files stay intact. Two profiles can share a provider ID, so **resuming an existing chat may send earlier messages to the new endpoint**. Turnraft estimates this from local session headers without starting Codex. Use `--projects` on a preview for paths and counts. Omit it when applying with `--version`.

![Endpoint change preview with synthetic profiles](docs/provider-endpoint-en.png)

## Manage backups

Open Backups and choose [Compare & restore](docs/backup-restore-en.png) to review a full file replacement. Check the path and changes to providers, MCP servers, permissions and API recovery records. A snapshot taken when the file was absent will delete the current file. If the preview expires, review again. To undo a restore, compare the snapshot labeled “Before snapshot restore”.

Use `turnraft backups restore codex SNAPSHOT_ID --json` to preview. Check `restore.action` and `restore.comparison` before adding `--version TOKEN`. An empty field list can mean a parsing failure. The CLI accepts the token as confirmation even for deletion or an unparseable snapshot. Rule and note previews include raw text.

[Clean up snapshots](docs/backup-cleanup-en.png) lets you review duplicates or versions older than 30 or 90 days. Manual snapshots, records needed for paused MCP servers and the five most recent automatic snapshots are protected. Cleanup never runs in the background.

Use `turnraft backups list codex` to inspect snapshots and `turnraft backups clean codex --policy duplicates` to preview cleanup. Adding `--version TOKEN` permanently deletes all previewed candidates. Add `--only SNAPSHOT_ID` for each version to delete just those items.

## App alerts and daily pet wishes

In **Inbox → Alert settings**, select the apps to watch. Turnraft checks local records every 15 seconds while running. Codex, Claude Code, Qoder CLI, New Qoder, TRAE and OpenCode need recognizable completion events. Cursor alerts only report new timestamped assistant text. Missing timestamps, delayed writes, large log tails or client format changes can cause missed alerts. A fresh install watches no apps. Choose **All alerts** for macOS notifications. Quiet hours suppress desktop and pet alerts while retaining the inbox history. Open a reply in Turnraft from its inbox entry.

In **Inbox → Other apps → Connect apps**, copy a command for an editor hook, script or macOS Shortcut. Try `turnraft notify --app Build --level success --title 'Build complete'` or pipe a single line to `turnraft notify --app Shortcuts`. The command queues up to 100 local messages for up to seven days. The desktop checks every five seconds and on focus. Turnraft does not read Notification Center. Labels come from the sender and cannot prove its identity. Keep secrets out of labels and messages.

New sources start in **Inbox only**. After the first message, choose **Allow alerts** or **Ignore** per source. Alerts show only the source or a count. Messages older than a minute or sent during quiet hours stay silent. Enable **Keep running after closing the window** in alert settings to stay in the menu bar. Quitting stops delivery until the next launch.

In **Pets → Care**, play the daily favorite, then feed, bathe or play a different game. Collect a finished activity to complete the set in any order. Free games and a lesson are enough. Open **Stamps** to see the last seven days and wear a charm. Each pet unlocks charms at 1, 3 and 7 stamped days, with no streak requirement. Finished activities prompt you once, even after a restart. Rewards require collection. Low-needs alerts are optional and limited to once per local day for the selected desktop pet.

Open the [Field journal](docs/oddities-en.png) in the room or garden. Each pet has 18 toys to find and play with. Let the floating pet finish an idle game or click **Explore** for the beach pair. Play together for a garden pair. Collect an activity reward for a harbor pair. Each route adds one pair per local day, with no repeats for the first three finds. No streak or token spend is required.

Pets [take out toys on their own](docs/find-play-preview.gif). To take over, click, drag or toss the toy. You can also open the floating pet’s context menu and choose **Toys**, or select **Play** in the journal. Each interaction has a distinct effect. Arrow keys toss, Enter or Space activates, and Esc puts the toy away. Play costs nothing and awards no extra XP. Finish or cancel an activity before taking out a toy.

A single assistant reply bubble opens the corresponding conversation at the last readable reply. Only that notification is marked read. Batched and local script messages still open the inbox.

Open [Catch stars](docs/star-catch-en.png) in the pet room or garden. Click the lit lane or press 1, 2 or 3. Catch six of nine stars to complete today's favorite game once. Each pet has separate timed and untimed records. Leaving the window pauses the round.

## Privacy

Browsing and copying run locally. Previews and copies can contain sensitive text, file paths and tool results. Resuming a session may send this content to the destination model provider.

## Multi-agent chat

**Start with just the lead.** In **Teams → New team**, choose a workspace and a lead. Add up to three permanent teammates now or later. Each chat can have up to four additional subagents at a time, for a total of eight agents. The lead assigns tasks in a shared workspace and summarizes the reports. Each user message allows up to four assignments, including the first task for each new helper. By default, each member receives its own assignment and can see changes in the shared workspace.

**Ask the lead to invite multiple subagents.** Even with just a Codex lead, you can split the review across several helpers.

> Invite Claude Code to check refund retries, then ask a new Codex instance to look for duplicate coupon refunds. After both report back, tell me which cases still need tests.

By default, review each assignment. Check the client, role and task, then select **Invite and run**. From a [pending invitation](docs/guest-invite-en.png) in the inbox, select **Open in Teams** to return to the original chat. Removing a helper preserves reports and the saved team.

**Let the lead read each report before inviting the next helper.** Select the add-person icon and choose [Auto-invite](docs/auto-invite-en.png). Set a limit for each client, then select **Allow and send**. The lead chooses who to invite and can run one read-only task per new helper. Unused invitations expire at the first pause for review, a request for help or the end of this message. [See a lead collect two reports](docs/auto-invite-result-en.png).

```sh
turnraft teams chat TEAM_ID "Ask for separate reviews of refund retries and coupon stacking. Summarize the risks." --auto-invite codex,codex,claude
```

The example allows up to two new Codex instances and one Claude Code instance, in any order. The same option works with `teams say`. Existing members, follow-up assignments and suggested report attachments still require review. Use `--auto-invite` on its own, without `--route` or `--auto`. The lead keeps its existing permissions. Providers may receive tasks and files and charge for usage.

### Let the lead choose reviewers

Open the add-person menu and select [Lead picks](docs/lead-choice-en.png). Choose existing teammates, allow new subagents, or mix both. Set a limit of one to four reviewers and select **Let lead choose**. The lead can answer directly or select a subset for independent read-only tasks. Reports appear as they arrive. Find the selected reviewers under **Assignments → Lead picks**.

```sh
turnraft teams chat TEAM_ID "Choose reviewers for refund retries and coupon stacking. Summarize the risks." --choose-from +codex,+codex,+claude --max-reviewers 2
```

Here the lead can ask up to two reviewers, including two separate Codex instances. Replace a `+client` with a member ID such as `codex:2` to include an existing teammate. The default limit is four. Available seats may reduce it. Only selected new helpers join the chat. This permission expires after the message. The lead also runs read-only for this review. Providers may receive tasks and files and charge for usage.

### Run a parallel review

Select the add-person icon and choose [Parallel review](docs/parallel-en.png). Pick two to four existing members or new subagents. You can invite several instances of the same client. Write one request and select **Start parallel review**. This authorizes one read-only assignment per reviewer for this message only. The lead can answer directly or split the work into independent tasks. Check the recipients first. Providers may receive tasks and files and charge separately.

```sh
turnraft teams chat TEAM_ID "Review retry handling, coupon stacking and stock updates. Which tests are missing?" --parallel +codex,+claude,+codex
```

Use a member ID such as `codex:2` in place of `+codex` to select an existing member. Each reviewer gets its own task. The lead and all reviewers run read-only for this turn, even when the team normally allows edits. All participants share the same directory. Client permissions, project settings and hooks still apply.

[See reports arrive](docs/parallel-running-en.png) in their original slots. Select **Assignments → Parallel review** to find them later. If a reviewer fails, the others can finish. Select **Summarize available reports** and confirm which reports are missing. In the CLI, use the current version from `teams show` and acknowledge every missing call in order, for example `turnraft teams summarize RUN_ID --version VERSION --skip-call 2,4`. Only the lead runs again. No reviewer is retried automatically. For dependent steps or edits, use **Set order**.

### Let a subagent edit files for one task

Ask the lead to send a fix back to the reviewer. Check the task, select **Write for this task**, then approve. You can do this on a new invitation or on a later assignment to a read-only subagent, including an automatic invitee. In the CLI, review `turnraft teams show RUN_ID` and run `turnraft teams approve RUN_ID --version VERSION --invite --write-once`.

![Giving a read-only Codex reviewer one editing task in a simulated team](docs/write-once-en.png)

The grant covers the whole assignment and may include multiple edits. Failure or cancellation can leave files changed. Check your working tree before retrying. The next assignment starts read-only. In **Assignments**, filter by **Write for this task** to see which tasks received a grant. Turnraft keeps the original member thread available for viewing only. Ask the lead to assign another task to continue.

**Write for this chat** (`--allow-write`) is available on first admission only. It also permits file edits on later assignments and private follow-ups. Client settings and tools enforce these permissions. The lead and other members keep their own permissions.

### Help and follow-up assignments

**Members can [ask for help](docs/team-help-en.png).** A reviewer who spots a gap in refund coverage can ask the lead for a tester. The lead can assign an existing teammate, propose a new subagent or answer you directly. Select **View request** on the proposed assignment to read the original report. You approve the next assignment and choose any reports to share.

**Hand the results back.** The lead can assign a new review to the requester. Select **Attach reports** to include the test results. To continue in the requester's original Codex, Claude Code or OpenCode thread, choose **Return to** on the helper's report. Review the full report or a selected excerpt in the [private draft](docs/team-return-draft-en.png) before sending.

**Looking for a report?** Select a member in the roster or open [Assignments](docs/team-assignments-en.png) to filter by instance, status or keyword. Enter `#8` to find assignment 8. Select its task to jump to the chat, or **Member thread** to open its linked native conversation. Search stays local and excludes private follow-ups.

**How much did each agent use?** Open [Usage](docs/team-usage-en.png) in the chat toolbar to compare token counts and estimated costs. Expand a teammate and select an assignment to jump back to the chat. Totals include private follow-ups and external turns in linked threads. Missing records and unpriced tokens are flagged separately. For JSON, run `turnraft teams usage RUN_ID`.

**Want to choose who goes first?** [Type `@` in the lead chat](docs/team-mention-en.png), use the arrow keys to select a teammate and press Enter to add a step. Try `@+codex` for a new Codex instance or `@#1` to reuse the helper invited in step 1. Select **Edit** above the message to change the order. Each step needs approval after sending. The lead can reply early or ask for clarification. The order applies to one message.

**Want the first reviewer back?** Invite Codex and Claude Code, then select **Use again** on the first row. The same Codex gets the third assignment. Each assignment starts a separate task. Attach any reports it needs when you approve the step. The CLI equivalent is `--route '+codex,+claude,@1'`, where `@1` points to the invitation at step 1 of this message.

![Give two subagents three assignments in a test workspace with simulated replies](docs/route-reuse-en.png)

**For recurring assignments**, add permanent teammates. Mix Codex, Claude Code, Qoder CLI and OpenCode or use **+** to [add another instance](docs/group-edit-en.png). For example, set up four Codex instances, grant write access only to Codex 2 and [select Codex 2 → Codex 3 → Codex 4](docs/route-edit-en.png). In the CLI, substitute your team ID for `TEAM_ID`.

```sh
turnraft teams chat TEAM_ID "Fix duplicate coupon deductions, review discount order, then test refunds and summarize." --route codex:2,codex:3,codex:4
```

Use `--route codex:2,+claude` to assign Codex 2 first, then invite a fresh Claude Code instance. Ordered assignments require approval at each step and cannot use `--auto`. Each message allows four assignments, including repeats and reassignments after a failure. This runs your installed, signed-in CLIs and can incur charges.

![Four Codex instances in a test workspace with simulated replies](docs/group-chat-en.png)

### Saved orders

To reuse a sequence, select **Save** next to **Assignment order** and give it a name. In another chat with the same team, workspace and lead, select the add-person icon, then **Saved orders → Load → Apply order**. This updates the draft. Send your instructions when ready.

For example, save `+codex,+claude,@1` to have the lead invite two new reviewers and bring the first one back for a final check. Each time you use the order, `@1` refers to the helper invited in step 1 of this message. New helpers start read-only. Approve each assignment and attach any reports it needs.

If you select a guest who already joined the chat, the app previews a fresh invitation when you save. Later steps for that guest use the new instance. Permanent teammates keep their IDs and use the team’s current permissions. The order stores no message text, guest history or permissions.

![Saved assignment orders in a sample workspace](docs/team-orders-en.png)

```sh
turnraft teams save-order TEAM_ID "Refund review" --route '+codex,+claude,@1'
turnraft teams orders TEAM_ID
turnraft teams chat TEAM_ID "Check refund retries, review the findings, then verify the edge cases." --order ORDER_ID --order-version ORDER_VERSION
```

Use the order’s `id` and `version` from `teams orders`. For an existing chat, add the same two flags to `teams say RUN_ID "Your message" --version RUN_VERSION`. Get the chat version from `teams show RUN_ID`. Saved orders cannot be combined with `--auto`, `--auto-invite` or `--route`.

To update a saved order, add `--order ORDER_ID --version ORDER_VERSION` to `teams save-order`. To delete it, run `turnraft teams remove-order TEAM_ID ORDER_ID --version ORDER_VERSION`. Check the latest order version first. Changes leave drafts and pending assignments intact.

### Review and manage assignments

**Edit a task before approval.** If the lead suggests running every test, select [Edit task](docs/task-edit-en.png) and narrow the scope to refunds. Check the recipient, permissions and attachments before approving. Both the member and lead can see the approved task. Open the assignment later to compare it with the original proposal. The CLI accepts the exact replacement text on stdin with [`teams approve --task-stdin`](docs/bridge.md#审批时修改任务).

**Pass a review to a new tester.** On a pending assignment, choose [Attach reports](docs/team-reports-en.png). Check a full report or use [Select excerpt](docs/team-excerpt-en.png) to highlight just the failed test case. Choose **Use excerpt** and **Apply selection**. Check the recipient, task and selected text before approving. The member may send them to its provider. A suggestion from the lead pauses auto-approval and leaves every report unchecked.

Use `turnraft teams approve RUN_ID --version VERSION --share-reports '1:2:8,2'` to send characters 2 through 7 of report #1 followed by all of report #2. Add `--invite` for a guest. Count Unicode scalar values from zero in the original text, including CR and LF separately. Choose at most one range per report and up to 32 KiB of UTF-8 text in total. A new assignment requires a fresh selection. The lead still has the original reports and everyone shares the workspace.

For an OpenCode pair, use `opencode` as the lead and grant write access only to `opencode:2`. These IDs select separate instances of the same installed CLI. Turnraft starts a fresh role for each invocation and forwards the team history on follow-up. It checks the CLI version before sending the task. [Tested with 1.3.3 and 2.6.7](docs/guide.md#用两个-opencode-实例协作). OpenCode enforces permissions and may include a containing Git worktree in its project boundary. Use trusted workspaces only.

### Search across team chats

Once you have a team chat, select **Search team chats** in the **Teams** sidebar. Enter `refund` and press Enter. Filter by team, agent and content type. Select a report or help request to open its original assignment. **Back to chat search** restores your query, filters and position and refreshes the results.

![Search results across simulated team chats](docs/team-search-en.png)

Search matches literal text, ignores case and accepts 1–128 characters. The app shows 30 results per page, starting with the most recently updated chats. A report appears once even if the phrase occurs several times. Its help request can appear separately. Selecting an agent includes all instances of that client, even former subagents, and excludes your own messages.

```sh
turnraft teams search "refund retry" --client claude --kind reports
turnraft teams search "refund retry" --team TEAM_ID --limit 30 --offset 30
```

Use the team's ID from `turnraft teams list`. The second command skips the first 30 matches. The CLI defaults to 40 results and accepts a limit of 1–100. For `--kind`, choose `all` (default), `messages`, `tasks`, `reports` or `help`. The JSON contains original excerpts. Review them before sharing.

Search reads local group chats, including retained history from deleted teams. It skips private follow-ups, drafts, superseded task proposals, workspace files, one-off plans and messages added directly in Codex.

**Already in the right chat?** Press **⌘ F** or **Ctrl F** to find messages, assignments and reports across its full history, including collapsed tasks and synced Codex messages. Filter by member and open a result to jump to its source. **Back to results** keeps the search and position. **Jump to latest** returns to the end of the chat.

![Jump to a member report in a synthetic team conversation](docs/team-jump-en.png)

### Copy or export a team chat

When the turn ends, open the chat in **Teams** and select **Copy chat**. Review the assignments and reports. Choose **Copy to…** to continue in a new session in the same workspace, or **Export…** to save Markdown, JSON or offline HTML. If the workspace is missing, you can still export.

![Previewing a simulated team chat before copying it](docs/team-transfer-en.png)

The transcript includes your messages, lead replies, tasks that ran, member reports and help requests. Assignments are labeled as history. Copying never runs them or connects the new session to the team. Private follow-ups, drafts, unused proposals and messages added directly in Codex stay out.

The app collapses records that may contain credentials and withholds them by default when copying or exporting. For CLI copies, specify `--hide-sensitive`. Check the text before sharing or sending it to another provider.

Find a job with `chat: true` in `turnraft teams list --json` and replace `RUN_ID` with its `id`. Both commands below preview the operation.

```sh
turnraft copy team:RUN_ID --to codex --hide-sensitive --if-new --dry-run --json
turnraft export team:RUN_ID --format md --dry-run --json
```

For a [copy](#preview-a-copy), replace `--dry-run` with `--review COPY_TOKEN` using `review.token`. For an [export](#export-a-conversation), replace it with `--review EXPORT_TOKEN --output review.md` using `token`. Keep the other options unchanged. Review again if the chat changes.

### Drafts and member follow-ups

Press **⌘ S** or **Ctrl S** in a team message to save an unsent draft. Open [Teams → Drafts](docs/drafts-en.png) after a restart to continue in the original chat or member assignment. Drafts start in memory. An explicit save writes a plain-text snapshot to this device. Save again after edits. Restoring never sends anything or enables automatic delegation.

Use `turnraft teams drafts` to list saved drafts without message text. Add `--text` to show the contents. To save from stdin, run `turnraft teams save-draft TEAM_ID --run RUN_ID --call 1 < message.txt`. Omit `--call` for the lead or both options for a new chat. Replacing a draft requires its current `--version VERSION`. Delete with `turnraft teams remove-draft DRAFT_ID --version VERSION`.

Use **Quote in draft** on a report or a member follow-up. Select text within it first to quote just that excerpt. Quotes append to the existing draft, identify the member and assignment, and turn off auto-approval. Review before sending. The draft limit is 32 KiB.

Expand a Codex assignment and select [Chat with member](docs/team-followups-en.png). [Check the model, provider and file permissions](docs/codex-review-en.png) before sending. Codex resumes the original thread and may send its history to the provider, incurring charges. If the workspace default has changed, the thread keeps its original provider and uses its last recorded model. Restore missing provider settings before continuing. The screenshots use a simulated client.

For the CLI, run `turnraft teams member-history RUN_ID --call 1 --review-settings`. This starts the local Codex app-server to read settings without starting a model turn. Use the returned `member_version` in `turnraft teams member-say RUN_ID --call 1 "Your question" --version MEMBER_VERSION --confirm-settings`. The second command sends immediately. Review again before each message. When `after_stop` is true, inspect the interrupted task and file changes before adding `--after-stop`. A busy thread or an unverified assignment stays read-only.

You can also copy the **Member thread** ID or check the Codex list. On macOS, **Open in Codex** inside the assignment opens that member’s thread. The button at the top opens the lead. Conversation mode starts a fresh native Codex thread for each assignment by default. Follow-ups made directly in a member’s thread stay there. Other team members can still see changes to shared files.

![Member thread controls with a simulated Codex client](docs/team-member-en.png)

Use **Check Codex list** at the top of a run to check its Codex threads together. The number includes the lead if it uses Codex. Each delegated thread shows its member, assignment number and task excerpt. Select only missing entries to refresh. On macOS, opening a thread rechecks its saved assignment, project and account. If that check fails, the dialog shows the current status. A custom CODEX_HOME requires manual lookup by ID.

![Lead and member list checks using a simulated Codex client](docs/team-index-en.png)

Run `turnraft teams codex-check RUN_ID` for a JSON object keyed by thread ID. Each result includes the recorded agent and call number (null for the lead). Use repeated `--only codex:UUID` options to narrow the selection. Add `--refresh` to request a metadata refresh for unindexed threads in that selection.

For a Claude Code member, expand the assignment and select [Chat with member](docs/claude-member-en.png). Turnraft resumes the verified native session with the original tool permissions, even after a failed or cancelled assignment if Claude saved a complete request. Check for partial edits first. **Reassign** starts a separate task after approval. On macOS you can also choose **Continue in Terminal**.

[Review the provider and model](docs/claude-confirm-en.png) before sending. Claude Code may send the conversation to your current provider and incur charges. The displayed settings are hints. Hooks and client settings can affect routing. The lead can see shared files but receives no automatic copy of your follow-up. If the member leaves the team or loses required write access, you can still read verified history.

For the CLI, run `turnraft teams member-history RUN_ID --call 1`. Use the latest `member_version` in `turnraft teams member-say RUN_ID --call 1 "Your question" --version MEMBER_VERSION --confirm-settings`. This sends immediately. Confirm settings on first use and whenever they change. When `after_stop` is true, check the interrupted request and add `--after-stop` to send a new message. The examples below use synthetic data.

![Opening a retained Claude Code session after a simulated model error](docs/claude-recovery-en.png)

**Chat with member** shows the ten most recent follow-ups. **Quote in draft** appends one reply to the lead draft and clears auto-approval. Check the text before sending it. Neither action contacts a model or modifies the original report.

![Reading later member turns with a synthetic thread](docs/team-followups-en.png)

Use `turnraft teams member-history RUN_ID --call 1` to inspect the first assignment. Add `--before N` with the returned `before` value to read earlier turns. The output contains unmasked messages.

For verified OpenCode assignments, open [Chat with member](docs/opencode-member-en.png) to ask a follow-up in the original native session. The member uses a fresh restricted role with its original write scope. The lead only receives text you choose to share, and can still see shared file changes. Check the current OpenCode provider before sending. In the CLI, use `turnraft teams member-say RUN_ID --call 1 "Your question" --version MEMBER_VERSION` with the `member_version` from the latest history page. This command sends immediately and may incur charges.

[Review the model and configured origin](docs/opencode-settings-en.png) before sending. A session can keep its own model after a default switch. If `member_destination.state` is `changed` or `unknown`, check your provider, account and full path, then add `--confirm-settings` with a fresh `member_version`. An outdated confirmation leaves the draft unsent. The displayed origin is a local configuration hint. Plugins, dynamic settings and redirects can alter the actual destination.

After Stop or Ctrl+C, check the interrupted request and any file changes. OpenCode retains the request in context. When history shows `after_stop: true`, confirm the next message in the app or add `--after-stop` in the CLI. Turnraft never retries automatically. Unverified interruptions may leave the session read-only.

If a member fails, choose an existing teammate and click **Reassign**, or select [**Invite a replacement**](docs/team-replacement-en.png) for a fresh subagent in the same chat. Check the workspace for partial changes first. Pick a client, enter its responsibility and click **Review invitation**. The replacement starts read-only. Choose reports and permissions again before approving.

In the CLI, pick a client from `reassign_clients` in `turnraft teams show RUN_ID`. Run `turnraft teams reassign RUN_ID --to '+codex' --role 'Coupon verification' --version FAILED_VERSION`. This queues the task for review. To run it, use `turnraft teams approve RUN_ID --version REVIEW_VERSION --invite` with the new version. The replacement takes one assignment and one subagent seat. Later steps keep their original recipients.

If the lead fails after members report back, open the run and choose **Retry summary only**. Review the request and saved reports before confirming. Turnraft invokes the original lead with read-only permissions and skips all member calls. A native Codex lead resumes its thread, which can send prior history to the provider. Model charges may apply.

![Reviewing a saved report with simulated clients](docs/team-summary-en.png)

In a conversation, if the last assignment failed or was cancelled after another member reported back, choose **Summarize available reports**. Check which task has no report before confirming. The lead gets the missing task text and number without the member’s raw error. Files may already have changed. A successful partial summary ends this turn and marks the missing report. You can follow up in the same conversation.

Run `turnraft teams show RUN_ID` first. If `summary_missing_call` is 2, use `turnraft teams summarize RUN_ID --version VERSION --skip-call 2` with the current version. One-shot plans still require all reports.

![Checking the missing task before a partial summary with simulated clients](docs/team-partial-en.png)

With Codex as lead, conversation mode uses the native Codex app server by default. Click the thread label to copy its full ID. A copied transcript and a copy resumed as a native thread have distinct labels. Only requests made through Turnraft can trigger team delegation.

If you continue the lead thread in Codex, choose **Review delegation** to compare your latest message with the original assignment. Approve to run that exact task or cancel and send new instructions. Another turn in Codex invalidates an open review. Your draft stays in Turnraft.

![Reviewing a pending assignment after a new message from a simulated Codex client](docs/team-review-en.png)

When you resume or approve a delegation in a native Codex chat, Turnraft checks the workspace provider settings. A thread may keep its original provider while a separate Codex member uses the new default. Review both services before continuing. Cancelling preserves the draft and the pending assignment.

![Reviewing a pinned lead and the current default in a test workspace](docs/team-provider-en.png)

### Use a saved profile once

After restoring your global settings, a native team thread may refer to the missing `turnraft` provider. When a saved Codex profile matches the last verified URL, you can select it for this lead action. This leaves the default provider and other Codex members alone. The next message or approval needs a new confirmation. If no profile matches, restore the original provider or start a new chat.

![Temporary Codex profile selection in a test workspace](docs/team-once-en.png)

## Upgrading from 0.6.0

Back up your Turnraft data and native agent settings before upgrading. Quit the old app and check the active profiles in API settings after starting the new version. OpenCode profiles written by 0.6.0 can be verified against the original file format. If you changed unrelated settings, preview **Restore API fields** before confirming.

The old `migrate` and `migrate-project` commands still work as aliases for `copy` and `copy-project`. Old copies have no receipts, so exclude them manually when repeating a batch. Scripts that need the transcript in `copy --dry-run --json` must opt in with `--include-messages`.

## License

[MIT](LICENSE). Third-party agent icons are from [Lobe Icons](https://github.com/lobehub/lobe-icons). See the [icon license](ui/icons/LICENSE.txt).
