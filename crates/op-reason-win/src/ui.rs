//! The window and toast texts, built from the same facts and the same table as the A' launcher (`Build-Ui`,
//! `Build-NotifyUi` and `Get-Texts` in `launcher/launcher.ps1`). A test reads that table out of the launcher and fails
//! when the two drift apart, so the PowerShell window and this one keep saying the same thing.
//!
//! The window of `op-reason.exe` also switches language ([`Both`], [`SWITCH`]; design
//! `2026-11-15-language-toggle-design.md` §4). The launcher's window has no switch.
//!
//! The window of `op-reason.exe` draws a [`look::View`] built next to the launcher's lines (design
//! `2026-11-26-modern-window-design.md` §4.2): the lines stay what the status `ui` reports, and the view adds the words of
//! that window alone ([`Words`]).
//!
//! Both windows list the references the call reads after the command line, and link those whose vault and item are
//! IDs to the 1Password app ([`RefLines`]; design `2026-11-17-refs-in-window-design.md` §4 and §5).

use op_reason_core::batch::Effect;
use op_reason_core::contract::{Facts, ItemTarget, Notify, Refs};
use op_reason_core::hold::{HoldStepLink, HoldStepLinks};
use op_reason_core::invisible;
use op_reason_core::lang::Lang;
use op_reason_core::{refs, targets};
use serde_json::{Value, json};

use crate::account;
use crate::look::{
    self, Band, CalmPoint, Chip, ChipKind, Icon, PreStage, Reason, Sketch, Step, StepLink,
    StepState, Steps, View,
};
use crate::resolve::{Candidate, Outcome, ResolvedCall};

/// The texts of one window and its toast (the launcher's status `ui`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texts {
    pub title: String,
    /// `(label, value)` per line.
    pub lines: Vec<(String, String)>,
    /// The target item of an `op item` / `op document` call, shown directly after the command line.
    pub target: Option<RefLines>,
    /// The references the call reads, shown before `lines[refs_at]` (after the command line / target, before notes).
    pub refs: Option<RefLines>,
    pub refs_at: usize,
    pub footer: String,
    /// Shown only while another op.exe runs.
    pub others: String,
    pub toast: Vec<String>,
    /// The buttons under the footer (the SSH relay's window, [`crate::relay_ui`]); none for `op` calls.
    pub buttons: Vec<(Button, String)>,
    /// What the window of `op-reason.exe` draws ([`look::View`]).
    pub view: View,
}

/// A button of the SSH relay's window: only a press and a release on it answers (design
/// `2026-11-17-ssh-relay-design.md` §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Allow this call.
    Allow,
    /// The relay: allow this ssh of a call of Claude Code's PowerShell tool (design
    /// `2026-11-27-relay-process-tree-design.md` §4).
    AllowSsh,
    /// Allow the terminal (a person's commands) for the time limit.
    AllowTerminal,
    /// Deny.
    Deny,
}

/// The block of references: a head, the references shown (each with the URL that opens its item, when it has one, and
/// an optional trailing caution suffix such as `"— not found"`), "and N more", and the line that says why there are no
/// links yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefLines {
    pub head: String,
    pub items: Vec<StepLink>,
    pub more: Option<String>,
    pub hint: Option<String>,
}

impl Texts {
    /// The status `ui` of a desktop call, in the launcher's shape (`lines` as pairs of label and value; `refs` only
    /// when the block is shown, with `linked` instead of the URL).
    pub fn json(&self) -> Value {
        let mut ui = json!({
            "title": self.title,
            "lines": self.lines.iter().map(|(l, v)| json!([l, v])).collect::<Vec<_>>(),
            "footer": self.footer,
            "others": self.others,
            "toast": self.toast,
        });
        if let Some(tgt) = &self.target {
            ui["target"] = json!({
                "head": tgt.head,
                "items": tgt.items.iter().map(|l| json!({"text": l.text, "linked": l.url.is_some()})).collect::<Vec<_>>(),
                "more": tgt.more,
                "hint": tgt.hint,
            });
        }
        if let Some(r) = &self.refs {
            ui["refs"] = json!({
                "head": r.head,
                "items": r.items.iter().map(|l| json!({"text": l.text, "linked": l.url.is_some()})).collect::<Vec<_>>(),
                "more": r.more,
                "hint": r.hint,
            });
        }
        if let Some(steps) = &self.view.steps {
            ui["steps"] = json!({
                "label": steps.label,
                "items": steps.items.iter().map(|s| {
                    let mut item = json!({
                        "reason": s.reason,
                        "command": s.code,
                        "pill": s.pill.as_ref().map(|(word, _)| word),
                        "state": match s.state {
                            StepState::Waiting => "waiting",
                            StepState::Running => "running",
                            StepState::Done => "done",
                            StepState::Failed => "failed",
                            StepState::NotRun => "not-run",
                        },
                    });
                    if !s.links.is_empty() {
                        item["links"] = json!(
                            s.links
                                .iter()
                                .map(|l| json!({"text": l.text, "linked": l.url.is_some()}))
                                .collect::<Vec<_>>()
                        );
                    }
                    if let Some(more) = &s.more {
                        item["more"] = json!(more);
                    }
                    item
                }).collect::<Vec<_>>(),
            });
        }
        ui
    }
}

/// The texts of one desktop call in both languages: the window's switch moves between them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Both {
    pub en: Texts,
    pub ja: Texts,
}

impl Both {
    /// [`build`] in English and in Japanese. `account` is the account ID for the links ([`account::pick`]).
    pub fn build(f: &Facts, account: Option<&str>) -> Both {
        Both {
            en: build(f, Lang::En, account),
            ja: build(f, Lang::Ja, account),
        }
    }

    /// [`build_batch`] in English and in Japanese.
    pub fn build_batch(
        f: &Facts,
        steps: &[BatchStep],
        states: &[StepState],
        account: Option<&str>,
    ) -> Both {
        Both {
            en: build_batch(f, steps, states, Lang::En, account),
            ja: build_batch(f, steps, states, Lang::Ja, account),
        }
    }

    /// Single-call texts in both languages with resolved target/reference outcomes ([`crate::resolve`]).
    pub fn build_resolved(f: &Facts, resolved: &ResolvedCall) -> Both {
        Both {
            en: build_resolved(f, resolved, Lang::En),
            ja: build_resolved(f, resolved, Lang::Ja),
        }
    }

    /// Batch texts in both languages with per-step resolved target/reference outcomes.
    pub fn build_batch_resolved(
        f: &Facts,
        steps: &[BatchStep],
        resolved: &[ResolvedCall],
        states: &[StepState],
    ) -> Both {
        Both {
            en: build_batch_resolved(f, steps, resolved, states, Lang::En),
            ja: build_batch_resolved(f, steps, resolved, states, Lang::Ja),
        }
    }

    /// Pre-approval texts in both languages with pre-computed per-step links (`HoldPlan.steps`).
    pub fn build_hold_resolved(
        f: &Facts,
        steps: &[BatchStep],
        links: &[HoldStepLinks],
        states: &[StepState],
        phase: &HoldPhase,
    ) -> Both {
        Both {
            en: build_hold_resolved(f, steps, links, states, Lang::En, phase),
            ja: build_hold_resolved(f, steps, links, states, Lang::Ja, phase),
        }
    }

    /// Pre-stage metadata resolution window texts in both languages (design `2027-01-01-item-links-design.md` §5.1).
    pub fn build_resolve(
        f: &Facts,
        queries: &[String],
        states: &[StepState],
        next_commands: &[String],
    ) -> Both {
        Both {
            en: build_resolve(f, queries, states, next_commands, Lang::En),
            ja: build_resolve(f, queries, states, next_commands, Lang::Ja),
        }
    }

    /// The texts in `lang`.
    pub fn get(&self, lang: Lang) -> &Texts {
        match lang {
            Lang::En => &self.en,
            Lang::Ja => &self.ja,
        }
    }

    /// Whether these texts belong to the automatic pre-stage metadata lookup window.
    pub fn is_pre_stage(&self) -> bool {
        self.en.view.is_pre_stage() || self.ja.view.is_pre_stage()
    }
}

/// The language switch: each language by its own name, side by side in a pill; the language shown is drawn bold on the
/// shown part, the other one is the half that switches ([`look::pill`]).
pub const SWITCH: [(&str, Lang); 2] = [("English", Lang::En), ("日本語", Lang::Ja)];

/// A rectangle in DIPs of the client area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    /// Whether the point is inside (the right and bottom edges excluded).
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// The toast of a `notify` call (a shared approval found by the WSL watchdog).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyTexts {
    pub title: String,
    /// The time line: `(label, time)`.
    pub time: (String, String),
    /// Title and body.
    pub toast: Vec<String>,
}

impl NotifyTexts {
    /// The status `ui` of a notify call, in the launcher's shape.
    pub fn json(&self) -> Value {
        json!({
            "title": self.title,
            "lines": [[self.time.0, self.time.1]],
            "toast": self.toast,
        })
    }
}

/// The entries of the launcher's `Get-Texts` that the window and the toast use (same keys).
#[derive(Debug)]
pub struct Table {
    pub title: &'static str,
    pub time: &'static str,
    pub caller: &'static str,
    pub herdr: &'static str,
    pub place: &'static str,
    pub reason: &'static str,
    pub command: &'static str,
    pub note: &'static str,
    pub human: &'static str,
    pub human_short: &'static str,
    pub herdr_line: &'static str,
    pub footer: &'static str,
    pub others: &'static str,
    pub toast_reason: &'static str,
    pub shared_cleared: &'static str,
    pub lock_skipped: &'static str,
    pub cleared_title: &'static str,
    pub cleared_body: &'static str,
    pub failed_title: &'static str,
    pub failed_body: &'static str,
    pub when_start: &'static str,
    pub when_end: &'static str,
    pub refs: &'static str,
    pub refs_args: &'static str,
    pub refs_stdin: &'static str,
    pub refs_sep: &'static str,
    pub refs_more: &'static str,
    pub refs_hint: &'static str,
    pub target: &'static str,
    pub target_vault: &'static str,
}

pub const EN: Table = Table {
    title: "1Password CLI approval request",
    time: "Time",
    caller: "Caller",
    herdr: "herdr",
    place: "Place",
    reason: "Reason",
    command: "Command",
    note: "Note",
    human: "Human (terminal)",
    human_short: "Human",
    herdr_line: "workspace \"{0}\" · pane {1}",
    footer: "Deny any 1Password approval prompt that comes without this window",
    others: "Other op.exe processes are running (without this window). If you cannot tell which approval this is, deny it",
    toast_reason: "Reason: {0}",
    shared_cleared: "Before this call, an approval reusable by later calls in this WSL session was left; it was cleared",
    lock_skipped: "The op call after this one in the pipe (reason \"{0}\") holds the lock and waits for this output. This call runs without the lock, so that call's window is open at the same time",
    cleared_title: "Cleared a shared 1Password CLI approval",
    cleared_body: "An approval reusable by later calls in this WSL session was left, so op-reason ran op.exe signout --all ({0}). Someone may have allowed a prompt without the op-reason window, or a tool ran op.exe directly.",
    failed_title: "Could not clear a shared 1Password CLI approval",
    failed_body: "An approval reusable by later calls in this WSL session is left ({0}). Run op.exe signout --all in WSL, or lock 1Password.",
    when_start: "before the call",
    when_end: "after the call",
    refs: "References to read ({0}, from {1})",
    refs_args: "arguments",
    refs_stdin: "stdin",
    refs_sep: ", ",
    refs_more: "and {0} more",
    refs_hint: "Links to the items appear once an approved call has finished (op-reason then learns the ID of the account op uses by default)",
    target: "Target item",
    target_vault: "{0} (vault {1})",
};

pub const JA: Table = Table {
    title: "1Password CLI の承認の依頼",
    time: "時刻",
    caller: "呼び手",
    herdr: "herdr",
    place: "場所",
    reason: "理由",
    command: "コマンド",
    note: "注意",
    human: "人 (端末)",
    human_short: "人",
    herdr_line: "workspace「{0}」 · pane {1}",
    footer: "このウィンドウが出ていない 1Password の承認は拒否してください",
    others: "ほかにも op.exe が動いています (このウィンドウの無いもの)。どれの承認か分からなければ拒否してください",
    toast_reason: "理由: {0}",
    shared_cleared: "打つ前に、この WSL セッションの後の呼び出しでも使える承認が残っていたので消しました",
    lock_skipped: "パイプの先の op (理由「{0}」) が lock を持ったまま、この op の出力を待っています。lock を待たずに打つので、その op のウィンドウも同時に出ています",
    cleared_title: "共有の 1Password CLI の承認を消しました",
    cleared_body: "この WSL セッションの後の呼び出しでも使える承認が残っていたので、op.exe signout --all で消しました ({0})。ウィンドウの出ていない承認の画面を許可したか、道具が op.exe を直に打ったのかもしれません。",
    failed_title: "共有の 1Password CLI の承認を消せませんでした",
    failed_body: "この WSL セッションの後の呼び出しでも使える承認が残っています ({0})。WSL で op.exe signout --all を打つか、1Password をロックしてください。",
    when_start: "op を打つ前",
    when_end: "op を打った後",
    refs: "読む参照 ({0} 件・{1} から)",
    refs_args: "引数",
    refs_stdin: "標準入力",
    refs_sep: "、",
    refs_more: "ほか {0} 件",
    refs_hint: "項目へのリンクは、承認が通った呼び出しを 1 回終えると付きます (そのとき、op が既定で使うアカウントの ID を覚えます)",
    target: "対象の項目",
    target_vault: "{0} (保管庫 {1})",
};

pub fn table(lang: Lang) -> &'static Table {
    match lang {
        Lang::En => &EN,
        Lang::Ja => &JA,
    }
}

/// The words of `op-reason.exe`'s window that the launcher's window does not have (design
/// `2026-11-26-modern-window-design.md` §5). The band's words in `⟦…⟧` and `⟪…⟫` are drawn in the accent and the caution
/// color ([`look::marked`]).
#[derive(Debug)]
pub struct Words {
    pub subtitle: &'static str,
    pub band_title: &'static str,
    pub band_line: &'static str,
    pub no_reason: &'static str,
}

pub const WORDS_EN: Words = Words {
    subtitle: "op-reason · asking 1Password for approval",
    band_title: "1Password's prompt usually opens in the ⟦middle of the screen⟧",
    band_line: "If it does not, open it from 1Password in the ⟪tray at the bottom right⟫ (under ^)",
    no_reason: "no reason given",
};

pub const WORDS_JA: Words = Words {
    subtitle: "op-reason · 1Password に承認を求めています",
    band_title: "1Password の画面は、ふつう⟦画面の中央⟧に出ます",
    band_line: "出ないときは⟪右下のトレイ⟫の 1Password (^ の中) から",
    no_reason: "理由なし",
};

pub fn words(lang: Lang) -> &'static Words {
    match lang {
        Lang::En => &WORDS_EN,
        Lang::Ja => &WORDS_JA,
    }
}

/// The words of a batch's window (design `2026-12-06-batch-approval-design.md` §3.3). Only `op-reason.exe` draws a
/// batch: the launcher runs one call at a time, so these are not in its table.
#[derive(Debug)]
pub struct BatchWords {
    /// `{0}`: the number of calls.
    pub subtitle: &'static str,
    pub label: &'static str,
    pub deletes: &'static str,
    pub changes: &'static str,
    /// The command line of the status `ui` and of the toast: `{0}` the first command, `{1}` the number of the others.
    pub more: &'static str,
}

pub const BATCH_EN: BatchWords = BatchWords {
    subtitle: "op-reason · {0} calls with one approval",
    label: "Calls, run in this order (stops at the first that fails)",
    deletes: "deletes",
    changes: "changes",
    more: "{0} (+{1} more)",
};

pub const BATCH_JA: BatchWords = BatchWords {
    subtitle: "op-reason · {0} 件を 1 回の承認で",
    label: "呼び出し (この順に打ち、失敗したらそこで止めます)",
    deletes: "削除",
    changes: "書き換え",
    more: "{0} (ほか {1} 件)",
};

pub fn batch_words(lang: Lang) -> &'static BatchWords {
    match lang {
        Lang::En => &BATCH_EN,
        Lang::Ja => &BATCH_JA,
    }
}

/// One call of a batch, as the window lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchStep {
    /// The call's own reason, when it gave one (the batch's reason is the window's).
    pub reason: Option<String>,
    /// The masked command.
    pub command: String,
    pub effect: Effect,
}

/// The texts of a batch's window: those of one call built from the batch's facts (its reason, its first command), with
/// the calls listed in the place of the command (design `2026-12-06-batch-approval-design.md` §3.3). `states` gives
/// each call's state (missing ones are waiting). As in [`build`], what the window and the toast show is made visible
/// first ([`Facts::shown`], and the calls' reasons and commands as one line each): `<U+202E>` in place of a character
/// that changes the direction of text.
pub fn build_batch(
    f: &Facts,
    steps: &[BatchStep],
    states: &[StepState],
    lang: Lang,
    account: Option<&str>,
) -> Texts {
    let b = batch_words(lang);
    let mut t = build(f, lang, account);
    let f = &f.shown();
    let n = steps.len().to_string();
    let first = steps
        .first()
        .map(|s| invisible::line(&s.command))
        .unwrap_or_default();
    let command = if steps.len() > 1 {
        fill(b.more, &[&first, &(steps.len() - 1).to_string()])
    } else {
        first
    };
    let table = table(lang);
    for (label, value) in t.lines.iter_mut() {
        if *label == table.command {
            *value = command.clone();
        }
    }
    if let Some(last) = t.toast.last_mut() {
        let short = caller_short(Some(f), lang);
        *last = format!("{short} · {}", clip_utf16(&command, 80));
    }
    t.view.subtitle = fill(b.subtitle, &[&n]);
    t.view.steps = Some(Steps {
        label: b.label.to_owned(),
        items: steps
            .iter()
            .enumerate()
            .map(|(i, s)| Step {
                reason: s.reason.as_deref().map(invisible::line),
                code: invisible::line(&s.command),
                pill: match s.effect {
                    Effect::Delete => Some((b.deletes.to_owned(), true)),
                    Effect::Change => Some((b.changes.to_owned(), false)),
                    Effect::Read => None,
                },
                state: states.get(i).copied().unwrap_or(StepState::Waiting),
                links: Vec::new(),
                more: None,
            })
            .collect(),
    });
    t
}

/// The words of `op-reason.exe`'s automatic pre-stage metadata lookup window (design
/// `2027-01-01-item-links-design.md` §5.1).
#[derive(Debug)]
pub struct ResolveWords {
    pub badge: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub calm: [(&'static str, &'static str); 3],
    pub label: &'static str,
    pub trigger_head: &'static str,
    pub trigger_reason: &'static str,
    pub trigger_more: &'static str,
    /// Trailing emphasis suffix appended to missing items/references (`"— not found"` / `"— 見つかりません"`).
    pub not_found_suffix: &'static str,
    pub target_ambiguous: &'static str,
    pub ref_ambiguous: &'static str,
}

pub const RESOLVE_EN: ResolveWords = ResolveWords {
    badge: "AUTO",
    title: "Internal lookup for item links",
    subtitle: "Auto-inserted by op-reason · not returned to caller",
    calm: [
        (
            "Not returned to the caller",
            " (used only by op-reason to build item links)",
        ),
        (
            "No secret values are read",
            " (item names and IDs only, read-only)",
        ),
        (
            "Signs out immediately (op signout --all);",
            " the main command asks for its own approval",
        ),
    ],
    label: "Internal command running now",
    trigger_head: "Triggered by (not run yet)",
    trigger_reason: "Reason: {0}",
    trigger_more: "… and {0} more",
    not_found_suffix: "— not found",
    target_ambiguous: "Target item ({0} matches)",
    ref_ambiguous: "{0} — {1} matches",
};

pub const RESOLVE_JA: ResolveWords = ResolveWords {
    badge: "自動前段",
    title: "リンク表示のための内部取得",
    subtitle: "op-reason が自動で実行 · 呼び出し元には返りません",
    calm: [
        (
            "呼び出し元には渡りません",
            " (op-reason のリンク表示にだけ使用)",
        ),
        ("秘密値は読みません", " (項目名・ID のみ / 読み取り専用)"),
        (
            "取得直後に自動で op signout --all",
            " (本命は改めて承認が出ます)",
        ),
    ],
    label: "今実行する内部コマンド",
    trigger_head: "きっかけになった本命リクエスト (まだ実行されません)",
    trigger_reason: "理由: {0}",
    trigger_more: "… ほか {0} 件",
    not_found_suffix: "— 見つかりません",
    target_ambiguous: "対象の項目 ({0} 件一致)",
    ref_ambiguous: "{0} — {1} 件一致",
};

pub fn resolve_words(lang: Lang) -> &'static ResolveWords {
    match lang {
        Lang::En => &RESOLVE_EN,
        Lang::Ja => &RESOLVE_JA,
    }
}

fn candidate_text(c: &Candidate) -> String {
    let vault = if c.vault_name.is_empty() {
        c.vault_id.as_str()
    } else {
        c.vault_name.as_str()
    };
    if c.title.is_empty() {
        format!("{} · {vault}", c.item_id)
    } else {
        format!("{} · {vault} ({})", c.title, c.item_id)
    }
}

fn candidate_url(account_id: Option<&str>, c: &Candidate) -> Option<String> {
    account_id.and_then(|a| account::item_url(a, &c.vault_id, &c.item_id))
}

fn raw_target_text(t: &Table, tgt: &ItemTarget) -> String {
    match tgt.vault.as_deref().filter(|v| !v.is_empty()) {
        Some(v) => fill(t.target_vault, &[&tgt.item, v]),
        None => tgt.item.clone(),
    }
}

fn target_lines_plain(t: &Table, tgt: &ItemTarget, account: Option<&str>) -> RefLines {
    let text = raw_target_text(t, tgt);
    let could_link =
        tgt.vault.as_deref().is_some_and(targets::is_item_id) && targets::is_item_id(&tgt.item);
    let url = account
        .filter(|_| could_link)
        .and_then(|a| account::item_url(a, tgt.vault.as_deref().unwrap_or_default(), &tgt.item));
    let hint = (could_link && url.is_none()).then(|| t.refs_hint.to_owned());
    RefLines {
        head: t.target.to_owned(),
        items: vec![StepLink::new(text, url)],
        more: None,
        hint,
    }
}

fn target_lines_resolved(lang: Lang, tgt: &ItemTarget, outcome: &Outcome) -> RefLines {
    let t = table(lang);
    let rw = resolve_words(lang);
    match outcome {
        Outcome::Complete {
            account_id,
            vault_id,
            item_id,
        } => {
            let text = fill(t.target_vault, &[item_id, vault_id]);
            let url = account::item_url(account_id, vault_id, item_id);
            RefLines {
                head: t.target.to_owned(),
                items: vec![StepLink::new(text, url)],
                more: None,
                hint: None,
            }
        }
        Outcome::AccountLearned {
            account_id,
            vault_id,
            item_id,
        } => {
            let text = fill(t.target_vault, &[item_id, vault_id]);
            let url = account_id
                .as_deref()
                .and_then(|a| account::item_url(a, vault_id, item_id));
            let hint = url.is_none().then(|| t.refs_hint.to_owned());
            RefLines {
                head: t.target.to_owned(),
                items: vec![StepLink::new(text, url)],
                more: None,
                hint,
            }
        }
        Outcome::Unlinked { could_link } => RefLines {
            head: t.target.to_owned(),
            items: vec![StepLink::new(raw_target_text(t, tgt), None)],
            more: None,
            hint: (*could_link).then(|| t.refs_hint.to_owned()),
        },
        Outcome::Resolved {
            account_id,
            candidate,
        } => RefLines {
            head: t.target.to_owned(),
            items: vec![StepLink::new(
                candidate_text(candidate),
                candidate_url(account_id.as_deref(), candidate),
            )],
            more: None,
            hint: None,
        },
        Outcome::NotFound => RefLines {
            head: t.target.to_owned(),
            items: vec![StepLink::with_caution_suffix(
                &raw_target_text(t, tgt),
                rw.not_found_suffix,
            )],
            more: None,
            hint: None,
        },
        Outcome::Ambiguous {
            account_id,
            total,
            shown,
        } => {
            let items: Vec<StepLink> = shown
                .iter()
                .map(|c| StepLink::new(candidate_text(c), candidate_url(account_id.as_deref(), c)))
                .collect();
            let more = (*total > items.len())
                .then(|| fill(t.refs_more, &[&(total - items.len()).to_string()]));
            RefLines {
                head: fill(rw.target_ambiguous, &[&total.to_string()]),
                items,
                more,
                hint: None,
            }
        }
    }
}

fn format_ref_outcome(lang: Lang, ref_text: &str, outcome: Option<&Outcome>) -> Vec<StepLink> {
    let rw = resolve_words(lang);
    match outcome {
        None | Some(Outcome::Unlinked { .. }) => vec![StepLink::new(ref_text.to_owned(), None)],
        Some(Outcome::Complete {
            account_id,
            vault_id,
            item_id,
        }) => vec![StepLink::new(
            ref_text.to_owned(),
            account::item_url(account_id, vault_id, item_id),
        )],
        Some(Outcome::AccountLearned {
            account_id,
            vault_id,
            item_id,
        }) => vec![StepLink::new(
            ref_text.to_owned(),
            account_id
                .as_deref()
                .and_then(|a| account::item_url(a, vault_id, item_id)),
        )],
        Some(Outcome::Resolved {
            account_id,
            candidate,
        }) => {
            let label = if candidate.title.is_empty() {
                ref_text.to_owned()
            } else {
                format!("{ref_text} — {}", candidate.title)
            };
            vec![StepLink::new(
                label,
                candidate_url(account_id.as_deref(), candidate),
            )]
        }
        Some(Outcome::NotFound) => {
            vec![StepLink::with_caution_suffix(ref_text, rw.not_found_suffix)]
        }
        Some(Outcome::Ambiguous {
            account_id,
            total,
            shown,
        }) => {
            let mut lines = vec![StepLink::new(
                fill(rw.ref_ambiguous, &[ref_text, &total.to_string()]),
                None,
            )];
            for c in shown {
                lines.push(StepLink::new(
                    format!("  ↳ {}", candidate_text(c)),
                    candidate_url(account_id.as_deref(), c),
                ));
            }
            lines
        }
    }
}

fn ref_lines_resolved(
    lang: Lang,
    r: &Refs,
    resolved_items: &[(String, Option<Outcome>)],
) -> RefLines {
    let t = table(lang);
    let from: Vec<String> = r
        .from
        .iter()
        .filter_map(|s| match s.kind.as_str() {
            "args" => Some(t.refs_args.to_owned()),
            "stdin" => Some(t.refs_stdin.to_owned()),
            "file" | "env-file" => s.name.clone().filter(|n| !n.is_empty()),
            _ => None,
        })
        .collect();
    let from = if from.is_empty() {
        "?".to_owned()
    } else {
        from.join(t.refs_sep)
    };
    let total = r.total.max(r.list.len());
    let max_lines = refs::SHOWN * 2;
    let mut items: Vec<StepLink> = Vec::new();
    let mut could_link = false;
    let mut omitted_candidates: usize = 0;
    for (idx, (text, out)) in resolved_items.iter().enumerate() {
        if matches!(
            out,
            Some(Outcome::Unlinked { could_link: true } | Outcome::AccountLearned { .. })
        ) {
            could_link = true;
        }
        if let Some(Outcome::Ambiguous {
            total: cand_total,
            shown,
            ..
        }) = out
        {
            omitted_candidates += cand_total.saturating_sub(shown.len());
        }
        let remaining_primary = resolved_items.len().saturating_sub(idx + 1);
        let mut lines = format_ref_outcome(lang, text, out.as_ref()).into_iter();
        if let Some(primary) = lines.next()
            && items.len() < max_lines
        {
            items.push(primary);
        }
        for sub in lines {
            if items.len() + remaining_primary < max_lines {
                items.push(sub);
            } else {
                omitted_candidates += 1;
            }
        }
    }
    let omitted_refs = total.saturating_sub(resolved_items.len());
    let more_count = if omitted_refs > 0 {
        omitted_refs
    } else {
        omitted_candidates
    };
    let hint =
        (could_link && items.iter().all(|l| l.url.is_none())).then(|| t.refs_hint.to_owned());
    RefLines {
        head: fill(t.refs, &[&total.to_string(), &from]),
        more: (more_count > 0).then(|| fill(t.refs_more, &[&more_count.to_string()])),
        hint,
        items,
    }
}

fn step_links_for(lang: Lang, call: &ResolvedCall) -> (Vec<StepLink>, Option<String>) {
    let t = table(lang);
    let rw = resolve_words(lang);
    let max_lines = refs::SHOWN * 2;
    let ref_primary_count = call.refs.as_ref().map_or(0, |(_, items)| items.len());
    let mut links = Vec::new();
    let mut omitted_candidates: usize = 0;
    if let Some((tgt, out)) = &call.target {
        match out {
            Outcome::Ambiguous {
                account_id,
                total,
                shown,
            } => {
                links.push(StepLink::new(
                    fill(
                        rw.ref_ambiguous,
                        &[&raw_target_text(t, tgt), &total.to_string()],
                    ),
                    None,
                ));
                omitted_candidates += total.saturating_sub(shown.len());
                for c in shown {
                    if links.len() + ref_primary_count < max_lines {
                        links.push(StepLink::new(
                            format!("  ↳ {}", candidate_text(c)),
                            candidate_url(account_id.as_deref(), c),
                        ));
                    } else {
                        omitted_candidates += 1;
                    }
                }
            }
            _ => {
                let block = target_lines_resolved(lang, tgt, out);
                for item in block.items {
                    if links.len() + ref_primary_count < max_lines {
                        links.push(item);
                    }
                }
            }
        }
    }
    let mut omitted_refs: usize = 0;
    if let Some((r, items)) = &call.refs {
        for (idx, (text, out)) in items.iter().enumerate() {
            if let Some(Outcome::Ambiguous {
                total: cand_total,
                shown,
                ..
            }) = out
            {
                omitted_candidates += cand_total.saturating_sub(shown.len());
            }
            let remaining_primary = items.len().saturating_sub(idx + 1);
            let mut lines = format_ref_outcome(lang, text, out.as_ref()).into_iter();
            if let Some(primary) = lines.next()
                && links.len() < max_lines
            {
                links.push(primary);
            }
            for sub in lines {
                if links.len() + remaining_primary < max_lines {
                    links.push(sub);
                } else {
                    omitted_candidates += 1;
                }
            }
        }
        let total = r.total.max(r.list.len());
        omitted_refs = total.saturating_sub(items.len());
    }
    let more_count = if omitted_refs > 0 {
        omitted_refs
    } else {
        omitted_candidates
    };
    let more = (more_count > 0).then(|| fill(t.refs_more, &[&more_count.to_string()]));
    (links, more)
}

/// Converts resolved per-step outcomes into serializable [`HoldStepLinks`] for `HoldPlan.steps`.
pub fn hold_step_links(resolved: &[ResolvedCall]) -> Vec<HoldStepLinks> {
    resolved
        .iter()
        .map(|c| {
            let (en_l, en_more) = step_links_for(Lang::En, c);
            let (ja_l, ja_more) = step_links_for(Lang::Ja, c);
            HoldStepLinks {
                en: en_l
                    .into_iter()
                    .map(|l| HoldStepLink {
                        text: l.text,
                        url: l.url,
                        caution_suffix: l.caution_suffix,
                    })
                    .collect(),
                en_more,
                ja: ja_l
                    .into_iter()
                    .map(|l| HoldStepLink {
                        text: l.text,
                        url: l.url,
                        caution_suffix: l.caution_suffix,
                    })
                    .collect(),
                ja_more,
            }
        })
        .collect()
}

pub fn build_resolved(f: &Facts, resolved: &ResolvedCall, lang: Lang) -> Texts {
    let mut t = build(f, lang, None);
    let f = &f.shown();
    t.target = resolved
        .target
        .as_ref()
        .map(|(tgt, out)| target_lines_resolved(lang, &tgt.shown(), out));
    t.refs = resolved
        .refs
        .as_ref()
        .filter(|(r, _)| !r.list.is_empty())
        .map(|(_, items)| {
            let shown_refs = f.refs.clone().unwrap_or_default();
            ref_lines_resolved(lang, &shown_refs, items)
        });
    t
}

pub fn build_batch_resolved(
    f: &Facts,
    steps: &[BatchStep],
    resolved: &[ResolvedCall],
    states: &[StepState],
    lang: Lang,
) -> Texts {
    let mut t = build_batch(f, steps, states, lang, None);
    t.target = None;
    if !resolved.is_empty() {
        t.refs = None;
    }
    if let Some(st) = t.view.steps.as_mut() {
        for (i, step) in st.items.iter_mut().enumerate() {
            if let Some(r) = resolved.get(i) {
                let (links, more) = step_links_for(lang, r);
                step.links = links;
                step.more = more;
            }
        }
    }
    t
}

pub fn build_hold_resolved(
    f: &Facts,
    steps: &[BatchStep],
    links: &[HoldStepLinks],
    states: &[StepState],
    lang: Lang,
    phase: &HoldPhase,
) -> Texts {
    let mut t = build_hold(f, steps, states, lang, None, phase);
    t.target = None;
    if !links.is_empty() {
        t.refs = None;
    }
    if let Some(st) = t.view.steps.as_mut() {
        for (i, step) in st.items.iter_mut().enumerate() {
            if let Some(h) = links.get(i) {
                let (src, more) = match lang {
                    Lang::En => (&h.en, &h.en_more),
                    Lang::Ja => (&h.ja, &h.ja_more),
                };
                step.links = src
                    .iter()
                    .map(|l| StepLink {
                        text: invisible::line(&l.text),
                        url: l.url.clone(),
                        caution_suffix: l.caution_suffix.as_deref().map(invisible::line),
                    })
                    .collect();
                step.more = more.as_deref().map(invisible::line);
            }
        }
    }
    t
}

pub fn build_resolve(
    f: &Facts,
    queries: &[String],
    states: &[StepState],
    next_commands: &[String],
    lang: Lang,
) -> Texts {
    let rw = resolve_words(lang);
    let mut t = build(f, lang, None);
    t.title = rw.title.to_owned();
    t.target = None;
    t.refs = None;
    t.view.icon = Icon::Lookup;
    t.view.subtitle = rw.subtitle.to_owned();
    t.view.steps = Some(Steps {
        label: rw.label.to_owned(),
        items: queries
            .iter()
            .enumerate()
            .map(|(i, q)| Step {
                reason: None,
                code: invisible::line(q),
                pill: None,
                state: states.get(i).copied().unwrap_or(StepState::Waiting),
                links: Vec::new(),
                more: None,
            })
            .collect(),
    });
    let reason_value = match &t.view.reason {
        Reason::Given(r) => r.clone(),
        Reason::Missing(m) => m.clone(),
    };
    let dot_kind = t.view.chips.first().map(|c| c.kind);
    let context_summary = t
        .view
        .chips
        .iter()
        .map(|c| c.text.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    let of = next_commands.len();
    let trigger_commands: Vec<String> = next_commands
        .iter()
        .enumerate()
        .map(|(i, cmd)| {
            let clean = invisible::line(cmd);
            if of <= 1 {
                clean
            } else {
                format!("[{}/{of}] {clean}", i + 1)
            }
        })
        .collect();
    t.view.pre_stage = Some(PreStage {
        badge: rw.badge.to_owned(),
        calm: rw
            .calm
            .iter()
            .map(|(lead, detail)| CalmPoint {
                lead: (*lead).to_owned(),
                detail: (*detail).to_owned(),
            })
            .collect(),
        trigger_head: rw.trigger_head.to_owned(),
        trigger_reason: fill(rw.trigger_reason, &[&reason_value]),
        trigger_context: (dot_kind, context_summary),
        trigger_commands,
        trigger_more: rw.trigger_more.to_owned(),
    });
    if let Some(first_q) = queries.first() {
        let f_shown = f.shown();
        let short = caller_short(Some(&f_shown), lang);
        t.toast = vec![
            rw.title.to_owned(),
            fill(
                table(lang).toast_reason,
                &[&clip_utf16(&f_shown.reason, 100)],
            ),
            format!("{short} · {}", clip_utf16(&invisible::line(first_q), 80)),
        ];
    }
    t
}

/// The words of a pre-approval's windows (design `2026-12-06-batch-approval-design.md` §4.5): the first call's window,
/// and the window that stays while the others may run.
#[derive(Debug)]
pub struct HoldWords {
    /// The first call's window: `{0}` the end (`HH:MM:SS`).
    pub ask_subtitle: &'static str,
    pub ask_label: &'static str,
    /// `{0}` the calls after the first ("2" or "2–N"), `{1}` the end.
    pub ask_note: &'static str,
    /// The window that stays.
    pub title: &'static str,
    /// `{0}` the calls left, `{1}` all of them, `{2}` the end.
    pub subtitle: &'static str,
    pub label: &'static str,
    /// `{0}` the caller.
    pub note: &'static str,
    /// The countdown, `{0}` the seconds left.
    pub countdown: &'static str,
    /// After the countdown: `{0}` the calls left, `{1}` all of them.
    pub status: &'static str,
    pub end: &'static str,
    /// The notification: `{0}` the end, `{1}` the calls left, `{2}` all of them.
    pub toast: &'static str,
}

pub const HOLD_EN: HoldWords = HoldWords {
    ask_subtitle: "op-reason · the first call now, the others without a window until {0}",
    ask_label: "Calls approved ahead (the first runs now; the others each once, exactly as written)",
    ask_note: "After you approve, calls {0} may run without this window until {1}: each once, exactly as listed, from this caller in this directory. Any other op call ends this",
    title: "Calls approved ahead",
    subtitle: "op-reason · {0} of {1} calls left, until {2}",
    label: "Calls (each runs once, without a window)",
    note: "Only {0}, from this directory, can run them. Any other op call, the time, or End now ends this and signs out",
    countdown: "{0} s left",
    status: "{0} of {1} left",
    end: "End now",
    toast: "Until {0}: {1} of {2} calls may run without a window",
};

pub const HOLD_JA: HoldWords = HoldWords {
    ask_subtitle: "op-reason · 最初の 1 件を今、残りは {0} までウィンドウなしで",
    ask_label: "前もって許す呼び出し (最初の 1 件を今打ち、残りはそれぞれ 1 回、書いたとおりに)",
    ask_note: "許可すると、{0} 件目は {1} までこのウィンドウなしで打てます (それぞれ 1 回、並べたとおりの引数で、この呼び手がこのディレクトリから)。ほかの op を打つと終わります",
    title: "前もって許した呼び出し",
    subtitle: "op-reason · {1} 件中 残り {0} 件 ({2} まで)",
    label: "呼び出し (それぞれ 1 回、ウィンドウなしで打ちます)",
    note: "打てるのは {0} がこのディレクトリから打つときだけです。ほかの op・時間切れ・今すぐ終える、のどれかで終わり、sign out します",
    countdown: "残り {0} 秒",
    status: "{1} 件中 残り {0} 件",
    end: "今すぐ終える",
    toast: "{0} まで、{2} 件中 {1} 件をウィンドウなしで打てます",
};

pub fn hold_words(lang: Lang) -> &'static HoldWords {
    match lang {
        Lang::En => &HOLD_EN,
        Lang::Ja => &HOLD_JA,
    }
}

/// Which window of a pre-approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldPhase {
    /// The first call's window, while 1Password asks: the end (`HH:MM:SS`).
    Ask { until: String },
    /// The window that stays while the others may run: the end, and how many calls are left.
    Held { until: String, left: usize },
}

/// The texts of a pre-approval's windows (design `2026-12-06-batch-approval-design.md` §4.5): those of a batch built
/// from the pre-approval's facts, with its own subtitle and lines. The window that stays has a countdown, the button
/// that ends it (an answer of Deny) and no band: 1Password is not expected to ask.
pub fn build_hold(
    f: &Facts,
    steps: &[BatchStep],
    states: &[StepState],
    lang: Lang,
    account: Option<&str>,
    phase: &HoldPhase,
) -> Texts {
    let w = hold_words(lang);
    let mut t = build_batch(f, steps, states, lang, account);
    // the caller's label and the reason, made visible as in build
    let f = &f.shown();
    let of = steps.len();
    match phase {
        HoldPhase::Ask { until } => {
            let rest = if of <= 2 {
                "2".to_owned()
            } else {
                format!("2–{of}")
            };
            t.view.subtitle = fill(w.ask_subtitle, &[until]);
            if let Some(st) = t.view.steps.as_mut() {
                st.label = w.ask_label.to_owned();
            }
            t.view.notes.push(fill(w.ask_note, &[&rest, until]));
        }
        HoldPhase::Held { until, left } => {
            let (left, all) = (left.to_string(), of.to_string());
            let short = caller_short(Some(f), lang);
            t.title = w.title.to_owned();
            t.view.subtitle = fill(w.subtitle, &[&left, &all, until]);
            if let Some(st) = t.view.steps.as_mut() {
                st.label = w.label.to_owned();
            }
            t.view.notes = vec![fill(w.note, &[&short])];
            t.view.countdown = Some(w.countdown.to_owned());
            t.view.status = fill(w.status, &[&left, &all]);
            t.view.band.title = String::new();
            t.view.band.line = String::new();
            t.buttons = vec![(Button::Deny, w.end.to_owned())];
            t.toast = vec![
                w.title.to_owned(),
                fill(w.toast, &[until, &left, &all]),
                format!("{short} · {}", clip_utf16(&f.reason, 80)),
            ];
        }
    }
    t
}

/// The launcher's `Get-Clip`: text longer than `n` UTF-16 units is cut (never inside a surrogate pair) and gets `…`.
pub fn clip_utf16(s: &str, n: usize) -> String {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() <= n {
        return s.to_owned();
    }
    let mut cut = n;
    if cut > 0 && (0xD800..0xDC00).contains(&units[cut - 1]) {
        cut -= 1;
    }
    format!("{}…", String::from_utf16_lossy(&units[..cut]))
}

/// PowerShell's `-f` for the `{0}` and `{1}` of the table.
fn fill(template: &str, args: &[&str]) -> String {
    let mut out = template.to_owned();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), a);
    }
    out
}

/// The launcher's `Build-Ui`. `account` is the account ID for the links ([`account::pick`]), when one is known. The
/// texts come from the facts as one line each that shows what it holds ([`Facts::shown`]): an entry of an older release
/// may send a character that changes the direction of text, and the window, the toast and the status show
/// `<U+202E>` in its place.
pub fn build(f: &Facts, lang: Lang, account: Option<&str>) -> Texts {
    let f = &f.shown();
    let t = table(lang);
    let view = view(f, lang);
    let mut lines = vec![(t.time.to_owned(), f.time.clone())];
    let (mut desc, mut short) = if f.caller.kind == "claude" {
        let desc = match f.caller.pid {
            Some(pid) => format!("Claude Code (pid {pid})"),
            None => "Claude Code".to_owned(),
        };
        (desc, "Claude Code".to_owned())
    } else {
        (t.human.to_owned(), t.human_short.to_owned())
    };
    if let Some(d) = f.caller.detail.as_deref().filter(|d| !d.is_empty()) {
        desc = format!("{desc} · {d}");
    }
    lines.push((t.caller.to_owned(), desc));
    if let Some(h) = &f.herdr {
        let label = if h.label.is_empty() { "?" } else { &h.label };
        let pane = if h.pane.is_empty() { "?" } else { &h.pane };
        lines.push((t.herdr.to_owned(), fill(t.herdr_line, &[label, pane])));
        if !h.label.is_empty() {
            short = format!("{short} · {}", h.label);
        }
    }
    let mut place = f.place.cwd.clone();
    if let Some(repo) = f.place.repo.as_deref().filter(|r| !r.is_empty()) {
        let branch = f
            .place
            .branch
            .as_deref()
            .filter(|b| !b.is_empty())
            .unwrap_or("?");
        place = format!("{repo} ({branch}) · {place}");
    }
    lines.push((t.place.to_owned(), place));
    lines.push((t.reason.to_owned(), f.reason.clone()));
    lines.push((t.command.to_owned(), f.command.clone()));
    let refs_at = lines.len();
    let target = f
        .target
        .as_ref()
        .filter(|tgt| !tgt.item.is_empty())
        .map(|tgt| target_lines_plain(t, tgt, account));
    let refs = f
        .refs
        .as_ref()
        .filter(|r| !r.list.is_empty())
        .map(|r| ref_lines(t, r, account));
    for n in &f.notes {
        match n.kind.as_str() {
            "shared-cleared" => lines.push((t.note.to_owned(), t.shared_cleared.to_owned())),
            "lock-skipped" => lines.push((
                t.note.to_owned(),
                fill(t.lock_skipped, &[n.holder_reason.as_deref().unwrap_or("")]),
            )),
            _ => {}
        }
    }
    let toast = vec![
        t.title.to_owned(),
        fill(t.toast_reason, &[&clip_utf16(&f.reason, 100)]),
        format!("{short} · {}", clip_utf16(&f.command, 80)),
    ];
    Texts {
        title: t.title.to_owned(),
        lines,
        target,
        refs,
        refs_at,
        footer: t.footer.to_owned(),
        others: t.others.to_owned(),
        toast,
        buttons: Vec::new(),
        view,
    }
}

/// The window's view of a call (design `2026-11-26-modern-window-design.md` §4.2): the reason first, the caller,
/// herdr, the repository and the directory as chips, the command in the box, the notes, the band and the footer.
fn view(f: &Facts, lang: Lang) -> View {
    let t = table(lang);
    let w = words(lang);
    let (time, date) = look::split_time(&f.time);
    let mut chips = Vec::new();
    let (kind, mut caller) = if f.caller.kind == "claude" {
        let c = match f.caller.pid {
            Some(pid) => format!("Claude Code (pid {pid})"),
            None => "Claude Code".to_owned(),
        };
        (ChipKind::Claude, c)
    } else {
        (ChipKind::Person, t.human.to_owned())
    };
    if let Some(d) = f.caller.detail.as_deref().filter(|d| !d.is_empty()) {
        caller = format!("{caller} · {d}");
    }
    chips.push(Chip { kind, text: caller });
    if let Some(h) = &f.herdr {
        let label = if h.label.is_empty() { "?" } else { &h.label };
        let pane = if h.pane.is_empty() { "?" } else { &h.pane };
        chips.push(Chip {
            kind: ChipKind::Herdr,
            text: format!("herdr · {label} · {pane}"),
        });
    }
    if let Some(repo) = f.place.repo.as_deref().filter(|r| !r.is_empty()) {
        let branch = f
            .place
            .branch
            .as_deref()
            .filter(|b| !b.is_empty())
            .unwrap_or("?");
        chips.push(Chip {
            kind: ChipKind::Repo,
            text: format!("{repo} · {branch}"),
        });
    }
    if !f.place.cwd.is_empty() {
        chips.push(Chip {
            kind: ChipKind::Folder,
            text: f.place.cwd.clone(),
        });
    }
    let notes = f
        .notes
        .iter()
        .filter_map(|n| match n.kind.as_str() {
            "shared-cleared" => Some(t.shared_cleared.to_owned()),
            "lock-skipped" => Some(fill(
                t.lock_skipped,
                &[n.holder_reason.as_deref().unwrap_or("")],
            )),
            _ => None,
        })
        .collect();
    View {
        icon: Icon::Lock,
        subtitle: w.subtitle.to_owned(),
        time,
        date,
        reason_label: t.reason.to_owned(),
        reason: if f.reason.is_empty() {
            Reason::Missing(w.no_reason.to_owned())
        } else {
            Reason::Given(f.reason.clone())
        },
        chips,
        code_label: t.command.to_owned(),
        code: f.command.clone(),
        code_note: None,
        tree: None,
        tree_short: None,
        steps: None,
        facts: Vec::new(),
        wholes: Vec::new(),
        notes,
        countdown: None,
        status: String::new(),
        band: Band {
            title: w.band_title.to_owned(),
            line: w.band_line.to_owned(),
            sketch: Sketch::Op,
            keep: false,
            alert: false,
        },
        footer: t.footer.to_owned(),
        pre_stage: None,
    }
}

/// The launcher's `Build-RefLines`: the head with the count and the sources, at most [`refs::SHOWN`] references (an ID
/// reference gets the URL of its item when the account is known), "and N more", and the hint when a reference shown
/// could be a link but no account is known.
fn ref_lines(t: &Table, r: &Refs, account: Option<&str>) -> RefLines {
    let from: Vec<String> = r
        .from
        .iter()
        .filter_map(|s| match s.kind.as_str() {
            "args" => Some(t.refs_args.to_owned()),
            "stdin" => Some(t.refs_stdin.to_owned()),
            "file" | "env-file" => s.name.clone().filter(|n| !n.is_empty()),
            _ => None,
        })
        .collect();
    let from = if from.is_empty() {
        "?".to_owned()
    } else {
        from.join(t.refs_sep)
    };
    let total = r.total.max(r.list.len());
    let shown = &r.list[..r.list.len().min(refs::SHOWN)];
    let items: Vec<StepLink> = shown
        .iter()
        .map(|text| {
            let url = account.and_then(|a| {
                refs::link_ids(text).and_then(|(vault, item)| account::item_url(a, vault, item))
            });
            StepLink::new(text.clone(), url)
        })
        .collect();
    let could_link = shown.iter().any(|text| refs::link_ids(text).is_some());
    RefLines {
        head: fill(t.refs, &[&total.to_string(), &from]),
        more: (total > items.len())
            .then(|| fill(t.refs_more, &[&(total - items.len()).to_string()])),
        hint: (could_link && items.iter().all(|l| l.url.is_none())).then(|| t.refs_hint.to_owned()),
        items,
    }
}

/// The launcher's `Get-CallerShort`: Claude Code or a person, and the herdr label (for the holder file).
pub fn caller_short(f: Option<&Facts>, lang: Lang) -> String {
    let t = table(lang);
    let mut short = match f {
        Some(f) if f.caller.kind == "claude" => "Claude Code".to_owned(),
        _ => t.human_short.to_owned(),
    };
    if let Some(label) = f
        .and_then(|f| f.herdr.as_ref())
        .map(|h| h.label.as_str())
        .filter(|l| !l.is_empty())
    {
        short = format!("{short} · {label}");
    }
    short
}

/// The launcher's `Build-NotifyUi`.
pub fn build_notify(n: &Notify, lang: Lang) -> NotifyTexts {
    let t = table(lang);
    let when = if n.when == "start" {
        t.when_start
    } else {
        t.when_end
    };
    let (title, body) = if n.cleared {
        (t.cleared_title, fill(t.cleared_body, &[when]))
    } else {
        (t.failed_title, fill(t.failed_body, &[when]))
    };
    NotifyTexts {
        title: title.to_owned(),
        time: (t.time.to_owned(), n.time.clone()),
        toast: vec![title.to_owned(), body],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use op_reason_core::contract::{FactsCaller, Herdr, Note, Place, RefSource};
    use std::collections::HashMap;

    /// The hexadecimal numbers of `$script:Invisible = @( … )` in a PowerShell script, as pairs.
    fn invisible_table(src: &str, file: &str) -> Vec<(u32, u32)> {
        let start = src
            .find("$script:Invisible = @(")
            .unwrap_or_else(|| panic!("the table of invisible characters in {file}"));
        let body = &src[start + "$script:Invisible = @(".len()..];
        let body = &body[..body.find(')').expect("end of the table")];
        let numbers: Vec<u32> = body
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|w| !w.is_empty())
            .map(|w| u32::from_str_radix(w.trim_start_matches("0x"), 16).expect(w))
            .collect();
        assert!(numbers.len().is_multiple_of(2), "{file}: pairs");
        numbers.chunks(2).map(|p| (p[0], p[1])).collect()
    }

    #[test]
    fn the_powershell_scripts_know_the_same_invisible_characters() {
        let core = op_reason_core::invisible::INVISIBLE.to_vec();
        for (file, src) in [
            (
                "launcher/launcher.ps1",
                include_str!("../../../launcher/launcher.ps1"),
            ),
            (
                "windows/op-reason.ps1",
                include_str!("../../../windows/op-reason.ps1"),
            ),
        ] {
            assert_eq!(
                invisible_table(src, file),
                core,
                "{file} differs from crates/op-reason-core/src/invisible.rs"
            );
        }
    }

    #[test]
    fn the_window_and_the_toast_show_invisible_characters() {
        let rlo = '\u{202E}';
        let f = Facts {
            reason: format!("deploy {rlo}gnp.exe"),
            command: format!("op read op://v/i/{rlo}txt.exe"),
            herdr: Some(Herdr {
                workspace: "w1".into(),
                label: format!("de{rlo}ploy"),
                pane: "w1:p2".into(),
            }),
            place: Place {
                repo: Some("o/r".into()),
                branch: Some("main\u{200B}".into()),
                cwd: format!("~/{rlo}w"),
            },
            ..facts()
        };
        let texts = build(&f, Lang::En, None);
        // Debug writes such a character as its escape, or as it is
        let all = format!("{texts:?}");
        for c in [rlo, '\u{200B}'] {
            let escaped = c.escape_unicode().to_string();
            assert!(!all.contains(c) && !all.contains(&escaped), "{all}");
        }
        let line = |label: &str| {
            texts
                .lines
                .iter()
                .find(|(l, _)| l == label)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        assert_eq!(line("Reason"), "deploy <U+202E>gnp.exe");
        assert_eq!(line("Command"), "op read op://v/i/<U+202E>txt.exe");
        assert_eq!(line("Place"), "o/r (main<U+200B>) · ~/<U+202E>w");
        assert_eq!(texts.toast[1], "Reason: deploy <U+202E>gnp.exe");
        assert_eq!(texts.view.code, "op read op://v/i/<U+202E>txt.exe");
    }

    /// `key = 'value'` lines of `Get-Texts`, Japanese block first, then English.
    fn launcher_tables() -> (HashMap<String, String>, HashMap<String, String>) {
        let src = include_str!("../../../launcher/launcher.ps1");
        let start = src
            .find("function Get-Texts")
            .expect("Get-Texts in launcher.ps1");
        let body = &src[start..];
        let body = &body[..body.find("\n}\n").expect("end of Get-Texts")];
        let mut ja = HashMap::new();
        let mut en = HashMap::new();
        let mut seen_title = 0;
        for line in body.lines() {
            let Some((key, rest)) = line.trim().split_once('=') else {
                continue;
            };
            let key = key.trim();
            let rest = rest.trim();
            let Some(value) = rest.strip_prefix('\'').and_then(|r| r.strip_suffix('\'')) else {
                continue;
            };
            if key == "title" {
                seen_title += 1;
            }
            let map = if seen_title <= 1 { &mut ja } else { &mut en };
            map.insert(key.to_owned(), value.replace("''", "'"));
        }
        (ja, en)
    }

    fn pairs(t: &Table) -> Vec<(&'static str, &'static str)> {
        vec![
            ("title", t.title),
            ("time", t.time),
            ("caller", t.caller),
            ("herdr", t.herdr),
            ("place", t.place),
            ("reason", t.reason),
            ("command", t.command),
            ("note", t.note),
            ("human", t.human),
            ("humanShort", t.human_short),
            ("herdrLine", t.herdr_line),
            ("footer", t.footer),
            ("others", t.others),
            ("toastReason", t.toast_reason),
            ("sharedCleared", t.shared_cleared),
            ("lockSkipped", t.lock_skipped),
            ("clearedTitle", t.cleared_title),
            ("clearedBody", t.cleared_body),
            ("failedTitle", t.failed_title),
            ("failedBody", t.failed_body),
            ("whenStart", t.when_start),
            ("whenEnd", t.when_end),
            ("refs", t.refs),
            ("refsArgs", t.refs_args),
            ("refsStdin", t.refs_stdin),
            ("refsSep", t.refs_sep),
            ("refsMore", t.refs_more),
            ("refsHint", t.refs_hint),
            ("target", t.target),
            ("targetVault", t.target_vault),
        ]
    }

    #[test]
    fn table_matches_the_launcher() {
        let (ja, en) = launcher_tables();
        for (lang, ours, theirs) in [("ja", &JA, &ja), ("en", &EN, &en)] {
            for (key, value) in pairs(ours) {
                assert_eq!(
                    theirs.get(key).map(String::as_str),
                    Some(value),
                    "{lang}.{key} differs from launcher/launcher.ps1"
                );
            }
        }
    }

    #[test]
    fn notify_texts_match_core_shared_notice() {
        for lang in [Lang::En, Lang::Ja] {
            for when in ["start", "end"] {
                for cleared in [true, false] {
                    let n = Notify {
                        kind: "shared-approval".into(),
                        when: when.into(),
                        cleared,
                        time: "12:34:56".into(),
                    };
                    let built = build_notify(&n, lang);
                    let (title, body) =
                        op_reason_core::messages::shared_notice(lang, when, cleared);
                    assert_eq!(built.title, title, "{lang:?} {when} {cleared}");
                    assert_eq!(built.toast, vec![title, body], "{lang:?} {when} {cleared}");
                }
            }
        }
    }

    fn facts() -> Facts {
        Facts {
            time: "2026-11-15 06:05:00".into(),
            caller: FactsCaller {
                kind: "claude".into(),
                pid: Some(42),
                session: Some("s".into()),
                detail: Some("Windows Terminal".into()),
            },
            herdr: None,
            place: Place {
                repo: Some("me/r".into()),
                branch: None,
                cwd: "~\\src\\r".into(),
            },
            reason: "r".repeat(150),
            command: "op vault list".into(),
            notes: vec![Note {
                kind: "lock-skipped".into(),
                holder_reason: Some("why".into()),
            }],
            refs: None,
            target: None,
        }
    }

    #[test]
    fn builds_like_the_launcher() {
        let t = build(&facts(), Lang::Ja, None);
        assert_eq!(t.title, "1Password CLI の承認の依頼");
        let labels: Vec<&str> = t.lines.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(
            labels,
            ["時刻", "呼び手", "場所", "理由", "コマンド", "注意"]
        );
        assert_eq!(t.lines[1].1, "Claude Code (pid 42) · Windows Terminal");
        assert_eq!(t.lines[2].1, "me/r (?) · ~\\src\\r");
        assert!(t.lines[5].1.contains("理由「why」"));
        assert_eq!(t.toast[1].chars().count(), "理由: ".chars().count() + 101);
        assert_eq!(t.toast[2], "Claude Code · op vault list");
    }

    fn batch_steps() -> Vec<BatchStep> {
        vec![
            BatchStep {
                reason: None,
                command: "op read op://Private/api/token".into(),
                effect: Effect::Read,
            },
            BatchStep {
                reason: Some("書き換える".into()),
                command: "op item edit x a=b".into(),
                effect: Effect::Change,
            },
            BatchStep {
                reason: Some("delete the older copy".into()),
                command: "op item delete y".into(),
                effect: Effect::Delete,
            },
        ]
    }

    #[test]
    fn a_batch_lists_its_calls_in_the_place_of_the_command() {
        let mut f = facts();
        f.notes.clear();
        f.reason = "clean up the duplicate tokens".into();
        f.command = "op read op://Private/api/token".into();
        let states = [StepState::Done, StepState::Running];
        let t = build_batch(&f, &batch_steps(), &states, Lang::En, None);
        assert_eq!(t.view.subtitle, "op-reason · 3 calls with one approval");
        assert_eq!(
            t.view.reason,
            Reason::Given("clean up the duplicate tokens".into())
        );
        let steps = t.view.steps.as_ref().expect("the list");
        assert_eq!(
            steps.label,
            "Calls, run in this order (stops at the first that fails)"
        );
        let pills: Vec<Option<(String, bool)>> =
            steps.items.iter().map(|s| s.pill.clone()).collect();
        assert_eq!(
            pills,
            [
                None,
                Some(("changes".into(), false)),
                Some(("deletes".into(), true))
            ]
        );
        let got: Vec<StepState> = steps.items.iter().map(|s| s.state).collect();
        assert_eq!(
            got,
            [StepState::Done, StepState::Running, StepState::Waiting],
            "a call without a state waits"
        );
        assert_eq!(steps.items[0].reason, None);
        assert_eq!(steps.items[2].code, "op item delete y");
        assert_eq!(
            t.lines[4],
            (
                "Command".into(),
                "op read op://Private/api/token (+2 more)".into()
            )
        );
        assert_eq!(
            t.toast[2],
            "Claude Code · op read op://Private/api/token (+2 more)"
        );
        let ui = t.json();
        assert_eq!(ui["steps"]["items"][1]["pill"], "changes");
        assert_eq!(ui["steps"]["items"][0]["state"], "done");
        assert_eq!(ui["steps"]["items"][2]["state"], "waiting");
        let ja = build_batch(&f, &batch_steps(), &[], Lang::Ja, None);
        assert_eq!(ja.view.subtitle, "op-reason · 3 件を 1 回の承認で");
        assert_eq!(
            ja.view.steps.as_ref().unwrap().items[2].pill,
            Some(("削除".into(), true))
        );
        assert_eq!(ja.lines[4].1, "op read op://Private/api/token (ほか 2 件)");
        let one = build_batch(&f, &batch_steps()[..1], &[], Lang::En, None);
        assert_eq!(one.lines[4].1, "op read op://Private/api/token");
        assert!(build(&f, Lang::En, None).view.steps.is_none());
        assert!(build(&f, Lang::En, None).json().get("steps").is_none());
    }

    #[test]
    fn a_batch_shows_the_characters_that_hide_text() {
        let mut f = facts();
        f.notes.clear();
        f.caller = FactsCaller {
            kind: "human".into(),
            ..FactsCaller::default()
        };
        f.herdr = Some(Herdr {
            workspace: "w".into(),
            label: "l\u{202E}ab".into(),
            pane: "1".into(),
        });
        let steps = vec![
            BatchStep {
                reason: None,
                command: "op read op://v/i/\u{202E}txt.exe".into(),
                effect: Effect::Read,
            },
            BatchStep {
                reason: Some("rename \u{200B}it".into()),
                command: "op item edit x".into(),
                effect: Effect::Change,
            },
        ];
        let t = build_batch(&f, &steps, &[], Lang::En, None);
        let items = &t.view.steps.as_ref().unwrap().items;
        assert_eq!(items[0].code, "op read op://v/i/<U+202E>txt.exe");
        assert_eq!(items[1].reason.as_deref(), Some("rename <U+200B>it"));
        let command = t.lines.iter().find(|(label, _)| label == "Command");
        assert_eq!(
            command.map(|(_, v)| v.as_str()),
            Some("op read op://v/i/<U+202E>txt.exe (+1 more)")
        );
        let toast = t.toast.last().unwrap();
        assert!(
            toast.contains("l<U+202E>ab") && toast.contains("<U+202E>txt.exe"),
            "{toast}"
        );
        assert!(!t.json().to_string().contains('\u{202E}'));
    }

    #[test]
    fn a_pre_approval_shows_the_characters_that_hide_text() {
        let mut f = facts();
        f.notes.clear();
        f.caller = FactsCaller {
            kind: "human".into(),
            ..FactsCaller::default()
        };
        f.herdr = Some(Herdr {
            workspace: "w".into(),
            label: "l\u{202E}ab".into(),
            pane: "1".into(),
        });
        f.reason = "tidy \u{200B}up".into();
        let held = build_hold(
            &f,
            &batch_steps(),
            &[StepState::Done],
            Lang::En,
            None,
            &HoldPhase::Held {
                until: "10:45:00".into(),
                left: 2,
            },
        );
        assert!(
            held.view.notes[0].contains("l<U+202E>ab"),
            "{:?}",
            held.view.notes
        );
        let toast = held.toast.last().unwrap();
        assert!(
            toast.contains("l<U+202E>ab") && toast.contains("tidy <U+200B>up"),
            "{toast}"
        );
        assert!(!held.json().to_string().contains('\u{202E}'));
    }

    #[test]
    fn a_pre_approval_asks_once_then_stays_with_a_button() {
        let mut f = facts();
        f.notes.clear();
        f.reason = "tidy up the tokens".into();
        let ask = build_hold(
            &f,
            &batch_steps(),
            &[StepState::Running],
            Lang::En,
            None,
            &HoldPhase::Ask {
                until: "10:45:00".into(),
            },
        );
        assert_eq!(
            ask.view.subtitle,
            "op-reason · the first call now, the others without a window until 10:45:00"
        );
        assert!(
            ask.view.notes[0].starts_with("After you approve, calls 2–3 may run"),
            "{:?}",
            ask.view.notes
        );
        assert!(
            ask.buttons.is_empty(),
            "1Password's prompt answers the first call"
        );
        assert!(
            !ask.view.band.title.is_empty(),
            "the band says where the prompt comes"
        );
        let held = build_hold(
            &f,
            &batch_steps(),
            &[StepState::Done, StepState::Waiting, StepState::Waiting],
            Lang::Ja,
            None,
            &HoldPhase::Held {
                until: "10:45:00".into(),
                left: 2,
            },
        );
        assert_eq!(held.title, "前もって許した呼び出し");
        assert_eq!(
            held.view.subtitle,
            "op-reason · 3 件中 残り 2 件 (10:45:00 まで)"
        );
        assert_eq!(
            held.buttons,
            vec![(Button::Deny, "今すぐ終える".to_owned())]
        );
        assert_eq!(held.view.countdown.as_deref(), Some("残り {0} 秒"));
        assert!(
            held.view.band.title.is_empty(),
            "no band: 1Password is not expected to ask"
        );
        assert!(
            held.view.notes[0].starts_with("打てるのは Claude Code が"),
            "{:?}",
            held.view.notes
        );
        assert_eq!(held.toast[0], "前もって許した呼び出し");
        assert_eq!(
            held.view.steps.as_ref().unwrap().items[0].state,
            StepState::Done
        );
    }

    #[test]
    fn people_and_herdr() {
        let mut f = facts();
        f.caller = FactsCaller {
            kind: "human".into(),
            ..FactsCaller::default()
        };
        f.herdr = Some(Herdr {
            workspace: "w".into(),
            label: "lab".into(),
            pane: String::new(),
        });
        let t = build(&f, Lang::En, None);
        assert_eq!(t.lines[1].1, "Human (terminal)");
        assert_eq!(
            t.lines[2],
            ("herdr".into(), "workspace \"lab\" · pane ?".into())
        );
        assert!(t.toast[2].starts_with("Human · lab · "));
    }

    #[test]
    fn notify_texts_and_the_status_shapes() {
        let n = Notify {
            kind: "shared-approval".into(),
            when: "start".into(),
            cleared: true,
            time: "12:34:56".into(),
        };
        let t = build_notify(&n, Lang::En);
        assert_eq!(t.title, "Cleared a shared 1Password CLI approval");
        assert!(t.toast[1].contains("(before the call)"), "{:?}", t.toast);
        assert_eq!(
            t.json(),
            json!({"title": t.title, "lines": [["Time", "12:34:56"]], "toast": t.toast})
        );
        let failed = build_notify(
            &Notify {
                when: "end".into(),
                cleared: false,
                ..n
            },
            Lang::Ja,
        );
        assert_eq!(
            failed.title,
            "共有の 1Password CLI の承認を消せませんでした"
        );
        assert!(failed.toast[1].contains("(op を打った後)"));
        let ui = build(&facts(), Lang::En, None).json();
        assert_eq!(ui["lines"][0], json!(["Time", "2026-11-15 06:05:00"]));
        assert_eq!(ui["toast"].as_array().map(Vec::len), Some(3));
    }

    #[test]
    fn caller_short_like_the_launcher() {
        let mut f = facts();
        assert_eq!(caller_short(Some(&f), Lang::Ja), "Claude Code");
        f.caller.kind = "human".into();
        f.herdr = Some(Herdr {
            workspace: "w".into(),
            label: "lab".into(),
            pane: "p".into(),
        });
        assert_eq!(caller_short(Some(&f), Lang::Ja), "人 · lab");
        assert_eq!(caller_short(None, Lang::En), "Human");
    }

    const ACCOUNT: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const ID_REF: &str = "op://abcdefghijklmnopqrstuvwxyz/0123456789abcdefghijklmnop/password";

    fn with_refs(list: &[&str], total: usize, from: Vec<RefSource>) -> Facts {
        let mut f = facts();
        f.refs = Some(Refs {
            total,
            from,
            list: list.iter().map(|r| r.to_string()).collect(),
            account: None,
        });
        f
    }

    fn src(kind: &str, name: Option<&str>) -> RefSource {
        RefSource {
            kind: kind.into(),
            name: name.map(str::to_owned),
        }
    }

    #[test]
    fn the_references_after_the_command_with_links_once_the_account_is_known() {
        let mut list = vec![
            ID_REF,
            "op://Private/proxmox/token",
            "op://$ENV/db/password",
        ];
        list.extend(["op://v/i/f"; 5]);
        let f = with_refs(
            &list,
            11,
            vec![
                src("args", None),
                src("file", Some("app.tpl")),
                src("stdin", None),
            ],
        );
        let t = build(&f, Lang::Ja, Some(ACCOUNT));
        assert_eq!(
            t.lines[t.refs_at - 1].0,
            "コマンド",
            "right after the command line"
        );
        assert_eq!(t.lines[t.refs_at].0, "注意", "before the notes");
        let r = t.refs.as_ref().unwrap();
        assert_eq!(r.head, "読む参照 (11 件・引数、app.tpl、標準入力 から)");
        assert_eq!(r.items.len(), 8);
        assert_eq!(
            r.items[0].url.as_deref(),
            Some(
                "onepassword://view-item?a=ABCDEFGHIJKLMNOPQRSTUVWXYZ&v=abcdefghijklmnopqrstuvwxyz&i=0123456789abcdefghijklmnop"
            )
        );
        assert!(
            r.items[1..].iter().all(|l| l.url.is_none()),
            "names and variables stay plain"
        );
        assert!(
            r.items.iter().all(|l| l.caution_suffix.is_none()),
            "unresolved plain refs carry no caution suffix"
        );
        assert_eq!(r.more.as_deref(), Some("ほか 3 件"));
        assert_eq!(r.hint, None);
        let en = build(&f, Lang::En, Some(ACCOUNT));
        let r = en.refs.as_ref().unwrap();
        assert_eq!(
            r.head,
            "References to read (11, from arguments, app.tpl, stdin)"
        );
        assert_eq!(r.more.as_deref(), Some("and 3 more"));
        assert_eq!(
            en.json()["refs"],
            json!({
                "head": r.head,
                "items": r.items.iter().map(|l| json!({"text": l.text, "linked": l.url.is_some()})).collect::<Vec<_>>(),
                "more": "and 3 more",
                "hint": null,
            })
        );
        assert_eq!(en.json()["refs"]["items"][0]["linked"], true);
    }

    #[test]
    fn the_hint_only_when_a_reference_could_be_a_link() {
        let f = with_refs(
            &[ID_REF, "op://Private/proxmox/token"],
            2,
            vec![src("env-file", Some(".env"))],
        );
        let t = build(&f, Lang::En, None);
        let r = t.refs.as_ref().unwrap();
        assert_eq!(r.head, "References to read (2, from .env)");
        assert!(r.items.iter().all(|l| l.url.is_none()));
        assert_eq!(r.more, None);
        assert_eq!(r.hint.as_deref(), Some(EN.refs_hint));
        assert_eq!(
            build(&f, Lang::Ja, None).refs.unwrap().hint.as_deref(),
            Some(JA.refs_hint)
        );
        let names = with_refs(&["op://Private/proxmox/token"], 1, vec![src("args", None)]);
        assert_eq!(build(&names, Lang::En, None).refs.unwrap().hint, None);
        assert_eq!(
            build(&f, Lang::En, Some("not-an-account"))
                .refs
                .unwrap()
                .hint
                .as_deref(),
            Some(EN.refs_hint),
            "an account that cannot build a URL gives no links"
        );
    }

    #[test]
    fn no_block_without_references() {
        let t = build(&facts(), Lang::En, Some(ACCOUNT));
        assert_eq!(t.refs, None);
        assert!(t.json().get("refs").is_none());
        let empty = with_refs(&[], 0, vec![]);
        assert_eq!(build(&empty, Lang::En, None).refs, None);
    }

    #[test]
    fn the_shared_link_table_through_the_texts() {
        let table: Value =
            serde_json::from_str(include_str!("../../../tests/cases/refs.json")).unwrap();
        for l in table["links"].as_array().unwrap() {
            let r = l["ref"].as_str().unwrap();
            let f = with_refs(&[r], 1, vec![src("args", None)]);
            let linked = build(&f, Lang::En, Some(ACCOUNT)).refs.unwrap().items[0]
                .url
                .is_some();
            assert_eq!(linked, l["vault"].is_string(), "{r}");
        }
    }

    #[test]
    fn both_languages_for_the_switch() {
        let both = Both::build(&facts(), None);
        assert_eq!(both.get(Lang::En).title, "1Password CLI approval request");
        assert_eq!(both.get(Lang::Ja).title, "1Password CLI の承認の依頼");
        assert_eq!(both.get(Lang::Ja), &build(&facts(), Lang::Ja, None));
        assert_eq!(both.en.lines.len(), both.ja.lines.len());
        let labels: Vec<&str> = SWITCH.iter().map(|(t, _)| *t).collect();
        assert_eq!(labels, ["English", "日本語"]);
    }

    #[test]
    fn the_view_of_a_call() {
        let v = build(&facts(), Lang::Ja, None).view;
        assert_eq!(v.icon, Icon::Lock);
        assert_eq!(v.subtitle, "op-reason · 1Password に承認を求めています");
        assert_eq!(
            (v.time.as_str(), v.date.as_str()),
            ("06:05:00", "2026-11-15")
        );
        assert_eq!(v.reason_label, "理由");
        assert_eq!(v.reason, Reason::Given("r".repeat(150)));
        assert_eq!(
            v.chips,
            vec![
                Chip {
                    kind: ChipKind::Claude,
                    text: "Claude Code (pid 42) · Windows Terminal".into()
                },
                Chip {
                    kind: ChipKind::Repo,
                    text: "me/r · ?".into()
                },
                Chip {
                    kind: ChipKind::Folder,
                    text: "~\\src\\r".into()
                },
            ]
        );
        assert_eq!(v.code_label, "コマンド");
        assert_eq!(v.code, "op vault list");
        assert_eq!(v.code_note, None);
        assert!(v.facts.is_empty());
        assert_eq!(v.notes.len(), 1);
        assert!(v.notes[0].contains("理由「why」"), "{:?}", v.notes);
        assert_eq!(v.countdown, None);
        assert_eq!(v.status, "");
        assert_eq!(v.band.sketch, Sketch::Op);
        assert_eq!(
            look::marked(&v.band.title).text,
            "1Password の画面は、ふつう画面の中央に出ます"
        );
        assert_eq!(
            look::marked(&v.band.line).text,
            "出ないときは右下のトレイの 1Password (^ の中) から"
        );
        assert_eq!(v.footer, JA.footer);
        let en = build(&facts(), Lang::En, None).view;
        assert_eq!(en.subtitle, "op-reason · asking 1Password for approval");
        assert_eq!(
            look::marked(&en.band.title).text,
            "1Password's prompt usually opens in the middle of the screen"
        );
        assert_eq!(en.footer, EN.footer);
    }

    #[test]
    fn herdr_and_a_person_in_chips() {
        let mut f = facts();
        f.caller = FactsCaller {
            kind: "human".into(),
            ..FactsCaller::default()
        };
        f.herdr = Some(Herdr {
            workspace: "w".into(),
            label: "lab".into(),
            pane: String::new(),
        });
        let v = build(&f, Lang::En, None).view;
        assert_eq!(
            v.chips[..2],
            [
                Chip {
                    kind: ChipKind::Person,
                    text: "Human (terminal)".into()
                },
                Chip {
                    kind: ChipKind::Herdr,
                    text: "herdr · lab · ?".into()
                },
            ]
        );
        f.reason = String::new();
        assert_eq!(
            build(&f, Lang::Ja, None).view.reason,
            Reason::Missing("理由なし".into())
        );
    }

    #[test]
    fn the_status_ui_keeps_the_launchers_shape() {
        let t = build(&facts(), Lang::En, None);
        let ui = t.json();
        let keys: Vec<&String> = ui.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["footer", "lines", "others", "title", "toast"]);
        assert_eq!(ui["lines"].as_array().map(Vec::len), Some(t.lines.len()));
    }

    #[test]
    fn clip_keeps_surrogate_pairs_whole() {
        assert_eq!(clip_utf16("abc", 3), "abc");
        assert_eq!(clip_utf16("abcd", 3), "abc…");
        // 😀 is two units: cutting after one would split it
        assert_eq!(clip_utf16("a😀b", 2), "a…");
    }

    #[test]
    fn single_call_target_links_hints_and_resolved_outcomes() {
        use crate::resolve::{Candidate, Outcome, ResolvedCall};
        use op_reason_core::contract::ItemTarget;

        let v = "abcdefghijklmnopqrstuvwxyz";
        let i = "0123456789abcdefghijklmnop";
        let mut f = facts();
        f.target = Some(ItemTarget {
            kind: "item".into(),
            item: i.into(),
            vault: Some(v.into()),
            account: None,
        });

        // Fast-path ID-complete with known account: linked, no hint
        let linked = build(&f, Lang::En, Some(ACCOUNT));
        let tgt = linked.target.as_ref().unwrap();
        assert_eq!(tgt.head, "Target item");
        assert_eq!(tgt.items.len(), 1);
        assert!(
            tgt.items[0]
                .url
                .as_deref()
                .unwrap()
                .starts_with("onepassword://view-item?a=")
        );
        assert_eq!(tgt.items[0].caution_suffix, None);
        assert_eq!(tgt.hint, None);
        assert_eq!(linked.json()["target"]["items"][0]["linked"], true);

        // No account known (launcher fallback / lock skipped): plain + hint
        let no_acct = build(&f, Lang::Ja, None);
        let tgt_ja = no_acct.target.as_ref().unwrap();
        assert_eq!(tgt_ja.head, "対象の項目");
        assert!(tgt_ja.items[0].url.is_none());
        assert_eq!(tgt_ja.items[0].caution_suffix, None);
        assert_eq!(tgt_ja.hint.as_deref(), Some(JA.refs_hint));

        // Resolved with title from pre-stage
        let res = ResolvedCall {
            target: Some((
                ItemTarget {
                    kind: "item".into(),
                    item: "deploy token".into(),
                    vault: Some("Private".into()),
                    account: None,
                },
                Outcome::Resolved {
                    account_id: Some(ACCOUNT.into()),
                    candidate: Candidate {
                        vault_id: v.into(),
                        vault_name: "Private".into(),
                        item_id: i.into(),
                        title: "deploy token".into(),
                    },
                },
            )),
            refs: None,
        };
        let both = Both::build_resolved(&f, &res);
        assert_eq!(
            both.en.target.as_ref().unwrap().items[0].text,
            format!("deploy token · Private ({i})")
        );
        assert!(both.en.target.as_ref().unwrap().items[0].url.is_some());
        assert_eq!(
            both.en.target.as_ref().unwrap().items[0].caution_suffix,
            None
        );

        // Not found carries bold-caution suffix for the trailing label only
        let nf = ResolvedCall {
            target: Some((
                ItemTarget {
                    kind: "item".into(),
                    item: "missing".into(),
                    vault: Some("Private".into()),
                    account: None,
                },
                Outcome::NotFound,
            )),
            refs: None,
        };
        let both_nf = Both::build_resolved(&f, &nf);
        let nf_en = &both_nf.en.target.as_ref().unwrap().items[0];
        let nf_ja = &both_nf.ja.target.as_ref().unwrap().items[0];
        assert_eq!(nf_en.text, "missing (vault Private) — not found");
        assert_eq!(nf_en.url, None);
        assert_eq!(nf_en.caution_suffix.as_deref(), Some("— not found"));
        assert_eq!(nf_en.caution_utf16_range(), Some((24, 11)));
        assert_eq!(nf_ja.text, "missing (保管庫 Private) — 見つかりません");
        assert_eq!(nf_ja.url, None);
        assert_eq!(nf_ja.caution_suffix.as_deref(), Some("— 見つかりません"));
        assert_eq!(nf_ja.caution_utf16_range(), Some((22, 9)));
        assert_eq!(
            both_nf.en.json()["target"]["items"],
            json!([{"text": "missing (vault Private) — not found", "linked": false}])
        );
    }

    #[test]
    fn batch_steps_carry_per_step_links_and_resolve_window_previews_upcoming_calls() {
        use crate::resolve::{Candidate, Outcome, ResolvedCall};
        use op_reason_core::contract::ItemTarget;

        let v = "abcdefghijklmnopqrstuvwxyz";
        let i = "0123456789abcdefghijklmnop";
        let f = facts();
        let steps = vec![BatchStep {
            reason: None,
            command: "op item delete \"deploy token\" --vault Private".into(),
            effect: Effect::Delete,
        }];
        let resolved = vec![ResolvedCall {
            target: Some((
                ItemTarget {
                    kind: "item".into(),
                    item: "deploy token".into(),
                    vault: Some("Private".into()),
                    account: None,
                },
                Outcome::Resolved {
                    account_id: Some(ACCOUNT.into()),
                    candidate: Candidate {
                        vault_id: v.into(),
                        vault_name: "Private".into(),
                        item_id: i.into(),
                        title: "deploy token".into(),
                    },
                },
            )),
            refs: None,
        }];
        let both = Both::build_batch_resolved(&f, &steps, &resolved, &[StepState::Running]);
        let step0 = &both.en.view.steps.as_ref().unwrap().items[0];
        assert_eq!(step0.links.len(), 1);
        assert!(step0.links[0].url.is_some());
        assert_eq!(
            both.en.json()["steps"]["items"][0]["links"][0]["linked"],
            true
        );

        let pre = Both::build_resolve(
            &f,
            &["op item list --vault Private --include-archive --format json".into()],
            &[StepState::Running],
            &["op item delete \"deploy token\" --vault Private".into()],
        );
        assert!(!both.en.view.is_pre_stage());
        assert!(pre.en.view.is_pre_stage());
        assert!(pre.ja.view.is_pre_stage());
        assert_eq!(pre.en.view.icon, Icon::Lookup);
        assert_eq!(pre.ja.view.icon, Icon::Lookup);
        assert_eq!(pre.en.title, "Internal lookup for item links");
        assert_eq!(pre.ja.title, "リンク表示のための内部取得");
        assert_eq!(
            pre.en.view.subtitle,
            "Auto-inserted by op-reason · not returned to caller"
        );
        assert_eq!(
            pre.ja.view.subtitle,
            "op-reason が自動で実行 · 呼び出し元には返りません"
        );
        assert!(
            pre.en.refs.is_none() && pre.ja.refs.is_none(),
            "main preview moves into the subdued trigger card instead of bottom refs"
        );

        let mut clean_f = f.clone();
        clean_f.notes.clear();
        clean_f.reason = "古いデプロイ用の API token の項目を消す".into();
        let pre_clean = Both::build_resolve(
            &clean_f,
            &["op item list --vault Private --include-archive --format json".into()],
            &[StepState::Running],
            &[
                "op item get \"deploy token\" --vault Private".into(),
                "op item delete \"deploy token\" --vault Private".into(),
            ],
        );
        assert!(
            pre_clean.en.view.notes.is_empty() && pre_clean.ja.view.notes.is_empty(),
            "yellow '!' warning note is replaced by the top calm banner"
        );
        assert_eq!(
            pre_clean.en.view.steps.as_ref().unwrap().label,
            "Internal command running now"
        );
        assert_eq!(
            pre_clean.ja.view.steps.as_ref().unwrap().label,
            "今実行する内部コマンド"
        );

        let ps_en = pre_clean.en.view.pre_stage.as_ref().expect("en pre_stage");
        let ps_ja = pre_clean.ja.view.pre_stage.as_ref().expect("ja pre_stage");
        assert_eq!(ps_en.badge, "AUTO");
        assert_eq!(ps_ja.badge, "自動前段");
        assert_eq!(ps_en.calm.len(), 3);
        assert_eq!(ps_ja.calm.len(), 3);
        assert!(ps_en.calm[0].lead.contains("Not returned to the caller"));
        assert!(ps_en.calm[1].lead.contains("No secret values are read"));
        assert!(ps_en.calm[2].lead.contains("op signout --all"));
        assert!(ps_ja.calm[0].lead.contains("呼び出し元には渡りません"));
        assert!(ps_ja.calm[1].lead.contains("秘密値は読みません"));
        assert!(ps_ja.calm[2].lead.contains("op signout --all"));
        assert_eq!(ps_en.trigger_head, "Triggered by (not run yet)");
        assert_eq!(
            ps_ja.trigger_head,
            "きっかけになった本命リクエスト (まだ実行されません)"
        );
        assert_eq!(
            ps_ja.trigger_reason,
            "理由: 古いデプロイ用の API token の項目を消す"
        );
        assert_eq!(ps_en.trigger_context.0, Some(ChipKind::Claude));
        assert!(ps_en.trigger_context.1.contains("Claude Code (pid 42)"));
        assert_eq!(
            ps_en.trigger_commands,
            vec![
                "[1/2] op item get \"deploy token\" --vault Private",
                "[2/2] op item delete \"deploy token\" --vault Private",
            ]
        );

        // Missing reason and invisible characters in pre-stage inputs are safely formatted.
        let mut rlo_f = clean_f;
        rlo_f.reason = String::new();
        let pre_empty_reason = Both::build_resolve(
            &rlo_f,
            &["op account get --account team\u{202E} --format json".into()],
            &[StepState::Running],
            &["op item delete \u{200B}tok".into()],
        );
        let ps_empty_en = pre_empty_reason.en.view.pre_stage.as_ref().unwrap();
        let ps_empty_ja = pre_empty_reason.ja.view.pre_stage.as_ref().unwrap();
        assert_eq!(ps_empty_en.trigger_reason, "Reason: no reason given");
        assert_eq!(ps_empty_ja.trigger_reason, "理由: 理由なし");
        assert_eq!(
            ps_empty_en.trigger_commands,
            vec!["op item delete <U+200B>tok"]
        );
        assert_eq!(
            pre_empty_reason.en.view.steps.as_ref().unwrap().items[0].code,
            "op account get --account team<U+202E> --format json"
        );
    }

    #[test]
    fn ambiguous_candidates_never_hide_subsequent_references_and_note_omitted_lines() {
        use crate::resolve::{Candidate, Outcome, ResolvedCall};
        use op_reason_core::contract::{RefSource, Refs};

        let make_ambig = |tag: char| {
            let shown: Vec<Candidate> = (0..8)
                .map(|k| Candidate {
                    vault_id: "abcdefghijklmnopqrstuvwxyz".into(),
                    vault_name: "Private".into(),
                    item_id: format!("{tag}{k:025}"),
                    title: "dup".into(),
                })
                .collect();
            Outcome::Ambiguous {
                account_id: Some(ACCOUNT.into()),
                total: 8,
                shown,
            }
        };
        let third_ref = "op://Production/prod-db/password";
        let r = Refs {
            total: 3,
            from: vec![RefSource {
                kind: "file".into(),
                name: Some("tpl.env".into()),
            }],
            list: vec![
                "op://Private/dup/one".into(),
                "op://Private/dup/two".into(),
                third_ref.into(),
            ],
            account: None,
        };
        let resolved = ResolvedCall {
            target: None,
            refs: Some((
                r.clone(),
                vec![
                    ("op://Private/dup/one".into(), Some(make_ambig('a'))),
                    ("op://Private/dup/two".into(), Some(make_ambig('b'))),
                    (third_ref.into(), Some(Outcome::NotFound)),
                ],
            )),
        };
        let mut f = facts();
        f.refs = Some(r);

        let both = Both::build_resolved(&f, &resolved);
        let en_refs = both.en.refs.as_ref().unwrap();
        assert_eq!(en_refs.items.len(), 16);
        let third_en = en_refs
            .items
            .iter()
            .find(|l| l.text.contains(third_ref))
            .expect("third reference must remain visible");
        assert_eq!(third_en.caution_suffix.as_deref(), Some("— not found"));
        assert!(third_en.caution_utf16_range().is_some());
        let third_ja = both
            .ja
            .refs
            .as_ref()
            .unwrap()
            .items
            .iter()
            .find(|l| l.text.contains(third_ref))
            .expect("third reference visible in ja");
        assert_eq!(third_ja.caution_suffix.as_deref(), Some("— 見つかりません"));
        assert!(third_ja.caution_utf16_range().is_some());
        assert_eq!(en_refs.more.as_deref(), Some("and 3 more"));
        assert_eq!(
            both.ja.refs.as_ref().unwrap().more.as_deref(),
            Some("ほか 3 件")
        );

        let steps = vec![BatchStep {
            reason: None,
            command: "op inject -i tpl.env".into(),
            effect: Effect::Read,
        }];
        let batch_both = Both::build_batch_resolved(&f, &steps, &[resolved], &[StepState::Running]);
        let step0 = &batch_both.en.view.steps.as_ref().unwrap().items[0];
        assert_eq!(step0.links.len(), 16);
        let batch_third = step0
            .links
            .iter()
            .find(|l| l.text.contains(third_ref))
            .expect("third reference must remain visible in batch step");
        assert_eq!(batch_third.caution_suffix.as_deref(), Some("— not found"));
        assert!(batch_third.caution_utf16_range().is_some());
        assert_eq!(step0.more.as_deref(), Some("and 3 more"));
    }

    #[test]
    fn not_found_caution_suffix_propagates_across_refs_batch_and_hold_plans() {
        use crate::resolve::{Candidate, Outcome, ResolvedCall};
        use op_reason_core::contract::{ItemTarget, RefSource, Refs};

        let v = "abcdefghijklmnopqrstuvwxyz";
        let i = "0123456789abcdefghijklmnop";
        let f = facts();

        // Single-call op:// refs mixing linked, dynamic $VAR (plain), and NotFound
        let r = Refs {
            total: 3,
            from: vec![RefSource {
                kind: "file".into(),
                name: Some("app.env.tpl".into()),
            }],
            list: vec![
                "op://Private/found-item/token".into(),
                "op://$APP_ENV/sentry/dsn".into(),
                "op://Private/missing-ref/password".into(),
            ],
            account: None,
        };
        let single_res = ResolvedCall {
            target: None,
            refs: Some((
                r.clone(),
                vec![
                    (
                        "op://Private/found-item/token".into(),
                        Some(Outcome::Resolved {
                            account_id: Some(ACCOUNT.into()),
                            candidate: Candidate {
                                vault_id: v.into(),
                                vault_name: "Private".into(),
                                item_id: i.into(),
                                title: "found-item".into(),
                            },
                        }),
                    ),
                    ("op://$APP_ENV/sentry/dsn".into(), None),
                    (
                        "op://Private/missing-ref/password".into(),
                        Some(Outcome::NotFound),
                    ),
                ],
            )),
        };
        let mut f_refs = f.clone();
        f_refs.refs = Some(r);
        let single_both = Both::build_resolved(&f_refs, &single_res);
        let en_items = &single_both.en.refs.as_ref().unwrap().items;
        assert!(en_items[0].url.is_some() && en_items[0].caution_suffix.is_none());
        assert!(en_items[1].url.is_none() && en_items[1].caution_suffix.is_none());
        assert_eq!(
            en_items[2].text,
            "op://Private/missing-ref/password — not found"
        );
        assert_eq!(en_items[2].caution_suffix.as_deref(), Some("— not found"));
        assert_eq!(en_items[2].caution_utf16_range(), Some((34, 11)));
        let ja_items = &single_both.ja.refs.as_ref().unwrap().items;
        assert_eq!(
            ja_items[2].text,
            "op://Private/missing-ref/password — 見つかりません"
        );
        assert_eq!(
            ja_items[2].caution_suffix.as_deref(),
            Some("— 見つかりません")
        );
        assert_eq!(ja_items[2].caution_utf16_range(), Some((34, 9)));

        // Batch & Hold (--pre-approve): resolved link + missing item target + missing op:// ref
        let batch_steps = vec![
            BatchStep {
                reason: None,
                command: "op item edit \"deploy token\" --vault Private".into(),
                effect: Effect::Change,
            },
            BatchStep {
                reason: None,
                command: "op item delete \"no-such-item-check-i5\" --vault Private".into(),
                effect: Effect::Delete,
            },
            BatchStep {
                reason: None,
                command: "op read op://Private/missing-ref/token".into(),
                effect: Effect::Read,
            },
        ];
        let batch_resolved = vec![
            ResolvedCall {
                target: Some((
                    ItemTarget {
                        kind: "item".into(),
                        item: "deploy token".into(),
                        vault: Some("Private".into()),
                        account: None,
                    },
                    Outcome::Resolved {
                        account_id: Some(ACCOUNT.into()),
                        candidate: Candidate {
                            vault_id: v.into(),
                            vault_name: "Private".into(),
                            item_id: i.into(),
                            title: "deploy token".into(),
                        },
                    },
                )),
                refs: None,
            },
            ResolvedCall {
                target: Some((
                    ItemTarget {
                        kind: "item".into(),
                        item: "no-such-item-check-i5".into(),
                        vault: Some("Private".into()),
                        account: None,
                    },
                    Outcome::NotFound,
                )),
                refs: None,
            },
            ResolvedCall {
                target: None,
                refs: Some((
                    Refs {
                        total: 1,
                        from: vec![RefSource {
                            kind: "args".into(),
                            name: None,
                        }],
                        list: vec!["op://Private/missing-ref/token".into()],
                        account: None,
                    },
                    vec![(
                        "op://Private/missing-ref/token".into(),
                        Some(Outcome::NotFound),
                    )],
                )),
            },
        ];

        // HoldStepLinks round-trips through JSON and preserves caution_suffix in both languages
        let hold_links = hold_step_links(&batch_resolved);
        let round_tripped: Vec<HoldStepLinks> =
            serde_json::from_str(&serde_json::to_string(&hold_links).unwrap()).unwrap();
        let hold_both = Both::build_hold_resolved(
            &f,
            &batch_steps,
            &round_tripped,
            &[StepState::Done, StepState::Waiting, StepState::Waiting],
            &HoldPhase::Held {
                until: "10:45:00".into(),
                left: 2,
            },
        );
        let en_steps = &hold_both.en.view.steps.as_ref().unwrap().items;
        assert!(en_steps[0].links[0].url.is_some());
        assert_eq!(en_steps[0].links[0].caution_suffix, None);
        assert_eq!(
            en_steps[1].links[0].text,
            "no-such-item-check-i5 (vault Private) — not found"
        );
        assert_eq!(
            en_steps[1].links[0].caution_suffix.as_deref(),
            Some("— not found")
        );
        assert_eq!(en_steps[1].links[0].caution_utf16_range(), Some((38, 11)));
        assert_eq!(
            en_steps[2].links[0].text,
            "op://Private/missing-ref/token — not found"
        );
        assert_eq!(
            en_steps[2].links[0].caution_suffix.as_deref(),
            Some("— not found")
        );

        let ja_steps = &hold_both.ja.view.steps.as_ref().unwrap().items;
        assert_eq!(
            ja_steps[1].links[0].text,
            "no-such-item-check-i5 (保管庫 Private) — 見つかりません"
        );
        assert_eq!(
            ja_steps[1].links[0].caution_suffix.as_deref(),
            Some("— 見つかりません")
        );
        assert_eq!(ja_steps[1].links[0].caution_utf16_range(), Some((36, 9)));
        assert_eq!(
            ja_steps[2].links[0].caution_suffix.as_deref(),
            Some("— 見つかりません")
        );
    }
}
