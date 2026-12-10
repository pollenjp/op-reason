//! The answers the SSH relay remembers, seen and forgotten from the settings (design
//! `2026-12-10-forget-answers-design.md` §6, §7): the request through the relay's control pipe, and the texts of the
//! command line and the window.

use serde_json::{Value, json};

use crate::args::clip;
use crate::lang::Lang;
use crate::logview::display_width;
use crate::settings::engine::Ctx;
use crate::ssh::ctl::{CtlError, Entry, Reply, Request, Which};
use crate::time;

/// What `answers` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// The answers remembered now.
    List,
    /// Forget these answers, or all.
    Forget(Which),
}

/// Asks the relay that answers on `pipe` (the default pipe when none) and returns its reply. A reply that says the
/// request failed is an error too.
pub fn ask(ctx: &Ctx, pipe: Option<&str>, act: &Act) -> Result<Reply, CtlError> {
    let request = match act {
        Act::List => Request::List,
        Act::Forget(which) => Request::Forget {
            which: which.clone(),
            from: ctx.from.to_owned(),
            caller: ctx.sys.caller(),
        },
    };
    let pipe = pipe.unwrap_or(crate::settings::values::RELAY_PIPE);
    let line = ctx.sys.relay_ctl(pipe, &request.render())?;
    let reply = Reply::parse(&line).map_err(CtlError::Failed)?;
    if !reply.ok {
        return Err(CtlError::Failed(
            reply.error.unwrap_or_else(|| "the relay refused".into()),
        ));
    }
    Ok(reply)
}

/// The JSON of a request that got no reply.
pub fn error_json(e: &CtlError) -> Value {
    let detail = match e {
        CtlError::NotRunning => json!({}),
        CtlError::Old(pid) => json!({"pid": pid}),
        CtlError::Failed(m) => json!({"error": m}),
    };
    json!({"v": 1, "ok": false, "error": e.code(), "detail": detail})
}

/// Why the relay gave no reply, one line.
pub fn error_line(lang: Lang, e: &CtlError) -> String {
    match (lang, e) {
        (Lang::En, CtlError::NotRunning) => {
            "the SSH relay is not running: no answers are remembered".into()
        }
        (Lang::Ja, CtlError::NotRunning) => {
            "SSH の中継は動いていません (覚えている答えはありません)".into()
        }
        (Lang::En, CtlError::Old(pid)) => format!(
            "the SSH relay (pid {pid}) does not tell its answers: it is older than this op-reason, or its control pipe could not be made; restart it (op-reason --settings relay restart)"
        ),
        (Lang::Ja, CtlError::Old(pid)) => format!(
            "SSH の中継 (pid {pid}) は覚えている答えを教えません。この op-reason より古いか、制御のパイプを作れませんでした。起こし直してください (op-reason --settings relay restart)"
        ),
        (Lang::En, CtlError::Failed(m)) => format!("could not ask the SSH relay: {m}"),
        (Lang::Ja, CtlError::Failed(m)) => format!("SSH の中継に聞けませんでした: {m}"),
    }
}

/// An answer as a word of the language, with what it covers.
pub fn answer_label(lang: Lang, answer: &str) -> String {
    match (lang, answer) {
        (Lang::En, "allow") => "Allowed (this call)".into(),
        (Lang::En, "allow-ssh") => "Allowed (this ssh)".into(),
        (Lang::En, "allow-terminal") => "Allowed (this terminal)".into(),
        (Lang::En, "deny") => "Denied".into(),
        (Lang::Ja, "allow") => "許可 (この呼び出し)".into(),
        (Lang::Ja, "allow-ssh") => "許可 (この ssh)".into(),
        (Lang::Ja, "allow-terminal") => "許可 (この端末)".into(),
        (Lang::Ja, "deny") => "拒否".into(),
        (_, other) => other.to_owned(),
    }
}

/// The last part of a path (`C:\…\Orca.exe` → `Orca.exe`).
fn base(name: &str) -> &str {
    name.rsplit(['\\', '/']).next().unwrap_or(name)
}

/// Who asked: the root with its PID and rule, then the client.
pub fn caller(lang: Lang, e: &Entry) -> String {
    let mut s = match &e.root {
        Some(r) => format!("{} (pid {}, {})", base(&r.name), r.pid, e.rule),
        None => e.rule.clone(),
    };
    if let Some(c) = &e.client {
        s.push_str(" → ");
        s.push_str(&format!("{} (pid {})", base(&c.name), c.pid));
    }
    if let Some(d) = &e.distro {
        s.push_str(match lang {
            Lang::En => " · WSL ",
            Lang::Ja => " · WSL ",
        });
        s.push_str(d);
    }
    s
}

/// The key: its name in 1Password, else its fingerprint.
pub fn key(e: &Entry) -> String {
    e.key
        .comment
        .clone()
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| e.key.fp.clone())
}

/// When it was given (the local time) and how long it has left.
pub fn when(lang: Lang, e: &Entry) -> String {
    let minutes = (e.left + 59) / 60;
    let at = time::at(e.at).hms;
    match lang {
        Lang::En => format!("{at} · {minutes} min left"),
        Lang::Ja => format!("{at} · 残り {minutes} 分"),
    }
}

/// The header of the list.
pub fn header(lang: Lang) -> [&'static str; 6] {
    match lang {
        Lang::En => ["Answer", "Caller", "Key", "Reason", "Answered", "Record"],
        Lang::Ja => ["答え", "呼び手", "鍵", "理由", "答えた時刻", "記録"],
    }
}

/// One answer as the list shows it.
pub fn row(lang: Lang, e: &Entry) -> [String; 6] {
    [
        answer_label(lang, &e.answer),
        caller(lang, e),
        key(e),
        if e.reason.is_empty() {
            "-".into()
        } else {
            clip(&e.reason, 40, "…")
        },
        when(lang, e),
        e.id.clone(),
    ]
}

/// The window's order: denials first, then the others, newest first in each.
pub fn window_order(entries: &[Entry]) -> Vec<Entry> {
    let mut out = entries.to_vec();
    out.sort_by(|a, b| {
        b.is_deny()
            .cmp(&a.is_deny())
            .then_with(|| b.at.cmp(&a.at))
            .then_with(|| b.id.cmp(&a.id))
    });
    out
}

/// The lines of `answers`.
pub fn list_lines(lang: Lang, reply: &Reply) -> Vec<String> {
    let entries = reply.answers.as_deref().unwrap_or(&[]);
    if entries.is_empty() {
        return vec![none(lang).to_owned()];
    }
    let mut rows: Vec<Vec<String>> = vec![header(lang).iter().map(|s| s.to_string()).collect()];
    rows.extend(entries.iter().map(|e| row(lang, e).to_vec()));
    table(&rows)
}

/// The line of an empty list.
pub fn none(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "no answers are remembered",
        Lang::Ja => "覚えている答えはありません",
    }
}

/// The lines of `answers forget`: one per answer forgotten, one per ID not remembered.
pub fn forget_lines(lang: Lang, reply: &Reply) -> Vec<String> {
    let forgot = reply.forgot.as_deref().unwrap_or(&[]);
    let missing = reply.missing.as_deref().unwrap_or(&[]);
    let mut out: Vec<String> = forgot
        .iter()
        .map(|e| {
            let what = format!(
                "{} · {} · {} ({})",
                answer_label(lang, &e.answer),
                caller(lang, e),
                key(e),
                e.id
            );
            match lang {
                Lang::En => format!("forgotten: {what}"),
                Lang::Ja => format!("忘れた: {what}"),
            }
        })
        .collect();
    out.extend(missing.iter().map(|id| match lang {
        Lang::En => format!("not remembered: {id}"),
        Lang::Ja => format!("覚えていない: {id}"),
    }));
    if out.is_empty() {
        out.push(none(lang).to_owned());
    }
    out
}

/// What the window says of the last forget, one line.
pub fn forget_status(lang: Lang, reply: &Reply) -> String {
    let n = reply.forgot.as_ref().map_or(0, Vec::len);
    let missing = reply.missing.as_ref().map_or(0, Vec::len);
    match lang {
        Lang::En if missing > 0 => {
            format!("forgot {n} answers; {missing} were no longer remembered")
        }
        Lang::En => format!("forgot {n} answers: the next request of their calls asks again"),
        Lang::Ja if missing > 0 => {
            format!("{n} 件の答えを忘れました。{missing} 件はもう覚えていませんでした")
        }
        Lang::Ja => {
            format!("{n} 件の答えを忘れました。その呼び出しの次の求めで、もう一度窓が出ます")
        }
    }
}

/// The rows padded to their columns (wide characters count twice), the last column as it is.
fn table(rows: &[Vec<String>]) -> Vec<String> {
    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut widths = vec![0usize; n];
    for r in rows {
        for (w, c) in widths.iter_mut().zip(r.iter()) {
            *w = (*w).max(display_width(c));
        }
    }
    rows.iter()
        .map(|r| {
            let mut line = String::new();
            for (k, c) in r.iter().enumerate() {
                line.push_str(c);
                if k + 1 < r.len() {
                    line.push_str(&" ".repeat(widths[k] - display_width(c) + 2));
                }
            }
            line.trim_end().to_owned()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::ctl::{KeyJson, ProcJson};

    fn entry(id: &str, answer: &str, at: i64) -> Entry {
        Entry {
            id: id.into(),
            answer: answer.into(),
            covers: vec!["call".into()],
            at,
            left: 3540,
            key: KeyJson {
                fp: "SHA256:k".into(),
                comment: None,
            },
            rule: "parent".into(),
            root: Some(ProcJson {
                pid: 4321,
                name: "explorer.exe".into(),
            }),
            client: Some(ProcJson {
                pid: 25568,
                name: r"C:\Orca\Orca.exe".into(),
            }),
            reason: String::new(),
            distro: None,
        }
    }

    #[test]
    fn the_texts_of_an_answer() {
        let e = entry("d1", "deny", 0);
        assert_eq!(
            caller(Lang::En, &e),
            "explorer.exe (pid 4321, parent) → Orca.exe (pid 25568)"
        );
        assert_eq!(key(&e), "SHA256:k", "the fingerprint without a comment");
        assert!(when(Lang::En, &e).ends_with("59 min left"));
        assert!(when(Lang::Ja, &e).ends_with("残り 59 分"));
        assert_eq!(answer_label(Lang::Ja, "deny"), "拒否");
        assert_eq!(answer_label(Lang::En, "allow-ssh"), "Allowed (this ssh)");
    }

    #[test]
    fn the_window_puts_denials_first() {
        let order = window_order(&[
            entry("a", "allow", 30),
            entry("d1", "deny", 10),
            entry("d2", "deny", 20),
        ]);
        assert_eq!(
            order.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(),
            ["d2", "d1", "a"]
        );
    }
}
