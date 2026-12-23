//! Makes the gateway's table of countries from DB-IP Country Lite, once a month:
//! gzip -dc dbip-country-lite-2026-12.csv.gz \
//!   | cargo run --release --example countries -- "DB-IP Country Lite 2026-12" > countries.txt

use std::io::{BufWriter, stdin, stdout};

fn main() {
    let source = std::env::args()
        .nth(1)
        .expect("needed: the name of the edition");
    match kai_gateway::countries::convert(stdin().lock(), &source, BufWriter::new(stdout().lock()))
    {
        Ok(n) => eprintln!("{n} ranges"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
