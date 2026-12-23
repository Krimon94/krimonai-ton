//! The made-up model source alone, for a gateway that runs on testnet. It listens on this
//! computer only and costs nothing.
//!
//!     cargo run --example model

mod made_up;

const LISTEN: &str = "127.0.0.1:8083";

#[tokio::main]
async fn main() {
    let listener = tokio::net::TcpListener::bind(LISTEN)
        .await
        .expect("port 8083 is busy");
    println!("made-up model on http://{LISTEN}/v1");
    made_up::serve(listener).await;
}
