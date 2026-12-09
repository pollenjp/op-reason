#!/usr/bin/env bash
# shellcheck shell=bash
#
# Black-box test of op-reason-ssh (the op-reason binary called by that name; design
# docs/superpowers/specs/2026-11-17-ssh-relay-design.md §7) with a fake ssh.exe, a fake herdr and a fake /proc.
#
#   bash tests/ssh.test.sh [<op-reason binary>]
#
# Needs bash, coreutils, jq and cmp. No real ssh.exe, no relay (the relay is tested on Windows by
# crates/op-reason-win/tests/relay.rs).
#
# ## What it checks
#
#   - ssh.exe gets the facts first (-o#OPREASON_SSH_CALL=<base64>, an option OpenSSH reads as a comment), then the
#     arguments unchanged (spaces, an empty one, --, -V, non-ASCII); binary stdin comes out whole on stdout, stderr is
#     ssh.exe's alone, and the exit code is ssh.exe's
#   - nothing of op-reason's in ssh.exe's environment (SendEnv could send it to the server): no OPREASON_SSH_CALL, no
#     OPREASON_SSH_REASON or OPREASON_SSH_REASON_SOURCE, and WSLENV keeps the caller's items without the OPREASON_ ones
#   - the facts from a fake /proc (OPREASON_PROC_ROOT, OPREASON_PROC_START): the rule, the root and the shell with their
#     PIDs and start times, the caller (a person, or Claude Code with its PID and session), herdr's workspace label and
#     pane, the repository and branch, the distribution and the normalized reason, and where the reason came from
#     (OPREASON_SSH_REASON_SOURCE, kept with a reason only); a reason that the hook passed on (pct:…) decoded before
#     it is shown (a U+202E in it as <U+202E>); ASCII JSON
#   - the root's line whole, masked, with its length (cmd_chars), for the relay's full text; a line too long for the
#     command line (the facts at most 24000 characters, some 23,900 here) cut to fit, longer than the records' 1000
#     characters
#   - the root's line masked inside a shell's string (bash -c "op read --session …"); U+202E in the root's line and in
#     the reason shows as <U+202E>, and the line's length counts it
#   - a command line with no room left for the facts: ssh.exe runs without them, the arguments unchanged
#   - a /proc it cannot read: ssh.exe still runs, without the facts
#   - OPREASON_SSH_EXE chooses ssh.exe; no ssh.exe at all: exit 127 and one line on stderr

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

mkdir -p "${work}/bin" "${work}/rec" "${work}/other"
ln -s "${bin}" "${work}/bin/op-reason-ssh"

# The fake ssh.exe: records its arguments (NUL after each), WSLENV, OPREASON_SSH_CALL, OPREASON_SSH_REASON and
# OPREASON_SSH_REASON_SOURCE, copies stdin to stdout, writes one line on stderr and exits with FAKE_RC.
fake "${work}/bin/ssh.exe" <<'EOF'
dir=${FAKE_SSH_DIR:?}
printf '%s\0' "$@" >"${dir}/args"
printf '%s' "${WSLENV-<unset>}" >"${dir}/wslenv"
printf '%s' "${OPREASON_SSH_CALL-<unset>}" >"${dir}/env-call"
printf '%s' "${OPREASON_SSH_REASON-<unset>}" >"${dir}/env-reason"
printf '%s' "${OPREASON_SSH_REASON_SOURCE-<unset>}" >"${dir}/env-source"
echo "${FAKE_SSH_NAME:-ssh.exe}" >"${dir}/which"
cat
echo "FAKE-SSH-ERR" >&2
exit "${FAKE_RC:-0}"
EOF
cp "${work}/bin/ssh.exe" "${work}/other/ssh-other.exe"

fake "${work}/bin/herdr" <<'EOF'
if [[ $1 == workspace && $2 == get && $3 == w1 ]]; then
  echo '{"result":{"workspace":{"label":"デプロイ"}}}'
fi
EOF

# A repository for the place: origin o/r, branch feat/x
repo="${work}/repo"
mkdir -p "${repo}/.git" "${repo}/sub"
echo 'ref: refs/heads/feat/x' >"${repo}/.git/HEAD"
printf '[remote "origin"]\n\turl = git@github.com:o/r.git\n' >"${repo}/.git/config"

# proc_entry <root> <pid> <comm> <ppid> <start> <argv>...: one process of a fake /proc (stat, comm, cmdline)
proc_entry() {
  local root=$1 pid=$2 comm=$3 ppid=$4 start=$5
  shift 5
  mkdir -p "${root}/${pid}"
  printf '%d (%s) S %d 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 0 %d 0 0\n' "${pid}" "${comm}" "${ppid}" "${start}" \
    >"${root}/${pid}/stat"
  printf '%s\n' "${comm}" >"${root}/${pid}/comm"
  printf '%s\0' "$@" >"${root}/${pid}/cmdline"
}

person="${work}/proc-person"
proc_entry "${person}" 1000 op-reason-ssh 999 300 op-reason-ssh host
proc_entry "${person}" 999 git 998 200 git push origin feat/x
proc_entry "${person}" 998 fish 1 100 fish

claude="${work}/proc-claude"
proc_entry "${claude}" 2000 op-reason-ssh 1999 400 op-reason-ssh host
proc_entry "${claude}" 1999 git 1998 300 git fetch
proc_entry "${claude}" 1998 bash 1997 200 /bin/bash -c -l "eval 'git fetch'"
proc_entry "${claude}" 1997 claude 1996 100 claude
proc_entry "${claude}" 1996 fish 1 50 fish

# ssh started by the user's service manager itself (a unit's ExecStart): a launcher as the client's parent
unit="${work}/proc-unit"
proc_entry "${unit}" 4000 op-reason-ssh 3999 400 op-reason-ssh -N bastion
proc_entry "${unit}" 3999 systemd 1 100 /lib/systemd/systemd --user

# Claude Code's long command (3000 characters after the assignment) and one too long for the call (39000)
pad=$(printf 'x%.0s' $(seq 3000))
long="${work}/proc-long"
proc_entry "${long}" 3000 op-reason-ssh 2999 400 op-reason-ssh host
proc_entry "${long}" 2999 bash 2998 200 /bin/bash -c "ssh host env API_TOKEN=s3cret deploy ${pad}"
proc_entry "${long}" 2998 claude 1 100 claude
huge_arg="ssh host ${pad}${pad}${pad}${pad}${pad}${pad}${pad}${pad}${pad}${pad}${pad}${pad}${pad}"
huge_line="bash -c \"${huge_arg}\""
huge="${work}/proc-huge"
proc_entry "${huge}" 3000 op-reason-ssh 2999 400 op-reason-ssh host
proc_entry "${huge}" 2999 bash 2998 200 /bin/bash -c "${huge_arg}"
proc_entry "${huge}" 2998 claude 1 100 claude

# run [env assignments...] -- <op-reason-ssh arguments...>: runs op-reason-ssh from the repository's subdirectory with
# the fake ssh.exe first in PATH; stdin from ${work}/in, stdout to ${work}/stdout, stderr to ${work}/stderr; sets rc.
run() {
  local -a envs=()
  while [[ $1 != -- ]]; do
    envs+=("$1")
    shift
  done
  shift
  rm -f "${work}/rec/"*
  (
    cd "${repo}/sub" || exit 99
    env -u OPREASON_SSH_CALL -u OPREASON_SSH_REASON -u OPREASON_SSH_EXE -u CLAUDE_CODE_SESSION_ID -u HERDR_ENV -u WSLENV \
      -u OPREASON_SSH_REASON_SOURCE \
      PATH="${work}/bin:${PATH}" FAKE_SSH_DIR="${work}/rec" HOME="${work}" WSL_DISTRO_NAME=Ubuntu-Test \
      "${envs[@]}" "${work}/bin/op-reason-ssh" "$@" <"${work}/in" >"${work}/stdout" 2>"${work}/stderr"
  )
  rc=$?
  facts
}

# facts: splits the arguments ssh.exe got into the facts (the first one, when it starts with the prefix: its base64
# decoded into rec/call, else rec/call says <none>) and the rest (rec/rest, NUL after each)
facts() {
  local -a got=()
  local a
  if [[ -e ${work}/rec/args ]]; then
    while IFS= read -r -d '' a; do
      got+=("${a}")
    done <"${work}/rec/args"
  fi
  if [[ ${got[0]-} == "${prefix}"* ]]; then
    printf '%s' "${got[0]#"${prefix}"}" | base64 -d >"${work}/rec/call" 2>/dev/null
    got=("${got[@]:1}")
  else
    printf '<none>' >"${work}/rec/call"
  fi
  if ((${#got[@]} > 0)); then printf '%s\0' "${got[@]}"; fi >"${work}/rec/rest"
}
prefix='-o#OPREASON_SSH_CALL='

call_field() {
  jq -r "$1" "${work}/rec/call"
}

# is_json <file>: the file holds one JSON value
is_json() {
  jq -e . "$1" >/dev/null
}

# not_in_call <text>: the call does not hold the text
not_in_call() {
  ! grep -qF -- "$1" "${work}/rec/call"
}

# ascii_only <file>: no byte outside the printable ASCII range
ascii_only() {
  ! LC_ALL=C grep -q '[^ -~]' "$1"
}

echo "== arguments, streams and the exit code"
head -c 200000 /dev/urandom >"${work}/in"
args=(-o 'SendEnv=GIT_PROTOCOL' '' 'git@github.com' "git-upload-pack 'me/r.git'" -- 'a  b' '日本語' -V)
run OPREASON_PROC_ROOT="${person}" OPREASON_PROC_START=1000 FAKE_RC=7 -- "${args[@]}"
printf '%s\0' "${args[@]}" >"${work}/want-args"
check "the exit code is ssh.exe's (7)" test "${rc}" = 7
check "ssh.exe gets the facts first" test "$(head -c "${#prefix}" "${work}/rec/args")" = "${prefix}"
check "then the arguments unchanged" cmp -s "${work}/want-args" "${work}/rec/rest"
check "binary stdin comes out whole" cmp -s "${work}/in" "${work}/stdout"
detail=$(cat "${work}/stderr")
check "stderr is ssh.exe's alone" test "$(cat "${work}/stderr")" = FAKE-SSH-ERR
unset detail

echo "== The facts of a person's command"
: >"${work}/in"
run OPREASON_PROC_ROOT="${person}" OPREASON_PROC_START=1000 WSLENV='FOO/u:OPREASON_SSH_REASON/u:BAR:OPREASON_X' \
  OPREASON_SSH_CALL=stale OPREASON_SSH_REASON=$'  push\tthe  fix\nto review  ' HERDR_ENV=1 HERDR_WORKSPACE_ID=w1 \
  HERDR_PANE_ID=w1:p2 -- host
detail=$(cat "${work}/rec/call")
check "the call is JSON" is_json "${work}/rec/call"
check "it is ASCII" ascii_only "${work}/rec/call"
check "WSLENV keeps the caller's items without op-reason's" test "$(cat "${work}/rec/wslenv")" = 'FOO/u:BAR'
check "no OPREASON_SSH_CALL or OPREASON_SSH_REASON in ssh.exe's environment" \
  test "$(cat "${work}/rec/env-call") $(cat "${work}/rec/env-reason")" = '<unset> <unset>'
check "the arguments after the facts" test "$(tr '\0' ' ' <"${work}/rec/rest")" = 'host '
check "version 1, the distribution" test "$(call_field '"\(.v) \(.distro)"')" = '1 Ubuntu-Test'
check "rule 2: the root is the shell's child (git, pid 999, start 200)" \
  test "$(call_field '"\(.rule) \(.root.pid) \(.root.start) \(.root.name)"')" = 'shell 999 200 git'
check "the root's command line" test "$(call_field .root.cmd)" = 'git push origin feat/x'
check "the shell (fish, pid 998, start 100)" test "$(call_field '"\(.shell.pid) \(.shell.start) \(.shell.name)"')" = '998 100 fish'
check "a person, no Claude Code" test "$(call_field '"\(.caller.type) \(.caller.claude_pid)"')" = 'human null'
check "herdr's label and pane" test "$(call_field '"\(.caller.herdr.label) \(.caller.herdr.pane)"')" = 'デプロイ w1:p2'
check "the repository and branch" test "$(call_field '"\(.caller.repo) \(.caller.branch)"')" = 'o/r feat/x'
# shellcheck disable=SC2088 # the literal ~ that op-reason-ssh writes for the home directory
check "the directory with ~" test "$(call_field .caller.cwd)" = '~/repo/sub'
check "the reason, normalized" test "$(call_field .reason)" = 'push the fix to review'
check "a reason given as such has no source" test "$(call_field .reason_source)" = null
unset detail

echo "== The facts of an ssh that a launcher started"
run OPREASON_PROC_ROOT="${unit}" OPREASON_PROC_START=4000 -- -N bastion
detail=$(cat "${work}/rec/call")
check "rule client: the root is op-reason-ssh itself (pid 4000), not systemd" \
  test "$(call_field '"\(.rule) \(.root.pid) \(.root.name)"')" = 'client 4000 op-reason-ssh'
check "no shell for rule client" test "$(call_field .shell)" = null
check "a program" test "$(call_field .caller.type)" = program
unset detail

echo "== where the reason came from"
run OPREASON_PROC_ROOT="${claude}" OPREASON_PROC_START=2000 OPREASON_SSH_REASON='Deploy the site' \
  OPREASON_SSH_REASON_SOURCE=bash-description -- host
detail=$(cat "${work}/rec/call")
check "the source next to the reason" \
  test "$(call_field '"\(.reason) / \(.reason_source)"')" = 'Deploy the site / bash-description'
check "in the facts on the command line, not in ssh.exe's environment" \
  test "$(cat "${work}/rec/env-reason") $(cat "${work}/rec/env-source")" = '<unset> <unset>'
run OPREASON_PROC_ROOT="${claude}" OPREASON_PROC_START=2000 OPREASON_SSH_REASON_SOURCE=bash-description -- host
detail=$(cat "${work}/rec/call")
check "no reason: no source either" test "$(call_field .reason_source)" = null
run OPREASON_PROC_ROOT="${claude}" OPREASON_PROC_START=2000 \
  OPREASON_SSH_REASON='pct:Deploy%20the%20site%20%E3%81%A0' OPREASON_SSH_REASON_SOURCE=bash-description -- host
detail=$(cat "${work}/rec/call")
check "a reason passed on by the hook (pct:) is decoded" test "$(call_field .reason)" = 'Deploy the site だ'
# U+202E (right-to-left override) percent-encoded: decoded first, then shown as its code point
run OPREASON_PROC_ROOT="${claude}" OPREASON_PROC_START=2000 \
  OPREASON_SSH_REASON='pct:Deploy%20%E2%80%AEgnp.exe' OPREASON_SSH_REASON_SOURCE=bash-description -- host
detail=$(cat "${work}/rec/call")
check "a passed-on reason that reverses text shows <U+202E>" test "$(call_field .reason)" = 'Deploy <U+202E>gnp.exe'
unset detail

echo "== The facts of Claude Code's command"
run OPREASON_PROC_ROOT="${claude}" OPREASON_PROC_START=2000 CLAUDE_CODE_SESSION_ID=sess-1 -- host
detail=$(cat "${work}/rec/call")
check "rule 1: the root is Claude Code's child (bash, pid 1998)" \
  test "$(call_field '"\(.rule) \(.root.pid) \(.root.name)"')" = 'claude 1998 bash'
check "no shell for rule 1" test "$(call_field .shell)" = null
check "Claude Code with its PID and session" \
  test "$(call_field '"\(.caller.type) \(.caller.claude_pid) \(.session)"')" = 'claude 1997 sess-1'
check "no reason given: empty" test "$(call_field .reason)" = ''
check "no WSLENV for a caller without one" test "$(cat "${work}/rec/wslenv")" = '<unset>'
check "the root line's length" test "$(call_field .root.cmd_chars)" = "$(call_field '.root.cmd | length')"
unset detail

echo "== the root's long line, whole and masked, for the relay's full text"
run OPREASON_PROC_ROOT="${long}" OPREASON_PROC_START=3000 -- host
detail=$(head -c 300 "${work}/rec/call")
want="bash -c \"ssh host env API_TOKEN=*** deploy ${pad}\""
check "the whole line, masked" test "$(call_field .root.cmd)" = "${want}"
check "its length (${#want})" test "$(call_field .root.cmd_chars)" = "${#want}"
check "the value of the assignment is not in the call" not_in_call s3cret
run OPREASON_PROC_ROOT="${huge}" OPREASON_PROC_START=3000 -- host
detail=$(head -c 300 "${work}/rec/call")
check "a line too long: the facts still fit (at most 24000 characters)" \
  test "$(wc -c <"${work}/rec/call")" -le 24000
check "and ssh.exe's command line too (at most 32000)" test "$(wc -c <"${work}/rec/args")" -le 32000
check "the line cut to fit, with …" test "$(call_field '.root.cmd | endswith("…")')" = true
check "longer than the records' 1000 characters" test "$(call_field '.root.cmd | length')" -gt 1000
check "the whole length (${#huge_line})" test "$(call_field .root.cmd_chars)" = "${#huge_line}"
check "the line's start" test "$(call_field '.root.cmd[:17]')" = "${huge_line:0:17}"
unset detail

echo "== The root's line masked inside a shell's string; a line and a reason that reverse text"
# U+202E (right-to-left override) as UTF-8 bytes
rlo=$(printf '\xe2\x80\xae')
masked="${work}/proc-masked"
proc_entry "${masked}" 3000 op-reason-ssh 2999 400 op-reason-ssh host
proc_entry "${masked}" 2999 bash 2998 300 bash -c "op read --session s3cret op://v/i/f && git push origin fix/${rlo}x"
proc_entry "${masked}" 2998 fish 1 100 fish
run OPREASON_PROC_ROOT="${masked}" OPREASON_PROC_START=3000 OPREASON_SSH_REASON="push ${rlo}the fix" -- host
detail=$(cat "${work}/rec/call")
check "the value of --session inside bash -c is masked, U+202E shows as <U+202E>" \
  test "$(call_field .root.cmd)" = 'bash -c "op read --session *** op://v/i/f && git push origin fix/<U+202E>x"'
check "the line's length counts the code point (the relay's full text)" \
  test "$(call_field .root.cmd_chars)" = "$(call_field '.root.cmd | length')"
check "the reason shows <U+202E>" test "$(call_field .reason)" = 'push <U+202E>the fix'
unset detail

echo "== No room left for the facts"
filler=$(printf 'y%.0s' $(seq 31990))
run OPREASON_PROC_ROOT="${person}" OPREASON_PROC_START=1000 -- host "${filler}"
printf '%s\0' host "${filler}" >"${work}/want-args"
check "ssh.exe runs without the facts" test "$(cat "${work}/rec/call")" = '<none>'
check "the arguments unchanged" cmp -s "${work}/want-args" "${work}/rec/rest"

echo "== a /proc it cannot read"
run OPREASON_PROC_ROOT="${work}/no-such-proc" WSLENV='FOO/u' FAKE_RC=3 -- host
check "ssh.exe still runs (its exit code)" test "${rc}" = 3
check "without the facts" test "$(cat "${work}/rec/call")" = '<none>'
check "the arguments as they were" test "$(tr '\0' ' ' <"${work}/rec/args")" = 'host '
check "WSLENV as it was" test "$(cat "${work}/rec/wslenv")" = 'FOO/u'
check "nothing but ssh.exe's line on stderr" test "$(cat "${work}/stderr")" = FAKE-SSH-ERR

echo "== which ssh.exe"
run OPREASON_SSH_EXE="${work}/other/ssh-other.exe" FAKE_SSH_NAME=other -- host
check "OPREASON_SSH_EXE chooses it" test "$(cat "${work}/rec/which")" = other
mv "${work}/bin/ssh.exe" "${work}/ssh.exe.away"
run OPREASON_PROC_ROOT="${person}" OPREASON_PROC_START=1000 PATH="${work}/bin:/nonexistent" -- host
mv "${work}/ssh.exe.away" "${work}/bin/ssh.exe"
detail=$(cat "${work}/stderr")
check "no ssh.exe: exit 127" test "${rc}" = 127
check "one line that names ssh.exe" test "$(wc -l <"${work}/stderr")" = 1
check "it names ssh.exe" grep -q 'ssh.exe' "${work}/stderr"
unset detail

finish
