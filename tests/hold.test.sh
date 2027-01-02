#!/usr/bin/env bash
# shellcheck shell=bash
#
# Black-box test of calls approved ahead from WSL (op-reason --pre-approve <file>; design
# 2026-12-06-batch-approval-design.md §4) with a fake op-reason.exe, op.exe and wslpath, and a fake /proc.
#
#   bash tests/hold.test.sh [<op-reason binary>]
#
# Needs bash, coreutils and jq. The holder itself (op-reason.exe --hold) runs in crates/op-reason-win/tests/exe.rs on
# Windows; here the fake op-reason.exe answers as the runner does after it asked the holder.
#
# ## What it checks
#
#   - --pre-approve without one word, and a file that cannot be pre-approved (one call, op run, two accounts, minutes
#     out of range): exit 2, refused (bad-pre-approval), no runner
#   - a pre-approval: one runner with payload mode pre-approve, every call, who (Claude Code's PID, start time and
#     session from /proc), the end (now + minutes), the WSL state directory as a Windows path, stdin null; the first
#     call's start and end (its pre-approval mark, the holder's sign-out "held"), the pre-approval's start record, the
#     line that says until when; OPREASON_HOLD_SECONDS shortens it
#   - a first call that is denied: the line that the pre-approval did not start, no start record of it
#   - OPREASON_RUNNER=launcher: exit 127, refused no-exe, no runner
#   - a desktop call carries who in its payload; one that the holder ran (the status's hold.passed) ends as passed with
#     the pre-approval's mark and one line on stderr; one that failed in the holder ends as failed with the mark
#   - --pre-approve end runs op-reason.exe --pre-approve end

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
work=$(mktemp -d "${TMPDIR:-/tmp}/op-reason-hold-test.XXXXXX")
work=$(cd "${work}" && pwd -P)
trap 'rm -rf "${work}"' EXIT

export LC_ALL=C.UTF-8 OPREASON_LANG=en
export HOME=${work}/home XDG_STATE_HOME=${work}/state
export FAKE_DIR=${work}/fake
fake_bin=${work}/bin
export FAKE_WIN=${work}/winapp
mkdir -p "${HOME}" "${XDG_STATE_HOME}" "${FAKE_DIR}" "${fake_bin}" "${FAKE_WIN}" "${work}/win" "${work}/names"
export PATH=${fake_bin}:${PATH}:${FAKE_WIN}
unset WSLENV HERDR_ENV HERDR_WORKSPACE_ID HERDR_PANE_ID OP_SERVICE_ACCOUNT_TOKEN OP_CONNECT_HOST OP_CONNECT_TOKEN \
  XDG_RUNTIME_DIR OPREASON_RUNNER OPREASON_EXE OPREASON_POWERSHELL OPREASON_HOLD_SECONDS FAKE_HOLD
export CLAUDE_CODE_SESSION_ID=sess-7

op=${work}/names/op
ln -s "${bin}" "${op}"

# A fake /proc: the wrapper (1000) under bash (999) under claude (998, started at tick 4242); field 22 is the start
proc=${work}/proc
stat_line() {
  printf '%s (%s) S %s %s\n' "$1" "$2" "$3" "$(printf '0 %.0s' {1..17})$4"
}
for p in "1000 op 999 5000" "999 bash 998 4800" "998 claude 1 4242"; do
  read -r pid comm ppid start <<<"${p}"
  mkdir -p "${proc}/${pid}"
  stat_line "${pid}" "${comm}" "${ppid}" "${start}" >"${proc}/${pid}/stat"
  echo "${comm}" >"${proc}/${pid}/comm"
done
export OPREASON_PROC_ROOT=${proc} OPREASON_PROC_START=1000

fake "${fake_bin}/wslpath" <<'EOF'
case $1 in
  -w) p=${2//\//\\}; printf "C:\\\\fake%s\n" "${p}" ;;
  -u) p=${2#C:\\fake}; printf "%s\n" "${p//\\//}" ;;
  *) exit 2 ;;
esac
EOF

# The fake op-reason.exe. With --pre-approve end: records its arguments. With a payload: records it; mode pre-approve
# runs the first call's op and answers as the runner does after the holder ran it (FAKE_HOLD=denied: the holder had no
# session); mode desktop runs op and, with FAKE_HOLD=passed or failed, answers as for a call that the holder ran.
fake "${FAKE_WIN}/op-reason.exe" <<'EOF'
d=${FAKE_DIR}
if [[ ${1-} == --pre-approve ]]; then
  printf "%s\n" "$@" >"${d}/end.argv"
  echo "op-reason: ended the pre-approval and signed out." >&2
  exit 0
fi
status=$(wslpath -u "$(jq -r '.status // empty' <<<"${OPREASON_PAYLOAD}")")
printf '{"started":false,"error":"","runner":"exe"}' >"${status}"
n=$(($(cat "${d}/ps.n" 2>/dev/null || echo 0) + 1))
echo "${n}" >"${d}/ps.n"
printf "%s" "${OPREASON_PAYLOAD}" >"${d}/ps.${n}.payload"
mode=$(jq -r .mode <<<"${OPREASON_PAYLOAD}")
op=$(wslpath -u "$(jq -r .op <<<"${OPREASON_PAYLOAD}")")
key=.args64
[[ ${mode} == pre-approve ]] && key=.calls[0].args64
args=()
while IFS= read -r b; do
  a=$(printf '%s' "${b}" | base64 -d; printf x)
  args+=("${a%x}")
done < <(jq -r "${key}[]" <<<"${OPREASON_PAYLOAD}")
rc=0
"${op}" "${args[@]}" </dev/null || rc=$?
until=$(jq -r '.hold.until // 0' <<<"${OPREASON_PAYLOAD}")
of=$(jq '.calls | length' <<<"${OPREASON_PAYLOAD}")
case ${mode}:${FAKE_HOLD:-} in
  pre-approve:denied)
    hold='{"id":"h1","n":1,"of":'"${of}"',"reason":"r","passed":false,"held":false,"until":'"${until}"',"left":'"${of}"',"why":"denied"}'
    signout='"not-signed-in"' match='"denied"' rc=1
    ;;
  pre-approve:*)
    hold='{"id":"h1","n":1,"of":'"${of}"',"reason":"r","passed":false,"held":true,"until":'"${until}"',"left":'"$((of - 1))"',"why":""}'
    signout='"held"' match=null
    ;;
  desktop:passed | desktop:failed)
    [[ ${FAKE_HOLD} == failed ]] && rc=4
    hold='{"id":"h1","n":2,"of":3,"reason":"tidy up","passed":true,"held":true,"until":2000000000,"left":1,"why":""}'
    signout='"held"' match=null
    ;;
  *) hold=null signout='"ok"' match=null ;;
esac
jq -cn --argjson rc "${rc}" --argjson hold "${hold}" --argjson so "${signout}" --argjson m "${match}" --arg res "${FAKE_RESOLVE_STATUS-}" \
  '{started: true, exit: $rc, error: "", window: (if $hold.passed then "skipped" else "shown" end), toast: "shown", others: 0, signout: $so, lock: "held", runner: "exe", stderrMatch: $m} + (if $hold == null then {} else {hold: $hold} end) + (if $res == "" then {} else {resolve: ($res | fromjson)} end)' >"${status}"
exit "${rc}"
EOF
touch "${FAKE_WIN}/launcher.ps1"
fake "${fake_bin}/powershell.exe" <<'EOF'
echo launcher >>"${FAKE_DIR}/launcher.ran"
exit 0
EOF

op_exe=${work}/win/op.exe
fake "${op_exe}" <<'EOF'
case ${1-} in
  whoami | signout) echo "$*" >>"${FAKE_DIR}/op.direct"; [[ $1 == signout ]]; exit ;;
esac
echo "$*" >>"${FAKE_DIR}/op.calls"
echo "out $*"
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
  "${op}" "$@" </dev/null >"${work}/${name}.out" 2>"${work}/${name}.err" || rc=$?
}
ps_count() {
  cat "${FAKE_DIR}/ps.n" 2>/dev/null || echo 0
}
payload_field() {
  jq -r "$1" "${FAKE_DIR}/ps.${2:-1}.payload" 2>/dev/null
}

ahead=${work}/ahead.json
cat >"${ahead}" <<'EOF'
{
  "reason": "tidy up the test items",
  "minutes": 2,
  "calls": [
    {"args": ["item", "get", "first"]},
    {"args": ["item", "get", "second"], "reason": "read the second one"},
    {"args": ["item", "delete", "third"], "reason": "delete the third one"}
  ]
}
EOF

echo "# usage and files that cannot be pre-approved"
reset
run_op usage --pre-approve
check "--pre-approve alone: exit 2, the usage line, nothing logged" test "${rc}" = 2 -a ! -e "${log}"
check "--pre-approve alone: the usage line" grep -q -- '--pre-approve takes one file' "${work}/usage.err"
bad() {
  local name=$1 text=$2 want=$3
  reset
  printf '%s' "${text}" >"${work}/${name}.json"
  run_op "${name}" --pre-approve "${work}/${name}.json"
  detail=$(cat "${work}/${name}.err")
  check "${name}: exit 2 and the line" grep -q -- "${want}" "${work}/${name}.err"
  check "${name}: refused bad-pre-approval, no runner" test \
    "$(jq -r .why "${log}" 2>/dev/null)" = bad-pre-approval -a "$(ps_count)" = 0 -a "${rc}" = 2
}
bad one-call '{"reason":"r","calls":[{"args":["item","get","a"]}]}' 'needs two calls or more'
bad op-run '{"reason":"r","calls":[{"args":["item","get","a"]},{"args":["run","--","env"]}]}' 'runs op run, which cannot be approved ahead'
bad accounts '{"reason":"r","calls":[{"args":["item","get","a","--account","x"]},{"args":["item","get","b"]}]}' 'different accounts'
bad minutes '{"reason":"r","minutes":11,"calls":[{"args":["item","get","a"]},{"args":["item","get","b"]}]}' 'from 1 to 10'

echo "# a pre-approval"
reset
before=$(date +%s)
run_op ahead --pre-approve "${ahead}"
after=$(date +%s)
detail=$(cat "${work}/ahead.err")
check "exit 0, the first call ran" test "${rc}" = 0 -a "$(cat "${FAKE_DIR}/op.calls" 2>/dev/null)" = "item get first"
check "stdout: the first call's output" test "$(cat "${work}/ahead.out")" = "out item get first"
check "one runner, payload mode pre-approve with every call" test \
  "$(ps_count)" = 1 -a "$(payload_field '[.mode, (.calls | length), .stdin] | join(" ")')" = "pre-approve 3 null"
check "payload calls carry per-step targets and start records first target" test \
  "$(payload_field '[.calls[0].target.item, .calls[1].target.item, .calls[2].target.item] | join("|")')" = "first|second|third" \
  -a "$(jq -r 'select(.event == "start") | .target.item' "${log}")" = "first"
check "payload who: Claude Code's PID, start and session" test "$(payload_field .who)" = "claude:998:4242:sess-7"
until=$(payload_field .hold.until)
check "payload end: now + 2 minutes" test "${until}" -ge $((before + 120)) -a "${until}" -le $((after + 120))
check "payload: the state directory as a Windows path, the caller and the session" test \
  "$(payload_field '[.hold.logDir, .hold.caller.type, .hold.session] | join(" ")')" = \
  "C:\\fake${state//\//\\} claude sess-7"
check "the first call's start and end, with the mark and the holder's sign-out" test \
  "$(jq -r 'select(.event == "end") | [.result, .signout, .hold.id, .hold.n, .hold.of] | map(tostring) | join(" ")' "${log}")" = \
  "approved held h1 1 3"
check "the pre-approval's start record: the calls and the end" test \
  "$(jq -r 'select(.event == "pre-approval") | [.what, (.calls | length), .until, .reason] | map(tostring) | join("|")' "${log}")" = \
  "start|3|${until}|tidy up the test items"
check "the line says until when" grep -q 'calls 2–3 of the pre-approval may run until' "${work}/ahead.err"
reset
OPREASON_HOLD_SECONDS=5 run_op short --pre-approve "${ahead}"
check "OPREASON_HOLD_SECONDS shortens it" test "$(payload_field .hold.until)" -le $(($(date +%s) + 5))

echo "# a denied first call"
reset
FAKE_HOLD=denied run_op denied --pre-approve "${ahead}"
check "exit 1 and the line that it did not start" grep -q 'the pre-approval did not start (denied)' "${work}/denied.err"
check "no start record of a pre-approval" test -z "$(jq -r 'select(.event == "pre-approval")' "${log}")"
check "the first call ends denied" test "$(jq -r 'select(.event == "end") | .result' "${log}")" = denied

echo "# the launcher"
reset
OPREASON_RUNNER=launcher run_op launcher --pre-approve "${ahead}"
check "exit 127, refused no-exe, no runner" test "${rc}" = 127 -a "$(jq -r .why "${log}")" = no-exe -a \
  "$(ps_count)" = 0 -a ! -e "${FAKE_DIR}/launcher.ran"
check "the line that it needs op-reason.exe" grep -q 'Calls approved ahead need op-reason.exe' "${work}/launcher.err"

echo "# later calls"
reset
run_op plain --reason "read the second one" item get second
check "a desktop call's payload says who calls" test "$(payload_field .who)" = "claude:998:4242:sess-7"
check "a call that the holder did not run ends as usual" test "$(jq -r 'select(.event == "end") | .result' "${log}")" = approved
reset
FAKE_HOLD=passed run_op passed --reason "read the second one" item get second
check "a call that the holder ran: exit 0" test "${rc}" = 0
check "it ends passed, with the pre-approval's mark" test \
  "$(jq -r 'select(.event == "end") | [.result, .window, .signout, .hold.id, .hold.n, .hold.of] | map(tostring) | join(" ")' "${log}")" = \
  "passed skipped held h1 2 3"
check "one line says it ran without a window" grep -q 'ran without a window: call 2 of 3 of the pre-approval' "${work}/passed.err"
reset
FAKE_HOLD=failed run_op failed --reason "read the second one" item get second
check "a call that failed in the holder: its exit code, failed with the mark" test "${rc}" = 4 -a \
  "$(jq -r 'select(.event == "end") | [.result, .hold.n] | map(tostring) | join(" ")' "${log}")" = "failed 2"

echo "# --pre-approve end"
reset
FAKE_RESOLVE_STATUS='{"start":50,"end":51,"commands":[["item","list","--include-archive","--format","json"]],"result":"approved","exit":0,"window":"shown","toast":"shown","others":0,"signout":"ok","matched":3,"missing":0,"ambiguous":0}' \
  run_op aheadres --pre-approve "${ahead}"
check "pre-approval with pre-stage logs event=resolve" test \
  "$(jq -r 'select(.event == "resolve") | [.result, .signout, .matched] | map(tostring) | join(" ")' "${log}")" = "approved ok 3"
reset
run_op end --pre-approve end
check "it runs op-reason.exe --pre-approve end" test "$(tr '\n' ' ' <"${FAKE_DIR}/end.argv" 2>/dev/null)" = "--pre-approve end " -a "${rc}" = 0
check "and passes its line on" grep -q 'ended the pre-approval' "${work}/end.err"

finish
