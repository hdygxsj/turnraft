#!/usr/bin/env bash
# Exercise only the extracted executable. No model, installed clients, or user data.
set -euo pipefail
cli=$1
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
work=$(cd "$work" && pwd -P)
id=019d23a1-420b-70ea-8105-c4778365fe72
dir="$work/.codex/sessions/2026/01/01"
mkdir -p "$dir" "$work/.claude" "$work/bookstore"
file="$dir/rollout-demo-$id.jsonl"
project="$work/bookstore"
# The generated project is embedded in JSON. Escape quotes and backslashes in TMPDIR.
project=${project//\\/\\\\}
project=${project//\"/\\\"}
cat > "$file" <<EOF
{"type":"session_meta","payload":{"id":"$id","cwd":"$project"}}
{"type":"event_msg","payload":{"type":"user_message","message":"sample question"}}
{"type":"event_msg","payload":{"type":"agent_message","message":"sample answer"}}
EOF
cp "$file" "$work/original"
run_cli() {
  env -i HOME="$work" PATH=/usr/bin:/bin "$cli" "$@"
}
# Verify the first-run experience on the actual distribution binary.
run_cli demo --from codex --json > "$work/demo"
grep -Fq '"status": "match"' "$work/demo"
run_cli demo --from claude --language zh | grep -Fq '副本校验通过'
[[ ! -e "$work/.turnraft" && ! -e "$work/.claude/projects" ]]
# Duplicate IDs must be rejected before trying to start any installed Codex.
duplicate="$dir/rollout-duplicate-$id.jsonl"
cp "$file" "$duplicate"
run_cli list --issues-only --agent codex --json > "$work/issues"
grep -Fq '"duplicate_id":2' "$work/issues"
if grep -Fq -e "$work" -e "$id" -e "sample question" -e '"sessions"' "$work/issues"; then
  echo "Issue report exposed private session information" >&2
  exit 1
fi
run_cli codex-check "codex:$id" --refresh --json > "$work/duplicate"
grep -Fq '"status":"conflict"' "$work/duplicate"
grep -Fq '"refresh_attempted":false' "$work/duplicate"
run_cli codex-check --project "$work/bookstore" --refresh --json > "$work/conflict"
grep -Fq '"status":"conflict"' "$work/conflict"
grep -Fq '"refresh_attempted":false' "$work/conflict"
run_cli codex-check --project "$work/bookstore/subfolder" --json | grep -Fxq '{}'
rm "$duplicate"
run_cli list --issues-only --json > "$work/issues"
grep -Fq '"unreadable":0' "$work/issues"
run_cli copy "codex:$id" --to claude --dry-run
run_cli copy "codex:$id" --to claude --dry-run --json > "$work/safe-plan"
grep -Fq '"count":2' "$work/safe-plan"
if grep -Eq 'sample question|sample answer|"chat":' "$work/safe-plan"; then
  echo "Dry run exposed the conversation" >&2
  exit 1
fi
[[ ! -e "$work/.claude/projects" ]]
run_cli copy "codex:$id" --to claude --if-new --skip-sensitive --dry-run > "$work/review"
token=$(sed -n 's/^.*--review \([0-9a-f]*\)$/\1/p' "$work/review")
[[ ${#token} == 64 ]]
if run_cli copy "codex:$id" --to claude --if-new --review "$token" 2>"$work/denied"; then
  echo "Approval accepted without the reviewed privacy policy" >&2
  exit 1
fi
grep -Fq "Copy preview expired" "$work/denied"
[[ ! -e "$work/.claude/projects" && ! -e "$work/.turnraft" ]]
run_cli copy "codex:$id" --to claude --if-new --skip-sensitive --review "$token" --json > "$work/receipt"
grep -Fq '"created":true' "$work/receipt"
run_cli copy "codex:$id" --to claude --if-new --dry-run --json > "$work/retry"
grep -Fq '"would_create":false' "$work/retry"
grep -Fq '"reason":"existing"' "$work/retry"
run_cli copy "codex:$id" --to claude --if-new --json > "$work/skip"
grep -Fq '"created":false' "$work/skip"
grep -Fq '"status":"unchanged"' "$work/skip"
[[ $(find "$work/.claude/projects" -name '*.jsonl' | wc -l) -eq 1 ]]
run_cli search "sample answer" --agent claude > "$work/result"
grep -Fq '"matched":"sample answer"' "$work/result"
run_cli copy-project "$work/bookstore" --from codex --to claude --json > "$work/repeated"
grep -Fq '"results":[]' "$work/repeated"
grep -Fq "\"codex:$id\"" "$work/repeated"
run_cli copy-project "$work/bookstore" --only "codex:$id" --to claude --dry-run --json > "$work/preview"
grep -Fq '"listed":{"claude":true}' "$work/preview"
run_cli copy-project "$work/bookstore" --only "codex:$id" --to claude --copy-again --json > "$work/again"
grep -Fq '"receipt":{' "$work/again"
[[ $(find "$work/.claude/projects" -name '*.jsonl' | wc -l) -eq 2 ]]
run_cli copy-project "$work/bookstore" --from claude --to codex --json > "$work/reverse"
grep -Fq '"results":[]' "$work/reverse"
grep -Fq '"originals":{"claude:' "$work/reverse"
grep -Fq '"duplicates":{"claude:' "$work/reverse"
[[ $(find "$work/.codex/sessions" -name '*.jsonl' | wc -l) -eq 1 ]]
cmp "$work/original" "$file"
echo "Packaged CLI copy and source preservation passed"
