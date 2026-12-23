//! Makes the gateway's table of regions from DB-IP City Lite, once a month:
//! gzip -dc dbip-city-lite-2026-12.csv.gz \
//!   | cargo run --release --example regions -- "DB-IP City Lite 2026-12" local-networks.txt > regions.txt

use std::io::{BufWriter, stdin, stdout};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(source), Some(local)) = (args.next(), args.next()) else {
        panic!("needed: the name of the edition, the file with local networks")
    };
    let local = std::fs::read_to_string(local).map_err(|e| e.to_string());
    let made = local
        .and_then(|text| kai_gateway::regions::networks(&text))
        .and_then(|local| {
            kai_gateway::regions::convert(
                stdin().lock(),
                local,
                &source,
                BufWriter::new(stdout().lock()),
            )
        });
    match made {
        Ok(n) => eprintln!("{n} ranges"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
