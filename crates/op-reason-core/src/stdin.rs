//! What `op.exe` gets on stdin (design `2026-12-04-op-stdin-design.md`).
//!
//! `op item create` and `op item edit` read an item template (JSON) from stdin when stdin is not a character device
//! (a pipe or a file), with or without `-`. A program that starts a Windows program from WSL hands it pipes in place of
//! a terminal or `/dev/null`, so `op.exe` would read an empty template and fail with `invalid JSON provided` after the
//! approval. The entries look at their own stdin and tell the runner to give `op.exe` the `NUL` device instead (the
//! payload's `stdin: "null"`), which `op.exe` sees as a character device, as `op` on Linux sees a terminal or
//! `/dev/null`.

use crate::refs::GLOBAL_VALUE_FLAGS;

/// The payload's `stdin` value that gives `op.exe` the `NUL` device.
pub const NULL: &str = "null";
/// The payload's `stdin` value (the default) that gives `op.exe` the runner's stdin.
pub const INHERIT: &str = "inherit";

/// The caller's stdin, as the entry sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// A terminal (a Windows console).
    Terminal,
    /// Another character device: `/dev/null`, `NUL`.
    Device,
    /// Something to read: a pipe, a file, a socket.
    Readable,
    /// No stdin (closed, or no handle).
    Closed,
}

/// What `op.exe` gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// The caller's stdin, as it is today (a pipe when the caller is on WSL).
    Inherit,
    /// The `NUL` device.
    Null,
    /// Read the caller's stdin to the end first: `op.exe` gets those bytes, or the `NUL` device when there are none (an
    /// empty template can only fail).
    Drain,
}

/// The call reads an item template from stdin when stdin is not a character device: `op item create` and
/// `op item edit` (`items` is op's alias of `item`), whatever else the arguments say. Read the way op does (pflag):
/// the first two arguments that are not flags, skipping the values of op's global flags; nothing after `--` is op's.
pub fn reads_item_template(args: &[String]) -> bool {
    let mut words = Vec::with_capacity(2);
    let mut i = 0;
    while i < args.len() && words.len() < 2 {
        let a = args[i].as_str();
        if a == "--" {
            break;
        }
        if a == "--account" || GLOBAL_VALUE_FLAGS.contains(&a) {
            i += 2;
            continue;
        }
        if !a.starts_with('-') {
            words.push(a);
        }
        i += 1;
    }
    matches!(words.as_slice(), ["item" | "items", "create" | "edit"])
}

/// What `op.exe` gets, from what the call does with stdin and what the caller's stdin is:
///
/// - a call that reads an item template ([`reads_item_template`]): `NUL` unless the caller gives something to read,
///   which is read first ([`Plan::Drain`]);
/// - any other call: `NUL` when the caller's stdin is a character device other than a terminal (`/dev/null`), the
///   caller's stdin otherwise (a terminal stays for `op run`'s command and for what op asks).
pub fn plan(reads_template: bool, caller: Caller) -> Plan {
    match (reads_template, caller) {
        (true, Caller::Readable) => Plan::Drain,
        (true, _) | (false, Caller::Device) => Plan::Null,
        (false, _) => Plan::Inherit,
    }
}

/// UTF-8's byte order mark.
pub const BOM: &[u8] = b"\xEF\xBB\xBF";

/// The template read for a [`Plan::Drain`] without the UTF-8 byte order mark in front of it: Windows PowerShell 5.1 puts
/// one before what it pipes to a native command (when the console's input code page is UTF-8, whatever
/// `$OutputEncoding` says), and op takes it for invalid JSON. A template that was only the mark is then empty, and
/// [`null_after`] gives `op.exe` the `NUL` device for it. Other plans' bytes (`op inject`'s template, a pipe from
/// another op-reason) are left as they are.
pub fn without_bom(plan: Plan, drained: Option<Vec<u8>>) -> Option<Vec<u8>> {
    match (plan, drained) {
        (Plan::Drain, Some(mut bytes)) if bytes.starts_with(BOM) => {
            bytes.drain(..BOM.len());
            Some(bytes)
        }
        (_, drained) => drained,
    }
}

/// Whether `op.exe` gets the `NUL` device, once the stdin was read (`drained`) for a [`Plan::Drain`].
pub fn null_after(plan: Plan, drained: Option<&[u8]>) -> bool {
    match plan {
        Plan::Inherit => false,
        Plan::Null => true,
        Plan::Drain => drained.is_none_or(<[u8]>::is_empty),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn item_create_and_edit_read_a_template() {
        for args in [
            &["item", "edit", "x", "notesPlain=a"][..],
            &["item", "create", "--vault", "v", "-"],
            &["items", "edit", "x"],
            &["--account", "a", "item", "edit", "x"],
            &["--format", "json", "item", "create"],
            &["--account=a", "item", "edit", "x"],
        ] {
            assert!(reads_item_template(&s(args)), "{args:?}");
        }
        for args in [
            &["item", "get", "x"][..],
            &["read", "op://a/b/c"],
            &["inject"],
            &["run", "--", "item", "edit"],
            &["item"],
            &["--format", "item", "edit"],
            &["document", "edit", "x"],
            &[],
        ] {
            assert!(!reads_item_template(&s(args)), "{args:?}");
        }
    }

    #[test]
    fn plan_by_caller() {
        use Caller::*;
        assert_eq!(plan(true, Terminal), Plan::Null);
        assert_eq!(plan(true, Device), Plan::Null);
        assert_eq!(plan(true, Closed), Plan::Null);
        assert_eq!(plan(true, Readable), Plan::Drain);
        assert_eq!(plan(false, Device), Plan::Null);
        assert_eq!(plan(false, Terminal), Plan::Inherit);
        assert_eq!(plan(false, Readable), Plan::Inherit);
        assert_eq!(plan(false, Closed), Plan::Inherit);
    }

    #[test]
    fn an_empty_template_becomes_nul() {
        assert!(null_after(Plan::Drain, Some(b"")));
        assert!(null_after(Plan::Drain, None));
        assert!(!null_after(Plan::Drain, Some(b"{}")));
        assert!(null_after(Plan::Null, Some(b"{}")));
        assert!(!null_after(Plan::Inherit, None));
    }

    #[test]
    fn a_template_loses_its_byte_order_mark() {
        let with = |b: &[u8]| Some([BOM, b].concat());
        assert_eq!(
            without_bom(Plan::Drain, with(b"{\"a\":1}\r\n")),
            Some(b"{\"a\":1}\r\n".to_vec())
        );
        // only the first mark, and only at the start
        assert_eq!(without_bom(Plan::Drain, with(BOM)), Some(BOM.to_vec()));
        assert_eq!(
            without_bom(Plan::Drain, Some(b"{}\xEF\xBB\xBF".to_vec())),
            Some(b"{}\xEF\xBB\xBF".to_vec())
        );
        // a part of a mark is not one
        assert_eq!(
            without_bom(Plan::Drain, Some(b"\xEF\xBB{}".to_vec())),
            Some(b"\xEF\xBB{}".to_vec())
        );
        // only the mark: empty, so op.exe gets NUL
        let only = without_bom(Plan::Drain, with(b""));
        assert_eq!(only, Some(Vec::new()));
        assert!(null_after(Plan::Drain, only.as_deref()));
        assert!(!null_after(
            Plan::Drain,
            without_bom(Plan::Drain, with(b"{}")).as_deref()
        ));
        // other plans keep their bytes (op inject's template, a pipe from another op-reason)
        assert_eq!(without_bom(Plan::Inherit, with(b"x")), with(b"x"));
        assert_eq!(without_bom(Plan::Null, with(b"x")), with(b"x"));
        assert_eq!(without_bom(Plan::Drain, None), None);
    }
}
