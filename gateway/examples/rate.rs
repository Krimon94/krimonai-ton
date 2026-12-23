//! Asks the three sources of the GRAM rate once. Free, no keys.

use kai_gateway::{now, rate::Rates, web};

#[tokio::main]
async fn main() {
    let rates = Rates::default();
    let web = web::Json::new(None).unwrap();
    let _ = tokio::time::timeout(std::time::Duration::from_secs(15), rates.watch(web)).await;
    println!("agreed rate, billionths of a USD: {:?}", rates.gram(now()));
}
