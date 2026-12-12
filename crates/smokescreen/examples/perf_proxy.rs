//! Local benchmark adapter. Never shipped as the smokescreen-rs CLI.
#[path = "../src/runtime.rs"]
mod runtime;
use egress_proxy_core::{BoxFuture, Decision, Policy, Proxy, RequestContext, Resolver};
use std::{
    io,
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

struct LocalPolicy(Arc<dyn Policy>);
impl Policy for LocalPolicy {
    fn snapshot(&self) -> Option<Arc<dyn Policy>> {
        self.0
            .snapshot()
            .map(|p| Arc::new(Self(p)) as Arc<dyn Policy>)
    }
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        self.0.allows_destination(host, port)
    }
    fn authorize(&self, c: &RequestContext, h: &str, p: u16) -> Decision {
        self.0.authorize(c, h, p)
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        ip == IpAddr::from([127, 0, 0, 1])
    }
}
struct LocalResolver {
    host: String,
}
impl Resolver for LocalResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, io::Result<Vec<SocketAddr>>> {
        Box::pin(async move {
            if host != self.host {
                return Err(io::Error::other("unexpected benchmark DNS"));
            }
            Ok(vec![SocketAddr::from(([127, 0, 0, 1], port))])
        })
    }
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("usage: perf_proxy <config.toml>")?;
    let host = std::env::var("PERF_DESTINATION_HOST").unwrap_or_else(|_| "origin.test".into());
    let system = match std::env::var("PERF_DNS_MODE").as_deref().unwrap_or("fixed") {
        "fixed" => false,
        "system" => true,
        _ => return Err("unknown benchmark DNS mode".into()),
    };
    runtime::run(
        smokescreen_rs::Startup {
            config: Some(path.into()),
            ..Default::default()
        },
        move |policy, limits| {
            let proxy = Proxy::new(LocalPolicy(policy), limits);
            if system {
                proxy
            } else {
                proxy.with_resolver(LocalResolver { host })
            }
        },
    )
    .await
}
