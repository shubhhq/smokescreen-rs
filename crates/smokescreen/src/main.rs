use clap::Parser;
use egress_proxy_core::Proxy;
use smokescreen_rs::Config;
use std::path::PathBuf;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;
#[derive(Parser)]
#[command(version, about = "Experimental Rust egress proxy")]
struct Args {
    #[arg(short, long, default_value = "config.toml")]
    config: PathBuf,
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let args = Args::parse();
    let config: Config = toml::from_str(&tokio::fs::read_to_string(args.config).await?)?;
    let policy = config.build_policy()?;
    let listener = TcpListener::bind(config.listen).await?;
    tracing::info!(address = %listener.local_addr()?, "listening");
    Proxy::new(policy, config.limits())
        .serve(listener, async {
            if let Err(err) = tokio::signal::ctrl_c().await {
                tracing::error!(%err, "shutdown signal failed");
            }
        })
        .await?;
    Ok(())
}
