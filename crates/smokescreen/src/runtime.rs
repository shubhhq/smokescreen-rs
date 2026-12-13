use egress_proxy_core::{Limits, Policy, Proxy};
use smokescreen_rs::{Config, ReloadablePolicy, Startup, admin};
use std::{error::Error, sync::Arc};
use tokio::{net::TcpListener, sync::watch};
use tracing_subscriber::EnvFilter;

type BoxError = Box<dyn Error + Send + Sync>;

// The CLI and local process tests share the complete lifecycle. Only tests
// substitute transport; the shipped binary always constructs the standard proxy.
pub async fn run<P: Policy>(
    startup: Startup,
    make_proxy: impl FnOnce(Arc<ReloadablePolicy>, Limits) -> Proxy<P>,
) -> Result<(), BoxError> {
    // Keep normal log I/O off Tokio workers without unbounded buffering or
    // silently dropping canonical policy decisions when the sink is saturated.
    let (log_writer, _log_guard) = tracing_appender::non_blocking::NonBlockingBuilder::default()
        .buffered_lines_limit(1024)
        .lossy(false)
        .finish(std::io::stdout());
    tracing_subscriber::fmt()
        .with_writer(log_writer)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let source = startup.clone();
    // Parsing, trust-store construction and ACL compilation are startup/reload
    // work; none of this blocks the async runtime or a request handler.
    let (config, policy, tls) = tokio::task::spawn_blocking(move || -> Result<_, BoxError> {
        let config = source.load()?;
        let policy = config.build_policy()?;
        let tls = config.tls.as_ref().map(|tls| tls.build()).transpose()?;
        Ok((config, policy, tls))
    })
    .await??;
    if startup.check {
        println!("configuration valid");
        return Ok(());
    }
    let policy = Arc::new(ReloadablePolicy::new(policy));
    let mut proxy = make_proxy(policy.clone(), config.limits());
    if startup.config_file.is_some() || startup.egress_acl_file.is_some() {
        proxy = proxy.with_smokescreen_denials();
    }
    if let Some(tls) = tls {
        proxy = proxy.with_tls(tls);
    }
    let listener = TcpListener::bind(config.listen).await?;
    let admin_listener = match config.admin_listen {
        Some(address) => Some(TcpListener::bind(address).await?),
        None => None,
    };
    let (stop, stopped) = watch::channel(false);
    let signal_stop = stop.clone();
    let shutdown = shutdown_signal()?;
    let signals = tokio::spawn(async move {
        if let Err(error) = shutdown.await {
            tracing::error!(%error, "shutdown signal failed");
        }
        let _ = signal_stop.send(true);
        tracing::info!("shutdown requested");
    });
    let reload = spawn_reload(startup, Arc::new(config), policy, stopped.clone())?;
    let admin_task = if let Some(listener) = admin_listener {
        tracing::info!(address = %listener.local_addr()?, "admin listening");
        let metrics = proxy.metrics();
        let stopped = stopped.clone();
        let stop = stop.clone();
        Some(tokio::spawn(async move {
            let result = admin::serve(listener, metrics, wait_stop(stopped)).await;
            let _ = stop.send(true);
            result
        }))
    } else {
        None
    };
    tracing::info!(address = %listener.local_addr()?, "listening");
    let result = proxy.serve(listener, wait_stop(stopped)).await;
    let _ = stop.send(true);
    signals.abort();
    let _ = signals.await;
    let _ = reload.await;
    if let Some(task) = admin_task {
        task.await??;
    }
    result?;
    Ok(())
}

async fn wait_stop(mut stopped: watch::Receiver<bool>) {
    while !*stopped.borrow_and_update() {
        if stopped.changed().await.is_err() {
            break;
        }
    }
}

// Install handlers before reporting readiness so an immediate SIGTERM or
// SIGHUP cannot take the process's default signal action during startup.
fn shutdown_signal() -> std::io::Result<impl std::future::Future<Output = std::io::Result<()>>> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate())?;
        let mut interrupt = signal(SignalKind::interrupt())?;
        Ok(async move {
            tokio::select! {
                _ = interrupt.recv() => Ok(()),
                _ = terminate.recv() => Ok(()),
            }
        })
    }
    #[cfg(not(unix))]
    {
        Ok(tokio::signal::ctrl_c())
    }
}

fn spawn_reload(
    startup: Startup,
    current: Arc<Config>,
    policy: Arc<ReloadablePolicy>,
    stopped: watch::Receiver<bool>,
) -> std::io::Result<tokio::task::JoinHandle<()>> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let hangup = signal(SignalKind::hangup())?;
        Ok(tokio::spawn(reload_loop(
            startup, current, policy, stopped, hangup,
        )))
    }
    #[cfg(not(unix))]
    {
        let _ = (startup, current, policy);
        Ok(tokio::spawn(wait_stop(stopped)))
    }
}

#[cfg(unix)]
async fn reload_loop(
    startup: Startup,
    current: Arc<Config>,
    policy: Arc<ReloadablePolicy>,
    mut stopped: watch::Receiver<bool>,
    mut hangup: tokio::signal::unix::Signal,
) {
    loop {
        tokio::select! {
            changed = stopped.changed() => {
                if changed.is_err() || *stopped.borrow() { return; }
            }
            signal = hangup.recv() => {
                if signal.is_none() { return; }
                let source = startup.clone();
                let current = current.clone();
                let loaded = tokio::task::spawn_blocking(move || -> Result<_, BoxError> {
                    let config = source.load()?;
                    current.validate_reload(&config)?;
                    Ok(config.build_policy()?)
                }).await;
                match loaded {
                    Ok(Ok(replacement)) => { policy.replace(replacement); tracing::info!("policy reloaded"); }
                    Ok(Err(error)) => tracing::warn!(%error, "reload rejected"),
                    Err(error) => tracing::error!(%error, "reload rejected"),
                }
            }
        }
    }
}
