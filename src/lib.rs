// SPDX-License-Identifier: GPL-3.0-or-later
//! Faithful port of GNU coreutils `test`/`[` (src/test.c): the Korn
//! posixtest windowing grammar, find_int/strintcmp integer comparison,
//! stat/euidaccess file tests, and test-vs-bracket argv[0] dispatch.

#![deny(unsafe_code)]
#![warn(missing_docs)]

pub mod ffi;

use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::sync::OnceLock;

// ------------------------------------------------------------------
// Locale detection (gnulib gettext_quote / MB_CUR_MAX)
// ------------------------------------------------------------------

/// Whether the locale codeset is UTF-8 (single-byte locales get ''
/// quotes and per-byte isprint checks, like MB_CUR_MAX == 1).
#[allow(unsafe_code)]
pub fn is_utf8_locale() -> bool {
    static UTF8: OnceLock<bool> = OnceLock::new();
    *UTF8.get_or_init(|| {
        // SAFETY: one-time locale probe at first use.
        unsafe {
            libc::setlocale(libc::LC_ALL, b"\0".as_ptr() as *const libc::c_char);
            let cs = libc::nl_langinfo(libc::CODESET);
            if cs.is_null() {
                return false;
            }
            let v = std::ffi::CStr::from_ptr(cs).to_string_lossy();
            let u = v.to_ascii_uppercase();
            u.contains("UTF-8") || u.contains("UTF8")
        }
    })
}

fn unibyte_locale() -> bool {
    !is_utf8_locale()
}
// quotearg: faithful port of quotearg_buffer_restyled for the styles
// pathchk needs (shell_escape+colon, shell_escape_always, locale).
// ------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum QStyle {
    /// Resolved shell_always_quoting_style (all shell styles resolve
    /// to this inside quotearg_buffer_restyled).
    ShellAlways,
    /// c_quoting_style (single-quote restyle).
    CQuote,
    /// locale_quoting_style.
    Locale,
}

struct QState {
    out: Vec<u8>,
    elide: bool,
    style: QStyle,
    escaping: bool,
    pending_shell_escape_end: bool,
    encountered_single_quote: bool,
    all_compat: bool,
    unibyte: bool,
    qtt_colon: bool,
}

impl QState {
    #[inline]
    fn store(&mut self, c: u8) {
        self.out.push(c);
    }

    /// START_ESC — Err means C `goto force_outer_quoting_style`.
    fn start_esc(&mut self) -> Result<(), ()> {
        if self.elide {
            return Err(());
        }
        self.escaping = true;
        if self.style == QStyle::ShellAlways && !self.pending_shell_escape_end {
            self.store(b'\'');
            self.store(b'$');
            self.store(b'\'');
            self.pending_shell_escape_end = true;
        }
        self.store(b'\\');
        Ok(())
    }

    /// END_ESC — runs before every store_c.
    fn end_esc(&mut self) {
        if self.pending_shell_escape_end && !self.escaping {
            self.store(b'\'');
            self.store(b'\'');
            self.pending_shell_escape_end = false;
        }
    }
}

/// UTF-8 quote marks for locale_quoting_style (gettext_quote fallback).
fn locale_quotes() -> (&'static [u8], &'static [u8]) {
    if is_utf8_locale() {
        ("\u{2018}".as_bytes(), "\u{2019}".as_bytes())
    } else {
        (b"'", b"'")
    }
}

/// scan one char / multibyte sequence: (length, printable)
fn scan_mb(arg: &[u8], i: usize, unibyte: bool) -> (usize, bool) {
    if unibyte {
        let c = arg[i];
        return (1, (0x20..=0x7e).contains(&c));
    }
    let rest = &arg[i..];
    match std::str::from_utf8(rest) {
        Ok(s) => {
            let ch = s.chars().next().unwrap();
            (ch.len_utf8(), is_c32print(ch))
        }
        Err(e) => {
            let v = e.valid_up_to();
            if v > 0 {
                let ch = std::str::from_utf8(&rest[..v])
                    .unwrap()
                    .chars()
                    .next()
                    .unwrap();
                (ch.len_utf8(), is_c32print(ch))
            } else {
                (1, false)
            }
        }
    }
}

/// Approximation of gnulib c32isprint.
fn is_c32print(ch: char) -> bool {
    !ch.is_control()
}

/// Result of one quotearg_buffer_restyled pass: output bytes plus the
/// state variables that persist across C's `goto process_input`
/// re-run (pending_shell_escape_end, encountered_single_quote,
/// all_c_and_shell_quote_compat are declared before the label in
/// coreutils 9.4's quotearg.c and therefore carry over).
#[derive(Default)]
pub struct QResult {
    out: Vec<u8>,
    pending_end: bool,
    all_compat: bool,
    encountered_sq: bool,
}

/// One pass of quotearg_buffer_restyled.
/// `pending0` seeds pending_shell_escape_end (nonzero only on the
/// C-faithful re-run after the single-quote scan pass).
/// Err(()) == C `goto force_outer_quoting_style`.
fn quotearg_pass(
    arg: &[u8],
    elide: bool,
    style: QStyle,
    qtt_colon: bool,
    pending0: bool,
) -> Result<QResult, ()> {
    let n = arg.len();
    let (left_quote, right_quote) = if style == QStyle::Locale {
        locale_quotes()
    } else {
        (&b"'"[..], &b"'"[..])
    };
    // quote_string: c/shell styles use "'" (shell) or "\"" (c);
    // locale uses right_quote.
    let quote_string: &[u8] = match style {
        QStyle::CQuote => b"\"",
        QStyle::Locale => right_quote,
        _ => b"'",
    };
    // is_shell: C `quoting_style == shell_always_quoting_style` after
    // style resolution — true for both ShellAlways and CQuote? No:
    // CQuote is the literal c_quoting_style, not shell_always.
    let is_shell = style == QStyle::ShellAlways;

    let mut q = QState {
        out: Vec::new(),
        elide,
        style,
        escaping: false,
        pending_shell_escape_end: pending0,
        encountered_single_quote: false,
        all_compat: true,
        unibyte: unibyte_locale(),
        qtt_colon,
    };

    // ---- style-resolution switch ----
    match style {
        QStyle::CQuote => {
            if !elide {
                q.store(b'"');
            }
        }
        QStyle::Locale => {
            if !elide {
                for &b in left_quote {
                    q.store(b);
                }
            }
        }
        QStyle::ShellAlways => {
            if !elide {
                q.store(b'\'');
            }
        }
    }

    let mut i = 0usize;
    while i < n {
        q.escaping = false;
        let mut is_right_quote = false;
        // backslash_escapes && style != shell_always && quote_string_len
        // && memeq(arg+i, quote_string)
        if style != QStyle::ShellAlways
            && !quote_string.is_empty()
            && arg[i..].starts_with(quote_string)
        {
            if elide {
                return Err(());
            }
            is_right_quote = true;
        }

        let c = arg[i];
        let mut compat = false;
        let mut esc: Option<u8> = None;
        let mut mb: Option<(usize, bool)> = None;
        let mut pre: Option<&'static [u8]> = None;

        match c {
            0 => {
                q.start_esc()?;
                if style != QStyle::ShellAlways && i + 1 < n && arg[i + 1].is_ascii_digit() {
                    q.store(b'0');
                    q.store(b'0');
                }
                // c = '0' → store_c stores '0' after the escape prefix
                q.end_esc();
                q.store(b'0');
                if !compat {
                    q.all_compat = false;
                }
                i += 1;
                continue;
            }
            b'?' => {
                // trigraph split only for c_quoting_style with
                // QA_SPLIT_TRIGRAPHS — never set for our callers.
                if is_shell && elide {
                    return Err(());
                }
            }
            0x07 => esc = Some(b'a'),
            0x08 => esc = Some(b'b'),
            0x0c => esc = Some(b'f'),
            b'\n' => {
                if is_shell && elide {
                    return Err(());
                }
                esc = Some(b'n');
            }
            b'\r' => {
                if is_shell && elide {
                    return Err(());
                }
                esc = Some(b'r');
            }
            b'\t' => {
                if is_shell && elide {
                    return Err(());
                }
                esc = Some(b't');
            }
            0x0b => esc = Some(b'v'),
            b'\\' => {
                if is_shell {
                    if elide {
                        return Err(());
                    }
                    // goto store_c: raw backslash
                } else {
                    esc = Some(b'\\');
                }
            }
            b'{' | b'}' => {
                if n == 1 {
                    // isolated → falls into #/~ group → i==0 →
                    // space/special group
                    compat = true;
                    if is_shell && elide {
                        return Err(());
                    }
                }
            }
            b'#' | b'~' => {
                if i == 0 {
                    compat = true;
                    if is_shell && elide {
                        return Err(());
                    }
                }
            }
            b' ' => {
                compat = true;
                if is_shell && elide {
                    return Err(());
                }
            }
            b'!' | b'"' | b'$' | b'&' | b'(' | b')' | b'*' | b';' | b'<' | b'=' | b'>' | b'['
            | b'^' | b'`' | b'|' => {
                if is_shell && elide {
                    return Err(());
                }
            }
            b'\'' => {
                q.encountered_single_quote = true;
                compat = true;
                if is_shell {
                    if elide {
                        return Err(());
                    }
                    pre = Some(b"'\\'");
                    q.pending_shell_escape_end = false;
                }
            }
            b'%'
            | b'+'
            | b','
            | b'-'
            | b'.'
            | b'/'
            | b'0'..=b'9'
            | b'A'..=b'Z'
            | b']'
            | b'_'
            | b'a'..=b'z'
            | b':' => {
                compat = true;
            }
            _ => {
                mb = Some(scan_mb(arg, i, q.unibyte));
            }
        }

        if let Some((m, printable)) = mb {
            compat = printable;
            if 1 < m || (!printable) {
                // multibyte sequence or unprintable unibyte char
                let ilim = i + m;
                let mut j = i;
                let mut cc = arg[j];
                loop {
                    if !printable {
                        q.start_esc()?;
                        q.store(b'0' + (cc >> 6));
                        q.store(b'0' + ((cc >> 3) & 7));
                        cc = b'0' + (cc & 7);
                    } else if is_right_quote {
                        q.store(b'\\');
                        is_right_quote = false;
                    }
                    if ilim <= j + 1 {
                        break;
                    }
                    q.end_esc();
                    q.store(cc);
                    j += 1;
                    cc = arg[j];
                }
                q.end_esc();
                q.store(cc);
                if !compat {
                    q.all_compat = false;
                }
                i = j + 1;
                continue;
            }
        }

        // quote_these_too escape: consulted when
        // ((backslash_escapes && style != shell_always) || elide)
        // && quote_these_too && bit(c).  backslash_escapes and
        // quote_string_len are always true for our styles; only ':'
        // is ever flagged.
        if !is_right_quote && (!is_shell || elide) && q.qtt_colon && c == b':' {
            q.start_esc()?;
            q.end_esc();
            q.store(b':');
            if !compat {
                q.all_compat = false;
            }
            i += 1;
            continue;
        }

        if let Some(p) = pre {
            for &b in p {
                q.store(b);
            }
        }
        if esc.is_some() {
            q.start_esc()?;
        }
        q.end_esc();
        q.store(esc.unwrap_or(c));
        if !compat {
            q.all_compat = false;
        }
        i += 1;
    }

    if q.out.is_empty() && is_shell && elide {
        return Err(());
    }

    // closing quote_string
    if !elide {
        for &b in quote_string {
            q.store(b);
        }
    }
    Ok(QResult {
        out: q.out,
        pending_end: q.pending_shell_escape_end,
        all_compat: q.all_compat,
        encountered_sq: q.encountered_single_quote,
    })
}

/// Non-elide shell_always pass with the C-faithful single-quote
/// handling: a scan pass detects whether every character is compatible
/// with both C and shell quoting; if so the result is restyled to
/// c_quoting_style, otherwise the pass re-runs with
/// pending_shell_escape_end carried over from the scan.
fn quotearg_shell_full(arg: &[u8], qtt_colon: bool) -> Vec<u8> {
    let r = quotearg_pass(arg, false, QStyle::ShellAlways, qtt_colon, false).unwrap_or_default();
    if !r.encountered_sq {
        return r.out;
    }
    if r.all_compat {
        return quotearg_pass(arg, false, QStyle::CQuote, qtt_colon, false)
            .map(|x| x.out)
            .unwrap_or_default();
    }
    quotearg_pass(arg, false, QStyle::ShellAlways, qtt_colon, r.pending_end)
        .map(|x| x.out)
        .unwrap_or_default()
}

/// quotef(): shell-escape quoting with ':' in quote_these_too.
/// Used for file-name diagnostics (coreutils quotef).
pub fn quotef(name: &[u8]) -> Vec<u8> {
    match quotearg_pass(name, true, QStyle::ShellAlways, true, false) {
        Ok(v) => v.out,
        Err(()) => quotearg_shell_full(name, false),
    }
}

/// quoteaf(): shell_escape_always_quoting_style — always '…' quoted,
/// restyled to "…" when a single quote is the only problem.
pub fn quoteaf(name: &[u8]) -> Vec<u8> {
    quotearg_shell_full(name, false)
}

/// quote(): locale_quoting_style — always quoted, C-style escapes.
pub fn quote_locale(name: &[u8]) -> Vec<u8> {
    quotearg_pass(name, false, QStyle::Locale, false, false)
        .map(|x| x.out)
        .unwrap_or_default()
}

// ------------------------------------------------------------------
// test.c eval engine — literal port. `argv` includes argv[0]; `pos`
// mirrors the C cursor. Errors are diagnostic message bytes (the
// caller prefixes "argv[0]: ").
// ------------------------------------------------------------------

/// Exit statuses (test.c: TEST_TRUE/TEST_FALSE/TEST_FAILURE).
pub const TEST_TRUE: i32 = 0;
/// Expression evaluated false.
pub const TEST_FALSE: i32 = 1;
/// Syntax error / I/O failure.
pub const TEST_FAILURE: i32 = 2;

type R = Result<bool, Vec<u8>>;

/// One evaluation context: full argv (incl. program name) + cursor.
pub struct Eval<'a> {
    /// Full argv including argv[0] AND any trailing "]" the caller
    /// stripped from `argc` — C keeps reading argv[pos] past argc.
    argv: &'a [Vec<u8>],
    /// Effective argc (argv.len() for test, argv.len()-1 for '[').
    argc: usize,
    pos: usize,
}

impl<'a> Eval<'a> {
    fn new(argv: &'a [Vec<u8>], argc: usize) -> Self {
        Eval { argv, argc, pos: 1 }
    }

    fn argc(&self) -> usize {
        self.argc
    }

    /// argv[i] or None past the end (C's argv[argc] == NULL).
    fn arg(&self, i: usize) -> Option<&'a [u8]> {
        self.argv.get(i).map(|v| v.as_slice())
    }

    fn streq(&self, i: usize, s: &[u8]) -> bool {
        self.arg(i) == Some(s)
    }

    /// C arg as a NUL-terminated view for quote/strlen purposes.
    fn cstr(&self, i: usize) -> &'a [u8] {
        self.arg(i).unwrap_or(b"")
    }

    /// advance(f): ++pos; if f && pos >= argc -> beyond().
    fn advance(&mut self, f: bool) -> R {
        self.pos += 1;
        if f && self.pos >= self.argc() {
            return Err(self.beyond());
        }
        Ok(true)
    }

    /// beyond(): "missing argument after %s" quoting the LAST arg.
    fn beyond(&self) -> Vec<u8> {
        let mut m = b"missing argument after ".to_vec();
        m.extend_from_slice(&quote_locale(self.cstr(self.argc() - 1)));
        m
    }

    // ---- find_int / strintcmp ----

    /// find_int(): validate "[blank]*[+-]?digit+blank*" and return the
    /// start offset of the numeric part (sign included for '-').
    fn find_int(&self, s: &[u8]) -> Result<usize, Vec<u8>> {
        let is_blank = |b: u8| b == b' ' || b == b'\t';
        let mut p = 0usize;
        while p < s.len() && is_blank(s[p]) {
            p += 1;
        }
        let number_start;
        if p < s.len() && s[p] == b'+' {
            p += 1;
            number_start = p;
        } else {
            number_start = p;
            if p < s.len() && s[p] == b'-' {
                p += 1;
            }
        }
        if p < s.len() && s[p].is_ascii_digit() {
            p += 1;
            while p < s.len() && s[p].is_ascii_digit() {
                p += 1;
            }
            while p < s.len() && is_blank(s[p]) {
                p += 1;
            }
            if p == s.len() {
                return Ok(number_start);
            }
        }
        let mut m = b"invalid integer ".to_vec();
        m.extend_from_slice(&quote_locale(s));
        Err(m)
    }

    // ---- file tests ----

    fn stat_path(&self, i: usize) -> Option<fs::Metadata> {
        fs::metadata(std::ffi::OsStr::from_bytes(self.cstr(i))).ok()
    }

    fn lstat_path(&self, i: usize) -> Option<fs::Metadata> {
        fs::symlink_metadata(std::ffi::OsStr::from_bytes(self.cstr(i))).ok()
    }

    /// get_mtime(): stat(2) following links -> (sec, nsec).
    fn get_mtime(&self, i: usize) -> Option<(i64, i64)> {
        let m = self.stat_path(i)?;
        Some((m.mtime(), m.mtime_nsec()))
    }

    fn timespec_cmp(a: (i64, i64), b: (i64, i64)) -> i32 {
        match a.0.cmp(&b.0).then(a.1.cmp(&b.1)) {
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Greater => 1,
        }
    }

    // ---- operators ----

    fn binop(&self, i: usize) -> bool {
        matches!(
            self.arg(i),
            Some(b"=")
                | Some(b"!=")
                | Some(b"==")
                | Some(b"-nt")
                | Some(b"-ot")
                | Some(b"-ef")
                | Some(b"-eq")
                | Some(b"-ne")
                | Some(b"-lt")
                | Some(b"-le")
                | Some(b"-gt")
                | Some(b"-ge")
        )
    }

    /// term() — leading '!'s, parens, dyadic, unary, or bare string.
    fn term(&mut self) -> R {
        let mut negated = false;
        while self.pos < self.argc() && self.streq(self.pos, b"!") {
            self.advance(true)?;
            negated = !negated;
        }
        if self.pos >= self.argc() {
            return Err(self.beyond());
        }

        let value = if self.streq(self.pos, b"(") {
            // paren-bracketed argument
            self.advance(true)?;
            let mut nargs = 1usize;
            while self.pos + nargs < self.argc() && !self.streq(self.pos + nargs, b")") {
                nargs += 1;
                if nargs == 4 {
                    nargs = self.argc() - self.pos;
                    break;
                }
            }
            let v = self.posixtest(nargs)?;
            if self.pos >= self.argv.len() {
                return Err(self.syntax_fmt0(b") expected"));
            }
            let cur = self.cstr(self.pos);
            if cur != b")" {
                // C: test_syntax_error("%s expected, found %s",
                //    quote_n(0,")"), quote_n(1,argv[pos]))
                let mut m2 = quote_locale(b")");
                m2.extend_from_slice(b" expected, found ");
                m2.extend_from_slice(&quote_locale(cur));
                return Err(m2);
            }
            self.advance(false)?;
            v
        } else if self.argc() - self.pos >= 4
            && self.streq(self.pos, b"-l")
            && self.binop_at(self.pos + 2)
        {
            self.binary_operator(true)?
        } else if self.argc() - self.pos >= 3 && self.binop_at(self.pos + 1) {
            self.binary_operator(false)?
        } else {
            let a = self.cstr(self.pos);
            let is_unary = a.len() == 2 && a[0] == b'-' && a[1] != 0;
            if is_unary {
                self.unary_operator()?
            } else {
                let v = !a.is_empty();
                self.advance(false)?;
                v
            }
        };
        Ok(negated ^ value)
    }

    fn syntax_fmt0(&self, _m: &[u8]) -> Vec<u8> {
        // "%s expected" with ")" quoted — used for missing close paren.
        let mut m = quote_locale(b")");
        m.extend_from_slice(b" expected");
        m
    }

    fn binop_at(&self, i: usize) -> bool {
        i < self.argc() && self.binop(i)
    }

    /// binary_operator(l_is_l): op = pos+1; operands argv[op-1],
    /// argv[op+1] (or argv[op+2] when the right side is '-l' str).
    fn binary_operator(&mut self, l_is_l: bool) -> R {
        if l_is_l {
            self.advance(false)?;
        }
        let op = self.pos + 1;

        let mut r_is_l = false;
        if op < self.argc().saturating_sub(2) && self.streq(op + 1, b"-l") {
            r_is_l = true;
            self.advance(false)?;
        }

        let oper = self.cstr(op);
        if oper.starts_with(b"-") {
            // integer comparisons: -eq -ne -lt -le -gt -ge (and -l forms)
            let o1 = oper.get(1).copied().unwrap_or(0);
            let o2 = oper.get(2).copied().unwrap_or(0);
            let is_int = ((o1 == b'l' || o1 == b'g') && (o2 == b'e' || o2 == b't'))
                || (o1 == b'e' && o2 == b'q')
                || (o1 == b'n' && o2 == b'e');
            if is_int && oper.get(3).is_none() {
                // l: l_is_l ? strlen(argv[op-1]) : find_int(argv[op-1])
                let lstr: Vec<u8> = if l_is_l {
                    self.cstr(op - 1).len().to_string().into_bytes()
                } else {
                    let st = self.find_int(self.cstr(op - 1))?;
                    self.cstr(op - 1)[st..].to_vec()
                };
                let rstr: Vec<u8> = if r_is_l {
                    self.cstr(op + 2).len().to_string().into_bytes()
                } else {
                    let st = self.find_int(self.cstr(op + 1))?;
                    self.cstr(op + 1)[st..].to_vec()
                };
                let cmp = strintcmp(&lstr, &rstr);
                let xe = o2 == b'e';
                self.pos += 3;
                return Ok(if o1 == b'l' {
                    cmp < if xe { 1 } else { 0 }
                } else if o1 == b'g' {
                    cmp > if xe { -1 } else { 0 }
                } else {
                    (cmp != 0) == xe
                });
            }
            match oper.get(1).copied().unwrap_or(0) {
                b'n' if oper.get(2) == Some(&b't') && oper.len() == 3 => {
                    // -nt: newer than
                    self.pos += 3;
                    if l_is_l || r_is_l {
                        return Err(b"-nt does not accept -l".to_vec());
                    }
                    let lt = self.get_mtime(op - 1);
                    let rt = self.get_mtime(op + 1);
                    return Ok(match (lt, rt) {
                        (Some(l), Some(r)) => Self::timespec_cmp(l, r) > 0,
                        (Some(_), None) => true,
                        _ => false,
                    });
                }
                b'e' if oper.get(2) == Some(&b'f') && oper.len() == 3 => {
                    // -ef: same dev+inode
                    self.pos += 3;
                    if l_is_l || r_is_l {
                        return Err(b"-ef does not accept -l".to_vec());
                    }
                    let a = self.stat_path(op - 1);
                    let b = self.stat_path(op + 1);
                    return Ok(match (a, b) {
                        (Some(ma), Some(mb)) => ma.dev() == mb.dev() && ma.ino() == mb.ino(),
                        _ => false,
                    });
                }
                b'o' if oper.get(2) == Some(&b't') && oper.len() == 3 => {
                    // -ot: older than
                    self.pos += 3;
                    if l_is_l || r_is_l {
                        return Err(b"-ot does not accept -l".to_vec());
                    }
                    let lt = self.get_mtime(op - 1);
                    let rt = self.get_mtime(op + 1);
                    return Ok(match (lt, rt) {
                        (Some(l), Some(r)) => Self::timespec_cmp(l, r) < 0,
                        (None, Some(_)) => true,
                        _ => false,
                    });
                }
                _ => {}
            }
            // "%s: unknown binary operator" with op quoted
            let mut m2 = quote_locale(oper);
            m2.extend_from_slice(b": unknown binary operator");
            return Err(m2);
        }

        if oper == b"=" || oper == b"==" {
            let v = self.cstr(self.pos) == self.cstr(self.pos + 2);
            self.pos += 3;
            return Ok(v);
        }
        if oper == b"!=" {
            let v = self.cstr(self.pos) != self.cstr(self.pos + 2);
            self.pos += 3;
            return Ok(v);
        }
        // C: affirm(false) — unreachable
        Err(b"internal error".to_vec())
    }

    /// unary_operator(): argv[pos] is "-X".
    fn unary_operator(&mut self) -> R {
        let op = self.cstr(self.pos);
        let flag = op.get(1).copied().unwrap_or(0);
        match flag {
            b'e' => {
                // exists (stat, follows links)
                self.unary_advance()?;
                Ok(self.stat_path(self.pos - 1).is_some())
            }
            b'r' => {
                self.unary_advance()?;
                Ok(self.euidaccess(self.pos - 1, libc::R_OK))
            }
            b'w' => {
                self.unary_advance()?;
                Ok(self.euidaccess(self.pos - 1, libc::W_OK))
            }
            b'x' => {
                self.unary_advance()?;
                Ok(self.euidaccess(self.pos - 1, libc::X_OK))
            }
            b'N' => {
                self.unary_advance()?;
                let Some(m) = self.stat_path(self.pos - 1) else {
                    return Ok(false);
                };
                Ok((m.mtime(), m.mtime_nsec()) > (m.atime(), m.atime_nsec()))
            }
            b'O' => {
                self.unary_advance()?;
                match self.stat_path(self.pos - 1) {
                    Some(m) => Ok(m.uid() == ffi::geteuid()),
                    None => Ok(false),
                }
            }
            b'G' => {
                self.unary_advance()?;
                match self.stat_path(self.pos - 1) {
                    Some(m) => Ok(m.gid() == ffi::getegid()),
                    None => Ok(false),
                }
            }
            b'f' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o170000 == 0o100000)
                    .unwrap_or(false))
            }
            b'd' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o170000 == 0o040000)
                    .unwrap_or(false))
            }
            b's' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.size() > 0)
                    .unwrap_or(false))
            }
            b'S' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o170000 == 0o140000)
                    .unwrap_or(false))
            }
            b'c' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o170000 == 0o020000)
                    .unwrap_or(false))
            }
            b'b' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o170000 == 0o060000)
                    .unwrap_or(false))
            }
            b'p' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o170000 == 0o010000)
                    .unwrap_or(false))
            }
            b'L' | b'h' => {
                self.unary_advance()?;
                Ok(self
                    .lstat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o170000 == 0o120000)
                    .unwrap_or(false))
            }
            b'u' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o4000 != 0)
                    .unwrap_or(false))
            }
            b'g' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o2000 != 0)
                    .unwrap_or(false))
            }
            b'k' => {
                self.unary_advance()?;
                Ok(self
                    .stat_path(self.pos - 1)
                    .map(|m| m.mode() & 0o1000 != 0)
                    .unwrap_or(false))
            }
            b't' => {
                self.unary_advance()?;
                let arg = self.cstr(self.pos - 1);
                let st = self.find_int(arg)?;
                // strtol(arg+st, 10): number_start is sign-or-digit.
                let s = &arg[st..];
                match strtol_i64(s) {
                    Some(fd) if (0..=i32::MAX as i64).contains(&fd) => Ok(ffi::isatty(fd as i32)),
                    _ => Ok(false),
                }
            }
            b'n' => {
                self.unary_advance()?;
                Ok(!self.cstr(self.pos - 1).is_empty())
            }
            b'z' => {
                self.unary_advance()?;
                Ok(self.cstr(self.pos - 1).is_empty())
            }
            _ => {
                let mut m = quote_locale(op);
                m.extend_from_slice(b": unary operator expected");
                Err(m)
            }
        }
    }

    fn unary_advance(&mut self) -> Result<(), Vec<u8>> {
        self.advance(true)?;
        self.pos += 1;
        Ok(())
    }

    fn euidaccess(&self, i: usize, mode: i32) -> bool {
        ffi::euidaccess(self.cstr(i), mode)
    }

    // ---- grammar levels ----

    /// and: term ('-a' and)*
    fn and(&mut self) -> R {
        let mut value = true;
        loop {
            value &= self.term()?;
            if !(self.pos < self.argc() && self.streq(self.pos, b"-a")) {
                return Ok(value);
            }
            self.advance(false)?;
        }
    }

    /// or: and ('-o' or)*
    fn or(&mut self) -> R {
        let mut value = false;
        loop {
            value |= self.and()?;
            if !(self.pos < self.argc() && self.streq(self.pos, b"-o")) {
                return Ok(value);
            }
            self.advance(false)?;
        }
    }

    /// expr: or — pos >= argc checked by caller path.
    fn expr(&mut self) -> R {
        if self.pos >= self.argc() {
            return Err(self.beyond());
        }
        self.or()
    }

    fn one_argument(&mut self) -> R {
        let v = !self.cstr(self.pos).is_empty();
        self.pos += 1;
        Ok(v)
    }

    fn two_arguments(&mut self) -> R {
        if self.streq(self.pos, b"!") {
            self.advance(false)?;
            Ok(!self.one_argument()?)
        } else {
            let a = self.cstr(self.pos);
            if a.len() == 2 && a[0] == b'-' && a[1] != 0 {
                self.unary_operator()
            } else {
                Err(self.beyond())
            }
        }
    }

    fn three_arguments(&mut self) -> R {
        if self.binop_at(self.pos + 1) {
            self.binary_operator(false)
        } else if self.streq(self.pos, b"!") {
            self.advance(true)?;
            Ok(!self.two_arguments()?)
        } else if self.streq(self.pos, b"(") && self.streq(self.pos + 2, b")") {
            self.advance(false)?;
            let v = self.one_argument()?;
            self.advance(false)?;
            Ok(v)
        } else if self.streq(self.pos + 1, b"-a") || self.streq(self.pos + 1, b"-o") {
            self.expr()
        } else {
            let mut m = quote_locale(self.cstr(self.pos + 1));
            m.extend_from_slice(b": binary operator expected");
            Err(m)
        }
    }

    /// posixtest(nargs): Korn windowing dispatch.
    fn posixtest(&mut self, nargs: usize) -> R {
        match nargs {
            1 => self.one_argument(),
            2 => self.two_arguments(),
            3 => self.three_arguments(),
            4 => {
                if self.streq(self.pos, b"!") {
                    self.advance(true)?;
                    Ok(!self.three_arguments()?)
                } else if self.streq(self.pos, b"(") && self.streq(self.pos + 3, b")") {
                    self.advance(false)?;
                    let v = self.two_arguments()?;
                    self.advance(false)?;
                    Ok(v)
                } else {
                    self.expr()
                }
            }
            _ => self.expr(),
        }
    }
}

/// strtol(s, 10) for the already-validated -t operand: returns Some(fd)
/// or None on ERANGE/underflow. Input is "[-]digits+ blanks*".
fn strtol_i64(s: &[u8]) -> Option<i64> {
    // strtol skips isspace (C locale: ' \t\n\v\f\r') itself.
    let mut i = 0usize;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'-' || s[i] == b'+') {
        neg = s[i] == b'-';
        i += 1;
    }
    let mut v: i128 = 0;
    let mut any = false;
    while i < s.len() && s[i].is_ascii_digit() {
        any = true;
        v = v * 10 + (s[i] - b'0') as i128;
        if v > i64::MAX as i128 + 1 {
            return None; // ERANGE
        }
        i += 1;
    }
    if !any {
        return None;
    }
    let r = if neg { -v } else { v };
    if r < i64::MIN as i128 || r > i64::MAX as i128 {
        return None;
    }
    Some(r as i64)
}

/// numcompare(a, b, CHAR_MAX+1, CHAR_MAX+1) — strintcmp: integer-string
/// comparison, '-' sign, leading zeros, magnitude by length then digits.
/// Operates on byte slices; end-of-slice acts as the C NUL.
pub fn strintcmp(a: &[u8], b: &[u8]) -> i32 {
    fn at(s: &[u8], i: usize) -> u8 {
        *s.get(i).unwrap_or(&0)
    }
    fn isdig(c: u8) -> bool {
        c.is_ascii_digit()
    }
    // cursor-based port of numcompare with decimal_point/thousands_sep
    // outside char range (both sentinels never match a byte).
    let (mut ai, mut bi) = (0usize, 0usize);
    let mut tmpa = at(a, ai);
    let mut tmpb = at(b, bi);

    if tmpa == b'-' {
        // skip '-' then '0's
        loop {
            ai += 1;
            tmpa = at(a, ai);
            if !(tmpa == b'0') {
                break;
            }
        }
        if tmpb != b'-' {
            if isdig(tmpa) {
                return -1;
            }
            while tmpb == b'0' {
                bi += 1;
                tmpb = at(b, bi);
            }
            return if isdig(tmpb) { -1 } else { 0 };
        }
        loop {
            bi += 1;
            tmpb = at(b, bi);
            if tmpb != b'0' {
                break;
            }
        }
        // both negative: compare magnitudes; result sign-flipped below.
        while tmpa == tmpb && isdig(tmpa) {
            ai += 1;
            tmpa = at(a, ai);
            bi += 1;
            tmpb = at(b, bi);
        }
        // decimal_point checks are dead (sentinel 256).
        let tmp = tmpb as i32 - tmpa as i32;
        let mut log_a = 0i32;
        while isdig(tmpa) {
            log_a += 1;
            ai += 1;
            tmpa = at(a, ai);
        }
        let mut log_b = 0i32;
        while isdig(tmpb) {
            log_b += 1;
            bi += 1;
            tmpb = at(b, bi);
        }
        if log_a != log_b {
            return if log_a < log_b { 1 } else { -1 };
        }
        if log_a == 0 {
            return 0;
        }
        tmp
    } else if tmpb == b'-' {
        loop {
            bi += 1;
            tmpb = at(b, bi);
            if tmpb != b'0' {
                break;
            }
        }
        // decimal_point skip dead.
        if isdig(tmpb) {
            return 1;
        }
        while tmpa == b'0' {
            ai += 1;
            tmpa = at(a, ai);
        }
        // decimal_point skip dead.
        if isdig(tmpa) {
            1
        } else {
            0
        }
    } else {
        while tmpa == b'0' {
            ai += 1;
            tmpa = at(a, ai);
        }
        while tmpb == b'0' {
            bi += 1;
            tmpb = at(b, bi);
        }
        while tmpa == tmpb && isdig(tmpa) {
            ai += 1;
            tmpa = at(a, ai);
            bi += 1;
            tmpb = at(b, bi);
        }
        // decimal_point checks dead.
        let tmp = tmpa as i32 - tmpb as i32;
        let mut log_a = 0i32;
        while isdig(tmpa) {
            log_a += 1;
            ai += 1;
            tmpa = at(a, ai);
        }
        let mut log_b = 0i32;
        while isdig(tmpb) {
            log_b += 1;
            bi += 1;
            tmpb = at(b, bi);
        }
        if log_a != log_b {
            return if log_a < log_b { -1 } else { 1 };
        }
        if log_a == 0 {
            return 0;
        }
        tmp
    }
}

/// Top-level entry mirroring test.c main() after bracket handling:
/// `args` is the full argv (incl. argv[0]); returns the exit status
/// or Err(diagnostic) which the caller prints as "argv0: msg".
pub fn run(argv: &[Vec<u8>], argc: usize) -> Result<i32, Vec<u8>> {
    // argv[0] is the program name; `argc` may be < argv.len() when
    // the bracket form stripped a trailing "]".
    let mut ev = Eval::new(argv, argc);
    if ev.pos >= argc {
        return Ok(TEST_FALSE);
    }
    let value = ev.posixtest(argc - 1)?;
    if ev.pos != argc {
        let mut m = b"extra argument ".to_vec();
        m.extend_from_slice(&quote_locale(ev.cstr(ev.pos)));
        return Err(m);
    }
    Ok(if value { TEST_TRUE } else { TEST_FALSE })
}
