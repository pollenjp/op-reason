use std::fs;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_op")
}

#[test]
fn metadata_queries_return_json_without_echoing_stdin_or_main_rc_and_signout_respects_override() {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "fake-op-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // Default `item list`: returns `[]`, exit 0, empty stderr, even when FAKE_RC / FAKE_STDERR / FAKE_ECHO_ARGS are set.
    let out = Command::new(bin())
        .args(["item", "list", "--include-archive", "--format", "json"])
        .env("FAKE_OP_DIR", &dir)
        .env("FAKE_RC", "42")
        .env("FAKE_STDERR", "main-err")
        .env("FAKE_ECHO_ARGS", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "[]");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");

    // Custom `FAKE_ITEM_LIST_OUT` and `FAKE_ACCOUNT_GET_OUT`
    let items_json = r#"[{"id":"0123456789abcdefghijklmnop","title":"deploy","vault":{"id":"abcdefghijklmnopqrstuvwxyz","name":"Private"}}]"#;
    let out = Command::new(bin())
        .args([
            "item",
            "list",
            "--vault",
            "Private",
            "--include-archive",
            "--format",
            "json",
        ])
        .env("FAKE_OP_DIR", &dir)
        .env("FAKE_ITEM_LIST_OUT", items_json)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), items_json);

    let acct_json = r#"{"id":"ABCDEFGHIJKLMNOPQRSTUVWXYZ","domain":"example.1password.com"}"#;
    let out = Command::new(bin())
        .args(["account", "get", "--format", "json"])
        .env("FAKE_OP_DIR", &dir)
        .env("FAKE_ACCOUNT_GET_OUT", acct_json)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), acct_json);

    // Pre-stage failure override (`FAKE_RESOLVE_RC` / `FAKE_RESOLVE_STDERR`)
    let out = Command::new(bin())
        .args(["item", "list", "--include-archive", "--format", "json"])
        .env("FAKE_OP_DIR", &dir)
        .env("FAKE_RESOLVE_RC", "1")
        .env("FAKE_RESOLVE_STDERR", "authorization prompt dismissed")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        "authorization prompt dismissed"
    );

    // Sign-out failure override (`FAKE_SIGNOUT_RC`)
    let out = Command::new(bin())
        .args(["signout", "--all"])
        .env("FAKE_OP_DIR", &dir)
        .env("FAKE_SIGNOUT_RC", "9")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(9));

    let _ = fs::remove_dir_all(&dir);
}
