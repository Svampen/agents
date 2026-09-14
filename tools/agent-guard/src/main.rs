//! Thin binary wrapper: read the role from argv, the tool call from
//! stdin, print a deny decision (or nothing) to stdout, always exit 0
//! — a nonzero exit is silently lost when PowerShell runs the hook.

use std::collections::HashMap;
use std::io::Read;

fn main() {
    let role = std::env::args().nth(1).unwrap_or_default();
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let env: HashMap<String, String> = std::env::vars().collect();

    let out = agent_guard::run(&input, &role, &env);
    if !out.is_empty() {
        println!("{out}");
    }
    std::process::exit(0);
}
