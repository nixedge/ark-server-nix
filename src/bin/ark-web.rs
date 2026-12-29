#[tokio::main]
async fn main() {
    if let Err(e) = arkctl::web::serve().await {
        eprintln!("ark-web: {}", arkctl::redact(&e.to_string()));
        std::process::exit(1);
    }
}
