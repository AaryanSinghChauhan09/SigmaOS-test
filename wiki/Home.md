# SigmaOS-test

`SigmaOS-test` is a byte-faithful Rust port of the `test(1)`/`[(1)`
conditional-expression evaluator from GNU coreutils: it evaluates
EXPRESSION as a condition and exits 0 when true, 1 when false, and 2
on syntax or I/O errors.

## What it does

`test EXPRESSION`, `[ EXPRESSION ]`, or `[ ]` writes nothing; the exit
status carries the result.

Supported surface:

- **Grammar** — the Korn `posixtest` windowing parser: `!`, `-a`, `-o`,
  `( )` with the reference's argument-count dispatch and its exact
  error diagnostics (`missing argument after`, `extra argument`,
  `binary operator expected`, `')' expected, found …`).
- **Strings** — bare STRING (nonempty → true), `-n`/`-z`, `=`/`==`/`!=`.
- **Integers** — `-eq -ne -lt -le -gt -ge` via gnulib `find_int`
  validation and `numcompare`/`strintcmp` (sign, leading zeros,
  arbitrary precision — no overflow), plus `-l STRING` length operands
  on either side.
- **Files** — `-e -f -d -r -w -x -s -S -c -b -p -h -L -u -g -k -O -G
  -N -t` using `stat`/`lstat`, `euidaccess`, `isatty`, and atime/mtime
  comparison; all file tests except `-h`/`-L` dereference symlinks.
- **`-nt`/`-ot`/`-ef`** — mtime and dev+inode comparisons.
- **Bracket form** — invoked as `[`, requires a trailing `]`, honors
  `--help`/`--version` only as a sole argument, and keeps the stripped
  `]` visible to past-`argc` argv reads exactly like the C original.
  `test` treats `--help`/`--version` as ordinary nonempty strings.
- **Diagnostics** — locale-style quoting (`‘…’` in UTF-8 locales),
  `argv[0]`-prefixed messages, exit status 2 on errors.

## Fidelity

Differential contract: exit statuses, stdout, and stderr are
byte-identical to GNU `test`/`[` 9.4 for the supported surface.
Verified against the system tools across the full grammar plus 7000
randomized expressions (0 diffs).

## Development

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

`src/lib.rs` is the evaluator (`Eval`, `posixtest`, `strintcmp`,
quotearg diagnostics); `src/ffi.rs` isolates the libc calls
(`euidaccess`, `geteuid`/`getegid`, `isatty`); `src/main.rs` is the
CLI with bracket-mode argv[0] dispatch.
