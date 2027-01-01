#!/usr/bin/env bash
# shellcheck shell=bash
#
# Black-box test of a batch from WSL (op-reason --batch <file>; design 2026-12-06-batch-approval-design.md §3) with a
# fake op-reason.exe, op.exe and wslpath.
#
#   bash tests/batch.test.sh [<op-reason binary>]
#
# Needs bash, coreutils, jq, flock and setsid (util-linux). The real op-reason.exe runs batches in
# crates/op-reason-win/tests/exe.rs on Windows; here the fake follows the runner contract of a batch.
#
# ## What it checks
#
#   - --batch without exactly one file: exit 2, the usage line, nothing logged, no runner
#   - a file that is not a batch (missing, not JSON, an unknown field, no reason, more than ten calls, --reason among a
#     call's arguments, op inject without -i): exit 2, one refused (bad-batch) with args --batch <file>, no runner
#   - a batch of three: one runner (op-reason.exe --run), payload mode batch with every call (args64, reason, own,
#     command), stdin null, stderr scan, the batch's facts; stdout has each call's header and output in order; one
#     line on stderr; exit 0; a start and an end per call with ids <batch>-<n>, batch marks, each call's reason; the
#     sign-out only on the last end; op-reason-log says (batch n/N)
#   - a call that fails: its exit code, the calls after it not run (refused batch-stopped), the line says which
#   - a denied prompt: end denied, the rest batch-stopped
#   - --batch - reads the batch from stdin
#   - OPREASON_RUNNER=launcher: exit 127, refused no-exe for every call, the line that a batch needs op-reason.exe
#   - a service account token: exit 2, refused bad-batch for every call
#   - an older op-reason.exe that does not know batches: exit 1, the first call's end launcher-failed, the rest
#     batch-stopped, no line about what ran
#   - TERM during the second call: exit 143, the first call approved, the second interrupted, the third refused
#     interrupted

# No -e: a failed check must not stop the checks after it.
set -u -o pipefail

here=$(
  cd -- "$(dirname "$0")" &>/dev/null || exit
  pwd -P
)
# shellcheck source=tests/lib.sh
. "${here}/lib.sh"
bin=${1:-${OPREASON_BIN:-${here}/../target/debug/op-reason}}
bin=$(cd -- "$(dirname "${bin}")" && pwd -P)/$(basename "${bin}")
work=$(mktemp -d "${TMPDIR:-/tmp}/op-reason-batch-test.XXXXXX")
work=$(cd "${work}" && pwd -P)
trap 'rm -rf "${work}"' EXIT

export LC_ALL=C.UTF-8 OPREASON_LANG=en
export HOME=${work}/home XDG_STATE_HOME=${work}/state
export FAKE_DIR=${work}/fake
fake_bin=${work}/bin
export FAKE_WIN=${work}/winapp
mkdir -p "${HOME}" "${XDG_STATE_HOME}" "${FAKE_DIR}" "${fake_bin}" "${FAKE_WIN}" "${work}/win" "${work}/names"
export PATH=${fake_bin}:${PATH}:${FAKE_WIN}
unset WSLENV HERDR_ENV HERDR_WORKSPACE_ID HERDR_PANE_ID CLAUDE_CODE_SESSION_ID OP_SERVICE_ACCOUNT_TOKEN \
  OP_CONNECT_HOST OP_CONNECT_TOKEN XDG_RUNTIME_DIR OPREASON_RUNNER OPREASON_EXE OPREASON_POWERSHELL FAKE_EXE
export OPREASON_PROC_ROOT=${work}/noproc

op=${work}/names/op
ln -s "${bin}" "${op}"
ln -s "${bin}" "${work}/names/op-reason-log"

fake "${fake_bin}/wslpath" <<'EOF'
case $1 in
  -w) p=${2//\//\\}; printf "C:\\\\fake%s\n" "${p}" ;;
  -u) p=${2#C:\\fake}; printf "%s\n" "${p//\\//}" ;;
  *) exit 2 ;;
esac
EOF

# The fake op-reason.exe: the runner contract of a batch (the first write, a header and op per call, the status when
# each call starts and ends, stop at the first failure, the sign-out, the exit code of the call that failed).
# FAKE_EXE=old: an op-reason.exe that does not know batches.
fake "${FAKE_WIN}/op-reason.exe" <<'EOF'
d=${FAKE_DIR}
status=$(wslpath -u "$(jq -r '.status // empty' <<<"${OPREASON_PAYLOAD}")")
printf '{"started":false,"error":"","runner":"exe"}' >"${status}"
n=$(($(cat "${d}/ps.n" 2>/dev/null || echo 0) + 1))
echo "${n}" >"${d}/ps.n"
printf "%s\n" "$@" >"${d}/ps.${n}.argv"
printf "%s" "${OPREASON_PAYLOAD}" >"${d}/ps.${n}.payload"
mode=$(jq -r .mode <<<"${OPREASON_PAYLOAD}")
if [[ ${FAKE_EXE:-} == old && ${mode} == batch ]]; then
  echo "op-reason: unknown mode: batch" >&2
  printf '{"started":false,"exit":null,"error":"unknown mode: batch","window":"skipped","toast":"skipped","others":0,"signout":"skipped","lock":"skipped","runner":"exe"}' >"${status}"
  exit 1
fi
if [[ -n ${FAKE_RESOLVE_ONLY:-} ]]; then
  rc=$(jq -r '.exit // 1' <<<"${FAKE_RESOLVE_STATUS}")
  jq -cn --arg res "${FAKE_RESOLVE_STATUS}" \
    '{started: false, exit: null, error: "", window: "skipped", toast: "skipped", others: 0, signout: "skipped", lock: "held", runner: "exe", resolve: ($res | fromjson)}' >"${status}"
  exit "${rc}"
fi
op=$(wslpath -u "$(jq -r .op <<<"${OPREASON_PAYLOAD}")")
of=$(jq '.calls | length' <<<"${OPREASON_PAYLOAD}")
calls='[]'
code=0
for ((i = 0; i < of; i++)); do
  args=()
  while IFS= read -r b; do
    a=$(printf '%s' "${b}" | base64 -d; printf x)
    args+=("${a%x}")
  done < <(jq -r ".calls[${i}].args64[]" <<<"${OPREASON_PAYLOAD}")
  printf '==> [%d/%d] %s <==\n' "$((i + 1))" "${of}" "$(jq -r ".calls[${i}].command" <<<"${OPREASON_PAYLOAD}")"
  start=$(date +%s)
  running=$(jq -c --argjson s "${start}" '. + [{started: true, exit: null, start: $s, end: null, stderrMatch: null}]' <<<"${calls}")
  jq -cn --argjson c "${running}" '{started: true, error: "", window: "shown", toast: "shown", others: 0, signout: "skipped", lock: "held", runner: "exe", calls: $c}' >"${status}"
  rc=0
  "${op}" "${args[@]}" </dev/null 2>"${d}/err.$((i + 1))" || rc=$?
  cat "${d}/err.$((i + 1))" >&2
  match=null
  if grep -q '^\[ERROR\].*authorization prompt dismissed' "${d}/err.$((i + 1))"; then match='"denied"'; fi
  calls=$(jq -c --argjson rc "${rc}" --argjson s "${start}" --argjson e "$(date +%s)" --argjson m "${match}" \
    '. + [{started: true, exit: $rc, start: $s, end: $e, stderrMatch: $m}]' <<<"${calls}")
  jq -cn --argjson c "${calls}" '{started: true, error: "", window: "shown", toast: "shown", others: 0, signout: "skipped", lock: "held", runner: "exe", calls: $c}' >"${status}"
  if ((rc != 0)); then
    code=${rc}
    break
  fi
done
jq -cn --argjson c "${calls}" --argjson rc "${code}" --arg res "${FAKE_RESOLVE_STATUS-}" \
  '{started: true, exit: $rc, error: "", window: "shown", toast: "shown", others: 0, signout: "ok", lock: "held", runner: "exe", calls: $c} + (if $res == "" then {} else {resolve: ($res | fromjson)} end)' >"${status}"
exit "${code}"
EOF
touch "${FAKE_WIN}/launcher.ps1"
fake "${fake_bin}/powershell.exe" <<'EOF'
echo launcher >>"${FAKE_DIR}/launcher.ran"
exit 0
EOF

# The fake op.exe: whoami fails (no shared approval), signout succeeds; a call prints "out <args>" and "err <args>",
# fails with FAKE_FAIL_RC when an argument is FAKE_FAIL_ARG, denies when one is FAKE_DENY_ARG, sleeps FAKE_SLEEP when
# one is FAKE_SLEEP_ARG
op_exe=${work}/win/op.exe
fake "${op_exe}" <<'EOF'
case ${1-} in
  whoami | signout) echo "$*" >>"${FAKE_DIR}/op.direct"; [[ $1 == signout ]]; exit ;;
esac
echo "$*" >>"${FAKE_DIR}/op.calls"
for a in "$@"; do
  if [[ -n ${FAKE_SLEEP_ARG:-} && ${a} == "${FAKE_SLEEP_ARG}" ]]; then sleep "${FAKE_SLEEP:-5}"; fi
done
echo "out $*"
echo "err $*" >&2
for a in "$@"; do
  if [[ -n ${FAKE_DENY_ARG:-} && ${a} == "${FAKE_DENY_ARG}" ]]; then
    echo "[ERROR] 2026/12/06 10:00:00 authorization prompt dismissed, please try again" >&2
    exit 1
  fi
  if [[ -n ${FAKE_FAIL_ARG:-} && ${a} == "${FAKE_FAIL_ARG}" ]]; then exit "${FAKE_FAIL_RC:-1}"; fi
done
exit 0
EOF
export OPREASON_OP_EXE=${op_exe}

state=${XDG_STATE_HOME}/op-reason
log=${state}/log.jsonl
reset() {
  rm -rf "${FAKE_DIR:?}"/* "${state}"
}
run_op() {
  local name=$1
  shift
  rc=0
  "${op}" "$@" <"${stdin_file:-/dev/null}" >"${work}/${name}.out" 2>"${work}/${name}.err" || rc=$?
}
ps_count() {
  cat "${FAKE_DIR}/ps.n" 2>/dev/null || echo 0
}
payload_field() {
  jq -r "$1" "${FAKE_DIR}/ps.1.payload" 2>/dev/null
}
events() {
  jq -r '[.event, .id, (.why // .result // ""), ((.batch.n // "") | tostring)] | join(" ")' "${log}" 2>/dev/null
}
op_runs() {
  if [[ -e ${FAKE_DIR}/op.calls ]]; then wc -l <"${FAKE_DIR}/op.calls"; else echo 0; fi
}
# lacks <pattern> <file>: the file has no line that matches
lacks() {
  ! grep -q "$1" "$2"
}

three=${work}/three.json
cat >"${three}" <<'EOF'
{
  "reason": "clean up the duplicate API tokens",
  "calls": [
    {"args": ["read", "op://Private/api/token"]},
    {"args": ["item", "get", "deploy token", "--vault", "Private"]},
    {"args": ["item", "delete", "kv2xr7c3fy6bqpuxl5ttm4wa3e", "--vault", "Private"], "reason": "delete the older copy"}
  ]
}
EOF

echo "# usage"
reset
run_op usage --batch
check "--batch alone: exit 2" test "${rc}" = 2
check "--batch alone: the usage line" grep -q -- '--batch takes one file' "${work}/usage.err"
check "--batch alone: nothing logged, no runner" test ! -e "${log}" -a "$(ps_count)" = 0
run_op usage2 --batch a.json b.json
check "--batch with two files: exit 2" test "${rc}" = 2

echo "# files that are not a batch"
bad() {
  local name=$1 text=$2 want=$3
  reset
  printf '%s' "${text}" >"${work}/${name}.json"
  run_op "${name}" --batch "${work}/${name}.json"
  detail=$(cat "${work}/${name}.err")
  check "${name}: exit 2 and the line" grep -q -- "${want}" "${work}/${name}.err"
  check "${name}: refused bad-batch with --batch <file>, no runner" test \
    "$(jq -c '[.event, .why, .args[0]]' "${log}" 2>/dev/null)" = '["refused","bad-batch","--batch"]' -a \
    "$(ps_count)" = 0 -a "${rc}" = 2
}
bad not-json 'nope' 'is not a batch'
bad unknown-field '{"reason":"r","calls":[{"arg":["x"]}]}' "unknown field .arg"
bad no-reason '{"calls":[{"args":["whoami"]}]}' 'has no reason'
bad too-many "{\"reason\":\"r\",\"calls\":[$(printf '{"args":["whoami"]},%.0s' 1 2 3 4 5 6 7 8 9 10){\"args\":[\"whoami\"]}]}" 'has 11 calls'
bad reason-in-args '{"reason":"r","calls":[{"args":["read","--reason","x","op://a/b/c"]}]}' 'Call 1 has --reason'
bad inject-stdin '{"reason":"r","calls":[{"args":["whoami"]},{"args":["inject","-o",".env"]}]}' 'Call 2 is op inject without -i'
reset
run_op missing --batch "${work}/no-such.json"
check "a missing file: exit 2, Cannot read" grep -q 'Cannot read the batch file' "${work}/missing.err"

echo "# a batch of three"
reset
run_op three --batch "${three}"
check "exit 0" test "${rc}" = 0
check "one runner, op-reason.exe --run" test "$(ps_count)" = 1 -a "$(cat "${FAKE_DIR}/ps.1.argv")" = --run
check "payload mode batch, stdin null, stderr scan" test \
  "$(payload_field '[.mode, .stdin, .stderr, (.args64 | length)] | join(" ")')" = "batch null scan 0"
check "payload calls: three, with their reasons and own" test \
  "$(payload_field '[.calls[] | "\(.own):\(.reason)"] | join("|")')" = \
  "false:clean up the duplicate API tokens|false:clean up the duplicate API tokens|true:delete the older copy"
check "payload calls: the commands" test \
  "$(payload_field '.calls[1].command')" = 'op item get "deploy token" --vault Private'
check "payload calls: args64" test \
  "$(payload_field '.calls[1].args64[2]' | base64 -d)" = "deploy token"
check "payload facts: the batch's reason and the first command" test \
  "$(payload_field '[.facts.reason, .facts.command] | join("|")')" = \
  "clean up the duplicate API tokens|op read op://Private/api/token"
check "payload facts: the references of every call" test "$(payload_field '.facts.refs.list | join(" ")')" = \
  "op://Private/api/token"
check "payload calls: per-step refs and targets" test \
  "$(payload_field '[.calls[0].refs.list[0], .calls[1].target.item, .calls[1].target.vault, .calls[2].target.item] | join("|")')" = \
  "op://Private/api/token|deploy token|Private|kv2xr7c3fy6bqpuxl5ttm4wa3e"
expected_out=$(
  cat <<'EOF'
==> [1/3] op read op://Private/api/token <==
out read op://Private/api/token
==> [2/3] op item get "deploy token" --vault Private <==
out item get deploy token --vault Private
==> [3/3] op item delete kv2xr7c3fy6bqpuxl5ttm4wa3e --vault Private <==
out item delete kv2xr7c3fy6bqpuxl5ttm4wa3e --vault Private
EOF
)
detail=$(cat "${work}/three.out")
check "stdout: each call's header and output, in order" test "$(cat "${work}/three.out")" = "${expected_out}"
detail=$(cat "${work}/three.err")
check "stderr: op's lines, then one line about the batch" test "$(tail -n 1 "${work}/three.err")" = \
  "op-reason: the batch ran all 3 calls."
id=$(jq -r 'select(.event == "start" and .batch.n == 1) | .batch.id' "${log}")
detail=$(events)
check "records: start and end per call, ids <batch>-<n>" test "$(events | tr '\n' ';')" = \
  "start ${id}-1  1;end ${id}-1 approved ;start ${id}-2  2;end ${id}-2 approved ;start ${id}-3  3;end ${id}-3 approved ;"
check "records: the batch marks" test \
  "$(jq -r 'select(.event == "start") | "\(.batch.n)/\(.batch.of) \(.batch.reason)"' "${log}" | sort -u | wc -l)" = 3 -a \
  "$(jq -r 'select(.event == "start" and .batch.n == 3) | .batch.of' "${log}")" = 3
check "records: each call's reason" test \
  "$(jq -r 'select(.event == "start") | .reason' "${log}" | tr '\n' '|')" = \
  "clean up the duplicate API tokens|clean up the duplicate API tokens|delete the older copy|"
check "records: the sign-out on the last end only" test \
  "$(jq -r 'select(.event == "end") | .signout // "null"' "${log}" | tr '\n' ' ')" = "null null ok "
check "records: runner exe, the batch's window" test \
  "$(jq -r 'select(.event == "end") | "\(.runner) \(.window)"' "${log}" | sort -u)" = "exe shown"
check "op-reason-log says (batch n/N)" grep -q 'approved (batch 3/3)' <("${work}/names/op-reason-log" --all)
check "nothing left in the state directory" test -z "$(ls -A "${state}/run" 2>/dev/null)" -a ! -e "${state}/current.json"

echo "# a call that fails"
reset
FAKE_FAIL_ARG="deploy token" FAKE_FAIL_RC=5 run_op fail --batch "${three}"
check "exit: the code of the call that failed" test "${rc}" = 5
check "the third call did not run" test "$(op_runs)" = 2
detail=$(events)
check "records: approved, failed, then refused batch-stopped" test \
  "$(jq -r '.why // .result // .event' "${log}" | tr '\n' ' ')" = "start approved start failed batch-stopped "
check "records: the sign-out on the end of the call that failed" test \
  "$(jq -r 'select(.event == "end") | .signout // "null"' "${log}" | tr '\n' ' ')" = "null ok "
check "the line says which call failed" grep -q 'call 2 of 3 failed (exit 5); the calls after it were not run.' "${work}/fail.err"

echo "# a denied prompt"
reset
FAKE_DENY_ARG="op://Private/api/token" run_op deny --batch "${three}"
check "exit 1, only the first call ran" test "${rc}" = 1 -a "$(op_runs)" = 1
check "records: denied, then batch-stopped twice" test \
  "$(jq -r '.why // .result // .event' "${log}" | tr '\n' ' ')" = "start denied batch-stopped batch-stopped "

echo "# --batch - reads stdin"
reset
stdin_file=${three} run_op stdin --batch -
check "exit 0, three calls" test "${rc}" = 0 -a "$(op_runs)" = 3

echo "# the launcher runs one call at a time"
reset
OPREASON_RUNNER=launcher run_op launcher --batch "${three}"
check "exit 127" test "${rc}" = 127
check "refused no-exe for every call, no runner" test \
  "$(jq -r '.why' "${log}" | tr '\n' ' ')" = "no-exe no-exe no-exe " -a "$(ps_count)" = 0 -a ! -e "${FAKE_DIR}/launcher.ran"
check "the line that a batch needs op-reason.exe" grep -q 'A batch needs op-reason.exe' "${work}/launcher.err"

echo "# a service account token"
reset
OP_SERVICE_ACCOUNT_TOKEN=x run_op service --batch "${three}"
check "exit 2, refused bad-batch for every call, no runner" test "${rc}" = 2 -a \
  "$(jq -r '.why' "${log}" | tr '\n' ' ')" = "bad-batch bad-batch bad-batch " -a "$(ps_count)" = 0
check "the line about service accounts" grep -q 'OP_SERVICE_ACCOUNT_TOKEN' "${work}/service.err"

echo "# an older op-reason.exe"
reset
FAKE_EXE=old run_op old --batch "${three}"
check "exit 1, no op.exe" test "${rc}" = 1 -a "$(op_runs)" = 0
check "records: the first call launcher-failed, the rest batch-stopped" test \
  "$(jq -r '.why // .result // .event' "${log}" | tr '\n' ' ')" = "start launcher-failed batch-stopped batch-stopped "
check "no line about what ran" lacks 'the batch ran\|failed (exit' "${work}/old.err"

echo "# TERM during the second call"
reset
FAKE_SLEEP_ARG="deploy token" FAKE_SLEEP=5 setsid "${op}" --batch "${three}" </dev/null >"${work}/term.out" 2>"${work}/term.err" &
pid=$!
for ((i = 0; i < 100; i++)); do
  [[ $(op_runs) -ge 2 ]] && break
  sleep 0.05
done
kill -TERM "${pid}"
rc=0
wait "${pid}" || rc=$?
check "exit 143" test "${rc}" = 143
detail=$(cat "${log}" 2>/dev/null)
check "records: the first approved, the second interrupted, the third refused interrupted" test \
  "$(jq -r '.why // .result // .event' "${log}" | tr '\n' ' ')" = "start approved start interrupted interrupted "

echo "# pre-stage resolution in a batch"
reset
FAKE_RESOLVE_STATUS='{"start":10,"end":11,"commands":[["item","list","--vault","Private","--include-archive","--format","json"]],"result":"approved","exit":0,"window":"shown","toast":"shown","others":0,"signout":"ok","matched":3,"missing":0,"ambiguous":0}' \
  run_op bresok --batch "${three}"
check "batch with pre-stage: event=resolve written before call records" test \
  "$(jq -r '.event' "${log}" | head -n 1)" = "resolve" -a \
  "$(jq -r 'select(.event == "start" and .batch.n == 2) | .target.item' "${log}")" = "deploy token"
reset
FAKE_RESOLVE_ONLY=1 \
  FAKE_RESOLVE_STATUS='{"start":10,"end":11,"commands":[["item","list","--vault","Private","--include-archive","--format","json"]],"result":"denied","exit":1,"window":"shown","toast":"shown","others":0,"signout":"ok","matched":0,"missing":0,"ambiguous":0}' \
  run_op bresdeny --batch "${three}"
check "batch with denied pre-stage: resolve denied + refused resolve-stopped for all 3 calls" test \
  "${rc}" = 1 -a "$(op_runs)" = 0 -a \
  "$(jq -r '.why // .result // .event' "${log}" | tr '\n' ' ')" = "denied resolve-stopped resolve-stopped resolve-stopped "

finish
