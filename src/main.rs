// SPDX-License-Identifier: GPL-3.0-or-later
//! test/[ — CLI driver for the test.c port. `argv[0]` decides the
//! bracket form (basename "["), matching the reference binaries.

#![forbid(unsafe_code)]

use sigmaos_test::{run, TEST_FAILURE};
use std::env;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::process::ExitCode;

fn usage_full() -> &'static [u8] {
    br#"Usage: test EXPRESSION
  or:  test
  or:  [ EXPRESSION ]
  or:  [ ]
  or:  [ OPTION
Exit with the status determined by EXPRESSION.

      --help        display this help and exit
      --version     output version information and exit

An omitted EXPRESSION defaults to false.  Otherwise,
EXPRESSION is true or false and sets exit status.  It is one of:

  ( EXPRESSION )               EXPRESSION is true
  ! EXPRESSION                 EXPRESSION is false
  EXPRESSION1 -a EXPRESSION2   both EXPRESSION1 and EXPRESSION2 are true
  EXPRESSION1 -o EXPRESSION2   either EXPRESSION1 or EXPRESSION2 is true

  -n STRING            the length of STRING is nonzero
  STRING               equivalent to -n STRING
  -z STRING            the length of STRING is zero
  STRING1 = STRING2    the strings are equal
  STRING1 != STRING2   the strings are not equal

  INTEGER1 -eq INTEGER2   INTEGER1 is equal to INTEGER2
  INTEGER1 -ge INTEGER2   INTEGER1 is greater than or equal to INTEGER2
  INTEGER1 -gt INTEGER2   INTEGER1 is greater than INTEGER2
  INTEGER1 -le INTEGER2   INTEGER1 is less than or equal to INTEGER2
  INTEGER1 -lt INTEGER2   INTEGER1 is less than INTEGER2
  INTEGER1 -ne INTEGER2   INTEGER1 is not equal to INTEGER2

  FILE1 -ef FILE2   FILE1 and FILE2 have the same device and inode numbers
  FILE1 -nt FILE2   FILE1 is newer (modification date) than FILE2
  FILE1 -ot FILE2   FILE1 is older than FILE2

  -b FILE     FILE exists and is block special
  -c FILE     FILE exists and is character special
  -d FILE     FILE exists and is a directory
  -e FILE     FILE exists
  -f FILE     FILE exists and is a regular file
  -g FILE     FILE exists and is set-group-ID
  -G FILE     FILE exists and is owned by the effective group ID
  -h FILE     FILE exists and is a symbolic link (same as -L)
  -k FILE     FILE exists and has its sticky bit set
  -L FILE     FILE exists and is a symbolic link (same as -h)
  -N FILE     FILE exists and has been modified since it was last read
  -O FILE     FILE exists and is owned by the effective user ID
  -p FILE     FILE exists and is a named pipe
  -r FILE     FILE exists and the user has read access
  -s FILE     FILE exists and has a size greater than zero
  -S FILE     FILE exists and is a socket
  -t FD       file descriptor FD is opened on a terminal
  -u FILE     FILE exists and its set-user-ID bit is set
  -w FILE     FILE exists and the user has write access
  -x FILE     FILE exists and the user has execute (or search) access

Except for -h and -L, all FILE-related tests dereference symbolic links.
Beware that parentheses need to be escaped (e.g., by backslashes) for shells.
INTEGER may also be -l STRING, which evaluates to the length of STRING.

NOTE: Binary -a and -o are inherently ambiguous.  Use 'test EXPR1 && test
EXPR2' or 'test EXPR1 || test EXPR2' instead.

NOTE: [ honors the --help and --version options, but test does not.
test treats each of those as it treats any other nonempty STRING.

NOTE: your shell may have its own version of test and/or [, which usually supersedes
the version described here.  Please refer to your shell's documentation
for details about the options it supports.

GNU coreutils online help: <https://www.gnu.org/software/coreutils/>
Full documentation <https://www.gnu.org/software/coreutils/test>
or available locally via: info '(coreutils) test invocation'
"#
}

fn version_text() -> &'static [u8] {
    b"[ (SigmaOS) 9.4\n\
Copyright (C) 2023 Free Software Foundation, Inc.\n\
License GPLv3+: GNU GPL version 3 or later <https://gnu.org/licenses/gpl.html>.\n\
This is free software: you are free to change and redistribute it.\n\
There is NO WARRANTY, to the extent permitted by law.\n\
\n\
Written by Kevin Braunsdorf and Matthew Bradburn.\n"
}

fn is_bracket(argv0: &[u8]) -> bool {
    // basename(argv[0]) == "[" — the reference ships test and [ as
    // two builds of the same source; we dispatch on the invoked name.
    let base = argv0.rsplit(|&b| b == b'/').next().unwrap_or(argv0);
    base == b"["
}

fn main() -> ExitCode {
    let args_os: Vec<std::ffi::OsString> = env::args_os().collect();
    let mut argv: Vec<Vec<u8>> = args_os.iter().map(|s| s.as_bytes().to_vec()).collect();
    if argv.is_empty() {
        argv.push(b"test".to_vec());
    }
    let bracket = is_bracket(&argv[0]);

    // ---- bracket-mode pre-processing (test.c main, LBRACKET) ----
    if bracket {
        let margc = argv.len();
        // --help/--version only when invoked as "[" with a single arg
        // and no trailing "]".
        if margc == 2 {
            if argv[1] == b"--help" {
                let _ = io::stdout().write_all(usage_full());
                return ExitCode::SUCCESS;
            }
            if argv[1] == b"--version" {
                let _ = io::stdout().write_all(version_text());
                return ExitCode::SUCCESS;
            }
        }
        if margc < 2 || argv[margc - 1] != b"]" {
            // test_syntax_error("missing %s", quote("]"))
            let mut m = b"missing ".to_vec();
            // locale-style quoted "]"
            m.extend_from_slice(&sigmaos_test::quote_locale(b"]"));
            let mut e = io::stderr().lock();
            let _ = e.write_all(&argv[0]);
            let _ = e.write_all(b": ");
            let _ = e.write_all(&m);
            let _ = e.write_all(b"\n");
            return ExitCode::from(TEST_FAILURE as u8);
        }
        // Keep the stripped "]" in argv: C's argv[pos] reads past
        // argc still see it (term()'s paren check relies on this).
    }

    let argc = if bracket { argv.len() - 1 } else { argv.len() };
    match run(&argv, argc) {
        Ok(code) => ExitCode::from(code as u8),
        Err(msg) => {
            let mut e = io::stderr().lock();
            let _ = e.write_all(&argv[0]);
            let _ = e.write_all(b": ");
            let _ = e.write_all(&msg);
            let _ = e.write_all(b"\n");
            ExitCode::from(TEST_FAILURE as u8)
        }
    }
}
