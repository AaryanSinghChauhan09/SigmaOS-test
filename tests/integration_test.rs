use pretty_assertions::assert_eq;
use sigmaos_test::eval;

fn t(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn string_nonempty() {
    assert!(eval(&t(&["hello"])));
    assert!(!eval(&t(&[""])));
}

#[test]
fn string_eq() {
    assert!(eval(&t(&["a", "=", "a"])));
    assert!(!eval(&t(&["a", "=", "b"])));
    assert!(eval(&t(&["a", "!=", "b"])));
}

#[test]
fn numeric() {
    assert!(eval(&t(&["3", "-gt", "2"])));
    assert!(!eval(&t(&["2", "-ge", "3"])));
    assert!(eval(&t(&["5", "-eq", "5"])));
}

#[test]
fn unary() {
    assert!(eval(&t(&["-n", "x"])));
    assert!(eval(&t(&["-z", ""])));
    assert!(!eval(&t(&["-e", "/nonexistent-sigtest-xyz"])));
    assert!(eval(&t(&["-d", "/tmp"])));
}

#[test]
fn logic() {
    assert!(eval(&t(&["1", "-eq", "1", "-a", "2", "-eq", "2"])));
    assert!(!eval(&t(&["1", "-eq", "2", "-o", "2", "-eq", "3"])));
    assert!(eval(&t(&["!", "1", "-eq", "2"])));
}
