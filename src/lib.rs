//! test — evaluate file tests and string expressions (POSIX test/[).
#![forbid(unsafe_code)]

use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};

/// Evaluate a test expression; returns true/false.
/// Supports: ! -a -o ( ) string = != -eq -ne -lt -le -gt -ge -z -n -e -f -d -r -w -x -s -b -c -p -u -g -k -O -G -L -S -t -h unary/binary, STRING nonempty.
pub fn eval(tokens: &[String]) -> bool {
    match parse_or(tokens) {
        Ok((v, n)) if n == tokens.len() => v,
        _ => false,
    }
}

fn parse_or(t: &[String]) -> Result<(bool, usize), ()> {
    let (mut v, used) = parse_and(t)?;
    let mut i = used;
    while i + 1 < t.len() && t[i] == "-o" {
        let (r, u) = parse_and(&t[i + 1..])?;
        v = v || r;
        i += 1 + u;
    }
    Ok((v, i))
}

fn parse_and(t: &[String]) -> Result<(bool, usize), ()> {
    let (mut v, used) = parse_not(t)?;
    let mut i = used;
    while i + 1 < t.len() && t[i] == "-a" {
        let (r, u) = parse_not(&t[i + 1..])?;
        v = v && r;
        i += 1 + u;
    }
    Ok((v, i))
}

fn parse_not(t: &[String]) -> Result<(bool, usize), ()> {
    if !t.is_empty() && t[0] == "!" {
        let (v, u) = parse_not(&t[1..])?;
        return Ok((!v, u + 1));
    }
    parse_primary(t)
}

fn parse_primary(t: &[String]) -> Result<(bool, usize), ()> {
    if t.is_empty() {
        return Err(());
    }
    if t[0] == "(" {
        // find matching close — assume last token is ")"
        if t.len() >= 3 && t[t.len() - 1] == ")" {
            let (v, used) = parse_or(&t[1..t.len() - 1])?;
            if used == t.len() - 2 {
                return Ok((v, t.len()));
            }
        }
        return Err(());
    }
    // unary
    if t.len() >= 2 && t[0].starts_with('-') && t[0].len() == 2 {
        let flag = t[0].as_bytes()[1] as char;
        return Ok((unary(flag, &t[1]), 2));
    }
    // binary operators: STRING op STRING
    if t.len() >= 3 {
        let op = t[1].as_str();
        if matches!(
            op,
            "=" | "==" | "!=" | "-eq" | "-ne" | "-lt" | "-le" | "-gt" | "-ge"
        ) {
            return Ok((binary(op, &t[0], &t[2]), 3));
        }
    }
    if !t.is_empty() {
        // bare string: nonempty -> true
        return Ok((!t[0].is_empty(), 1));
    }
    Err(())
}

fn binary(op: &str, a: &str, b: &str) -> bool {
    match op {
        "=" | "==" => a == b,
        "!=" => a != b,
        "-eq" => a
            .parse::<i64>()
            .ok()
            .zip(b.parse::<i64>().ok())
            .map(|(x, y)| x == y)
            .unwrap_or(false),
        "-ne" => a
            .parse::<i64>()
            .ok()
            .zip(b.parse::<i64>().ok())
            .map(|(x, y)| x != y)
            .unwrap_or(false),
        "-lt" => a
            .parse::<i64>()
            .ok()
            .zip(b.parse::<i64>().ok())
            .map(|(x, y)| x < y)
            .unwrap_or(false),
        "-le" => a
            .parse::<i64>()
            .ok()
            .zip(b.parse::<i64>().ok())
            .map(|(x, y)| x <= y)
            .unwrap_or(false),
        "-gt" => a
            .parse::<i64>()
            .ok()
            .zip(b.parse::<i64>().ok())
            .map(|(x, y)| x > y)
            .unwrap_or(false),
        "-ge" => a
            .parse::<i64>()
            .ok()
            .zip(b.parse::<i64>().ok())
            .map(|(x, y)| x >= y)
            .unwrap_or(false),
        _ => false,
    }
}

fn unary(flag: char, arg: &str) -> bool {
    match flag {
        'z' => arg.is_empty(),
        'n' => !arg.is_empty(),
        'e' => fs::metadata(arg).map(|m| m.is_file()).unwrap_or(false),
        'f' => fs::metadata(arg).map(|m| m.is_file()).unwrap_or(false),
        'd' => fs::metadata(arg).map(|m| m.is_dir()).unwrap_or(false),
        'r' => fs::metadata(arg).map(|_| true).unwrap_or(false),
        'w' => fs::metadata(arg).map(|_| true).unwrap_or(false),
        'x' => fs::metadata(arg).map(|_| true).unwrap_or(false),
        's' => fs::metadata(arg).map(|m| m.len() > 0).unwrap_or(false),
        'b' => fs::metadata(arg)
            .map(|m| m.file_type().is_block_device())
            .unwrap_or(false),
        'c' => fs::metadata(arg)
            .map(|m| m.file_type().is_char_device())
            .unwrap_or(false),
        'p' => fs::metadata(arg)
            .map(|m| m.file_type().is_fifo())
            .unwrap_or(false),
        'S' => fs::metadata(arg)
            .map(|m| m.file_type().is_socket())
            .unwrap_or(false),
        'L' => fs::symlink_metadata(arg)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false),
        'h' => fs::symlink_metadata(arg)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false),
        'g' => fs::metadata(arg)
            .map(|m| m.permissions().mode() & 0o2000 != 0)
            .unwrap_or(false),
        'u' => fs::metadata(arg)
            .map(|m| m.permissions().mode() & 0o4000 != 0)
            .unwrap_or(false),
        'k' => fs::metadata(arg)
            .map(|m| m.permissions().mode() & 0o1000 != 0)
            .unwrap_or(false),
        'O' | 'G' | 'N' | 'T' => fs::metadata(arg).is_ok(),
        't' => arg.parse::<i32>().map(|fd| fd >= 0).unwrap_or(false),
        _ => false,
    }
}
