#!/usr/bin/env bash
# Orchestrator helper: start an implementer or reviewer agent for a task, in its own Herdr workspace.
# Usage: [TIER=light|medium|heavy] [MCP=e2e-mcp.json] migration/dispatch.sh <task-id> <codex|claude|opencode> <impl|review|fix> [claude-settings-file]
# TIER (user decisions 2026-10-19): light (default) = GPT-6 Luna / Sonnet 5.5 / OpenCode deepseek-v4.1-flash-free (200k ctx);
# medium = OpenCode opencode-go/deepseek-v4.1-flash (1M ctx), Codex/Claude as light; heavy (complex tasks only) = GPT-6.1-Sol / Opus 5.5.
# OpenCode permissions come from migration/opencode-agent.jsonc, copied into <worktree>/lingarr-rust/.opencode/ (untracked).
# review/fix start a second agent in the existing worktree of rm/<task-id> (named <task>-rev / <task>-fix).
# Prints JSON: {"name","workspace","pane","worktree"}. Flags follow docs/specs/10-execution-plan.md §4 "Agent permissions".
set -euo pipefail

task="$1"
kind="$2"
role="${3:-impl}"
settings="${4:-agent-settings.json}"
tier="${TIER:-light}"
case "$tier" in
  light) codex_model=(-m gpt-6-luna); claude_model=(--model claude-sonnet-5-5); opencode_model=opencode/deepseek-v4.1-flash-free ;;
  medium) codex_model=(-m gpt-6-luna); claude_model=(--model claude-sonnet-5-5); opencode_model=opencode-go/deepseek-v4.1-flash ;;
  heavy) codex_model=(); claude_model=(--model claude-opus-5-5); opencode_model= ;;
  *) echo "unknown TIER $tier" >&2; exit 1 ;;
esac
REPO=/Users/mmaquiel/Developer/lingarr
branch="rm/$task"

json() { python3 -c "import sys,json; d=json.load(sys.stdin); print(eval(sys.argv[1]))" "$1"; }

if [ "$role" = impl ]; then
  name="$task"
  out=$(herdr worktree create --cwd "$REPO" --branch "$branch" --base rust-migration --label "$task" --no-focus)
  ws=$(printf '%s' "$out" | json "d['result']['workspace']['workspace_id']")
  pane=$(printf '%s' "$out" | json "d['result']['root_pane']['pane_id']")
  wt=$(printf '%s' "$out" | json "d['result']['worktree']['path']")
  herdr pane run "$pane" "cd $wt/lingarr-rust" >/dev/null
else
  if [ "$role" = fix ]; then name="${task}-fix"; else name="${task}-rev"; fi
  wt=$(git -C "$REPO" worktree list --porcelain | awk -v b="refs/heads/$branch" '/^worktree /{p=$2} $0=="branch "b{print p}')
  [ -n "$wt" ] || { echo "no worktree for $branch" >&2; exit 1; }
  ws=$(herdr worktree list --cwd "$REPO" | python3 -c "
import sys,json
for w in json.load(sys.stdin)['result']['worktrees']:
    if w['path']=='$wt': print(w.get('open_workspace_id') or '')")
  [ -n "$ws" ] || { echo "no open workspace for $wt" >&2; exit 1; }
  # Reuse a pane whose agent has exited (keeps one pane per workspace); split only if every pane is busy.
  pane=$(herdr pane list --workspace "$ws" | json "next((p['pane_id'] for p in d['result']['panes'] if not p.get('agent')), '')")
  if [ -n "$pane" ]; then
    herdr pane run "$pane" "cd $wt/lingarr-rust" >/dev/null
  else
    first=$(herdr pane list --workspace "$ws" | json "d['result']['panes'][0]['pane_id']")
    pane=$(herdr pane split "$first" --direction right --cwd "$wt/lingarr-rust" --no-focus | json "d['result']['pane']['pane_id']")
  fi
fi

case "$kind" in
  codex)
    herdr agent start "$name" --kind codex --pane "$pane" --timeout 90000 -- \
      ${codex_model[@]+"${codex_model[@]}"} -s workspace-write -a never \
      -c sandbox_workspace_write.network_access=true \
      -c 'model_reasoning_effort="high"' \
      -c "projects.\"$wt/lingarr-rust\".trust_level=\"trusted\"" \
      --add-dir "$REPO/.git" --add-dir "$HOME/.cargo" >/dev/null ;;
  claude)
    # MCP=<file under migration/>: only that MCP config (W3-e2e's sandboxed browser); otherwise none.
    mcp=(--strict-mcp-config)
    [ -n "${MCP:-}" ] && mcp+=(--mcp-config "$REPO/lingarr-rust/migration/$MCP")
    herdr agent start "$name" --kind claude --pane "$pane" --timeout 90000 -- \
      "${claude_model[@]}" "${mcp[@]}" --permission-mode dontAsk \
      --add-dir "$REPO/.git" \
      --settings "$REPO/lingarr-rust/migration/$settings" >/dev/null ;;
  opencode)
    [ -n "$opencode_model" ] || { echo "opencode has no heavy tier" >&2; exit 1; }
    mkdir -p "$wt/lingarr-rust/.opencode"
    sed "s|@MODEL@|$opencode_model|" "$REPO/lingarr-rust/migration/opencode-agent.jsonc" > "$wt/lingarr-rust/.opencode/opencode.jsonc"
    # --standalone: a private server reads this worktree's config; the shared background service caches old config.
    herdr agent start "$name" --kind opencode --pane "$pane" --timeout 90000 -- --standalone >/dev/null ;;
  *) echo "unknown kind $kind" >&2; exit 1 ;;
esac

printf '{"name":"%s","workspace":"%s","pane":"%s","worktree":"%s","tier":"%s"}\n' "$name" "$ws" "$pane" "$wt" "$tier"
