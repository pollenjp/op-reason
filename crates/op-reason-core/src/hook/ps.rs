//! A lexer for the commands of Claude Code's PowerShell tool (design `2026-12-06-ssh-reason-hook-design.md` §5.3):
//! statements, the words of those that run a command, and the commands nested in parentheses, subexpressions and
//! script blocks. Not PowerShell's parser: enough to tell the words that run as programs from strings, comments,
//! variables and expressions. It never panics, and its work is linear in the length of the command.

use super::{DEPTH_MAX, Simple, Word};

/// The simple commands of `src` (statements that run a command, nested ones too), or `None` when the lexer cannot
/// follow it: an unterminated string, block or comment, or more nesting than [`DEPTH_MAX`].
pub fn parse(src: &str) -> Option<Vec<Simple>> {
    parse_at(src, true, 0)
}

/// [`parse`] for a text of its own (`spans`: the words' byte ranges are in the command and may be written after).
pub(super) fn parse_at(src: &str, spans: bool, depth: usize) -> Option<Vec<Simple>> {
    if depth > DEPTH_MAX {
        return None;
    }
    let mut lx = Lexer {
        s: src,
        i: 0,
        spans,
        depth,
        out: Vec::new(),
    };
    lx.list(None, false)?;
    Some(lx.out)
}

/// PowerShell's single quotes: `'` and the typographic ones it reads as the same.
pub const SINGLE_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'];
/// PowerShell's double quotes.
pub const DOUBLE_QUOTES: [char; 4] = ['"', '\u{201c}', '\u{201d}', '\u{201e}'];

/// Keywords: a statement that starts with one runs no command itself (its blocks are parsed on their own).
const KEYWORDS: [&str; 34] = [
    "if",
    "elseif",
    "else",
    "foreach",
    "for",
    "while",
    "do",
    "until",
    "switch",
    "try",
    "catch",
    "finally",
    "function",
    "filter",
    "param",
    "begin",
    "process",
    "end",
    "return",
    "throw",
    "trap",
    "break",
    "continue",
    "exit",
    "class",
    "enum",
    "using",
    "data",
    "dynamicparam",
    "workflow",
    "parallel",
    "sequence",
    "inlinescript",
    "configuration",
];

/// Assignment operators.
const ASSIGNMENTS: [&str; 7] = ["=", "+=", "-=", "*=", "/=", "%=", "??="];

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\u{c}' | '\u{a0}')
}

/// Ends a bare word.
fn ends_word(c: char) -> bool {
    is_blank(c) || matches!(c, '\n' | ';' | '|' | '&' | '(' | ')' | '{' | '}')
}

struct Lexer<'a> {
    s: &'a str,
    i: usize,
    spans: bool,
    depth: usize,
    out: Vec<Simple>,
}

/// One statement being read.
#[derive(Default)]
struct Stmt {
    words: Vec<Word>,
    /// The next word is a redirection's target.
    target: bool,
    /// The statements of a `switch` body: the first word is a label.
    labels: bool,
}

impl Lexer<'_> {
    fn peek(&self, k: usize) -> Option<char> {
        self.s.get(self.i..)?.chars().nth(k)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        self.i += c.len_utf8();
        Some(c)
    }

    /// Statements up to the end (`close` `None`) or up to and past `close` (`)` or `}`). `labels`: the body of a
    /// `switch`, whose statements start with a label (`ssh { … }`), not a command.
    fn list(&mut self, close: Option<char>, labels: bool) -> Option<()> {
        let mut st = Stmt {
            labels,
            ..Stmt::default()
        };
        loop {
            let Some(c) = self.peek(0) else {
                self.flush(&mut st);
                return if close.is_none() { Some(()) } else { None };
            };
            match c {
                c if is_blank(c) => self.i += c.len_utf8(),
                '\n' | ';' => {
                    self.i += 1;
                    self.flush(&mut st);
                }
                '`' if self.peek(1) == Some('\n') => self.i += 2,
                '`' if self.peek(1) == Some('\r') && self.peek(2) == Some('\n') => self.i += 3,
                '#' => self.skip_line(),
                '<' if self.peek(1) == Some('#') => self.block_comment()?,
                '|' => {
                    self.i += if self.peek(1) == Some('|') { 2 } else { 1 };
                    self.flush(&mut st);
                }
                '&' if self.peek(1) == Some('&') => {
                    self.i += 2;
                    self.flush(&mut st);
                }
                '&' if st.words.is_empty() => {
                    // the call operator
                    self.i += 1;
                    st.words.push(self.mark("&", self.i - 1));
                }
                '&' => {
                    self.i += 1;
                    self.flush(&mut st);
                }
                ')' | '}' => {
                    self.flush(&mut st);
                    self.i += 1;
                    if close == Some(c) {
                        return Some(());
                    }
                }
                '(' | '{' => {
                    let start = self.i;
                    self.i += 1;
                    let switch = c == '{'
                        && st
                            .words
                            .first()
                            .is_some_and(|w| w.literal && w.value.eq_ignore_ascii_case("switch"));
                    self.nested_list(if c == '(' { ')' } else { '}' }, switch)?;
                    self.push(&mut st, self.group(start));
                }
                '>' | '<' => self.redirection(&mut st),
                '0'..='9' | '*' if self.redirects_here() => self.redirection(&mut st),
                _ => {
                    let w = self.word()?;
                    self.push(&mut st, w);
                }
            }
        }
    }

    /// A word for an operator (the call operator).
    fn mark(&self, text: &str, start: usize) -> Word {
        Word {
            value: text.to_owned(),
            literal: true,
            raw: text.to_owned(),
            assign: None,
            span: self.spans.then_some((start, self.i)),
        }
    }

    /// A parenthesized group or a script block that ended at `i`: one word, not literal.
    fn group(&self, start: usize) -> Word {
        Word {
            value: String::new(),
            literal: false,
            raw: self.s.get(start..self.i).unwrap_or("").to_owned(),
            assign: None,
            span: self.spans.then_some((start, self.i)),
        }
    }

    fn push(&mut self, st: &mut Stmt, w: Word) {
        if st.target {
            st.target = false;
        } else {
            st.words.push(w);
        }
    }

    /// Digits or `*` right before `>`: a redirection's stream.
    fn redirects_here(&self) -> bool {
        let mut k = 0;
        while matches!(self.peek(k), Some('0'..='9' | '*')) {
            k += 1;
        }
        self.peek(k) == Some('>')
    }

    /// `>`, `>>`, `2>`, `2>&1`, `*>`: the next word is the target, unless the operator names a stream.
    fn redirection(&mut self, st: &mut Stmt) {
        while matches!(self.peek(0), Some('0'..='9' | '*')) {
            self.i += 1;
        }
        self.i += 1;
        if self.peek(0) == Some('>') {
            self.i += 1;
        }
        if self.peek(0) == Some('&') && matches!(self.peek(1), Some('0'..='9')) {
            self.i += 2;
            return;
        }
        st.target = true;
    }

    /// Ends a statement: keeps it when it runs a command, from the command's name on. A statement that sets an
    /// environment variable (`$env:NAME = …`) is kept whole, for what the hook passes on; its first word is not
    /// literal, so it runs no program.
    fn flush(&mut self, st: &mut Stmt) {
        st.target = false;
        let mut words = std::mem::take(&mut st.words);
        if st.labels && !words.is_empty() {
            words.remove(0);
        }
        if let Some(from) = command_start(&words, 0) {
            self.out.push(Simple {
                words: words.into_iter().skip(from).collect(),
            });
        } else if words.len() >= 2
            && words[0].raw.to_ascii_lowercase().starts_with("$env:")
            && words[1].raw == "="
        {
            self.out.push(Simple { words });
        }
    }

    /// A list inside `(`, `$(`, `@(` or `{`, in place (after the opening character).
    fn nested(&mut self, close: char) -> Option<()> {
        self.nested_list(close, false)
    }

    fn nested_list(&mut self, close: char, labels: bool) -> Option<()> {
        if self.depth >= DEPTH_MAX {
            return None;
        }
        self.depth += 1;
        let r = self.list(Some(close), labels);
        self.depth -= 1;
        r
    }

    fn skip_line(&mut self) {
        while let Some(c) = self.peek(0) {
            if c == '\n' {
                break;
            }
            self.i += c.len_utf8();
        }
    }

    /// `<# … #>`.
    fn block_comment(&mut self) -> Option<()> {
        let end = self.s.get(self.i + 2..)?.find("#>")?;
        self.i += 2 + end + 2;
        Some(())
    }

    /// A word: bare text with quoted parts, variables and subexpressions, up to a blank or an operator.
    fn word(&mut self) -> Option<Word> {
        let start = self.i;
        let mut value = String::new();
        let mut literal = true;
        // an assignment operator is a word of its own
        for op in ASSIGNMENTS {
            if self.s.get(self.i..)?.starts_with(op)
                && self
                    .s
                    .get(self.i + op.len()..)
                    .is_some_and(|rest| !rest.starts_with('='))
            {
                self.i += op.len();
                return Some(self.finish(start, op.to_owned(), true));
            }
        }
        if self.peek(0) == Some('@') {
            match self.peek(1) {
                Some(q) if SINGLE_QUOTES.contains(&q) || DOUBLE_QUOTES.contains(&q) => {
                    self.here_string(&mut value, &mut literal)?;
                    return Some(self.finish(start, value, literal));
                }
                Some('{') => {
                    self.i += 1;
                    self.skip_hash()?;
                    return Some(self.finish(start, String::new(), false));
                }
                Some('(') => {
                    self.i += 2;
                    self.nested(')')?;
                    literal = false;
                }
                _ => {}
            }
        }
        while let Some(c) = self.peek(0) {
            if ends_word(c) {
                break;
            }
            if c == '`' {
                self.i += 1;
                match self.bump() {
                    Some('\n') | None => {}
                    Some(e) => value.push(e),
                }
            } else if SINGLE_QUOTES.contains(&c) {
                self.i += c.len_utf8();
                self.single(&mut value)?;
            } else if DOUBLE_QUOTES.contains(&c) {
                self.i += c.len_utf8();
                self.double(&mut value, &mut literal)?;
            } else if c == '$' {
                // a variable ends at `=` (`$x=git push`)
                self.dollar(&mut literal)?;
                if self.peek(0) == Some('=') {
                    break;
                }
            } else if c == '[' {
                self.skip_brackets()?;
                literal = false;
            } else if c == '@' && self.peek(1) == Some('{') {
                // `[ordered]@{ … }`, `[pscustomobject]@{ … }`
                self.i += 1;
                self.skip_hash()?;
                literal = false;
            } else if c == '@' && self.peek(1) == Some('(') {
                self.i += 2;
                self.nested(')')?;
                literal = false;
            } else {
                value.push(c);
                self.i += c.len_utf8();
            }
        }
        Some(self.finish(start, value, literal))
    }

    fn finish(&self, start: usize, value: String, literal: bool) -> Word {
        Word {
            value,
            literal,
            raw: self.s.get(start..self.i).unwrap_or("").to_owned(),
            assign: None,
            span: self.spans.then_some((start, self.i)),
        }
    }

    /// After an opening single quote: up to and past the closing one (two quotes stand for one).
    fn single(&mut self, value: &mut String) -> Option<()> {
        loop {
            let c = self.bump()?;
            if SINGLE_QUOTES.contains(&c) {
                match self.peek(0) {
                    Some(n) if SINGLE_QUOTES.contains(&n) => {
                        value.push(n);
                        self.i += n.len_utf8();
                    }
                    _ => return Some(()),
                }
            } else {
                value.push(c);
            }
        }
    }

    /// After an opening double quote: escapes, variables and subexpressions, up to and past the closing one.
    fn double(&mut self, value: &mut String, literal: &mut bool) -> Option<()> {
        loop {
            let c = self.peek(0)?;
            if DOUBLE_QUOTES.contains(&c) {
                self.i += c.len_utf8();
                match self.peek(0) {
                    Some(n) if DOUBLE_QUOTES.contains(&n) => {
                        value.push(n);
                        self.i += n.len_utf8();
                    }
                    _ => return Some(()),
                }
            } else if c == '`' {
                self.i += 1;
                if let Some(e) = self.bump() {
                    value.push(e);
                }
            } else if c == '$' {
                self.dollar(literal)?;
            } else {
                value.push(c);
                self.i += c.len_utf8();
            }
        }
    }

    /// `$…`: a subexpression (parsed in place), `${…}`, or a variable; a lone `$` stays text.
    fn dollar(&mut self, literal: &mut bool) -> Option<()> {
        match self.peek(1) {
            Some('(') => {
                self.i += 2;
                self.nested(')')?;
                *literal = false;
            }
            Some('{') => {
                let end = self.s.get(self.i..)?.find('}')?;
                self.i += end + 1;
                *literal = false;
            }
            Some(c) if c.is_alphanumeric() || matches!(c, '_' | '?' | '^' | ':') => {
                self.i += 1;
                while let Some(c) = self.peek(0) {
                    if c.is_alphanumeric() || matches!(c, '_' | ':' | '?' | '^') {
                        self.i += c.len_utf8();
                    } else {
                        break;
                    }
                }
                *literal = false;
            }
            _ => {
                self.i += 1;
            }
        }
        Some(())
    }

    /// `@'…'@` and `@"…"@`: the closing quote and `@` start a line.
    fn here_string(&mut self, value: &mut String, literal: &mut bool) -> Option<()> {
        self.i += 1;
        let q = self.bump()?;
        let expand = DOUBLE_QUOTES.contains(&q);
        let body_start = self.i;
        let mut line_start = true;
        loop {
            let c = self.peek(0)?;
            let closes = if expand {
                DOUBLE_QUOTES.contains(&c)
            } else {
                SINGLE_QUOTES.contains(&c)
            };
            if line_start && closes && self.peek(1) == Some('@') {
                value.push_str(self.s.get(body_start..self.i)?);
                self.i += c.len_utf8() + 1;
                return Some(());
            }
            if expand && c == '$' {
                self.dollar(literal)?;
                line_start = false;
                continue;
            }
            if expand && c == '`' {
                self.i += 1;
                self.bump();
                line_start = false;
                continue;
            }
            line_start = c == '\n';
            self.i += c.len_utf8();
        }
    }

    /// `@{ … }` (a hash literal): skipped with its strings and nested braces.
    fn skip_hash(&mut self) -> Option<()> {
        let mut depth = 0usize;
        loop {
            let c = self.peek(0)?;
            if SINGLE_QUOTES.contains(&c) {
                self.i += c.len_utf8();
                self.single(&mut String::new())?;
                continue;
            }
            if DOUBLE_QUOTES.contains(&c) {
                self.i += c.len_utf8();
                let mut lit = true;
                self.double(&mut String::new(), &mut lit)?;
                continue;
            }
            self.i += c.len_utf8();
            match c {
                '{' => depth += 1,
                '}' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(());
                    }
                }
                '`' => {
                    self.bump();
                }
                _ => {}
            }
        }
    }

    /// `[…]` (a type, an attribute, an index), with nested brackets and strings.
    fn skip_brackets(&mut self) -> Option<()> {
        let mut depth = 0usize;
        loop {
            let c = self.peek(0)?;
            if SINGLE_QUOTES.contains(&c) {
                self.i += c.len_utf8();
                self.single(&mut String::new())?;
                continue;
            }
            if DOUBLE_QUOTES.contains(&c) {
                self.i += c.len_utf8();
                let mut lit = true;
                self.double(&mut String::new(), &mut lit)?;
                continue;
            }
            self.i += c.len_utf8();
            match c {
                '[' => depth += 1,
                ']' => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(());
                    }
                }
                _ => {}
            }
        }
    }
}

/// Where the command of a statement starts (its name), `None` when the statement runs none: a keyword, an expression
/// (a string, a number, a variable, a group), or nothing. `$x = <command>` runs the command after the operator, and
/// `& <name>` and `. <name>` run the name (quoted or not).
fn command_start(words: &[Word], depth: usize) -> Option<usize> {
    if depth > 4 {
        return None;
    }
    let first = words.first()?;
    if first.raw == "&" || first.raw == "." {
        return words.get(1).map(|_| 1);
    }
    let lead = first.raw.chars().next()?;
    if (lead == '$' || lead == '[')
        && words
            .get(1)
            .is_some_and(|w| ASSIGNMENTS.contains(&w.raw.as_str()))
    {
        return command_start(&words[2..], depth + 1).map(|k| k + 2);
    }
    let bare = first.literal
        && !first.value.is_empty()
        && !SINGLE_QUOTES.contains(&lead)
        && !DOUBLE_QUOTES.contains(&lead)
        && !matches!(
            lead,
            '$' | '@' | '(' | '[' | '{' | '-' | '.' | ',' | '=' | '0'..='9'
        );
    let keyword = KEYWORDS.iter().any(|k| first.value.eq_ignore_ascii_case(k));
    (bare && !keyword).then_some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn programs(src: &str) -> Vec<String> {
        parse(src)
            .unwrap_or_else(|| panic!("parses: {src}"))
            .iter()
            .map(|s| s.words[0].value.clone())
            .collect()
    }

    #[test]
    fn statements_and_pipelines() {
        assert_eq!(
            programs(
                "cd repo; git push origin main | Out-Host\nssh host uptime && Write-Output ok"
            ),
            vec!["cd", "git", "Out-Host", "ssh", "Write-Output"]
        );
    }

    #[test]
    fn strings_are_not_commands() {
        assert_eq!(
            programs("'ssh host'; \"git push\"; Write-Output 'ssh x'"),
            vec!["Write-Output"]
        );
        // the typographic quotes are quotes too
        assert_eq!(
            programs("Write-Output ‘ssh’ “git push”; ls"),
            vec!["Write-Output", "ls"]
        );
        let w = &parse("git commit -m 'it''s ssh' -m \"a `\"b`\" $x\"").unwrap()[0].words;
        assert_eq!(w[3].value, "it's ssh");
        assert_eq!(w[5].value, "a \"b\" ");
        assert!(!w[5].literal);
        // here-strings
        let src = "$t = @'\nssh host\n'@\nWrite-Output $t";
        assert_eq!(programs(src), vec!["Write-Output"]);
        let src = "@\"\n$(ssh host hostname)\n\"@ | Out-File x";
        assert_eq!(programs(src), vec!["ssh", "Out-File"]);
    }

    #[test]
    fn comments_are_not_commands() {
        assert_eq!(
            programs("ls # ssh host\n<# ssh\n git push #> pwd"),
            vec!["ls", "pwd"]
        );
        assert_eq!(parse("echo a#b").unwrap()[0].words[1].value, "a#b");
    }

    #[test]
    fn blocks_groups_and_subexpressions() {
        assert_eq!(
            programs("foreach ($h in $hosts) { ssh $h uptime }"),
            vec!["ssh"]
        );
        assert_eq!(
            programs("Get-Content hosts | ForEach-Object { scp f \"${_}:\" }"),
            vec!["Get-Content", "scp", "ForEach-Object"]
        );
        assert_eq!(
            programs("if (Test-Path x) { git fetch } else { 'no' }"),
            vec!["Test-Path", "git"]
        );
        assert_eq!(
            programs("Write-Output (ssh host hostname)"),
            vec!["ssh", "Write-Output"]
        );
        assert_eq!(
            programs("Write-Output \"up: $(ssh host uptime)\""),
            vec!["ssh", "Write-Output"]
        );
        assert_eq!(
            programs("$h = @{ ssh = 1; git = 'push' }; $h.Count"),
            Vec::<String>::new()
        );
        assert_eq!(programs("function Go { git push }"), vec!["git"]);
    }

    #[test]
    fn assignments_call_operator_and_expressions() {
        assert_eq!(programs("$out = git push 2>&1"), vec!["git"]);
        assert_eq!(programs("$out=ssh host"), vec!["ssh"]);
        assert_eq!(programs("[string]$v = git ls-remote"), vec!["git"]);
        // the call operator: the command is the (quoted) name after it
        let s = &parse("& 'C:\\Windows\\System32\\OpenSSH\\ssh.exe' host").unwrap()[0];
        assert_eq!(s.words[0].value, "C:\\Windows\\System32\\OpenSSH\\ssh.exe");
        assert_eq!(s.words[1].value, "host");
        assert_eq!(programs("$x; 42; -1; $env:PATH"), Vec::<String>::new());
        assert_eq!(programs("git push &"), vec!["git"]);
        assert_eq!(
            programs("echo x > ssh; type ssh 2> err"),
            vec!["echo", "type"]
        );
    }

    #[test]
    fn typed_hash_literals_and_switch_labels_are_not_commands() {
        assert_eq!(
            programs("$o = [pscustomobject]@{ Name='a'; ssh=$true }; $o"),
            Vec::<String>::new()
        );
        assert_eq!(
            programs("[ordered]@{\n  ssh = 1\n  git = 2\n} | Out-Host"),
            vec!["Out-Host"]
        );
        assert_eq!(
            programs("switch ($p) { ssh { 'remote' } 'git' { git fetch } default { ls } }"),
            vec!["git", "ls"]
        );
        assert_eq!(
            programs("switch -Regex ($x) {\n  '^ssh' { scp a b:c }\n}"),
            vec!["scp"]
        );
    }

    #[test]
    fn environment_assignments_are_kept_whole() {
        let s = &parse("$env:OPREASON_SSH_REASON = 'push it'; git push").unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].words[0].raw, "$env:OPREASON_SSH_REASON");
        assert!(!s[0].words[0].literal, "it runs no program");
        assert_eq!(s[0].words[2].value, "push it");
        assert_eq!(s[1].words[0].value, "git");
        assert_eq!(programs("$x = 'y'; $Env:A = 1"), vec![""]);
    }

    #[test]
    fn spans_point_into_the_command() {
        let src = "Invoke-Thing { hc exec --on m -- git push }";
        let inner = &parse(src).unwrap()[0];
        assert_eq!(inner.words[0].value, "hc");
        let (a, b) = inner.words[1].span.unwrap();
        assert_eq!(&src[a..b], "exec");
    }

    #[test]
    fn unterminated_text_cannot_be_followed() {
        for src in ["echo 'x", "echo \"x", "echo $(ls", "{ ls", "<# x", "@'\nx"] {
            assert_eq!(parse(src), None, "{src}");
        }
    }

    #[test]
    fn never_panics_on_random_text() {
        let alphabet: Vec<char> = "ab $'\"`()<>|&;#{}[]=@\n\t-0123ssh‘’“”日".chars().collect();
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..20_000 {
            let len = (seed % 40) as usize;
            let mut s = String::new();
            for _ in 0..len {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                s.push(alphabet[(seed % alphabet.len() as u64) as usize]);
            }
            let _ = parse(&s);
        }
    }
}
