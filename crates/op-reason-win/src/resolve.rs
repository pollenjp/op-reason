//! Portable two-stage metadata resolution planning and matching (design `2027-01-01-item-links-design.md` §4).
//!
//! When a desktop call (or any step of a `--batch` / `--pre-approve`) touches a target item (`op item` / `op document`)
//! or a non-variable `op://` reference whose account, vault, or item ID is missing, `op-reason.exe` plans the smallest
//! set of read-only metadata commands (`op account get` or `op item list --include-archive --format json`), runs them
//! under a dedicated pre-stage window, learns `(id, host)` via `op whoami`, closes every CLI session with mandatory
//! `op signout --all`, and matches the returned metadata into clickable `onepassword://view-item?…` links.

use op_reason_core::args::clip;
use op_reason_core::contract::{BatchCall, Facts, ItemTarget, Refs};
use op_reason_core::{args, refs, targets};
use serde_json::Value;

use crate::account::{self, Account};

/// Maximum candidate links shown when multiple items share a title (`refs::SHOWN` = 8).
pub const CANDIDATE_SHOWN: usize = refs::SHOWN;
/// Maximum characters kept for a resolved item title or vault name.
pub const META_CHARS: usize = 120;

/// The target item and/or `op://` references of one call.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CallInput {
    pub target: Option<ItemTarget>,
    pub refs: Option<Refs>,
}

impl CallInput {
    /// Builds input for a single call from `facts`, falling back to extracting `ItemTarget` from `fallback_args` when
    /// an older WSL executable sent a payload without `facts.target` (respecting `piped_item_template` so `op item edit`
    /// with piped template bytes on stdin never extracts a positional target).
    pub fn from_facts(
        facts: &Facts,
        fallback_args: Option<&[String]>,
        piped_item_template: bool,
    ) -> Self {
        let f = facts.shown();
        let target = f.target.or_else(|| {
            fallback_args
                .and_then(|a| targets::collect(a, piped_item_template))
                .map(|t| t.facts())
        });
        CallInput {
            target,
            refs: f.refs,
        }
    }

    /// Builds input for one step of a batch or pre-approval, falling back to `decoded_args` when an older WSL
    /// executable omitted `BatchCall.target` / `BatchCall.refs`.
    pub fn from_batch_call(call: &BatchCall, decoded_args: &[String]) -> Self {
        let target = call
            .target
            .as_ref()
            .map(ItemTarget::shown)
            .or_else(|| targets::collect(decoded_args, false).map(|t| t.facts()));
        let refs = call
            .refs
            .as_ref()
            .map(|r| {
                let f = Facts {
                    refs: Some(r.clone()),
                    ..Facts::default()
                };
                f.shown().refs.unwrap()
            })
            .or_else(|| refs::collect(decoded_args, &|_| None, None).facts());
        CallInput { target, refs }
    }
}

/// Returns the single explicit `--account` selector shared by every call in `calls_args`, or `None` when any call uses
/// the default account (no `--account`) or when two calls specify different `--account` values.
pub fn single_account_selector<S: AsRef<[String]>>(calls_args: &[S]) -> Option<String> {
    let first = calls_args.first()?;
    let want = refs::plan(first.as_ref()).account?;
    let clean = want.trim();
    if clean.is_empty() {
        return None;
    }
    for args in &calls_args[1..] {
        let other = refs::plan(args.as_ref()).account?;
        if !other.trim().eq_ignore_ascii_case(clean) {
            return None;
        }
    }
    Some(clean.to_owned())
}

/// Which read-only `op` metadata command a pre-stage query runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryKind {
    /// Every target in this account group already has 26-char vault and item IDs; only `account_id` is missing.
    AccountGet,
    /// At least one target needs item and/or vault ID lookup (`vault: None` searches all accessible vaults).
    ItemList { vault: Option<String> },
}

/// One planned pre-stage metadata command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    pub account: Option<String>,
    pub kind: QueryKind,
}

impl Query {
    /// `op`'s arguments (without `op`).
    pub fn op_args(&self) -> Vec<String> {
        let mut out = Vec::new();
        match &self.kind {
            QueryKind::AccountGet => {
                out.push("account".into());
                out.push("get".into());
                if let Some(acct) = &self.account {
                    out.push("--account".into());
                    out.push(acct.clone());
                }
                out.push("--format".into());
                out.push("json".into());
            }
            QueryKind::ItemList { vault } => {
                out.push("item".into());
                out.push("list".into());
                if let Some(v) = vault {
                    out.push("--vault".into());
                    out.push(v.clone());
                }
                if let Some(acct) = &self.account {
                    out.push("--account".into());
                    out.push(acct.clone());
                }
                out.push("--include-archive".into());
                out.push("--format".into());
                out.push("json".into());
            }
        }
        out
    }

    /// Masked display command (`op item list …` / `op account get …`) for the pre-stage window.
    pub fn display_command(&self) -> String {
        args::display(&args::mask(&self.op_args()))
    }
}

/// One matching item returned by `op item list --format json` (metadata only, sanitized).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub vault_id: String,
    pub vault_name: String,
    pub item_id: String,
    pub title: String,
}

/// Resolution result for one target item or `op://` reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// All 3 IDs were already known without running a pre-stage.
    Complete {
        account_id: String,
        vault_id: String,
        item_id: String,
    },
    /// Pre-stage did not run (`lock == "skipped"`, or `launcher.ps1` equivalent) and at least one ID is missing.
    /// `could_link`: both `vault` and `item` are 26-char IDs (so `refs_hint` explains why no link is shown).
    Unlinked { could_link: bool },
    /// Both `vault` and `item` were already 26-char IDs; `AccountGet` / `whoami` ran to learn `account_id`.
    AccountLearned {
        account_id: Option<String>,
        vault_id: String,
        item_id: String,
    },
    /// Exactly one item matched in `op item list`.
    Resolved {
        account_id: Option<String>,
        candidate: Candidate,
    },
    /// Zero items matched in `op item list`.
    NotFound,
    /// Multiple items matched in `op item list` (`shown` capped at [`CANDIDATE_SHOWN`]).
    Ambiguous {
        account_id: Option<String>,
        total: usize,
        shown: Vec<Candidate>,
    },
}

/// One shown `op://` reference text and its optional resolution outcome (`None` means `$VAR` or non-item syntax).
pub type ResolvedRef = (String, Option<Outcome>);

/// The resolved target and/or references of one call.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedCall {
    pub target: Option<(ItemTarget, Outcome)>,
    pub refs: Option<(Refs, Vec<ResolvedRef>)>,
}

/// Aggregate match counts across a pre-stage run (for `Status.resolve` and `log::Resolve`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub matched: usize,
    pub missing: usize,
    pub ambiguous: usize,
}

/// The pre-stage query plan for a call, batch, or pre-approval.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub calls: Vec<CallInput>,
    pub queries: Vec<Query>,
    /// Distinct account selectors (`--account`) touched by `queries`, in first-seen order.
    pub account_groups: Vec<Option<String>>,
    /// Known accounts before the pre-stage ran (so already-complete 3-ID targets stay distinguished from incomplete ones).
    initial_accounts: Vec<Account>,
}

/// Normalizes an `--account` selector for grouping (`None` when absent/blank; lowercased without `https://` or `/`).
fn account_key(want: Option<&str>) -> Option<String> {
    let w = want.map(str::trim).filter(|w| !w.is_empty())?;
    let lower = w.to_ascii_lowercase();
    let stripped = lower.strip_prefix("https://").unwrap_or(&lower);
    let trimmed = stripped.trim_end_matches('/');
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Normalizes a vault specifier for deduplicating `--vault` queries: exact for 26-char IDs, lowercase for names.
fn vault_key(v: &str) -> String {
    if targets::is_item_id(v) {
        v.to_owned()
    } else {
        v.to_ascii_lowercase()
    }
}

struct Need {
    acct_raw: Option<String>,
    acct_key: Option<String>,
    vault: Option<String>,
    ids_complete: bool,
}

fn inspect_need(
    acct_raw: Option<&str>,
    vault: Option<&str>,
    item: &str,
    accounts: &[Account],
) -> Option<Need> {
    let ids_complete = vault.is_some_and(targets::is_item_id) && targets::is_item_id(item);
    let known_acct = account::pick(accounts, acct_raw).is_some();
    if ids_complete && known_acct {
        return None;
    }
    let clean_raw = acct_raw
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_owned);
    Some(Need {
        acct_key: account_key(clean_raw.as_deref()),
        acct_raw: clean_raw,
        vault: vault.map(str::to_owned),
        ids_complete,
    })
}

/// Plans the minimal read-only metadata queries needed across `calls` (Spec §4.1–§4.2).
/// `Plan.queries` is empty whenever every target and non-variable `op://` reference already has all three IDs.
pub fn plan(calls: &[CallInput], accounts: &[Account]) -> Plan {
    struct Group {
        acct_key: Option<String>,
        acct_raw: Option<String>,
        needs_item_list: bool,
        has_omitted_vault: bool,
        vaults: Vec<(String, String)>, // (vault_key, first-seen raw vault)
    }

    let mut groups: Vec<Group> = Vec::new();
    let mut push_need = |need: Need| {
        let g = match groups.iter_mut().find(|g| g.acct_key == need.acct_key) {
            Some(g) => g,
            None => {
                groups.push(Group {
                    acct_key: need.acct_key,
                    acct_raw: need.acct_raw,
                    needs_item_list: false,
                    has_omitted_vault: false,
                    vaults: Vec::new(),
                });
                groups.last_mut().expect("just pushed")
            }
        };
        if !need.ids_complete {
            g.needs_item_list = true;
            match need.vault {
                None => g.has_omitted_vault = true,
                Some(v) => {
                    let vk = vault_key(&v);
                    if !g.vaults.iter().any(|(k, _)| k == &vk) {
                        g.vaults.push((vk, v));
                    }
                }
            }
        }
    };

    for call in calls {
        if let Some(t) = &call.target
            && let Some(need) =
                inspect_need(t.account.as_deref(), t.vault.as_deref(), &t.item, accounts)
        {
            push_need(need);
        }
        if let Some(r) = &call.refs {
            let shown = &r.list[..r.list.len().min(refs::SHOWN)];
            for text in shown {
                if let Some((v, i)) = refs::vault_item(text)
                    && let Some(need) = inspect_need(r.account.as_deref(), Some(v), i, accounts)
                {
                    push_need(need);
                }
            }
        }
    }

    let mut queries = Vec::new();
    let mut account_groups = Vec::new();
    for g in groups {
        account_groups.push(g.acct_raw.clone());
        if !g.needs_item_list {
            queries.push(Query {
                account: g.acct_raw,
                kind: QueryKind::AccountGet,
            });
        } else if g.has_omitted_vault {
            queries.push(Query {
                account: g.acct_raw,
                kind: QueryKind::ItemList { vault: None },
            });
        } else {
            for (_, v) in g.vaults {
                queries.push(Query {
                    account: g.acct_raw.clone(),
                    kind: QueryKind::ItemList { vault: Some(v) },
                });
            }
        }
    }

    Plan {
        calls: calls.to_vec(),
        queries,
        account_groups,
        initial_accounts: accounts.to_vec(),
    }
}

/// Evaluates `calls` without running any pre-stage (used on the fast path when `plan.queries.is_empty()`, and when
/// `lock == "skipped"`).
pub fn without_pre_stage(calls: &[CallInput], accounts: &[Account]) -> Vec<ResolvedCall> {
    let eval_one = |acct: Option<&str>, vault: Option<&str>, item: &str| -> Outcome {
        let ids_ok = vault.is_some_and(targets::is_item_id) && targets::is_item_id(item);
        if ids_ok && let Some(a) = account::pick(accounts, acct) {
            return Outcome::Complete {
                account_id: a.id.clone(),
                vault_id: vault.unwrap_or_default().to_owned(),
                item_id: item.to_owned(),
            };
        }
        Outcome::Unlinked { could_link: ids_ok }
    };

    calls
        .iter()
        .map(|c| {
            let target = c.target.as_ref().map(|t| {
                let out = eval_one(t.account.as_deref(), t.vault.as_deref(), &t.item);
                (t.clone(), out)
            });
            let refs = c.refs.as_ref().map(|r| {
                let shown = &r.list[..r.list.len().min(refs::SHOWN)];
                let items = shown
                    .iter()
                    .map(|text| {
                        let out = refs::vault_item(text)
                            .map(|(v, i)| eval_one(r.account.as_deref(), Some(v), i));
                        (text.clone(), out)
                    })
                    .collect();
                (r.clone(), items)
            });
            ResolvedCall { target, refs }
        })
        .collect()
}

/// Parses `op item list --format json` output into sanitized [`Candidate`] records; malformed JSON or entries without
/// 26-char `id` and `vault.id` are skipped.
pub fn parse_item_list(json: &str) -> Vec<Candidate> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(json.trim_start_matches('\u{feff}'))
    else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|entry| {
            let item_id = entry.get("id")?.as_str()?;
            let vault = entry.get("vault")?;
            let vault_id = vault.get("id")?.as_str()?;
            if !targets::is_item_id(item_id) || !targets::is_item_id(vault_id) {
                return None;
            }
            let title = entry
                .get("title")
                .and_then(Value::as_str)
                .map(|s| clip(&refs::shown(s), META_CHARS, "…"))
                .unwrap_or_default();
            let vault_name = vault
                .get("name")
                .and_then(Value::as_str)
                .map(|s| clip(&refs::shown(s), META_CHARS, "…"))
                .unwrap_or_default();
            Some(Candidate {
                vault_id: vault_id.to_owned(),
                vault_name,
                item_id: item_id.to_owned(),
                title,
            })
        })
        .collect()
}

fn match_candidates(
    entries: &[Candidate],
    scoped_to_vault: bool,
    want_vault: Option<&str>,
    want_item: &str,
) -> Vec<Candidate> {
    let want_item = refs::shown(want_item);
    let want_item = want_item.as_str();
    let want_vault_shown = want_vault.map(refs::shown);
    let want_vault = want_vault_shown.as_deref();
    let in_vault: Vec<&Candidate> = entries
        .iter()
        .filter(|c| {
            if scoped_to_vault {
                return true;
            }
            let Some(v) = want_vault else {
                return true;
            };
            if targets::is_item_id(v) {
                c.vault_id == v
            } else {
                c.vault_id.eq_ignore_ascii_case(v) || c.vault_name.eq_ignore_ascii_case(v)
            }
        })
        .collect();

    let matched: Vec<&Candidate> = if targets::is_item_id(want_item) {
        let by_id: Vec<&Candidate> = in_vault
            .iter()
            .copied()
            .filter(|c| c.item_id == want_item)
            .collect();
        if !by_id.is_empty() {
            by_id
        } else {
            in_vault
                .into_iter()
                .filter(|c| c.title.eq_ignore_ascii_case(want_item))
                .collect()
        }
    } else {
        in_vault
            .into_iter()
            .filter(|c| c.title.eq_ignore_ascii_case(want_item))
            .collect()
    };

    let mut unique: Vec<Candidate> = Vec::new();
    for c in matched {
        if !unique
            .iter()
            .any(|u| u.vault_id == c.vault_id && u.item_id == c.item_id)
        {
            unique.push(c.clone());
        }
    }
    unique
}

/// Evaluates all targets and references against the JSON `outputs` of `plan.queries`, the updated `accounts` list, and
/// any per-group `(account_selector, Account)` pairs learned during pre-stage (Spec §4.4 — needed when `--account` was
/// an email address or custom shorthand not derivable from `(id, host)` in `account.json`).
pub fn finish(
    plan: &Plan,
    outputs: &[String],
    accounts: &[Account],
    learned: &[(Option<String>, Account)],
) -> (Vec<ResolvedCall>, Counts) {
    let parsed: Vec<(&Query, Vec<Candidate>)> = plan
        .queries
        .iter()
        .enumerate()
        .map(|(idx, q)| {
            let items = match &q.kind {
                QueryKind::AccountGet => Vec::new(),
                QueryKind::ItemList { .. } => outputs
                    .get(idx)
                    .map(|s| parse_item_list(s))
                    .unwrap_or_default(),
            };
            (q, items)
        })
        .collect();

    let mut counts = Counts::default();

    let mut resolve_one = |acct_raw: Option<&str>,
                           want_vault: Option<&str>,
                           want_item: &str|
     -> Outcome {
        let key = account_key(acct_raw);
        let initial_account = account::pick(&plan.initial_accounts, acct_raw);
        let account_id = learned
            .iter()
            .find(|(g, _)| account_key(g.as_deref()) == key)
            .map(|(_, a)| a.id.clone())
            .or_else(|| account::pick(accounts, acct_raw).map(|a| a.id.clone()));
        let ids_ok = want_vault.is_some_and(targets::is_item_id) && targets::is_item_id(want_item);
        let was_complete = ids_ok && initial_account.is_some();

        // Find matching ItemList query for `(key, want_vault)` first (it may exist even for an ID-complete target when
        // another target in the same vault/account needed `op item list`, giving us the item's title for free!).
        let list_query = parsed.iter().find_map(|(q, items)| {
            if account_key(q.account.as_deref()) != key {
                return None;
            }
            match &q.kind {
                QueryKind::AccountGet => None,
                QueryKind::ItemList { vault: None } => Some((false, items.as_slice())),
                QueryKind::ItemList { vault: Some(qv) } => (want_vault.map(vault_key).as_deref()
                    == Some(vault_key(qv).as_str()))
                .then_some((true, items.as_slice())),
            }
        });

        if ids_ok {
            if let Some((scoped, items)) = list_query {
                let cands = match_candidates(items, scoped, want_vault, want_item);
                if cands.len() == 1 {
                    if !was_complete {
                        counts.matched += 1;
                    }
                    return Outcome::Resolved {
                        account_id,
                        candidate: cands.into_iter().next().expect("1 candidate"),
                    };
                }
            }
            let v = want_vault.unwrap_or_default().to_owned();
            let i = want_item.to_owned();
            if was_complete {
                return Outcome::Complete {
                    account_id: account_id
                        .or_else(|| initial_account.map(|a| a.id.clone()))
                        .expect("was_complete implies initial_account"),
                    vault_id: v,
                    item_id: i,
                };
            }
            let had_pre_stage = parsed
                .iter()
                .any(|(q, _)| account_key(q.account.as_deref()) == key);
            if had_pre_stage {
                if account_id.is_some() {
                    counts.matched += 1;
                }
                return Outcome::AccountLearned {
                    account_id,
                    vault_id: v,
                    item_id: i,
                };
            }
            if let Some(a) = account_id {
                return Outcome::Complete {
                    account_id: a,
                    vault_id: v,
                    item_id: i,
                };
            }
            return Outcome::Unlinked { could_link: true };
        }

        if let Some((scoped, items)) = list_query {
            let cands = match_candidates(items, scoped, want_vault, want_item);
            return match cands.len() {
                0 => {
                    counts.missing += 1;
                    Outcome::NotFound
                }
                1 => {
                    counts.matched += 1;
                    Outcome::Resolved {
                        account_id,
                        candidate: cands.into_iter().next().expect("1 candidate"),
                    }
                }
                total => {
                    counts.ambiguous += 1;
                    Outcome::Ambiguous {
                        account_id,
                        total,
                        shown: cands.into_iter().take(CANDIDATE_SHOWN).collect(),
                    }
                }
            };
        }

        Outcome::Unlinked { could_link: false }
    };

    let out = plan
        .calls
        .iter()
        .map(|c| {
            let target = c.target.as_ref().map(|t| {
                let o = resolve_one(t.account.as_deref(), t.vault.as_deref(), &t.item);
                (t.clone(), o)
            });
            let refs = c.refs.as_ref().map(|r| {
                let shown = &r.list[..r.list.len().min(refs::SHOWN)];
                let items = shown
                    .iter()
                    .map(|text| {
                        let o = refs::vault_item(text)
                            .map(|(v, i)| resolve_one(r.account.as_deref(), Some(v), i));
                        (text.clone(), o)
                    })
                    .collect();
                (r.clone(), items)
            });
            ResolvedCall { target, refs }
        })
        .collect();

    (out, counts)
}

#[cfg(test)]
mod tests {
    use op_reason_core::contract::{ItemTarget, RefSource, Refs};

    use super::*;
    use crate::account::Account;

    const A: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    const B: &str = "ZYXWVUTSRQPONMLKJIHGFEDCBA";
    const V1: &str = "abcdefghijklmnopqrstuvwxyz";
    const V2: &str = "zyxwvutsrqponmlkjihgfedcba";
    const I1: &str = "0123456789abcdefghijklmnop";
    const I2: &str = "ponmlkjihgfedcba9876543210";

    fn acct(id: &str, host: &str) -> Account {
        Account {
            id: id.into(),
            host: host.into(),
        }
    }

    #[test]
    fn fast_path_plans_zero_queries_when_all_three_ids_are_present() {
        let accounts = vec![acct(A, "example.1password.com")];
        let calls = vec![
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: I1.into(),
                    vault: Some(V1.into()),
                    account: None,
                }),
                refs: None,
            },
            CallInput {
                target: None,
                refs: Some(Refs {
                    total: 2,
                    from: vec![RefSource {
                        kind: "args".into(),
                        name: None,
                    }],
                    list: vec![
                        format!("op://{V1}/{I2}/password"),
                        "op://$VAULT/dyn/secret".into(),
                    ],
                    account: Some("example".into()),
                }),
            },
        ];
        let p = plan(&calls, &accounts);
        assert!(p.queries.is_empty(), "{:?}", p.queries);
        let resolved = without_pre_stage(&calls, &accounts);
        assert!(matches!(
            resolved[0].target.as_ref().map(|(_, o)| o),
            Some(Outcome::Complete { account_id, vault_id, item_id })
                if account_id == A && vault_id == V1 && item_id == I1
        ));
    }

    #[test]
    fn plans_account_get_when_only_account_is_unknown() {
        let calls = vec![CallInput {
            target: Some(ItemTarget {
                kind: "item".into(),
                item: I1.into(),
                vault: Some(V1.into()),
                account: Some("work".into()),
            }),
            refs: None,
        }];
        let p = plan(&calls, &[acct(A, "personal.1password.com")]);
        assert_eq!(
            p.queries,
            vec![Query {
                account: Some("work".into()),
                kind: QueryKind::AccountGet,
            }]
        );
        assert_eq!(
            p.queries[0].op_args(),
            ["account", "get", "--account", "work", "--format", "json"]
        );
    }

    #[test]
    fn coalesces_queries_per_vault_and_all_vaults_when_vault_omitted() {
        let accounts = vec![acct(A, "example.1password.com")];
        // Three steps in the same named vault -> 1 `op item list --vault Private`
        let same_vault = vec![
            CallInput {
                target: None,
                refs: Some(Refs {
                    total: 1,
                    from: vec![],
                    list: vec!["op://Private/api/token".into()],
                    account: None,
                }),
            },
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: "deploy token".into(),
                    vault: Some("private".into()),
                    account: None,
                }),
                refs: None,
            },
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: I1.into(),
                    vault: Some("Private".into()),
                    account: None,
                }),
                refs: None,
            },
        ];
        let p = plan(&same_vault, &accounts);
        assert_eq!(
            p.queries,
            vec![Query {
                account: None,
                kind: QueryKind::ItemList {
                    vault: Some("Private".into())
                },
            }]
        );

        // Adding one vault-less call collapses the whole account group to 1 vault-less `op item list`!
        let mut with_omitted = same_vault;
        with_omitted.push(CallInput {
            target: Some(ItemTarget {
                kind: "document".into(),
                item: "tls-cert".into(),
                vault: None,
                account: None,
            }),
            refs: None,
        });
        let p2 = plan(&with_omitted, &accounts);
        assert_eq!(
            p2.queries,
            vec![Query {
                account: None,
                kind: QueryKind::ItemList { vault: None },
            }]
        );
    }

    #[test]
    fn matches_single_missing_ambiguous_and_sanitizes_invisible_chars() {
        let rlo = '\u{202E}';
        let zwsp = '\u{200B}';
        let json = format!(
            r#"[
              {{"id":"{I1}","title":"Deploy{rlo} Token","vault":{{"id":"{V1}","name":"Pri{zwsp}vate"}},"urls":[{{"href":"https://secret"}}]}},
              {{"id":"{I2}","title":"dup","vault":{{"id":"{V1}","name":"Private"}}}},
              {{"id":"11111111111111111111111111","title":"DUP","vault":{{"id":"{V2}","name":"Shared"}}}}
            ]"#
        );
        let calls = vec![
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: format!("deploy{rlo} token"),
                    vault: None,
                    account: None,
                }),
                refs: None,
            },
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: "missing".into(),
                    vault: None,
                    account: None,
                }),
                refs: None,
            },
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: "dup".into(),
                    vault: None,
                    account: None,
                }),
                refs: None,
            },
        ];
        let p = plan(&calls, &[]);
        assert_eq!(p.queries.len(), 1);
        let updated_accounts = vec![acct(A, "example.1password.com")];
        let (resolved, counts) = finish(&p, &[json], &updated_accounts, &[]);
        assert_eq!(
            (counts.matched, counts.missing, counts.ambiguous),
            (1, 1, 1)
        );
        match &resolved[0].target.as_ref().unwrap().1 {
            Outcome::Resolved {
                account_id,
                candidate,
            } => {
                assert_eq!(account_id.as_deref(), Some(A));
                assert_eq!(candidate.title, "Deploy<U+202E> Token");
                assert_eq!(candidate.vault_name, "Pri<U+200B>vate");
                assert!(!candidate.title.contains(rlo));
                assert!(!candidate.vault_name.contains(zwsp));
            }
            other => panic!("expected Resolved, got {other:?}"),
        }
        assert_eq!(resolved[1].target.as_ref().unwrap().1, Outcome::NotFound);
        match &resolved[2].target.as_ref().unwrap().1 {
            Outcome::Ambiguous {
                account_id,
                total,
                shown,
            } => {
                assert_eq!(account_id.as_deref(), Some(A));
                assert_eq!(*total, 2);
                assert_eq!(shown.len(), 2);
                assert_eq!(shown[0].item_id, I2);
                assert_eq!(shown[1].vault_id, V2);
            }
            other => panic!("expected Ambiguous, got {other:?}"),
        }
        let _ = B;
    }

    #[test]
    fn mixed_batch_preserves_already_complete_ids_when_sibling_runs_item_list() {
        let accounts = vec![acct(A, "example.1password.com")];
        let calls = vec![
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: I1.into(),
                    vault: Some(V1.into()),
                    account: None,
                }),
                refs: None,
            },
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: "missing-name".into(),
                    vault: None,
                    account: None,
                }),
                refs: None,
            },
        ];
        let p = plan(&calls, &accounts);
        assert_eq!(p.queries.len(), 1);
        let (resolved, counts) = finish(&p, &["[]".into()], &accounts, &[]);
        assert_eq!(
            (counts.matched, counts.missing, counts.ambiguous),
            (0, 1, 0)
        );
        assert_eq!(
            resolved[0].target.as_ref().unwrap().1,
            Outcome::Complete {
                account_id: A.into(),
                vault_id: V1.into(),
                item_id: I1.into(),
            }
        );
        assert_eq!(resolved[1].target.as_ref().unwrap().1, Outcome::NotFound);
    }

    #[test]
    fn from_facts_does_not_reextract_target_on_piped_item_edit() {
        let args = vec![
            "item".to_owned(),
            "edit".to_owned(),
            "my-item".to_owned(),
            "--vault".to_owned(),
            "Private".to_owned(),
        ];
        let piped = CallInput::from_facts(&Facts::default(), Some(&args), true);
        assert_eq!(piped.target, None);

        let unpiped = CallInput::from_facts(&Facts::default(), Some(&args), false);
        assert_eq!(
            unpiped.target.as_ref().map(|t| t.item.as_str()),
            Some("my-item")
        );
    }

    #[test]
    fn finish_links_email_and_custom_shorthand_accounts_from_learned_groups() {
        let calls = vec![
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: "deploy token".into(),
                    vault: Some("Private".into()),
                    account: Some("user@work.example.com".into()),
                }),
                refs: None,
            },
            CallInput {
                target: Some(ItemTarget {
                    kind: "item".into(),
                    item: I2.into(),
                    vault: Some(V1.into()),
                    account: Some("corp".into()),
                }),
                refs: None,
            },
        ];
        let p = plan(&calls, &[acct(A, "personal.1password.com")]);
        assert_eq!(p.queries.len(), 2);
        let list_json = format!(
            r#"[{{"id":"{I1}","title":"deploy token","vault":{{"id":"{V1}","name":"Private"}}}}]"#
        );
        // `account.json` keeps only `(id, host)`, so neither `"user@work.example.com"` nor `"corp"` matches
        // `"team.1password.eu"` via `account::pick` — `finish` must use the per-group learned `Account`.
        let updated_accounts = vec![
            acct(A, "personal.1password.com"),
            acct(B, "team.1password.eu"),
        ];
        let learned = vec![
            (
                Some("user@work.example.com".into()),
                acct(B, "team.1password.eu"),
            ),
            (Some("corp".into()), acct(B, "team.1password.eu")),
        ];
        let (resolved, counts) = finish(&p, &[list_json, "{}".into()], &updated_accounts, &learned);
        assert_eq!(counts.matched, 2);
        match &resolved[0].target.as_ref().unwrap().1 {
            Outcome::Resolved { account_id, .. } => assert_eq!(account_id.as_deref(), Some(B)),
            other => panic!("expected Resolved with B, got {other:?}"),
        }
        assert_eq!(
            resolved[1].target.as_ref().unwrap().1,
            Outcome::AccountLearned {
                account_id: Some(B.into()),
                vault_id: V1.into(),
                item_id: I2.into(),
            }
        );
    }

    #[test]
    fn single_account_selector_requires_all_calls_to_share_explicit_account() {
        let s = |words: &[&str]| -> Vec<String> { words.iter().map(|w| (*w).to_owned()).collect() };
        assert_eq!(
            single_account_selector(&[s(&["vault", "list", "--account", "work"])]),
            Some("work".into())
        );
        assert_eq!(
            single_account_selector(&[
                s(&["item", "get", "a", "--account", "work"]),
                s(&["item", "get", "b", "--account=WORK"]),
            ]),
            Some("work".into())
        );
        assert_eq!(
            single_account_selector(&[
                s(&["item", "get", "a", "--account", "work"]),
                s(&["item", "get", "b"]),
            ]),
            None
        );
        assert_eq!(
            single_account_selector(&[
                s(&["item", "get", "a", "--account", "work"]),
                s(&["item", "get", "b", "--account", "personal"]),
            ]),
            None
        );
        assert_eq!(single_account_selector(&[s(&["vault", "list"])]), None);
    }
}
