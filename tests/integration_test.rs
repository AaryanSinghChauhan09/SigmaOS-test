use sigmaos_test::{run, TEST_FALSE, TEST_TRUE};

fn v(args: &[&str]) -> Vec<Vec<u8>> {
    let mut out = vec![b"test".to_vec()];
    out.extend(args.iter().map(|s| s.as_bytes().to_vec()));
    out
}

fn rc(args: &[&str]) -> i32 {
    run(&v(args), args.len() + 1).unwrap()
}

#[test]
fn bare_string() {
    assert_eq!(rc(&["hello"]), TEST_TRUE);
    assert_eq!(rc(&[""]), TEST_FALSE);
    assert_eq!(rc(&[]), TEST_FALSE);
}

#[test]
fn string_eq() {
    assert_eq!(rc(&["a", "=", "a"]), TEST_TRUE);
    assert_eq!(rc(&["a", "=", "b"]), TEST_FALSE);
    assert_eq!(rc(&["a", "!=", "b"]), TEST_TRUE);
    assert_eq!(rc(&["a", "==", "a"]), TEST_TRUE);
}

#[test]
fn integer_ops() {
    assert_eq!(rc(&["3", "-gt", "2"]), TEST_TRUE);
    assert_eq!(rc(&["2", "-ge", "3"]), TEST_FALSE);
    assert_eq!(rc(&["5", "-eq", "5"]), TEST_TRUE);
    assert_eq!(rc(&["007", "-eq", "7"]), TEST_TRUE);
    assert_eq!(rc(&["-5", "-lt", "-10"]), TEST_FALSE);
    assert_eq!(rc(&["-10", "-lt", "-5"]), TEST_TRUE);
    assert_eq!(rc(&["-0", "-eq", "0"]), TEST_TRUE);
    assert_eq!(rc(&["99999999999999999999", "-gt", "1"]), TEST_TRUE);
}

#[test]
fn minus_l() {
    assert_eq!(rc(&["-l", "abc", "-eq", "3"]), TEST_TRUE);
    assert_eq!(rc(&["4", "-eq", "-l", "abcd"]), TEST_TRUE);
    assert_eq!(rc(&["3", "-eq", "-l", "abcd"]), TEST_FALSE);
    assert_eq!(rc(&["-l", "a", "-eq", "-l", "b"]), TEST_TRUE);
    assert_eq!(rc(&["-l", "", "-eq", "0"]), TEST_TRUE);
}

#[test]
fn unary_ops() {
    assert_eq!(rc(&["-n", "x"]), TEST_TRUE);
    assert_eq!(rc(&["-z", ""]), TEST_TRUE);
    assert_eq!(rc(&["-e", "/nonexistent-sigtest-xyz"]), TEST_FALSE);
    assert_eq!(rc(&["-d", "/tmp"]), TEST_TRUE);
    assert_eq!(rc(&["-f", "/etc/hostname"]), TEST_TRUE);
    assert_eq!(rc(&["-h", "/etc/hostname"]), TEST_FALSE);
    assert_eq!(rc(&["-t", "0"]), TEST_FALSE); // not a tty under test
}

#[test]
fn logic_ops() {
    assert_eq!(rc(&["1", "-eq", "1", "-a", "2", "-eq", "2"]), TEST_TRUE);
    assert_eq!(rc(&["1", "-eq", "2", "-o", "2", "-eq", "3"]), TEST_FALSE);
    assert_eq!(rc(&["!", "1", "-eq", "2"]), TEST_TRUE);
    assert_eq!(rc(&["!", "!", "x"]), TEST_TRUE);
}

#[test]
fn parens() {
    assert_eq!(rc(&["(", "a", "=", "a", ")"]), TEST_TRUE);
    assert_eq!(rc(&["(", "a", "=", "b", ")", "-o", "x"]), TEST_TRUE);
    assert_eq!(
        rc(&["(", "a", "=", "a", ")", "-a", "(", "b", "!=", "c", ")"]),
        TEST_TRUE
    );
}

#[test]
fn errors() {
    // invalid integer
    assert!(run(&v(&["a", "-eq", "1"]), 4).is_err());
    // "-eq" alone is a nonempty string -> true, not an error
    assert_eq!(rc(&["-eq"]), TEST_TRUE);
    // extra argument
    assert!(run(&v(&["a", "-o", "b", "c"]), 5).is_err());
    // missing close paren
    assert!(run(&v(&["(", "a"]), 3).is_err());
    // unknown unary
    assert!(run(&v(&["-Q", "x"]), 3).is_err());
}

#[test]
fn bracket_argv_keeps_stripped_rbracket() {
    // "[ a -o ( 1 ]" — the stripped ']' remains visible to argv[pos]
    // reads past argc, yielding "')' expected, found ']'".
    let mut av: Vec<Vec<u8>> = vec![b"[".to_vec()];
    for a in ["a", "-o", "(", "1", "]"] {
        av.push(a.as_bytes().to_vec());
    }
    let err = run(&av, av.len() - 1).unwrap_err();
    let msg = String::from_utf8_lossy(&err);
    assert!(msg.contains("expected, found"), "got: {msg}");
}
