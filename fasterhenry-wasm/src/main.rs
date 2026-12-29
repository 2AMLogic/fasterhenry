//! Stdin → stdout JSON entry point for the `wasm32-wasip1` Web Worker solver.

#![forbid(unsafe_code)]

use std::io::{Read, Write};

fn main() {
    let mut input = String::new();
    let output = match std::io::stdin().read_to_string(&mut input) {
        Ok(_) => fasterhenry_wasm::solve_json_str(&input),
        Err(err) => format!(
            "{{\"status\":\"error\",\"error\":\"failed reading stdin: {}\"}}",
            err
        ),
    };
    let _ = std::io::stdout().write_all(output.as_bytes());
    let _ = std::io::stdout().flush();
}
