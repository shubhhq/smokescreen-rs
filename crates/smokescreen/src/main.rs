mod runtime;

use clap::Parser;
use egress_proxy_core::Proxy;
use std::{error::Error, path::PathBuf};

#[derive(Parser)]
#[command(version, about = "Experimental Rust egress proxy")]
struct Args {
    #[arg(short, long, default_value = "config.toml")]
    config: PathBuf,
    /// Validate configuration, ACLs and TLS material without opening listeners.
    #[arg(long)]
    check: bool,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let args = Args::parse();
    runtime::run(args.config, args.check, Proxy::new).await
}
