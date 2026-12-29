# Turnraft CLI for Linux

This preview contains a native command-line executable for the architecture in the archive name. It needs glibc. It does not include the macOS desktop app. Check the archive against its accompanying SHA-256 file before extracting it. From inside the extracted directory run these read-only commands.

```sh
./turnraft --version
./turnraft demo
./turnraft doctor
./turnraft list
./turnraft --help
```

Run `./turnraft demo --from claude --json` for a verified Claude Code to Codex example. Both directions use temporary storage and synthetic tool history. No client or account is required. The separate `list` command displays your actual session titles and paths.

If sessions are missing, run `./turnraft list --issues-only --json`. This scans session data and prints only issue counts by agent and reason. Add `--agent codex` to scan only Codex. Project and workspace filters cannot be used with this option. A failed database counts once, while two files with the same session ID count as two skipped entries. Back up your data before investigating duplicate files. Use `./turnraft doctor` for a metadata-only check.

Run `./turnraft activity --history exclude-copied --json` to see Skill and MCP hits without verified copied history. Calls added after a copy still count. Use `only-copied` to inspect the copied hits or omit the option for all hits. If `history_unavailable` is true or `unverified_copies` is positive, some hits may count twice. The output includes chat titles and project paths.

Use `./turnraft usage --by-session --json` to identify expensive chats. Group rows by `session` across local dates, models, providers, project paths and log sources. Check `source` for `standard`, `subagent` or `archived`. Claude Code child logs use the parent session ID. Native Codex archives contribute to usage without being listed as copyable chats. A null `cost_usd` indicates missing rates. Check `unpriced_tokens` for partial coverage and `unreadable` for incomplete sources. The report contains session IDs. Use `./turnraft usage --json` to omit those IDs.

To continue a local session interactively, run `./turnraft resume codex:UUID --json` using a key from the list. Review the project, storage and executable paths locally. Only `./turnraft resume codex:UUID --review TOKEN` starts the client, using the returned token. This works with Codex, Claude Code, Qoder CLI and the local OpenCode database under `$XDG_DATA_HOME/opencode/opencode.db`. OpenCode imports from other locations cannot be resumed this way. Verify the active provider before sending any messages. For Codex, `./turnraft resume codex:UUID --profile office` reviews the base config plus `office.config.toml` from that session’s Codex home. Retain `--profile office` when confirming. This requires a Codex CLI that supports named profile files.

To export, run `./turnraft export codex:UUID --format html --dry-run --json` for a summary. When masking finds matches, `hidden_records` counts all withheld records. The `withheld` list gives the first 32 positions, types and reasons without excerpts. Positions start at 1 in the full session, even with `--added-only`. Replace `--dry-run --json` with `--review TOKEN --output chat.html` using the returned `token`. This creates a private file without overwriting existing files. Without either option, export prints the transcript. Default masking may miss secrets. Check the file before sharing.

To inspect masked records locally, substitute `--inspect-records TOKEN` for `--dry-run --json`. The output includes conversation content. To hide additional records, add `--source-version VERSION --hide-record 7` to the dry run and to the save command. Use the initial `source_version` for `VERSION` and the updated `token` for the save. Repeat `--hide-record` as needed. Linked tool records are masked too.

To preview a copy, replace `codex:UUID` with an ID from the first column of the list. Initialize the destination client first.

```sh
./turnraft copy codex:UUID --to claude --if-new --skip-sensitive --dry-run
```

Review the preview locally. If it says `would skip`, check the reason. To create the reviewed copy, keep all copy options and replace `--dry-run` with the displayed `--review TOKEN`. Direct copies without a token can still write immediately. Tool output and conversation text can contain secrets. Continuing the copy in another client can send the history to its model provider. Back up any experimental database before writing.

When a Claude Code transcript includes structured results, the JSON dry run groups them by kind under `review.preservation.structured_results`. Each entry has a count and the zero-based index of the first affected record. These counts overlap the native pairs and text fallback totals. Review links, page text, execution output and MCP images before continuing a copy.

For a retry, use `./turnraft copy codex:UUID --to claude --if-new`. This skips a recorded copy or an unchanged return to its original store, even when the destination ID is no longer listed. Without this flag, a direct copy creates a separate session. Use `--dry-run --json` to inspect `review.previous` and `review.original` locally. As of 0.40, JSON dry runs omit the source transcript. Add `--include-messages` only if you need the original content. Use `--skip-sensitive` with `copy` or `copy-project` to skip conversations flagged by local credential checks. These checks can miss secrets and do not inspect images. To withhold matching records and linked tool pairs, use `--hide-sensitive` instead. All embedded images in flagged chats are excluded. Unflagged chats keep their usual settings. Without either option the copy preserves the original text. To confirm that specific review, replace `--dry-run` with `--review TOKEN` using `review.token` and retain your other options.

Project copy previews and results include `unreadable` and `issues` in JSON. The counts cover all scanned sources or the agent specified with `--from`, including entries that could not be assigned to a project. Check the counts before relying on a complete project copy. A broken TRAE workspace cache or invalid session row can be skipped while other sessions remain available.

Project copies skip recorded versions. For copies created with 0.36 or later, unchanged copies returning to the original store are skipped. A batch selects one source per recorded version, preferring the original when available. Repeat `--only` to select exact source IDs. Add `--copy-again` to create new copies of the selected versions. A destination that is no longer listed may be archived or unavailable. Verify it in the destination client before repeating.

```sh
./turnraft copy-project "$PWD" --only codex:UUID --to claude --copy-again --dry-run
```

To leave out every embedded image, add `--exclude-all-images` to `copy` or `copy-project`. To omit individual images, use the one-based positions from `inspect-image`. Both user images and tool screenshots count. Repeat the selection and replace `TOKEN` with the dry run's `review.token`. Other occurrences, normal text and attachment references remain in the copy.

```sh
./turnraft copy codex:UUID --to claude --exclude-image 1,3 --dry-run --json
./turnraft copy codex:UUID --to claude --exclude-image 1,3 --review TOKEN
```

Compare `./turnraft doctor --json` with desktop diagnostics when a chat is missing. The optional `storage_env` field identifies the selected environment variable without exposing its value. With `storage: "relative"`, Turnraft skips that agent for session reads and writes. Set the named variable to an absolute path or unset it before retrying. Other agents remain available. Empty overrides count as unset. For Qoder CLI, `TURNRAFT_QODER_HOME` takes priority over `QODER_CONFIG_DIR`.

The default homes include `~/.codex` and `~/.claude`. Use `CODEX_HOME` or `CLAUDE_CONFIG_DIR` to override them. OpenCode uses `$XDG_DATA_HOME/opencode/opencode.db` with a fallback under `~/.local/share`. Turnraft ignores relative XDG directories. The Linux CLI is tested on synthetic stores. Actual desktop client paths and schema versions can vary.

For profiles already saved on this machine, inspect the profile IDs and preview a switch or restore. To apply, repeat the exact command with `--version` followed by its preview token. Use `--keep-edits` only when status reports `"recovery": "available"`. This restores API fields while retaining unrelated changes. Both native settings and local snapshots can contain plaintext keys.

```sh
./turnraft api status codex
./turnraft api switch codex PROFILE_ID
./turnraft api restore codex
./turnraft api restore codex --keep-edits
```

Codex switch and restore previews may include `codex_history` estimates from local session headers. Provider changes may hide or reveal chats in the default list. Resuming a chat after an endpoint change can send history to the new service. Use `--projects` with `api switch`, `api restore` or `backups restore` to include project paths. Omit it when applying with `--version`.

To inspect local snapshots for one settings file, run `./turnraft backups list codex`. The default scope is the user API configuration. Use `--kind mcp` for MCP settings or `--kind rules` for rules. Save a manual snapshot with `./turnraft backups create codex`. Snapshots may contain plaintext secrets.

```sh
./turnraft backups clean codex --policy duplicates
./turnraft backups clean codex --policy older-90
./turnraft backups restore codex SNAPSHOT_ID
```

These commands preview changes. Review the file path and IDs. Repeating cleanup with `--version TOKEN` permanently deletes all candidates shown. Include `--only SNAPSHOT_ID` for each candidate to delete just those items. Manual snapshots, paused MCP entries and the five most recent automatic copies are protected. Restoring with the preview token replaces the whole file after saving its current contents.

[Source and guide](https://github.com/hdygxsj/turnraft) · MIT license

## Resume a Codex team chat

Use the complete `version` string from `./turnraft teams show RUN_ID`. A new turn in the native Codex lead thread can invalidate a pending send, reassignment, approval or summary. If you see `Codex conversation changed`, check `desktop.messages` and the pending task again before continuing. Follow-ups in member threads stay separate.

If the lead failed after receiving reports, check `./turnraft teams show RUN_ID` for `summary_reports` and `version`. Review the reports, then run `./turnraft teams summarize RUN_ID --version VERSION`. This calls only the original lead with read-only permissions. A native Codex lead may send thread history to the provider. Charges may apply. If `summary_missing_call` is present, inspect the unreported task before adding `--skip-call` with that exact number. A successful partial summary ends the turn without running the missing assignment.

If `teams say`, `teams approve` or `teams summarize` exits with `state` set to `destination_review`, review the original and current origins. With `pinned: true`, the lead keeps its thread provider and separate Codex members can use `default_origin`. Repeat the original command with its version and `--confirm-destination TOKEN` using `destination_review.token`. If the original `turnraft` provider is missing and `destination_review.temporary_profiles` is present, use the selected entry's `token` instead. This confirms the saved profile for one lead action with the same full endpoint. The workspace default stays in place for separate Codex members. If no profile matches, restore the original settings or start a new chat.

In conversation mode, Codex members use a separate native thread for each approved assignment by default. Run `./turnraft teams show RUN_ID` and look up the delegation number in `chat.codex_threads`. For Claude Code members, look up the same call number in `chat.claude_threads`. Each verified entry contains `id` and the original `write` flag. A failed or cancelled Claude Code member can retain a session if the CLI saved the original assignment. Continuing it in Claude Code leaves the stopped task unchanged. A missing mapping means no verified session for that agent. The lead ID is in `codex.id` when the lead is Codex. Direct member follow-ups stay in the member thread. Use `./turnraft teams member-history RUN_ID --call 1` for up to ten later turns on the first assignment. To page backward, pass the returned `before` value as `--before N` until it is null. This reads local files only. It prints unmasked text. Set `TURNRAFT_CODEX_CHAT=exec` to use the legacy background member runner.

## Run two OpenCode instances

```sh
./turnraft teams create review --workspace "$PWD" --lead opencode --members opencode:2 --write opencode:2
./turnraft teams chat TEAM_ID "Delegate a small edit to the member, then read back the file."
./turnraft teams approve RUN_ID --version VERSION
./turnraft teams say RUN_ID "What changed?" --version NEW_VERSION
```

Use the returned IDs and latest version. Read the assignment before approving it. The CLI checks `opencode --version` before each task. Each instance gets its own temporary role, and OpenCode 2 runs with `--standalone`. The lead gets the team conversation on follow-up. OpenCode enforces the requested permissions and can treat the containing Git worktree as part of the project. Run only in trusted workspaces. Check for partial changes before retrying.

To continue with a specific OpenCode member, run `./turnraft teams member-history RUN_ID --call 1`. Check the member, workspace, write access and OpenCode provider. When `member_version` is present, `./turnraft teams member-say RUN_ID --call 1 "Your message" --version MEMBER_VERSION` sends directly in the recorded member session. Use the returned `member_version` for the next question. The lead chat stays unchanged. The client may send prior messages to its configured provider.

Press Ctrl+C to stop a member request. Run `member-history` again and check the workspace for partial changes. OpenCode may still include the interrupted request in the next prompt. If `after_stop` is true and a new `member_version` is present, pass `--after-stop` with the new message to acknowledge this. Turnraft does not retry or rewrite OpenCode history. If the stop cannot be verified, sending remains disabled.

Check `member_destination` before sending. It shows the session model override or last recorded model and the configured origin when available. If `state` is `changed` or `unknown`, review the full OpenCode settings, then add `--confirm-settings` with the latest `member_version`. Combine this with `--after-stop` if needed. For `unreadable`, correct the settings and refresh. The review covers local JSON/JSONC layers and selected environment variables. Plugins, file substitutions, redirects and external edits after the last check can still change the actual destination.

## OpenCode sessions

The 2.6.7 CLI uses a separate session table. With both layouts present, Turnraft reads unique sessions from both and writes new copies to v2. An archived v2 ID stays hidden even if it exists in v1. A preview with `opencode_project_required` means the folder has no unique local project match. Run `opencode session list` in the exact folder, verify the project in OpenCode, then exit the client and back up its data. Repeat the preview before copying. Use `opencode session list` and `opencode --session ID` to check the copy. The session list, export, history in follow-up requests and usage after a fork were tested with a loopback provider on Linux arm64.

Preview a saved global profile with `./turnraft api switch opencode PROFILE_ID --format v2` for 2.6.7 or `--format v1` for 1.3.3. Repeat with the same format and `--version TOKEN` to confirm. Use `./turnraft api restore opencode` to preview restoring the original settings. Version 2 ignores an implicit legacy `config.json`. Check the path in the preview and restart OpenCode after switching.

## Check local MCP commands

Run `./turnraft mcp-check codex --json` with `codex`, `claude`, `cursor` or `opencode`. Add `--project "$PWD"` for an existing session project instead of user settings. Only entries in that file are checked. No child process or network request is made. The report includes server names and lookup sources, without arguments, paths, URLs or environment variables. The CLI and the desktop app may inherit different search paths.

Run `./turnraft mcp-check opencode --files` to see file identifiers, MCP layouts and counts. The star marks Turnraft’s default. Use an identifier such as `./turnraft mcp-check opencode --file opencode.jsonc` or `./turnraft backups list opencode --kind mcp --file opencode.jsonc`. With both extensions in one project directory, OpenCode 1.3.3 favored JSON and 2.6.7 favored JSONC in local MCP tests. Turnraft defaults to JSONC when it sees the grouped format in either project file. Check your client’s active settings before making changes.

Use `--strict` to exit unsuccessfully after printing a report with unresolved commands. Missing, relative, invalid and non-executable commands count as issues. Remote and disabled entries are skipped. A missing configuration produces an empty list. Finding a launcher does not verify its interpreter, dependencies or authentication.

## Check a Codex thread

If an imported thread is missing from Codex, run `./turnraft codex-check codex:UUID --json`. This starts the installed Codex CLI to query its local index. For `unindexed`, add `--refresh` to request a metadata read and verify the list again. A `listed` result confirms a CLI list match under the project and current account filters. The check does not send a turn, create a copy or verify a desktop sidebar.

For a batch, use `./turnraft codex-check --project "$PWD" --json` or pass two or more `codex:UUID` keys. The project option matches local session headers in that exact directory, excluding nested folders. Batch JSON maps each key to its status and flags. Add `--refresh` to request metadata only for unindexed threads. Check each result, including `unavailable`, before retrying. This output contains session IDs.
