//! Masking the values of op's rules inside command lines (design `2026-12-06-shown-text-and-ssh-facts-design.md` §3):
//! a shell's `-c` string, the words of `eval`, ssh's remote command, the command of `cmd /c` or `pwsh -Command`, and
//! any argument that holds blanks. The value of `--session` and `--secret-key` and the value of `name=value` become
//! `***` in them too, word by word as a POSIX shell splits the line (quotes, escapes, operators), however deep they are
//! wrapped; the rest of the line stays as it was written. Text that is not known to be a command line (an argument of
//! another program) is split at spaces only, as op-reason did before, its quotes read. A value covers what is glued to
//! it, and a line whose quote does not close is masked from the first word that could hold a value to its end: more is
//! masked than needed rather than a value shown.

use std::ops::Range;

/// What a masked value becomes.
const MASK: &str = "***";

/// How deep a command line inside command lines is read; a word deeper than that, holding blanks, is masked whole.
const DEPTH: usize = 8;

/// Where a character of a word's value was: outside quotes, in single quotes, in double quotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quote {
    Out,
    Single,
    Double,
}

/// One character of a word's value: where it is in the value, and where it was in the text (it is as long there) and in
/// which quotes.
#[derive(Debug, Clone, Copy)]
struct At {
    value: usize,
    text: usize,
    len: usize,
    quote: Quote,
}

/// A word as a POSIX shell splits a line: where it is in the text (quotes included), its value (quotes and escapes taken
/// off), and where each character of the value came from.
#[derive(Debug, Clone)]
struct Word {
    span: Range<usize>,
    value: String,
    at: Vec<At>,
    /// An operator outside quotes (a command line only).
    op: bool,
}

/// The characters between words: in a command line (`line`) blanks (space, tab, newline), as a shell reads it; in other
/// text spaces only, so that a tab or a newline stays a character of a value, as op-reason read such text before.
fn is_sep(c: char, line: bool) -> bool {
    if line {
        matches!(c, ' ' | '\t' | '\n')
    } else {
        c == ' '
    }
}

fn has_sep(s: &str, line: bool) -> bool {
    s.chars().any(|c| is_sep(c, line))
}

/// The characters that end a word outside quotes and make words of their own (`;`, `&&`, `||`, `|`, `(`, `)`).
fn is_operator(c: char) -> bool {
    matches!(c, ';' | '&' | '|' | '(' | ')')
}

/// The words of `text`, and where the word whose quote does not close starts (`None` when every quote closes). In a
/// command line (`line`) an operator outside quotes is a word of its own: a run of `;`, `&` and `|`, or one `(` or `)`.
/// A backslash before a newline joins the lines (a word of nothing else is no word).
fn words(text: &str, line: bool) -> (Vec<Word>, Option<usize>) {
    let mut out = Vec::new();
    let mut it = text.char_indices().peekable();
    loop {
        while it.next_if(|&(_, c)| is_sep(c, line)).is_some() {}
        let Some(&(start, first)) = it.peek() else {
            return (out, None);
        };
        if line && is_operator(first) {
            it.next();
            let mut end = start + first.len_utf8();
            if !matches!(first, '(' | ')') {
                while let Some((j, c)) = it.next_if(|&(_, c)| matches!(c, ';' | '&' | '|')) {
                    end = j + c.len_utf8();
                }
            }
            let value = text[start..end].to_owned();
            let at = value
                .char_indices()
                .map(|(k, c)| At {
                    value: k,
                    text: start + k,
                    len: c.len_utf8(),
                    quote: Quote::Out,
                })
                .collect();
            out.push(Word {
                span: start..end,
                value,
                at,
                op: true,
            });
            continue;
        }
        let mut value = String::new();
        let mut at = Vec::new();
        let mut push = |c: char, i: usize, quote: Quote| {
            at.push(At {
                value: value.len(),
                text: i,
                len: c.len_utf8(),
                quote,
            });
            value.push(c);
        };
        let mut quote = Quote::Out;
        // a quote was opened: an empty value is still a word ('')
        let mut quoted = false;
        let mut end = text.len();
        while let Some(&(i, c)) = it.peek() {
            if quote == Quote::Out && (is_sep(c, line) || (line && is_operator(c))) {
                end = i;
                break;
            }
            it.next();
            match (quote, c) {
                (Quote::Out, '\'') => {
                    quote = Quote::Single;
                    quoted = true;
                }
                (Quote::Out | Quote::Double, '"') => {
                    quoted = true;
                    quote = if quote == Quote::Out {
                        Quote::Double
                    } else {
                        Quote::Out
                    }
                }
                (Quote::Single, '\'') => quote = Quote::Out,
                (Quote::Out | Quote::Double, '\\') => match it.peek().copied() {
                    // a line continuation
                    Some((_, '\n')) => {
                        it.next();
                    }
                    // outside quotes a backslash takes any character; inside double quotes these four
                    Some((j, n)) if quote == Quote::Out || matches!(n, '\\' | '"' | '$' | '`') => {
                        it.next();
                        push(n, j, quote);
                    }
                    _ => push('\\', i, quote),
                },
                (q, c) => push(c, i, q),
            }
        }
        if quote != Quote::Out {
            return (out, Some(start));
        }
        if value.is_empty() && !quoted {
            continue;
        }
        out.push(Word {
            span: start..end,
            value,
            at,
            op: false,
        });
    }
}

/// What the words read so far say about the next one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum State {
    /// The name of a command may come.
    #[default]
    Start,
    /// A POSIX shell's options: `-c` (alone or in a group) makes the words after it command lines.
    Shell,
    /// The words that follow are command lines.
    Lines,
    /// ssh's options, until its destination.
    Ssh,
    /// After ssh's `--`: the destination.
    SshDestination,
    /// cmd.exe's switches, until `/c` or `/k`.
    Cmd,
    /// PowerShell's options, until `-Command`.
    Pwsh,
}

/// The programs that read `-c <command line>`: POSIX shells, fish, `su` and `script`.
const SHELLS: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "mksh", "ash", "yash", "fish", "su", "script",
];

/// ssh's options that take a value (OpenSSH 9), as in [`super::cmdline::destination`].
const SSH_VALUED: &str = "BbcDEeFIiJLlmOoPpQRSWw";

/// PowerShell's options that take a value.
const PWSH_VALUED: &[&str] = &[
    "-executionpolicy",
    "-ep",
    "-ex",
    "-workingdirectory",
    "-wd",
    "-configurationname",
    "-config",
    "-outputformat",
    "-of",
    "-o",
    "-inputformat",
    "-if",
    "-in",
    "-windowstyle",
    "-w",
    "-settingsfile",
    "-custompipename",
    "-version",
    "-v",
    "-encodedcommand",
    "-ec",
    "-e",
];

/// Which of the words are command lines: the words after a shell's `-c`, after `eval`, after ssh's destination, after
/// `cmd /c` and after `pwsh -Command` (also when another command runs them, as `sudo bash -c` or `env A=1 sh -c`). It
/// only decides how a `name=value` word that holds blanks is read: in a command line it starts with an assignment
/// (`GIT_SSH_COMMAND=op-reason-ssh git push`), elsewhere its whole value is masked.
#[derive(Debug, Clone, Copy, Default)]
struct Context {
    state: State,
    /// The word after this one is an option's value.
    value_next: bool,
}

/// A command's name as the rules compare it: its file name in lowercase, without `.exe`.
fn command_name(w: &str) -> String {
    let base = w
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(w)
        .to_ascii_lowercase();
    base.strip_suffix(".exe").map(str::to_owned).unwrap_or(base)
}

impl Context {
    /// Whether the word `w` (its value) is a command line, then what it says about the words after it.
    fn next(&mut self, w: &str) -> bool {
        if matches!(
            w,
            ";" | "&&" | "||" | "|" | "|&" | "&" | ";;" | "(" | ")" | "{" | "}" | "!"
        ) {
            *self = Context::default();
            return false;
        }
        if self.value_next {
            self.value_next = false;
            return false;
        }
        match self.state {
            State::Lines => return true,
            State::Start => {
                if w == "eval" {
                    self.state = State::Lines;
                } else {
                    let name = command_name(w);
                    self.state = match name.as_str() {
                        n if SHELLS.contains(&n) => State::Shell,
                        "ssh" => State::Ssh,
                        "cmd" => State::Cmd,
                        "pwsh" | "powershell" => State::Pwsh,
                        _ => State::Start,
                    };
                }
            }
            State::Shell => {
                if w == "--command" {
                    self.state = State::Lines;
                } else if matches!(w, "-o" | "+o" | "-O" | "+O" | "--rcfile" | "--init-file") {
                    self.value_next = true;
                } else if let Some(group) = w.strip_prefix('-').filter(|g| !g.starts_with('-')) {
                    if group.contains('c') {
                        self.state = State::Lines;
                    }
                } else if !(w.starts_with("--") || w.starts_with('+')) {
                    // a script (or su's user): its arguments are words
                    self.state = State::Start;
                }
            }
            State::Ssh => {
                if w == "--" {
                    self.state = State::SshDestination;
                } else if let Some(flags) = w.strip_prefix('-').filter(|f| !f.is_empty()) {
                    if let Some((i, c)) =
                        flags.char_indices().find(|&(_, c)| SSH_VALUED.contains(c))
                    {
                        self.value_next = flags[i + c.len_utf8()..].is_empty();
                    }
                } else {
                    // the destination: the words after it are the remote command
                    self.state = State::Lines;
                }
            }
            State::SshDestination => self.state = State::Lines,
            State::Cmd => {
                if w.eq_ignore_ascii_case("/c") || w.eq_ignore_ascii_case("/k") {
                    self.state = State::Lines;
                } else if !w.starts_with('/') {
                    self.state = State::Start;
                }
            }
            State::Pwsh => {
                let lower = w.to_ascii_lowercase();
                match lower.as_str() {
                    "-command" | "-c" | "-commandwithargs" | "-cwa" => self.state = State::Lines,
                    "-file" | "-f" => self.state = State::Start,
                    o if PWSH_VALUED.contains(&o) => self.value_next = true,
                    o if o.starts_with('-') => {}
                    // Windows PowerShell takes the rest of its line as the command
                    _ => {
                        self.state = State::Lines;
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// What op's rules do with one word (its value).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// It stays.
    Keep,
    /// `--session` or `--secret-key`: the next word is the value.
    Next,
    /// The value after the `=` at this byte of the word.
    Value(usize),
    /// It holds blanks: the words inside it.
    Inside,
}

/// `--session` or `--secret-key`: the option whose next word is its value.
fn is_secret_option(w: &str) -> bool {
    w == "--session" || w == "--secret-key"
}

/// The rule for the word `w` (its value), written as `written` in the text; `line`: it is a command line
/// ([`Context`]), and its inside is read as one. An option or a reference stays only as written: a quote or a backslash
/// in front (`'--password=x'`) makes it a word like another (its value after `=` is masked), as op-reason read it
/// before.
fn rule(w: &str, written: &str, line: bool) -> Rule {
    if is_secret_option(w) {
        return Rule::Next;
    }
    if let Some(eq) = ["--session=", "--secret-key="]
        .iter()
        .find(|p| w.starts_with(*p))
        .map(|p| p.len() - 1)
    {
        return Rule::Value(eq);
    }
    let blank = has_sep(w, line);
    if (w.starts_with('-') && written.starts_with('-'))
        || (w.starts_with("op://") && written.starts_with("op://"))
    {
        return if blank { Rule::Inside } else { Rule::Keep };
    }
    // `name=value`: a name without blanks before the first `=` (`env A=1 b` is a command line, not a name)
    match w.find('=').filter(|&eq| !has_sep(&w[..eq], line)) {
        Some(_) if blank && line => Rule::Inside,
        Some(eq) => Rule::Value(eq),
        None if blank => Rule::Inside,
        None => Rule::Keep,
    }
}

/// An edit of a text: a range, and what goes there.
type Edit = (Range<usize>, String);

/// The edits that mask the text `text`, and whether its last word asks for the next word as its value (`--session` at
/// its end). `depth`: how deep `text` is inside other command lines; `line`: it is a command line, split as a shell
/// splits it (else at spaces only).
fn scan(text: &str, depth: usize, line: bool) -> (Vec<Edit>, bool) {
    let (words, open) = words(text, line);
    let mut ctx = Context::default();
    let mut edits = Vec::new();
    let mut pending = false;
    let mut k = 0;
    while k < words.len() {
        let w = &words[k];
        if w.op {
            // the command ends: a --session before it has no value
            ctx = Context::default();
            pending = false;
            k += 1;
            continue;
        }
        let is_line = ctx.next(&w.value);
        // a value covers the words glued to it (no blank between), but not the operators at their end
        let last = glued_end(&words, k);
        if pending {
            // `--session --session X`: the second is a value, or the option again; either way X is masked too
            if !is_secret_option(&w.value) {
                edits.push((w.span.start..words[last].span.end, MASK.to_owned()));
                pending = false;
            }
            k = last + 1;
            continue;
        }
        match rule(&w.value, &text[w.span.clone()], is_line) {
            Rule::Keep => {}
            Rule::Next => pending = true,
            Rule::Value(eq) => {
                let (range, with) = value_edit(w, eq);
                edits.push((range.start..range.end.max(words[last].span.end), with));
                k = last + 1;
                continue;
            }
            Rule::Inside if depth >= DEPTH => edits.push((w.span.clone(), MASK.to_owned())),
            Rule::Inside => {
                let (inner, next) = scan(&w.value, depth + 1, is_line);
                pending = next;
                edits.extend(lift(w, &inner));
            }
        }
        k += 1;
    }
    if let Some(start) = open {
        if let Some(from) = first_masked(&text[start..], pending, line) {
            edits.push((start + from..text.len(), MASK.to_owned()));
        }
        pending = false;
    }
    (edits, pending)
}

/// The last word that a value starting at word `k` covers: the words glued to it (no blank between them), without the
/// operators at their end (`k;` keeps its `;`, `a&3` is one value).
fn glued_end(words: &[Word], k: usize) -> usize {
    let mut last = k;
    while words
        .get(last + 1)
        .is_some_and(|n| n.span.start == words[last].span.end)
    {
        last += 1;
    }
    while last > k && words[last].op {
        last -= 1;
    }
    last
}

/// The edit that masks what follows the `=` at byte `eq` of the word's value, to the end of the word, closing the quote
/// the `=` was in.
fn value_edit(w: &Word, eq: usize) -> Edit {
    let Some(a) =
        w.at.binary_search_by_key(&eq, |a| a.value)
            .ok()
            .and_then(|i| w.at.get(i))
    else {
        return (w.span.clone(), MASK.to_owned());
    };
    let close = match a.quote {
        Quote::Out => "",
        Quote::Single => "'",
        Quote::Double => "\"",
    };
    (a.text + a.len..w.span.end, format!("{MASK}{close}"))
}

/// The edits of a word's value as edits of the text: each where its characters were, when they stood side by side in
/// the text (no quote or escape between them) and what goes there means the same in their quotes; otherwise the whole
/// word, in single quotes, with every edit made.
fn lift(w: &Word, edits: &[Edit]) -> Vec<Edit> {
    if edits.is_empty() {
        return Vec::new();
    }
    let placed: Option<Vec<Edit>> = edits
        .iter()
        .map(|(range, with)| place(w, range, with).map(|r| (r, with.clone())))
        .collect();
    placed.unwrap_or_else(|| {
        let masked = apply(&w.value, edits);
        vec![(
            w.span.clone(),
            format!("'{}'", masked.replace('\'', r"'\''")),
        )]
    })
}

/// Where a range of a word's value was in the text, when that is the plain place to edit ([`lift`]).
fn place(w: &Word, range: &Range<usize>, with: &str) -> Option<Range<usize>> {
    // the characters are in the order of the value
    let first = w.at.binary_search_by_key(&range.start, |a| a.value).ok()?;
    let last =
        w.at.partition_point(|a| a.value < range.end)
            .checked_sub(1)?;
    let chars = w.at.get(first..=last)?;
    let (head, tail) = (chars.first()?, chars.last()?);
    if tail.value + tail.len != range.end
        || chars.windows(2).any(|p| p[1].text != p[0].text + p[0].len)
    {
        return None;
    }
    let plain = match head.quote {
        Quote::Out => !with.contains(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '\\')),
        Quote::Single => !with.contains('\''),
        Quote::Double => !with.contains(['"', '\\', '$', '`']),
    };
    plain.then(|| head.text..tail.text + tail.len)
}

/// `text` with the edits made (they are in the order of the text and do not overlap).
fn apply(text: &str, edits: &[Edit]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (range, with) in edits {
        if range.start < at {
            continue;
        }
        out.push_str(&text[at..range.start]);
        out.push_str(with);
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

/// What op-reason masked before it read a shell's words, as edits of the argument `a`: when it holds a space or a tab,
/// each piece between spaces by op's rules (what follows the first `=` of a piece that does not start with `-` or
/// `op://`, and the value of `--session=` and `--secret-key=`); else `a` as one piece. [`mask_args`] masks this too, so
/// that nothing it hid shows now, whatever the words read otherwise.
fn earlier_edits(a: &str) -> Vec<Edit> {
    let mut edits = Vec::new();
    let mut at = 0;
    for piece in a.split(' ') {
        let start = at;
        at += piece.len() + 1;
        let secret = piece.starts_with("--session=") || piece.starts_with("--secret-key=");
        if !secret && (piece.starts_with('-') || piece.starts_with("op://")) {
            continue;
        }
        if let Some(eq) = piece.find('=') {
            edits.push((start + eq + 1..start + piece.len(), MASK.to_owned()));
        }
    }
    edits
}

/// Two lists of edits of one text (each in the order of the text, without overlaps) as one, the first list's edit
/// first where two have the same range: an edit inside another goes; edits that overlap otherwise become one that
/// masks both ranges.
fn merge(a: Vec<Edit>, b: Vec<Edit>) -> Vec<Edit> {
    let mut all: Vec<Edit> = a.into_iter().chain(b).collect();
    // a stable sort: of two edits with the same range, the first list's stays first
    all.sort_by_key(|(r, _)| (r.start, r.end));
    let mut out: Vec<Edit> = Vec::with_capacity(all.len());
    for (range, with) in all {
        match out.last_mut() {
            Some((last, last_with)) if range.start < last.end => {
                if range.end <= last.end {
                    // inside the last one
                } else if range.start == last.start {
                    // the last one is inside this one
                    *last = range;
                    *last_with = with;
                } else {
                    last.end = range.end;
                    *last_with = MASK.to_owned();
                }
            }
            _ => out.push((range, with)),
        }
    }
    out
}

/// Where masking starts in `rest`, the end of a line whose quote does not close, read word by word between blanks with
/// its quotes as plain characters: the first word when the word before asked for a value (`pending`), else the value of
/// the first word that has one (a `--session` makes it the word after).
fn first_masked(rest: &str, mut pending: bool, line: bool) -> Option<usize> {
    let mut start = 0;
    for piece in rest.split(|c| is_sep(c, line)) {
        let here = start;
        start += piece.len() + 1;
        if piece.is_empty() {
            continue;
        }
        let bare: String = piece.chars().filter(|c| !matches!(c, '\'' | '"')).collect();
        if pending && !is_secret_option(&bare) {
            return Some(here);
        }
        match rule(&bare, piece, false) {
            Rule::Next => pending = true,
            Rule::Value(_) => return Some(here + piece.find('=').map_or(0, |e| e + 1)),
            Rule::Keep | Rule::Inside => {}
        }
    }
    None
}

/// The arguments of `program` (its name or path; `None` when it is not known) as the window and the records show them:
/// the rules of `op` calls (the value of `--session` and `--secret-key`, and of `name=value`, become `***`; options and
/// `op://` references stay), and inside every argument that holds blanks, the same rules word by word ([`scan`]),
/// together with what op-reason masked there before ([`earlier_edits`]). No rule for what follows `--`.
pub fn mask_args(program: Option<&str>, args: &[String]) -> Vec<String> {
    let mut ctx = Context::default();
    if let Some(p) = program {
        ctx.next(p);
    }
    let mut out = Vec::with_capacity(args.len());
    let mut pending = false;
    for a in args {
        let line = ctx.next(a);
        if pending {
            // `--session --session X`: the second is a value, or the option again; either way X is masked too
            if is_secret_option(a) {
                out.push(a.clone());
            } else {
                out.push(MASK.to_owned());
                pending = false;
            }
            continue;
        }
        out.push(match rule(a, a, line) {
            Rule::Keep => a.clone(),
            Rule::Next => {
                pending = true;
                a.clone()
            }
            Rule::Value(eq) => format!("{}={MASK}", &a[..eq]),
            Rule::Inside => {
                let (edits, next) = scan(a, 1, line);
                pending = next;
                apply(a, &merge(edits, earlier_edits(a)))
            }
        });
    }
    out
}

/// A command line (one string, as a shell reads it) masked by the rules of [`mask_args`].
pub fn mask_line(text: &str) -> String {
    apply(text, &merge(scan(text, 0, true).0, earlier_edits(text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn values(text: &str) -> Vec<String> {
        words(text, true).0.into_iter().map(|w| w.value).collect()
    }

    #[test]
    fn words_as_a_posix_shell_splits_them() {
        assert_eq!(values("a  b\tc\nd"), v(&["a", "b", "c", "d"]));
        assert_eq!(values(r#"'a b' "c d" e\ f"#), v(&["a b", "c d", "e f"]));
        assert_eq!(
            values(r#""a\"b\\c\$d\e" 'x\y'"#),
            v(&[r#"a"b\c$d\e"#, r"x\y"])
        );
        assert_eq!(values(r"eval 'it'\''s'"), v(&["eval", "it's"]));
        assert_eq!(values("a\\\nb"), v(&["ab"]), "a line continuation");
        assert_eq!(values("x=\"1 2\"y"), v(&["x=1 2y"]));
        assert_eq!(
            values("a;b&&c||d|e (f) 'g;h' i\\;j"),
            v(&[
                "a", ";", "b", "&&", "c", "||", "d", "|", "e", "(", "f", ")", "g;h", "i;j"
            ])
        );
        let (w, open) = words("a 'b c", true);
        assert_eq!((w.len(), open), (1, Some(2)), "a quote that does not close");
        assert_eq!(words("", true).0.len(), 0);
    }

    #[test]
    fn values_inside_a_shell_string_are_masked() {
        let bash = |s: &str| mask_args(Some("/bin/bash"), &v(&["-c", s]))[1].clone();
        assert_eq!(
            bash("op read --session s3cret op://v/i/f"),
            "op read --session *** op://v/i/f"
        );
        assert_eq!(
            bash("op read --session 'my token' x"),
            "op read --session *** x"
        );
        assert_eq!(
            bash(r#"op read --session="a b" x"#),
            "op read --session=*** x"
        );
        assert_eq!(
            bash("op read '--secret-key=k'"),
            "op read '--secret-key=***'"
        );
        assert_eq!(
            bash(r#"API_TOKEN="a b" deploy.sh"#),
            "API_TOKEN=*** deploy.sh"
        );
        assert_eq!(
            bash("op signin --raw | op read --session"),
            "op signin --raw | op read --session"
        );
        assert_eq!(
            bash("true --session k1; X=k2&& (op read --session k3)"),
            "true --session ***; X=*** (op read --session ***)",
            "an operator ends a value; what follows `=` up to a space stays masked, as before"
        );
        assert_eq!(
            bash("git push origin main"),
            "git push origin main",
            "nothing to mask: as written"
        );
        assert_eq!(bash("  spaced   out  "), "  spaced   out  ");
    }

    #[test]
    fn wrapped_command_lines_are_read_inside_out() {
        let bash = |s: &str| mask_args(Some("bash"), &v(&["-c", "-l", s]))[2].clone();
        // eval inside sh -c: the value's characters stand side by side in the text, so only they change
        assert_eq!(
            bash("eval 'op read --session s3cret'"),
            "eval 'op read --session ***'"
        );
        assert_eq!(
            bash(r#"sh -c "eval 'op read --session s3cret' && echo done""#),
            r#"sh -c "eval 'op read --session ***' && echo done""#
        );
        // Claude Code's Bash tool: an assignment in front of the command under eval
        assert_eq!(
            bash(
                "source /x/snapshot.sh && eval 'GIT_SSH_COMMAND=op-reason-ssh git push origin main' \\< /dev/null && pwd -P >| /tmp/c"
            ),
            "source /x/snapshot.sh && eval 'GIT_SSH_COMMAND=*** git push origin main' \\< /dev/null && pwd -P >| /tmp/c"
        );
        // a value that the quoting splits in the text: the word in single quotes, masked
        assert_eq!(
            bash(r"eval 'op read --session '\''my token'\'''"),
            r"eval 'op read --session ***'"
        );
        // deeper than the limit: the word holding blanks is masked whole
        let mut line = "op read --session s".to_owned();
        for _ in 0..DEPTH + 1 {
            line = format!("sh -c '{}'", line.replace('\'', r"'\''"));
        }
        let masked = mask_line(&line);
        assert!(!masked.contains(" s'") && masked.contains(MASK), "{masked}");
    }

    #[test]
    fn a_quoted_option_is_a_word_like_another() {
        let bash = |s: &str| mask_args(Some("bash"), &v(&["-c", s]))[1].clone();
        assert_eq!(
            bash("mysql -u root '--password=hunter2' db"),
            "mysql -u root '--password=***' db"
        );
        assert_eq!(bash(r"x \-p=k y"), r"x \-p=*** y");
        assert_eq!(bash("op read 'op://v/i/f=x'"), "op read 'op://v/i/f=***'");
        assert_eq!(
            bash("git log --format=%H -n1"),
            "git log --format=%H -n1",
            "an option as written stays"
        );
    }

    /// op-reason's masking before it read a shell's words (each word between spaces by op's rules), to compare with.
    fn earlier(args: &[String]) -> Vec<String> {
        fn word(a: &str) -> String {
            if let Some(name) = ["--session=", "--secret-key="]
                .into_iter()
                .find(|p| a.starts_with(p))
            {
                return format!("{name}***");
            }
            if a.starts_with('-') || a.starts_with("op://") {
                return a.to_owned();
            }
            match a.split_once('=') {
                Some((name, _)) => format!("{name}=***"),
                None => a.to_owned(),
            }
        }
        let mut out = Vec::new();
        let mut secret_next = false;
        for a in args {
            if secret_next {
                out.push("***".to_owned());
                secret_next = false;
            } else if a == "--session" || a == "--secret-key" {
                out.push(a.clone());
                secret_next = true;
            } else if a.contains([' ', '\t']) {
                out.push(a.split(' ').map(word).collect::<Vec<_>>().join(" "));
            } else {
                out.push(word(a));
            }
        }
        out
    }

    #[test]
    fn nothing_the_earlier_masking_hid_is_shown_outside_command_lines() {
        // arguments of a program that takes no command line, made of pieces at random (a fixed seed), one of them a
        // secret: when the earlier masking hid it, the masking now hides it too
        let pieces = [
            " ",
            " ",
            "\t",
            "\n",
            "'",
            "\"",
            "\\",
            "=",
            "-",
            "--session",
            "--secret-key",
            "--secret-key=",
            "--x=",
            "A=",
            "x",
            "日本",
            ";",
            "&",
            "|",
            "(",
            ")",
            "op://v",
            "''",
            "SECRET",
        ];
        let mut seed: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as usize
        };
        for _ in 0..20_000 {
            let args: Vec<String> = (0..1 + next() % 4)
                .map(|_| {
                    (0..next() % 10)
                        .map(|_| pieces[next() % pieces.len()])
                        .collect()
                })
                .collect();
            if !args.concat().contains("SECRET") {
                continue;
            }
            let before = earlier(&args).concat();
            let now = mask_args(Some("tool"), &args).concat();
            if !before.contains("SECRET") {
                assert!(
                    !now.contains("SECRET"),
                    "{args:?}: before {before:?}, now {now:?}"
                );
            }
        }
    }

    #[test]
    fn a_line_continuation_is_no_word() {
        // a backslash before a newline joins the lines: it does not take the value of --session
        let bash = |s: &str| mask_args(Some("bash"), &v(&["-c", s]))[1].clone();
        assert_eq!(
            bash("op item get x --session \\\n    abc123def --fields password"),
            "op item get x --session \\\n    *** --fields password"
        );
        assert_eq!(
            mask_line("op read --secret-key \\\n  A3-XXXX op://v/i/f"),
            "op read --secret-key \\\n  *** op://v/i/f"
        );
        assert_eq!(values("a \\\n b"), v(&["a", "b"]));
        assert_eq!(
            values("'' x"),
            v(&["", "x"]),
            "an empty quoted word stays a word"
        );
    }

    #[test]
    fn a_value_is_masked_to_the_end_of_what_is_glued_to_it() {
        // outside a command line only spaces part words: operators and tabs are characters of the value
        let ssh = |a: &str| mask_args(Some("ssh.exe"), &v(&["-o", a, "host"]))[1].clone();
        assert_eq!(
            ssh("SetEnv DB_PASSWORD=Tr0ub4dor&3"),
            "SetEnv DB_PASSWORD=***"
        );
        assert_eq!(ssh("SetEnv TOKEN=ab;cd(ef)|gh"), "SetEnv TOKEN=***");
        assert_eq!(ssh("SetEnv X=a\tb"), "SetEnv X=***");
        // in a command line an operator ends the command, but a value still covers what is glued to it, except the
        // operators at its end
        let sh = |s: &str| mask_args(Some("sh"), &v(&["-c", s]))[1].clone();
        assert_eq!(sh("X=a&3 b"), "X=*** b");
        assert_eq!(sh("op read --session k&3 x"), "op read --session *** x");
        assert_eq!(sh("op read --session k; x"), "op read --session ***; x");
        assert_eq!(sh(r#"X="a b";y z"#), "X=*** z");
        assert_eq!(
            sh("op read --session ; x"),
            "op read --session ; x",
            "no value before the operator"
        );
    }

    #[test]
    fn many_values_in_one_long_word_are_quick() {
        // 8000 assignments in one 32,000-character word, under eval (each edit is placed without a search through
        // the word)
        let inner: String = (0..8000).map(|i| format!("A{}=b ", i % 10)).collect();
        let line = format!("eval '{inner}'");
        let t0 = std::time::Instant::now();
        let masked = mask_line(&line);
        assert!(masked.contains("A1=*** A2=***"), "{}", &masked[..60]);
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(2),
            "{:?}",
            t0.elapsed()
        );
    }

    #[test]
    fn a_quote_that_does_not_close_is_masked_from_the_first_value() {
        assert_eq!(
            mask_line("op read --session 'abc def"),
            "op read --session ***"
        );
        assert_eq!(
            mask_line("op read --session='abc def"),
            "op read --session=***"
        );
        assert_eq!(mask_line("X=1 Y='a b"), "X=*** Y=***");
        assert_eq!(
            mask_line("op read '--session abc"),
            "op read '--session ***"
        );
        assert_eq!(
            mask_line("git commit -m it's done"),
            "git commit -m it's done",
            "nothing that could hold a value: as written"
        );
        assert_eq!(mask_line("echo 'x --session"), "echo 'x --session");
    }

    #[test]
    fn an_assignment_with_blanks_is_masked_whole_outside_command_lines() {
        // an argument such as docker -e "PASSWORD=a b": one value
        assert_eq!(
            mask_args(
                Some("docker"),
                &v(&["run", "-e", "PASSWORD=my secret pass", "img"])
            ),
            v(&["run", "-e", "PASSWORD=***", "img"])
        );
        assert_eq!(
            mask_args(None, &v(&["env", "A=b c", "x"])),
            v(&["env", "A=***", "x"])
        );
        // in a command line it is an assignment in front of a command
        assert_eq!(
            mask_args(Some("sh"), &v(&["-c", "RUST_LOG=debug cargo test"])),
            v(&["-c", "RUST_LOG=*** cargo test"])
        );
        assert_eq!(
            mask_args(Some("sudo"), &v(&["-u", "me", "bash", "-c", "X=1 make"])),
            v(&["-u", "me", "bash", "-c", "X=*** make"]),
            "a shell that another command runs"
        );
        assert_eq!(
            mask_args(Some("ssh.exe"), &v(&["-p", "22", "host", "TOKEN=t deploy"])),
            v(&["-p", "22", "host", "TOKEN=*** deploy"]),
            "ssh's remote command"
        );
        assert_eq!(
            mask_args(
                Some(r"C:\Windows\System32\cmd.exe"),
                &v(&["/d", "/c", "SET_X=1 tool --session k"])
            ),
            v(&["/d", "/c", "SET_X=*** tool --session ***"])
        );
        assert_eq!(
            mask_args(
                Some("pwsh.exe"),
                &v(&[
                    "-NoProfile",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    "A=1 b"
                ])
            ),
            v(&[
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                "A=*** b"
            ])
        );
        // a script's arguments are words again
        assert_eq!(
            mask_args(Some("bash"), &v(&["deploy.sh", "A=b c"])),
            v(&["deploy.sh", "A=***"])
        );
    }

    #[test]
    fn any_line_is_masked_without_a_panic() {
        // pieces that quotes, escapes, assignments and wrappers are made of, put together at random (a fixed seed)
        let pieces = [
            " ",
            "\t",
            "\n",
            "'",
            "\"",
            "\\",
            "=",
            "-",
            "--session",
            "--secret-key=",
            "eval",
            "sh",
            "-c",
            "ssh",
            "cmd",
            "/c",
            "pwsh",
            "-Command",
            "A=",
            "x",
            "日本",
            "😀",
            "$(",
            ")",
            "`",
            ";",
            "&&",
            "|",
            "op://v/i/f",
            "''",
            "\\'",
        ];
        let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize
        };
        for _ in 0..3000 {
            let n = next() % 24;
            let line: String = (0..n).map(|_| pieces[next() % pieces.len()]).collect();
            let masked = mask_line(&line);
            let args = mask_args(
                Some("bash"),
                &[String::from("-c"), line.clone(), line.clone()],
            );
            assert_eq!(args.len(), 3);
            // a line without a value to mask stays as it was written
            if !line.contains('=') && !line.contains("--session") && !line.contains("--secret-key")
            {
                assert_eq!(masked, line);
            }
        }
    }

    #[test]
    fn arguments_keep_the_rules_of_op_calls() {
        assert_eq!(
            mask_args(
                None,
                &v(&[
                    "-o",
                    "SendEnv=GIT_PROTOCOL",
                    "-oBatchMode=yes",
                    "git@github.com",
                    "git-upload-pack 'me/r.git'"
                ])
            ),
            v(&[
                "-o",
                "SendEnv=***",
                "-oBatchMode=yes",
                "git@github.com",
                "git-upload-pack 'me/r.git'"
            ])
        );
        assert_eq!(
            mask_args(
                None,
                &v(&["host", "env API_TOKEN=abc deploy.sh", "--", "x=1"])
            ),
            v(&["host", "env API_TOKEN=*** deploy.sh", "--", "x=***"])
        );
        assert_eq!(
            mask_args(
                None,
                &v(&["--session", "s3cret", "--secret-key=k", "op://v/i/f"])
            ),
            v(&["--session", "***", "--secret-key=***", "op://v/i/f"])
        );
        assert_eq!(
            mask_args(None, &v(&["-oProxyCommand=ssh -W %h:%p jump", "h"])),
            v(&["-oProxyCommand=ssh -W %h:%p jump", "h"])
        );
        assert_eq!(
            mask_args(None, &v(&["--command=op read --session k"])),
            v(&["--command=op read --session ***"]),
            "an option that holds a command line"
        );
        // a command line that ends with --session: its value is the next argument
        assert_eq!(
            mask_args(Some("sh"), &v(&["-c", "op read --session", "k"])),
            v(&["-c", "op read --session", "***"])
        );
    }
}
