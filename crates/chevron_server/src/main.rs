use chevron_core::GameConfig;
use clap::Parser;
use tracing::info;

#[derive(Parser)]
#[command(name = "chevron-server")]
struct Args {
    /// Port to listen on. Cloud Run injects $PORT automatically.
    #[arg(long, default_value = "3000", env = "PORT")]
    port: u16,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let args = Args::parse();
    let (app, _state) = chevron_server::build_app(GameConfig::default());

    let addr = format!("0.0.0.0:{}", args.port);
    info!("listening on {addr}");

    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
