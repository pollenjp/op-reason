//! The target item of an argument-targeted `op` call (design `2027-01-01-item-links-design.md` §3):
//! `op item get / edit / delete / move / share <item>` and `op document get / edit / delete <item>` (with `items` and
//! `documents` aliases, and `--current-vault` as the vault of `item move`).
//!
//! The PowerShell entry implements the same rules; `tests/cases/targets.json` keeps the two in step.

use crate::args::clip;
use crate::contract::ItemTarget;
use crate::refs::{self, ACCOUNT_CHARS, GLOBAL_VALUE_FLAGS, LOGGED_CHARS, SHOWN_CHARS, shown};

/// Whether `s` is a 1Password vault or item ID: 26 ASCII lowercase letters or digits.
pub fn is_item_id(s: &str) -> bool {
    s.len() == 26
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// Command-specific long flags that take a separate value argument when written without `=`.
const VALUE_FLAGS: [&str; 12] = [
    "--destination-vault",
    "--fields",
    "--title",
    "--url",
    "--tags",
    "--template",
    "--emails",
    "--expires-in",
    "--out-file",
    "--file-mode",
    "--file-name",
    "--category",
];

/// The extracted target of one call, before payload/log clipping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collected {
    /// `"item"` or `"document"`.
    pub kind: &'static str,
    /// The target item (`<itemName>` or `<itemID>`), as [`refs::shown`].
    pub item: String,
    /// The target vault (`--vault`, or `--current-vault` for `item move`), as [`refs::shown`].
    pub vault: Option<String>,
    /// The last `--account` before `--`, as [`refs::shown`].
    pub account: Option<String>,
}

impl Collected {
    /// The payload's `facts.target` / `BatchCall.target` (cut at [`SHOWN_CHARS`] and [`ACCOUNT_CHARS`]).
    pub fn facts(&self) -> ItemTarget {
        ItemTarget {
            kind: self.kind.to_string(),
            item: clip(&self.item, SHOWN_CHARS, "…"),
            vault: self.vault.as_deref().map(|v| clip(v, SHOWN_CHARS, "…")),
            account: self.account.as_deref().map(|a| clip(a, ACCOUNT_CHARS, "…")),
        }
    }

    /// The log's `start.target` (cut at [`LOGGED_CHARS`], without `account`).
    pub fn log(&self) -> ItemTarget {
        ItemTarget {
            kind: self.kind.to_string(),
            item: clip(&self.item, LOGGED_CHARS, "…"),
            vault: self.vault.as_deref().map(|v| clip(v, LOGGED_CHARS, "…")),
            account: None,
        }
    }
}

/// Extracts the target item of a call from `op`'s arguments (after `--reason` has been removed).
/// `piped_item_template`: true when `op item edit` received non-empty piped template bytes on stdin, in which case the
/// target item lives in the piped JSON rather than positional arguments.
pub fn collect(args: &[String], piped_item_template: bool) -> Option<Collected> {
    let mut pos: Vec<&str> = Vec::with_capacity(5);
    let mut vault_flag: Option<&str> = None;
    let mut current_vault_flag: Option<&str> = None;
    let mut account_flag: Option<&str> = None;

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            break;
        }
        if a == "--account" {
            account_flag = args.get(i + 1).map(String::as_str);
            i += 2;
            continue;
        }
        if let Some(v) = a.strip_prefix("--account=") {
            account_flag = Some(v);
            i += 1;
            continue;
        }
        if a == "--vault" {
            vault_flag = args.get(i + 1).map(String::as_str);
            i += 2;
            continue;
        }
        if let Some(v) = a.strip_prefix("--vault=") {
            vault_flag = Some(v);
            i += 1;
            continue;
        }
        if a == "--current-vault" {
            current_vault_flag = args.get(i + 1).map(String::as_str);
            i += 2;
            continue;
        }
        if let Some(v) = a.strip_prefix("--current-vault=") {
            current_vault_flag = Some(v);
            i += 1;
            continue;
        }
        if GLOBAL_VALUE_FLAGS.contains(&a) || VALUE_FLAGS.contains(&a) {
            i += 2;
            continue;
        }
        if a.starts_with("--") {
            // `--flag=value` carries its own value; boolean / optional-`=` flags consume no separate argument.
            i += 1;
            continue;
        }
        // Bare `"-"` is a positional stdin marker in pflag, NOT a short flag!
        if a != "-" && a.starts_with('-') {
            // Short flag group (e.g. `-o out.bin` or `-fo out.bin` on `op document get`): `-o` takes either the rest of
            // the group or the next argument.
            let group: Vec<char> = a[1..].chars().collect();
            let mut step = 1;
            for (k, c) in group.iter().enumerate() {
                if *c == 'o' {
                    if k + 1 == group.len() {
                        step = 2;
                    }
                    break;
                }
            }
            i += step;
            continue;
        }
        if pos.len() < 5 {
            pos.push(a);
        }
        i += 1;
    }

    let [noun_raw, verb_raw, target_raw, extra @ ..] = pos.as_slice() else {
        return None;
    };
    let noun = noun_raw.to_ascii_lowercase();
    let verb = verb_raw.to_ascii_lowercase();
    let kind = match (noun.as_str(), verb.as_str()) {
        ("item" | "items", "edit") => "item",
        ("item" | "items", "get" | "delete" | "move" | "share") if extra.is_empty() => "item",
        ("document" | "documents", "edit") if extra.len() <= 1 => "document",
        ("document" | "documents", "get" | "delete") if extra.is_empty() => "document",
        _ => return None,
    };

    // Exclusions: stdin (`-`), share links (`http(s)://...`), and `op item edit` piped templates / `field=value`
    // assignments when `-` was omitted.
    if *target_raw == "-" {
        return None;
    }
    let lower_target = target_raw.to_ascii_lowercase();
    if lower_target.starts_with("https://") || lower_target.starts_with("http://") {
        return None;
    }
    if kind == "item" && verb == "edit" && (piped_item_template || target_raw.contains('=')) {
        return None;
    }

    let item = shown(target_raw);
    if item.is_empty() {
        return None;
    }
    let chosen_vault = if kind == "item" && verb == "move" {
        current_vault_flag
    } else {
        vault_flag
    };
    let vault = chosen_vault.map(shown).filter(|v| !v.is_empty());
    let account = account_flag.map(shown).filter(|a| !a.is_empty());

    let _ = refs::SHOWN; // keeps module link explicit
    Some(Collected {
        kind,
        item,
        vault,
        account,
    })
}
