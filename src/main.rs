#![forbid(unsafe_code)]
use sigmaos_test::eval;
use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    // [ requires trailing ]
    let mut tokens = args;
    if tokens.last().map(|s| s.as_str()) == Some("]") {
        tokens.pop();
    }
    if tokens.iter().any(|a| a == "--help") {
        println!("Usage: test EXPRESSION\n  or:  test\n  or:  [ EXPRESSION ]\n\nEvaluate EXPRESSION as a condition. Exit 0 if true, 1 if false.");
        return ExitCode::SUCCESS;
    }
    if tokens.is_empty() {
        return ExitCode::from(1);
    }
    if eval(&tokens) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
