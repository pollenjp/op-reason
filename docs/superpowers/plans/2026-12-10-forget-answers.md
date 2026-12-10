# Forget the relay's remembered answers from the settings — plan

Design: [2026-12-10-forget-answers-design.md](../specs/2026-12-10-forget-answers-design.md).

1. `op-reason-core/src/ssh/decide.rs`: `About`, `Remembered`, `Cover`; `Book::remember` takes the `About`;
   `Book::answers`, `Book::forget`, `Book::forget_all`; tests (a forgotten denial no longer covers its call).
2. `op-reason-core/src/ssh/ctl.rs`: the control pipe's name, its requests and replies (JSON lines), and `serve` on a
   book; tests.
3. `op-reason-core/src/ssh/record.rs`: the `ssh-forget` record; `logview.rs`: its line in `op-reason --log`.
4. `op-reason-core/src/settings`: the `System` trait asks the relay (`relay_ctl`); `engine::answers` and
   `engine::forget_answers`; `cli`: the word `answers` (`forget <id>…`, `forget --all`, `--json`, `--pipe`), the text,
   the JSON and the exit codes; the fake system holds a real book; `text.rs`: the words in both languages, the usage.
5. `op-reason-win`: the relay passes the `About` to the book (`conn.rs`, `ask.rs`), serves the control pipe
   (`win/relay/ctl.rs`) and writes `ssh-forget`; the settings connect to it (`relayctl.rs`) and check its server's PID.
6. The settings window: the group **Remembered answers** (list, Forget, Forget all), denials first and in red.
7. Windows tests: Deny, list, forget, the window asks again, the record; the control pipe's DACL.
8. Documents: README (en, ja), the guide (`skill/SKILL.md`), the architecture, the manual checks, the CHANGELOG.
