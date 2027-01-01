//! Runs the target extraction and `op://` decomposition table (`tests/cases/targets.json`) against `op_reason_core`.

use op_reason_core::contract::{BatchCall, Facts, ItemTarget};
use op_reason_core::{refs, targets};
use serde_json::{Value, json};

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .expect("array")
        .iter()
        .map(|s| s.as_str().expect("string").to_string())
        .collect()
}

fn table() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/cases/targets.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn target_table() {
    let table = table();
    let cases = table["cases"].as_array().unwrap();
    assert!(
        cases.len() >= 30,
        "the target table should stay comprehensive"
    );
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let args = strings(&case["args"]);
        let piped = case
            .get("pipedTemplate")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let got = targets::collect(&args, piped);
        let expect = &case["expect"];
        if expect.is_null() {
            assert_eq!(got, None, "{name}");
            continue;
        }
        let c = got.unwrap_or_else(|| panic!("{name}: expected Some, got None"));
        assert_eq!(c.kind, expect["kind"].as_str().unwrap(), "{name}: kind");
        assert_eq!(c.item, expect["item"].as_str().unwrap(), "{name}: item");
        assert_eq!(
            c.vault.as_deref(),
            expect["vault"].as_str(),
            "{name}: vault"
        );
        assert_eq!(
            c.account.as_deref(),
            expect["account"].as_str(),
            "{name}: account"
        );
        assert!(!c.item.contains("supersecret"), "{name}: no secret leak");
    }
}

#[test]
fn ref_vault_item_table() {
    let table = table();
    let list = table["refs"].as_array().unwrap();
    assert!(list.len() >= 10);
    for entry in list {
        let r = entry["ref"].as_str().unwrap();
        let got = refs::vault_item(r).map(|(v, i)| json!([v, i]));
        let want = entry["vault"]
            .as_str()
            .map(|v| json!([v, entry["item"].as_str().unwrap()]));
        assert_eq!(got, want, "{r}");
        assert_eq!(
            refs::link_ids(r).is_some(),
            entry["ids"].as_bool().unwrap(),
            "{r}: ids"
        );
    }
}

#[test]
fn target_clips_and_contract_shown() {
    let args = vec![
        "--account".to_string(),
        "a".repeat(140),
        "item".to_string(),
        "get".to_string(),
        "i".repeat(350),
        "--vault".to_string(),
        "v".repeat(350),
    ];
    let c = targets::collect(&args, false).unwrap();
    let f = c.facts();
    assert_eq!(f.item.chars().count(), refs::SHOWN_CHARS + 1);
    assert_eq!(
        f.vault.as_ref().unwrap().chars().count(),
        refs::SHOWN_CHARS + 1
    );
    assert_eq!(
        f.account.as_ref().unwrap().chars().count(),
        refs::ACCOUNT_CHARS + 1
    );
    let l = c.log();
    assert_eq!(l.item.chars().count(), refs::LOGGED_CHARS + 1);
    assert_eq!(
        l.vault.as_ref().unwrap().chars().count(),
        refs::LOGGED_CHARS + 1
    );
    assert_eq!(l.account, None);

    let rlo = '\u{202E}';
    let facts = Facts {
        target: Some(ItemTarget {
            kind: format!("item{rlo}"),
            item: format!("tok{rlo}en"),
            vault: Some(format!("Pri{rlo}vate")),
            account: Some(format!("ac{rlo}ct")),
        }),
        ..Facts::default()
    };
    let shown = facts.shown();
    let t = shown.target.unwrap();
    assert_eq!(t.kind, "item<U+202E>");
    assert_eq!(t.item, "tok<U+202E>en");
    assert_eq!(t.vault.as_deref(), Some("Pri<U+202E>vate"));
    assert_eq!(t.account.as_deref(), Some("ac<U+202E>ct"));

    let bc = BatchCall {
        args64: vec!["aXRlbQ==".into()],
        reason: "r".into(),
        own: false,
        command: "op item delete x".into(),
        target: Some(ItemTarget {
            kind: "item".into(),
            item: "x".into(),
            vault: None,
            account: None,
        }),
        refs: None,
    };
    let json = serde_json::to_string(&bc).unwrap();
    assert!(
        json.contains(r#""target":{"kind":"item","item":"x"}"#),
        "{json}"
    );
    assert!(!json.contains(r#""refs""#), "{json}");
}
