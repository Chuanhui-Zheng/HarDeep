#[tokio::main]
async fn main() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("__mcp-fixture") {
        hardeep::mcp::run_fixture_stdio().await;
        return;
    }
    let code = hardeep::commands::run_cli(args).await;
    std::process::exit(code);
}
