//! A lexer for the commands of Claude Code's Bash tool (design `2026-12-06-ssh-reason-hook-design.md` §5.3): enough of
//! the shell's grammar to tell the words that run as programs from those that do not (quotes, comments,
//! here-documents, arguments), not a shell. It never panics, and its work is linear in the length of the command.

use super::{DEPTH_MAX, Simple, Word};

/// The simple commands of `src` (those inside substitutions too), or `None` when the lexer cannot follow it: an
/// unterminated quote or substitution, or more nesting than [`DEPTH_MAX`].
pub fn parse(src: &str) -> Option<Vec<Simple>> {
    parse_at(src, true, 0)
}

/// [`parse`] for a text of its own (`spans`: the words' byte ranges are in the command and may be written after).
pub(super) fn parse_at(src: &str, spans: bool, depth: usize) -> Option<Vec<Simple>> {
    if depth > DEPTH_MAX {
        return None;
    }
    let mut lx = Lexer {
        b: src.as_bytes(),
        s: src,
        i: 0,
        spans,
        depth,
        out: Vec::new(),
        pending: Vec::new(),
        cond: false,
    };
    lx.list(false)?;
    Some(lx.out)
}

/// A here-document whose body starts at the next newline.
struct Heredoc {
    delimiter: String,
    /// `<<-`: leading tabs come off the body's lines.
    strip: bool,
    /// The delimiter was quoted: the body is not expanded.
    quoted: bool,
}

/// Where a `case` statement is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    /// After `case`, before `in`: the word to match.
    Head,
    /// Before `)`: patterns.
    Pattern,
    /// Commands, until `;;`, `;&`, `;;&` or `esac`.
    Body,
}

/// What the next word is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    /// The target of a redirection (a file, a descriptor, a here-string).
    Plain,
    /// A here-document's delimiter.
    Heredoc { strip: bool },
}

/// One list of commands (the whole text, or what is inside `$( … )`).
#[derive(Default)]
struct Ctx {
    words: Vec<Word>,
    target: Option<Target>,
    case: Vec<Case>,
    /// The rest of this simple command is no command: the list of `for` and `select`.
    skip: bool,
    /// The next word is a function's name (after `function`).
    name_next: bool,
    /// Subshells open in this list: their `)` does not close it.
    parens: usize,
}

struct Lexer<'a> {
    b: &'a [u8],
    s: &'a str,
    i: usize,
    spans: bool,
    depth: usize,
    out: Vec<Simple>,
    pending: Vec<Heredoc>,
    /// Inside `[[ … ]]`: `(`, `)`, `|`, `&`, `<` and `>` belong to the words of the expression.
    cond: bool,
}

/// Words that start a command without being one (the word after them is in command position), and the words that
/// end a compound command.
const LEADERS: [&str; 13] = [
    "if", "then", "else", "elif", "do", "while", "until", "{", "}", "!", "fi", "done", "coproc",
];

fn is_blank(c: u8) -> bool {
    c == b' ' || c == b'\t'
}

/// `NAME=` or `NAME+=` at the start of `raw`: the length of that prefix.
pub(super) fn assignment(raw: &str) -> Option<usize> {
    let b = raw.as_bytes();
    let first = *b.first()?;
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }
    let mut i = 1;
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
        i += 1;
    }
    match (b.get(i), b.get(i + 1)) {
        (Some(b'='), _) => Some(i + 1),
        (Some(b'+'), Some(b'=')) => Some(i + 2),
        _ => None,
    }
}

/// A here-document's delimiter as bash takes it: the word as written with its quotes taken off and nothing expanded,
/// and whether any part of it was quoted (then the body is not expanded either).
fn delimiter(raw: &str) -> (String, bool) {
    let mut out = String::new();
    let mut quoted = false;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                quoted = true;
                for d in chars.by_ref() {
                    if d == '\'' {
                        break;
                    }
                    out.push(d);
                }
            }
            '"' => {
                quoted = true;
                while let Some(d) = chars.next() {
                    match d {
                        '"' => break,
                        '\\' => match chars.peek().copied() {
                            Some(e @ ('$' | '`' | '"' | '\\')) => {
                                out.push(e);
                                chars.next();
                            }
                            Some('\n') => {
                                chars.next();
                            }
                            _ => out.push('\\'),
                        },
                        _ => out.push(d),
                    }
                }
            }
            '\\' => {
                quoted = true;
                if let Some(d) = chars.next()
                    && d != '\n'
                {
                    out.push(d);
                }
            }
            _ => out.push(c),
        }
    }
    (out, quoted)
}

impl Lexer<'_> {
    fn at(&self, k: usize) -> u8 {
        self.b.get(self.i + k).copied().unwrap_or(0)
    }

    fn eof(&self) -> bool {
        self.i >= self.b.len()
    }

    /// The character at `i` (`i` is always on a character boundary: every byte the lexer stops at is ASCII).
    fn char_here(&self) -> Option<char> {
        self.s.get(self.i..)?.chars().next()
    }

    /// A list of commands up to the end (`close` false) or up to the `)` that closes it (`close` true; the `)` is
    /// consumed). `None`: it cannot be followed.
    fn list(&mut self, close: bool) -> Option<()> {
        let mut c = Ctx::default();
        loop {
            if self.eof() {
                self.flush(&mut c);
                return if close { None } else { Some(()) };
            }
            match self.at(0) {
                b' ' | b'\t' | b'\r' => self.i += 1,
                b'&' | b'|' | b'(' | b')' | b'<' | b'>' if self.cond => {
                    let start = self.i;
                    let w = self.word()?;
                    self.take(&mut c, w, start)?;
                }
                b'\n' => {
                    self.i += 1;
                    if c.case.last() != Some(&Case::Pattern) {
                        self.flush(&mut c);
                    }
                    self.bodies()?;
                }
                b'#' => {
                    while !self.eof() && self.at(0) != b'\n' {
                        self.i += 1;
                    }
                }
                b'\\' if self.at(1) == b'\n' => self.i += 2,
                b';' => {
                    let case_end = match (self.at(1), self.at(2)) {
                        (b';', b'&') => {
                            self.i += 3;
                            true
                        }
                        (b';', _) | (b'&', _) => {
                            self.i += 2;
                            true
                        }
                        _ => {
                            self.i += 1;
                            false
                        }
                    };
                    self.flush(&mut c);
                    if case_end && let Some(top) = c.case.last_mut() {
                        *top = Case::Pattern;
                    }
                }
                b'&' if self.at(1) == b'>' => self.redirection(&mut c),
                b'&' => {
                    self.i += if self.at(1) == b'&' { 2 } else { 1 };
                    self.flush(&mut c);
                }
                b'|' => {
                    self.i += if matches!(self.at(1), b'|' | b'&') {
                        2
                    } else {
                        1
                    };
                    // in a case pattern, `|` separates the alternatives
                    if c.case.last() != Some(&Case::Pattern) {
                        self.flush(&mut c);
                    }
                }
                b'(' => self.open(&mut c)?,
                b')' => {
                    if c.case.last() == Some(&Case::Pattern) {
                        self.i += 1;
                        c.words.clear();
                        if let Some(top) = c.case.last_mut() {
                            *top = Case::Body;
                        }
                        continue;
                    }
                    self.flush(&mut c);
                    self.i += 1;
                    if c.parens > 0 {
                        // a subshell's end, not the end of this list
                        c.parens -= 1;
                        continue;
                    }
                    if close {
                        return Some(());
                    }
                }
                b'<' | b'>' if self.at(1) != b'(' => self.redirection(&mut c),
                b'0'..=b'9' if self.fd_redirection() => self.redirection(&mut c),
                _ => {
                    let start = self.i;
                    let w = self.word()?;
                    self.take(&mut c, w, start)?;
                }
            }
        }
    }

    /// Digits right before `<` or `>` at the start of a word: a redirection's descriptor.
    fn fd_redirection(&self) -> bool {
        let mut k = 0;
        while self.at(k).is_ascii_digit() {
            k += 1;
        }
        matches!(self.at(k), b'<' | b'>') && self.at(k + 1) != b'('
    }

    /// A redirection operator (after its descriptor): the next word is its target.
    fn redirection(&mut self, c: &mut Ctx) {
        while self.at(0).is_ascii_digit() {
            self.i += 1;
        }
        let target = match (self.at(0), self.at(1), self.at(2)) {
            (b'<', b'<', b'<') => {
                self.i += 3;
                Target::Plain
            }
            (b'<', b'<', b'-') => {
                self.i += 3;
                Target::Heredoc { strip: true }
            }
            (b'<', b'<', _) => {
                self.i += 2;
                Target::Heredoc { strip: false }
            }
            (b'&', b'>', b'>') => {
                self.i += 3;
                Target::Plain
            }
            (b'<' | b'>' | b'&', b'>' | b'&' | b'|', _) => {
                self.i += 2;
                Target::Plain
            }
            _ => {
                self.i += 1;
                Target::Plain
            }
        };
        c.target = Some(target);
    }

    /// `(`: a function's `()`, an arithmetic command `(( … ))`, or a subshell.
    fn open(&mut self, c: &mut Ctx) -> Option<()> {
        let one_name = c.words.len() == 1 && c.words[0].assign.is_none() && c.target.is_none();
        if one_name {
            let mut k = 1;
            while is_blank(self.at(k)) {
                k += 1;
            }
            if self.at(k) == b')' {
                // `name ()`: a function definition, its body follows
                self.i += k + 1;
                c.words.clear();
                return Some(());
            }
        }
        if c.words.is_empty() && self.at(1) == b'(' {
            self.skip_balanced(b'(', b')')?;
            return Some(());
        }
        self.flush(c);
        self.i += 1;
        c.parens += 1;
        Some(())
    }

    /// Takes a finished word: a redirection's target, a reserved word, or a word of the current command.
    fn take(&mut self, c: &mut Ctx, w: Word, start: usize) -> Option<()> {
        if let Some(t) = c.target.take() {
            if let Target::Heredoc { strip } = t {
                // bash takes the delimiter as written, with only its quotes taken off (`<<$EOF` ends at `$EOF`)
                let (delimiter, quoted) = delimiter(self.s.get(start..self.i).unwrap_or(""));
                self.pending.push(Heredoc {
                    delimiter,
                    strip,
                    quoted,
                });
            }
            return Some(());
        }
        let bare = |word: &str| w.literal && w.raw == word;
        if self.cond {
            if bare("]]") {
                self.cond = false;
            }
            c.words.push(w);
            return Some(());
        }
        match c.case.last().copied() {
            Some(Case::Head) => {
                if bare("in")
                    && let Some(top) = c.case.last_mut()
                {
                    *top = Case::Pattern;
                }
                return Some(());
            }
            Some(Case::Pattern) => {
                if bare("esac") {
                    c.case.pop();
                }
                return Some(());
            }
            _ => {}
        }
        if c.skip {
            return Some(());
        }
        if c.name_next {
            // the function's name, and its `()`
            c.name_next = false;
            let mut k = 0;
            while is_blank(self.at(k)) {
                k += 1;
            }
            if self.at(k) == b'(' {
                k += 1;
                while is_blank(self.at(k)) {
                    k += 1;
                }
                if self.at(k) == b')' {
                    self.i += k + 1;
                }
            }
            return Some(());
        }
        if c.words.is_empty() {
            if LEADERS.iter().any(|l| bare(l)) {
                return Some(());
            }
            if bare("esac") {
                c.case.pop();
                return Some(());
            }
            if bare("case") {
                c.case.push(Case::Head);
                return Some(());
            }
            if bare("for") || bare("select") {
                c.skip = true;
                return Some(());
            }
            if bare("function") {
                c.name_next = true;
                return Some(());
            }
            if bare("((") {
                return Some(());
            }
            if bare("[[") {
                self.cond = true;
            }
        }
        c.words.push(w);
        Some(())
    }

    /// Ends the current simple command.
    fn flush(&mut self, c: &mut Ctx) {
        c.target = None;
        c.skip = false;
        c.name_next = false;
        self.cond = false;
        if !c.words.is_empty() {
            self.out.push(Simple {
                words: std::mem::take(&mut c.words),
            });
        }
    }

    /// One word, up to a blank or an operator.
    fn word(&mut self) -> Option<Word> {
        let start = self.i;
        let mut value = String::new();
        let mut literal = true;
        while !self.eof() {
            match self.at(0) {
                b' ' | b'\t' | b'\r' | b'\n' | b';' => break,
                // inside `[[ … ]]`, part of the expression (`=~ ^(ssh|scp)$`)
                b'&' | b'|' | b')' | b'(' | b'<' | b'>' if self.cond => {
                    value.push(self.at(0) as char);
                    self.i += 1;
                }
                b'&' | b'|' | b')' => break,
                b'<' | b'>' => {
                    if self.at(1) != b'(' {
                        break;
                    }
                    // a process substitution
                    self.i += 2;
                    self.nested()?;
                    literal = false;
                }
                b'(' => {
                    let so_far = self.s.get(start..self.i).unwrap_or("");
                    let array = so_far.ends_with('=') && assignment(so_far) == Some(so_far.len());
                    let extglob = so_far.ends_with(['?', '*', '+', '@', '!']);
                    if !(array || extglob) {
                        break;
                    }
                    self.skip_balanced(b'(', b')')?;
                    literal = false;
                }
                b'\'' => {
                    let end = self.b[self.i + 1..].iter().position(|&x| x == b'\'')?;
                    value.push_str(self.s.get(self.i + 1..self.i + 1 + end)?);
                    self.i += end + 2;
                }
                b'"' => {
                    self.i += 1;
                    self.dquote(&mut value, &mut literal, false)?;
                }
                b'\\' => match self.at(1) {
                    b'\n' => self.i += 2,
                    0 if self.i + 1 >= self.b.len() => {
                        value.push('\\');
                        self.i += 1;
                    }
                    _ => {
                        self.i += 1;
                        let ch = self.char_here()?;
                        value.push(ch);
                        self.i += ch.len_utf8();
                    }
                },
                b'$' => self.dollar(&mut value, &mut literal, false)?,
                b'`' => {
                    self.backquote()?;
                    literal = false;
                }
                _ => {
                    let ch = self.char_here()?;
                    value.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
        let raw = self.s.get(start..self.i)?.to_owned();
        Some(Word {
            assign: assignment(&raw),
            value,
            literal,
            span: self.spans.then_some((start, self.i)),
            raw,
        })
    }

    /// Inside double quotes (after the opening one), up to and past the closing one; `heredoc`: an unquoted
    /// here-document's body, which no quote ends.
    fn dquote(&mut self, value: &mut String, literal: &mut bool, heredoc: bool) -> Option<()> {
        loop {
            if self.eof() {
                return if heredoc { Some(()) } else { None };
            }
            match self.at(0) {
                b'"' if !heredoc => {
                    self.i += 1;
                    return Some(());
                }
                b'\\' => match self.at(1) {
                    b'\n' => self.i += 2,
                    b'$' | b'`' | b'"' | b'\\' => {
                        value.push(self.at(1) as char);
                        self.i += 2;
                    }
                    _ => {
                        value.push('\\');
                        self.i += 1;
                    }
                },
                b'$' => self.dollar(value, literal, true)?,
                b'`' => {
                    self.backquote()?;
                    *literal = false;
                }
                _ => {
                    let ch = self.char_here()?;
                    value.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
    }

    /// `$…`: a substitution, an expansion, a quoted string, or a plain `$`.
    fn dollar(&mut self, value: &mut String, literal: &mut bool, quoted: bool) -> Option<()> {
        match self.at(1) {
            b'(' if self.at(2) == b'(' => {
                self.i += 1;
                self.skip_balanced(b'(', b')')?;
                *literal = false;
            }
            b'(' => {
                self.i += 2;
                self.nested()?;
                *literal = false;
            }
            b'{' => {
                self.i += 1;
                self.skip_balanced(b'{', b'}')?;
                *literal = false;
            }
            b'\'' if !quoted => {
                self.i += 2;
                self.ansi_c(value)?;
            }
            b'"' if !quoted => {
                self.i += 2;
                self.dquote(value, literal, false)?;
            }
            c if c.is_ascii_alphanumeric() || c == b'_' => {
                self.i += 1;
                while self.at(0).is_ascii_alphanumeric() || self.at(0) == b'_' {
                    self.i += 1;
                }
                *literal = false;
            }
            b'@' | b'*' | b'#' | b'?' | b'$' | b'!' | b'-' => {
                self.i += 2;
                *literal = false;
            }
            _ => {
                value.push('$');
                self.i += 1;
            }
        }
        Some(())
    }

    /// `$'…'` after its quote: the common escapes are decoded.
    fn ansi_c(&mut self, value: &mut String) -> Option<()> {
        loop {
            match self.at(0) {
                0 if self.eof() => return None,
                b'\'' => {
                    self.i += 1;
                    return Some(());
                }
                b'\\' => {
                    let decoded = match self.at(1) {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'e' | b'E' => '\u{1b}',
                        0 => return None,
                        c if c.is_ascii() => c as char,
                        _ => '\\',
                    };
                    value.push(decoded);
                    self.i += if decoded == '\\' && !self.at(1).is_ascii() {
                        1
                    } else {
                        2
                    };
                }
                _ => {
                    let ch = self.char_here()?;
                    value.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
    }

    /// A list inside `$( … )` or a process substitution, in place (after the `(`).
    fn nested(&mut self) -> Option<()> {
        if self.depth >= DEPTH_MAX {
            return None;
        }
        self.depth += 1;
        let cond = std::mem::replace(&mut self.cond, false);
        let r = self.list(true);
        self.cond = cond;
        self.depth -= 1;
        r
    }

    /// `` `…` ``: its text (with `` \` ``, `\\` and `\$` unescaped) is parsed on its own.
    fn backquote(&mut self) -> Option<()> {
        self.i += 1;
        let mut text = String::new();
        loop {
            match self.at(0) {
                0 if self.eof() => return None,
                b'`' => {
                    self.i += 1;
                    break;
                }
                b'\\' if matches!(self.at(1), b'`' | b'\\' | b'$') => {
                    text.push(self.at(1) as char);
                    self.i += 2;
                }
                _ => {
                    let ch = self.char_here()?;
                    text.push(ch);
                    self.i += ch.len_utf8();
                }
            }
        }
        let inner = parse_at(&text, false, self.depth + 1)?;
        self.out.extend(inner);
        Some(())
    }

    /// From an opening `open` at `i`, past its closing `close`, minding quotes and escapes (`${ … }`, `$(( … ))`,
    /// `(( … ))`, array assignments, extended globs).
    fn skip_balanced(&mut self, open: u8, close: u8) -> Option<()> {
        let mut depth = 0usize;
        while !self.eof() {
            match self.at(0) {
                b'\\' => self.i += 2,
                b'\'' if open == b'{' => {
                    let end = self.b[self.i + 1..].iter().position(|&x| x == b'\'')?;
                    self.i += end + 2;
                }
                b'"' => {
                    self.i += 1;
                    let mut sink = String::new();
                    let mut lit = true;
                    self.dquote(&mut sink, &mut lit, false)?;
                }
                c if c == open => {
                    depth += 1;
                    self.i += 1;
                }
                c if c == close => {
                    self.i += 1;
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return Some(());
                    }
                }
                _ => self.i += 1,
            }
        }
        None
    }

    /// The bodies of the here-documents started on the line that just ended.
    fn bodies(&mut self) -> Option<()> {
        for h in std::mem::take(&mut self.pending) {
            let body_start = self.i;
            let mut body_end = self.b.len();
            while !self.eof() {
                let line_end = self.b[self.i..]
                    .iter()
                    .position(|&x| x == b'\n')
                    .map_or(self.b.len(), |p| self.i + p);
                let line = self.s.get(self.i..line_end).unwrap_or("");
                let line = if h.strip {
                    line.trim_start_matches('\t')
                } else {
                    line
                };
                if line == h.delimiter {
                    body_end = self.i;
                    self.i = (line_end + 1).min(self.b.len());
                    break;
                }
                self.i = (line_end + 1).min(self.b.len());
            }
            if !h.quoted {
                let body = self.s.get(body_start..body_end).unwrap_or("");
                self.expansions(body)?;
            }
        }
        Some(())
    }

    /// The commands in an unquoted here-document's body (its `$( … )` and backquotes).
    fn expansions(&mut self, body: &str) -> Option<()> {
        let mut lx = Lexer {
            b: body.as_bytes(),
            s: body,
            i: 0,
            spans: false,
            depth: self.depth + 1,
            out: Vec::new(),
            pending: Vec::new(),
            cond: false,
        };
        if lx.depth > DEPTH_MAX {
            return None;
        }
        let mut sink = String::new();
        let mut lit = true;
        lx.dquote(&mut sink, &mut lit, true)?;
        self.out.extend(lx.out);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The program words (the first word that is not an assignment) of every simple command, in the order they end.
    fn programs(src: &str) -> Vec<String> {
        parse(src)
            .unwrap_or_else(|| panic!("parses: {src}"))
            .iter()
            .filter_map(|s| s.words.iter().find(|w| w.assign.is_none()))
            .map(|w| w.value.clone())
            .collect()
    }

    fn words(src: &str) -> Vec<Vec<String>> {
        parse(src)
            .unwrap()
            .iter()
            .map(|s| s.words.iter().map(|w| w.value.clone()).collect())
            .collect()
    }

    #[test]
    fn splits_simple_commands_at_operators_and_newlines() {
        assert_eq!(
            words("cd repo && git push origin main; ls | wc -l\necho done & sleep 1 || true"),
            vec![
                vec!["cd", "repo"],
                vec!["git", "push", "origin", "main"],
                vec!["ls"],
                vec!["wc", "-l"],
                vec!["echo", "done"],
                vec!["sleep", "1"],
                vec!["true"],
            ]
        );
    }

    #[test]
    fn quotes_and_escapes_come_off_the_values() {
        let w = &parse(r#"git commit -m 'fix ssh' -m "a \"b\" $x" \s\sh"#).unwrap()[0].words;
        assert_eq!(w[3].value, "fix ssh");
        assert!(w[3].literal);
        assert_eq!(w[5].value, "a \"b\" ");
        assert!(!w[5].literal, "an expansion");
        assert_eq!(w[6].value, "ssh");
        assert_eq!(w[6].raw, r"\s\sh");
        let w = &parse(r"$'s\'sh' $'a\tb'").unwrap()[0].words;
        assert_eq!(w[0].value, "s'sh");
        assert!(w[0].literal);
        assert_eq!(w[1].value, "a\tb");
    }

    #[test]
    fn comments_are_not_commands() {
        assert_eq!(
            programs("ls # then ssh host\n# ssh host\necho a#b"),
            vec!["ls", "echo"]
        );
        assert_eq!(words("echo a#b")[0][1], "a#b");
    }

    #[test]
    fn here_documents_are_not_commands() {
        let src = "cat <<'EOF' > notes.md\nssh host\ngit push\nEOF\necho after";
        assert_eq!(programs(src), vec!["cat", "echo"]);
        let src = "cat <<-EOF\n\tssh host\n\tEOF\nls";
        assert_eq!(programs(src), vec!["cat", "ls"]);
        // two on one line
        let src = "paste <<A <<B\nssh 1\nA\nssh 2\nB\npwd";
        assert_eq!(programs(src), vec!["paste", "pwd"]);
        // an unquoted body still runs its substitutions
        let src = "cat <<EOF\nhost: $(ssh host hostname)\nEOF";
        assert_eq!(programs(src), vec!["cat", "ssh"]);
        // a here-string is a word
        assert_eq!(programs("grep -q x <<< 'ssh host'"), vec!["grep"]);
    }

    #[test]
    fn arguments_and_redirection_targets_are_not_programs() {
        assert_eq!(programs("grep ssh ~/.ssh/config"), vec!["grep"]);
        assert_eq!(programs("2>/dev/null ssh host"), vec!["ssh"]);
        assert_eq!(programs("echo x > ssh; cat < ssh"), vec!["echo", "cat"]);
        assert_eq!(programs("cmd 2>&1 >out &>log"), vec!["cmd"]);
    }

    #[test]
    fn substitutions_are_commands_of_their_own() {
        assert_eq!(programs("echo $(ssh host uptime)"), vec!["ssh", "echo"]);
        assert_eq!(programs("echo \"$(git fetch)\""), vec!["git", "echo"]);
        assert_eq!(programs("echo `ssh host`"), vec!["ssh", "echo"]);
        assert_eq!(
            programs("diff <(ssh a cat f) <(ssh b cat f)"),
            vec!["ssh", "ssh", "diff"]
        );
        assert_eq!(programs("x=$(( 1 + 2 )); echo ${x:-ssh}"), vec!["echo"]);
    }

    #[test]
    fn reserved_words_and_compound_commands() {
        assert_eq!(
            programs("if git fetch; then ssh h; else echo no; fi"),
            vec!["git", "ssh", "echo"]
        );
        assert_eq!(
            programs("for h in ssh scp; do ssh $h uptime; done"),
            vec!["ssh"]
        );
        assert_eq!(
            programs("while true; do ! ssh h; done"),
            vec!["true", "ssh"]
        );
        assert_eq!(programs("{ ssh h; } 2>&1"), vec!["ssh"]);
        assert_eq!(programs("(cd x && git push)"), vec!["cd", "git"]);
        assert_eq!(programs("(( n > 1 )) && ssh h"), vec!["ssh"]);
    }

    #[test]
    fn subshells_inside_substitutions_keep_the_quotes_in_step() {
        // the subshell's `)` does not end the substitution: the -c string stays a string
        let src = "out=\"$( (cd /repo); bash -c \"true; hc exec --on m -- ls\" )\"; pwd";
        let simples = parse(src).unwrap();
        let progs: Vec<_> = simples
            .iter()
            .filter_map(|s| s.words.iter().find(|w| w.assign.is_none()))
            .map(|w| w.value.clone())
            .collect();
        assert_eq!(progs, vec!["cd", "bash", "pwd"]);
        let bash = simples.iter().find(|s| s.words[0].value == "bash").unwrap();
        assert_eq!(bash.words[2].value, "true; hc exec --on m -- ls");
        assert_eq!(
            programs("echo $( ( (ls) ) | wc -l ) done"),
            vec!["ls", "wc", "echo"]
        );
    }

    #[test]
    fn here_document_delimiters_are_taken_as_written() {
        let src = "bash <<$EOF\necho start\n\nssh host\n$EOF\npwd";
        assert_eq!(programs(src), vec!["bash", "pwd"]);
        assert_eq!(delimiter("'E O'"), ("E O".to_owned(), true));
        assert_eq!(delimiter("\"E\\$\"F"), ("E$F".to_owned(), true));
        assert_eq!(delimiter("\\EOF"), ("EOF".to_owned(), true));
        assert_eq!(delimiter("$EOF"), ("$EOF".to_owned(), false));
        assert_eq!(programs("cat <<\"END\"\nssh h\nEND\nls"), vec!["cat", "ls"]);
    }

    #[test]
    fn conditional_expressions_are_one_command() {
        assert_eq!(
            programs("[[ $cmd =~ ^(ssh|scp)$ ]] && echo remote"),
            vec!["[[", "echo"]
        );
        assert_eq!(
            programs("if [[ -n $a && ( $b == x || $c < y ) ]]; then ssh h; fi"),
            vec!["[[", "ssh"]
        );
        assert_eq!(
            programs("[[ -f $(which ssh) ]] && ls"),
            vec!["which", "[[", "ls"]
        );
    }

    #[test]
    fn case_patterns_are_not_commands() {
        let src = "case \"$1\" in\n  ssh|scp) echo remote ;;\n  (git) git fetch ;;\n  *) ls ;;\nesac\npwd";
        assert_eq!(programs(src), vec!["echo", "git", "ls", "pwd"]);
        assert_eq!(programs("case x in ssh) ssh h;; esac"), vec!["ssh"]);
    }

    #[test]
    fn function_names_array_assignments_and_extglobs() {
        assert_eq!(programs("ssh() { echo fake; }; ssh"), vec!["echo", "ssh"]);
        assert_eq!(programs("function ssh { echo x; }"), vec!["echo"]);
        assert_eq!(
            programs("echo $(function ssh() { ls; }; pwd)"),
            vec!["ls", "pwd", "echo"]
        );
        assert_eq!(programs("hosts=(ssh scp) ls"), vec!["ls"]);
        assert_eq!(programs("ls !(ssh|scp)"), vec!["ls"]);
    }

    #[test]
    fn assignments_and_spans() {
        let src = "GIT_SSH_COMMAND='ssh -v' git push";
        let s = &parse(src).unwrap()[0];
        assert_eq!(s.words[0].assign, Some("GIT_SSH_COMMAND=".len()));
        assert_eq!(s.words[0].value, "GIT_SSH_COMMAND=ssh -v");
        assert_eq!(s.words[1].assign, None);
        let (a, b) = s.words[2].span.unwrap();
        assert_eq!(&src[a..b], "push");
        // inside $( … ) the spans are in the command
        let src = "echo \"$(hc exec --on m -- ls)\"";
        let inner = &parse(src).unwrap()[0];
        let (a, b) = inner.words[1].span.unwrap();
        assert_eq!(&src[a..b], "exec");
        // inside backquotes they are not
        assert_eq!(parse("echo `hc exec`").unwrap()[0].words[1].span, None);
        assert_eq!(assignment("\"A=b\""), None);
        assert_eq!(assignment("A+=b"), Some(3));
        assert_eq!(assignment("9A=b"), None);
    }

    #[test]
    fn unterminated_text_cannot_be_followed() {
        for src in [
            "echo 'x",
            "echo \"x",
            "echo $(ls",
            "echo `ls",
            "echo ${x",
            "((1",
        ] {
            assert_eq!(parse(src), None, "{src}");
        }
        let deep = format!(
            "{}ls{}",
            "$(".repeat(DEPTH_MAX + 2),
            ")".repeat(DEPTH_MAX + 2)
        );
        assert_eq!(parse(&deep), None);
    }

    #[test]
    fn never_panics_on_random_text() {
        let alphabet: Vec<char> = "ab $'\"`\\()<>|&;#{}=\n\t-0123ssh日本EOF".chars().collect();
        let mut seed = 0x2545_f491_4f6c_dd1du64;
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
