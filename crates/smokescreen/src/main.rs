mod runtime;

use clap::Parser;
use egress_proxy_core::Proxy;
use smokescreen_rs::Startup;
use std::error::Error;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    runtime::run(Startup::parse(), Proxy::new).await
}
