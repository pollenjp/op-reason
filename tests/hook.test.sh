#!/usr/bin/env bash
# shellcheck shell=bash
#
# Black-box test of `op-reason --hook claude|codex|agy` (design docs/superpowers/specs/2026-12-06-ssh-reason-hook-design.md):
# the agents' PreToolUse calls on stdin, the answers on stdout, and the rewritten commands run in bash and pwsh.
#
#   bash tests/hook.test.sh [<op-reason binary>]
#
# Needs bash, jq, pwsh and git.
#
# ## What it checks
#
#   - A Bash call: updatedInput keeps every field of the call and changes only the command, and gives no
#     permissionDecision; run by bash, the command sees OPREASON_SSH_REASON as the normalized description (quotes, $,
#     backquotes, backslashes, newlines, the typographic quotes, non-ASCII) and OPREASON_SSH_REASON_SOURCE as
#     bash-description, also after `cd … &&`
#   - A PowerShell call: the same in pwsh, with powershell-description
#   - Nothing printed, exit 0: a command that mentions OPREASON_SSH_REASON, no description, another tool, another event,
#     input that is not JSON, input over 4 MiB
#   - A command that visibly runs ssh without a reason is denied, naming what it saw and op-reason --skill; the false
#     positives of the design (quotes, a here-document, a comment, grep) get the reason instead
#   - git with the call's cwd: a remote over HTTPS runs without a reason (with the description); a remote over SSH,
#     insteadOf to SSH, and git inside bash -c are denied
#   - hook.json (OPREASON_HOOK_CONFIG): hc exec gets --env with the reason (percent-encoded, pct:…) and its source,
#     which a fake hc receives as one argument each (from bash and from pwsh); a literal reason given in front of hc is
#     passed on too
#   - Commands whose shape the lexer once misjudged (a subshell inside $( … ), a here-document ended by `$EOF`): run by
#     bash, a description that holds command substitutions runs nothing
#   - Codex CLI (--hook codex): nothing to fill (no description); a command that runs ssh is denied; a reason given in
#     front of hc exec is passed on, with permissionDecision allow and the command alone in updatedInput
#   - Antigravity CLI (--hook agy): the summary (toolSummary) is filled as agy-summary through overwrite.CommandLine;
#     a command that runs ssh is denied with decision deny; every other answer is {"decision":"allow"}
#   - A wrong option: exit 1 with the usage on stderr (never 2, which would block the call); no answer of Claude Code's
#     hook ever allows

# No -e: a failed check must not stop the checks after it.
set -u -o pipefail

here=$(
  cd -- "$(dirname "$0")" &>/dev/null || exit
  pwd -P
)
# shellcheck source=tests/lib.sh
. "${here}/lib.sh"

bin=$(realpath "${1:-${OPREASON_BIN:-${here}/../target/debug/op-reason}}")
work=$(mktemp -d)
trap 'rm -rf "${work}"' EXIT
mkdir -p "${work}/bin" "${work}/home" "${work}/run"
: >"${work}/answers"

# The fake hc: its arguments, NUL after each
fake "${work}/bin/hc" <<'EOF'
printf '%s\0' "$@" >"${FAKE_HC_OUT:?}"
EOF
# What a command sees (as ssh under it would): "<reason>|<source>" in ./seen. The commands under test must not name
# the variable, or the hook leaves them as they are.
fake "${work}/bin/show-reason" <<'EOF'
printf '%s|%s' "${OPREASON_SSH_REASON-unset}" "${OPREASON_SSH_REASON_SOURCE-unset}" >seen
EOF
# Fake cloud command (aws) that records OPREASON_CLOUD_REASON and OPREASON_CLOUD_REASON_SOURCE in ./cloud-seen
fake "${work}/bin/aws" <<'EOF'
printf '%s|%s' "${OPREASON_CLOUD_REASON-unset}" "${OPREASON_CLOUD_REASON_SOURCE-unset}" >cloud-seen
EOF

cat >"${work}/hook.json" <<'EOF'
{"forward": [{"command": ["hc", "exec"], "env": ["--env", "{name}={value}"]}]}
EOF
cat >"${work}/hook-no-cloud.json" <<'EOF'
{"cloud-reason": false}
EOF
cat >"${work}/hook-cloud-only.json" <<'EOF'
{"describe": false, "cloud-commands": ["my-cloud"]}
EOF
fake "${work}/bin/my-cloud" <<'EOF'
printf '%s|%s' "${OPREASON_CLOUD_REASON-unset}" "${OPREASON_CLOUD_REASON_SOURCE-unset}" >cloud-seen
EOF

# The agent of the hook (--hook <agent>)
agent=claude

# call <tool> <command> <description>: Claude Code's PreToolUse input
call() {
  jq -cn --arg t "$1" --arg c "$2" --arg d "$3" \
    '{session_id: "s", hook_event_name: "PreToolUse", tool_name: $t,
      tool_input: {command: $c, description: $d, timeout: 120000, run_in_background: false}, tool_use_id: "t"}'
}

# hook [<config>]: runs the hook on ${work}/in; stdout to ${work}/out, stderr to ${work}/err; sets rc
hook() {
  local -a cfg=()
  if [[ -n ${1:-} ]]; then
    cfg=(OPREASON_HOOK_CONFIG="$1")
  fi
  env -u OPREASON_HOOK_CONFIG HOME="${work}/home" XDG_CONFIG_HOME="${work}/home/.config" OPREASON_LANG=en \
    "${cfg[@]}" "${bin}" --hook "${agent}" <"${work}/in" >"${work}/out" 2>"${work}/err"
  rc=$?
  # Codex and agy rewrite with an allow that approves nothing there; Claude Code's answers must never allow
  if [[ ${agent} == claude ]]; then
    cat "${work}/out" >>"${work}/answers"
  fi
}

# answer <tool> <command> <description> [<config>]
answer() {
  call "$1" "$2" "$3" >"${work}/in"
  hook "${4:-}"
}

# jqe <jq arguments>...: jq -e, quietly
jqe() {
  jq -e "$@" >/dev/null
}

new_command() {
  jq -r '.hookSpecificOutput.updatedInput.command // .overwrite.CommandLine' "${work}/out"
}

# run_bash: runs the new command in bash in ${work}/run, with the fake hc first in PATH
run_bash() {
  new_command >"${work}/cmd.sh"
  (cd "${work}/run" && env -u OPREASON_SSH_REASON -u OPREASON_SSH_REASON_SOURCE \
    -u OPREASON_CLOUD_REASON -u OPREASON_CLOUD_REASON_SOURCE PATH="${work}/bin:${PATH}" \
    FAKE_HC_OUT="${work}/hc.args" bash "${work}/cmd.sh")
}

# run_pwsh: the same in pwsh
run_pwsh() {
  new_command >"${work}/cmd.ps1"
  (cd "${work}/run" && env -u OPREASON_SSH_REASON -u OPREASON_SSH_REASON_SOURCE \
    -u OPREASON_CLOUD_REASON -u OPREASON_CLOUD_REASON_SOURCE PATH="${work}/bin:${PATH}" \
    FAKE_HC_OUT="${work}/hc.args" pwsh -NoProfile -NonInteractive -File "${work}/cmd.ps1")
}

# seen: what the command saw, "<reason>|<source>"
seen() {
  cat "${work}/run/seen"
}

cloud_seen() {
  cat "${work}/run/cloud-seen"
}

# hc_got <argument>...: the fake hc got exactly these arguments
hc_got() {
  printf '%s\0' "$@" | cmp -s - "${work}/hc.args"
}

hc_args() {
  tr '\0' '|' <"${work}/hc.args"
}

nasty=$'it\'s "$HOME" `id` $(id) \\ ; & | > \u2018quoted\u2019 \u65e5\u672c\n  next\tline  '
nasty_sh=$'it\'s "$HOME" `id` $(id) \\ ; & | > \u2018quoted\u2019 \u65e5\u672c next line'

echo "== a Bash call gets the description as its reason"
answer Bash 'show-reason' "${nasty}"
detail=$(cat "${work}/out" "${work}/err")
check "exit 0" test "${rc}" = 0
check "updatedInput, without a permission decision" \
  jqe '.hookSpecificOutput | .hookEventName == "PreToolUse" and has("updatedInput")
    and (has("permissionDecision") | not)' "${work}/out"
# shellcheck disable=SC2016 # a variable of jq
check "every other field of the call stays" \
  jqe --slurpfile in "${work}/in" \
  '.hookSpecificOutput.updatedInput | del(.command) == ($in[0].tool_input | del(.command))' "${work}/out"
run_bash
detail="$(new_command) → $(seen)"
check "bash sees the normalized description and its source" \
  test "$(seen)" = "${nasty_sh}|bash-description"
answer Bash 'mkdir -p sub && cd sub && show-reason && cp seen ..' "Look around"
run_bash
detail="$(new_command) → $(seen)"
check "the variables reach every command of the call" test "$(seen)" = "Look around|bash-description"
unset detail

echo "== a PowerShell call"
answer PowerShell 'show-reason' "${nasty}"
run_pwsh
detail="$(new_command) → $(seen)"
check "pwsh sees the description and its source" \
  test "$(seen)" = "${nasty_sh}|powershell-description"
answer PowerShell 'show-reason' $'Claude\u2019s \u2018check\u2019; Remove-Item nothing'
run_pwsh
detail="$(new_command) → $(seen)"
check "the typographic quotes stay inside the string" \
  test "$(seen)" = $'Claude\u2019s \u2018check\u2019; Remove-Item nothing|powershell-description'
unset detail

echo "== left as it is"
nothing() {
  [[ ${rc} == 0 && ! -s ${work}/out ]]
}
answer Bash "OPREASON_SSH_REASON='push the fix to github.com' git push" "Push"
check "a command that gives a reason" nothing
answer Bash "make deploy" ""
check "no description" nothing
answer Monitor "tail -f log" "Watch"
check "another tool" nothing
jq -c '.hook_event_name = "PostToolUse"' <<<"$(call Bash make Make)" >"${work}/in"
hook
check "another event" nothing
printf 'not json' >"${work}/in"
hook
check "input that is not JSON" nothing
{
  printf '{"tool_name": "Bash", "tool_input": {"description": "Big", "command": "'
  head -c 4200000 /dev/zero | tr '\0' a
  printf '"}}'
} >"${work}/in"
hook
check "input over 4 MiB" nothing

echo "== commands that visibly run ssh"
answer Bash "cd repo && git push origin main" "Push the fix"
detail=$(cat "${work}/out")
check "denied" jqe '.hookSpecificOutput.permissionDecision == "deny"' "${work}/out"
check "the message names what it saw and the guide" \
  jqe '.hookSpecificOutput.permissionDecisionReason | contains("git push") and contains("op-reason --skill")
    and contains("OPREASON_SSH_REASON=")' "${work}/out"
answer PowerShell "& 'C:\\Windows\\System32\\OpenSSH\\ssh.exe' web1 uptime" "Check"
# shellcheck disable=SC2016 # the text $env: in the message
check "PowerShell: denied, with \$env: in the example" \
  jqe '.hookSpecificOutput | .permissionDecision == "deny" and (.permissionDecisionReason | contains("$env:OPREASON_SSH_REASON"))' \
  "${work}/out"
for cmd in "echo 'ssh host'" $'cat <<\'EOF\' >notes.md\nssh host\nEOF' "ls # then ssh host" "grep ssh ~/.ssh/config"; do
  answer Bash "${cmd}" "Not ssh"
  check "not ssh, so the reason is filled: ${cmd%%$'\n'*}" \
    jqe '.hookSpecificOutput | has("updatedInput") and (has("permissionDecision") | not)' "${work}/out"
done
unset detail

echo "== git that stays off SSH (the call's cwd)"
for kind in https ssh; do
  mkdir -p "${work}/repos/${kind}"
  git -C "${work}/repos/${kind}" init -q
done
git -C "${work}/repos/https" remote add origin https://example.org/me/r.git
git -C "${work}/repos/ssh" remote add origin git@example.org:me/r.git
# answer_in <dir> <command>: a Bash call from <dir>
answer_in() {
  call Bash "$2" "Fetch" | jq -c --arg w "$1" '. + {cwd: $w}' >"${work}/in"
  hook
}
for cmd in "git fetch origin" "cd ../https && git push origin HEAD" "git ls-remote https://example.org/other.git"; do
  answer_in "${work}/repos/https" "${cmd}"
  check "a remote over HTTPS runs without a reason, with the description: ${cmd}" \
    jqe '.hookSpecificOutput | (has("permissionDecision") | not) and (.updatedInput.command | startswith("export OPREASON_SSH_REASON="))' \
    "${work}/out"
done
for cmd in "git fetch origin" "git -C ../https fetch && git push" "bash -c 'git fetch'"; do
  answer_in "${work}/repos/ssh" "${cmd}"
  check "a remote over SSH, or what the hook cannot tell, is denied: ${cmd}" \
    jqe '.hookSpecificOutput.permissionDecision == "deny"' "${work}/out"
done
answer_in "${work}/repos/https" "git -c url.git@example.org:.insteadOf=https://example.org/ fetch"
check "insteadOf to SSH is denied" jqe '.hookSpecificOutput.permissionDecision == "deny"' "${work}/out"

echo "== hc exec gets the reason (hook.json)"
answer Bash "hc exec --on m -- make deploy" "Deploy the site" "${work}/hook.json"
run_bash
detail="$(new_command) → $(hc_args)"
check "the fake hc gets one --env argument per variable" \
  hc_got exec --env OPREASON_SSH_REASON=pct:Deploy%20the%20site --env OPREASON_SSH_REASON_SOURCE=bash-description \
  --on m -- make deploy
answer Bash "OPREASON_SSH_REASON='push it'\\''s fix' hc exec --on m -- git push" "Push" "${work}/hook.json"
run_bash
detail="$(new_command) → $(hc_args)"
check "a literal reason given in front of hc is passed on" \
  hc_got exec --env OPREASON_SSH_REASON=pct:push%20it%27s%20fix --on m -- git push
answer Bash "hc exec --on m -- git push" "Push" "${work}/hook.json"
check "visible ssh through hc without a reason: denied" \
  jqe '.hookSpecificOutput.permissionDecision == "deny"' "${work}/out"
answer PowerShell "hc exec --on m -- make deploy" 'Deploy "it" now' "${work}/hook.json"
run_pwsh
detail="$(new_command) → $(hc_args)"
check "from pwsh too" \
  hc_got exec --env OPREASON_SSH_REASON=pct:Deploy%20%22it%22%20now \
  --env OPREASON_SSH_REASON_SOURCE=powershell-description --on m -- make deploy
unset detail

echo "== a description never runs"
evil=$'Deploy;echo${IFS}RAN>ran-1 "$(echo RAN >ran-2)" `echo RAN >ran-3` $(echo RAN >ran-4)'
no_ran() {
  ! ls "${work}/run"/ran-* >/dev/null 2>&1
}
# shellcheck disable=SC2016 # commands for the hook, not for this shell
for cmd in 'out="$( (cd .); bash -c "true; hc exec --on m -- ls" )"' \
  $'bash <<$EOF\necho start\n\nhc exec --on m -- ls\n$EOF' \
  'hc exec --on m -- ls; x=$(hc exec --on n -- ls)'; do
  rm -f "${work}/run"/ran-*
  answer Bash "${cmd}" "${evil}" "${work}/hook.json"
  run_bash >/dev/null 2>&1
  detail="$(new_command)"
  check "nothing of the description runs: ${cmd%%$'\n'*}" no_ran
done
unset detail

echo "== Codex CLI"
agent=codex
# codex_call <command>: Codex's PreToolUse input, which has no description
codex_call() {
  jq -cn --arg c "$1" '{session_id: "s", turn_id: "t", hook_event_name: "PreToolUse", model: "m",
    permission_mode: "default", tool_name: "Bash", tool_input: {command: $c}, tool_use_id: "call_1"}' >"${work}/in"
}
codex_call make
hook
check "nothing to fill: nothing printed, exit 0" test "${rc}:$(wc -c <"${work}/out")" = "0:0"
codex_call "git push"
hook
check "a command that runs ssh is denied" jqe '.hookSpecificOutput.permissionDecision == "deny"
  and (.hookSpecificOutput.permissionDecisionReason | contains("(git push)"))' "${work}/out"
codex_call "export OPREASON_SSH_REASON='Deploy the site'; hc exec --on m -- make deploy"
hook "${work}/hook.json"
check "a reason given in front of hc exec: allow, with the command alone" jqe '.hookSpecificOutput.permissionDecision ==
  "allow" and (.hookSpecificOutput.updatedInput | keys) == ["command"]' "${work}/out"
rm -f "${work}/hc.args"
run_bash >/dev/null 2>&1
check "hc gets the reason" hc_got exec --env OPREASON_SSH_REASON=pct:Deploy%20the%20site --on m -- make deploy

echo "== Antigravity CLI"
agent=agy
# agy_call <command> <summary>: agy's PreToolUse input for run_command
agy_call() {
  jq -cn --arg c "$1" --arg s "$2" '{toolCall: {id: "toolu_01", name: "run_command",
    args: {CommandLine: $c, WaitMsBeforeAsync: 5000, toolSummary: $s}}, stepIdx: 3, hookEventName: "PreToolUse",
    cwd: "/w", workspacePaths: ["/w"], conversationId: "c"}' >"${work}/in"
}
agy_call show-reason "Site 'build' check"
hook
check "the summary is filled through overwrite" jqe '.decision == "allow" and (.overwrite | keys) == ["CommandLine"]' \
  "${work}/out"
run_bash >/dev/null 2>&1
check "the command sees the summary as agy-summary" test "$(seen)" = "Site 'build' check|agy-summary"
agy_call "git push" "Push"
hook
check "a command that runs ssh is denied" jqe '.decision == "deny" and (.reason | contains("(git push)"))' "${work}/out"
for input in "$(agy_call make "" && cat "${work}/in")" "$(agy_call make x && sed 's/run_command/view_file/' "${work}/in")" \
  "not json"; do
  printf '%s' "${input}" >"${work}/in"
  hook
  check "every other answer is a plain allow: ${input:0:40}" test "$(cat "${work}/out")" = '{"decision":"allow"}'
done
agent=claude

echo "== cloud commands get percent-encoded OPREASON_CLOUD_REASON (never denied)"
answer Bash "aws s3 ls" "List staging buckets"
run_bash
detail="$(new_command) → $(cloud_seen)"
check "bash sees pct-encoded OPREASON_CLOUD_REASON and bash-description" \
  test "$(cloud_seen)" = "pct:List%20staging%20buckets|bash-description"
answer PowerShell "aws s3 ls" "List staging buckets"
run_pwsh
detail="$(new_command) → $(cloud_seen)"
check "pwsh sees pct-encoded OPREASON_CLOUD_REASON and powershell-description" \
  test "$(cloud_seen)" = "pct:List%20staging%20buckets|powershell-description"
answer Bash "aws s3 ls" ""
check "cloud command without description is left alone (never denied)" nothing
answer Bash "aws s3 ls" "List buckets" "${work}/hook-no-cloud.json"
run_bash
detail="$(new_command) → $(cloud_seen)"
check "cloud-reason: false skips cloud injection" test "$(cloud_seen)" = "unset|unset"
answer Bash "my-cloud status" "Check status" "${work}/hook-cloud-only.json"
run_bash
detail="$(new_command) → $(cloud_seen)"
check "cloud-commands injects even with describe: false" \
  test "$(cloud_seen)" = "pct:Check%20status|bash-description"
answer Bash "OPREASON_CLOUD_REASON='pct:custom' aws s3 ls" "Other" "${work}/hook-cloud-only.json"
check "already mentioning OPREASON_CLOUD_REASON is left alone" nothing
answer Bash "hc exec --on m -- aws s3 ls" "List buckets" "${work}/hook.json"
run_bash
detail="$(new_command) → $(hc_args)"
check "hc exec forwards both SSH and cloud reasons for cloud commands" \
  hc_got exec --env OPREASON_SSH_REASON=pct:List%20buckets --env OPREASON_SSH_REASON_SOURCE=bash-description \
  --env OPREASON_CLOUD_REASON=pct:List%20buckets --env OPREASON_CLOUD_REASON_SOURCE=bash-description \
  --on m -- aws s3 ls
unset detail

echo "== options"
"${bin}" --hook </dev/null >"${work}/out" 2>"${work}/err"
rc=$?
check "--hook alone: exit 1" test "${rc}" = 1
check "with the usage on stderr" grep -q 'op-reason --hook claude|codex|agy' "${work}/err"
"${bin}" --hook gemini </dev/null >/dev/null 2>&1
check "an agent it does not know: exit 1" test "$?" = 1
no_allow() {
  ! grep -q '"allow"' "${work}/answers"
}
check "no answer of Claude Code's hook ever allows" no_allow

finish
