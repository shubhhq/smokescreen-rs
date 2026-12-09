//! A streaming forward proxy with explicit policy, resolution and dialing boundaries.
mod io;
mod metrics;
mod server;

pub use metrics::{Metrics, Snapshot};
pub use server::Proxy;

use bytes::Bytes;
use http::Extensions;
use http_body_util::{BodyExt, Full, combinators::UnsyncBoxBody};
use hyper::{Request, Response};
use std::{
    future::Future,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::Arc,
    time::Duration,
};

pub type BoxError = Box<dyn std::error::Error + Send + Sync>;
pub type Body = UnsyncBoxBody<Bytes, BoxError>;
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Per-request context. Identity comes from the authenticated transport, never a header.
pub struct RequestContext {
    pub request_id: u64,
    pub peer: SocketAddr,
    pub identity: Option<Arc<str>>,
    pub extensions: Extensions,
}

#[derive(Clone, Debug)]
pub struct Decision {
    pub allowed: bool,
    pub would_deny: bool,
    pub reason: &'static str,
    pub project: Option<Arc<str>>,
}
impl Decision {
    pub fn allow(reason: &'static str) -> Self {
        Self {
            allowed: true,
            would_deny: false,
            reason,
            project: None,
        }
    }
    pub fn deny(reason: &'static str) -> Self {
        Self {
            allowed: false,
            would_deny: false,
            reason,
            project: None,
        }
    }
}

/// Host authorization precedes resolution. All DNS answers are validated before dialing.
pub trait Policy: Send + Sync + 'static {
    fn allows_destination(&self, host: &str, port: u16) -> bool;
    fn allows_ip(&self, ip: IpAddr) -> bool;
    /// Capture an immutable policy revision once per request when supporting reload.
    fn snapshot(&self) -> Option<Arc<dyn Policy>> {
        None
    }
    fn authorize(&self, _context: &RequestContext, host: &str, port: u16) -> Decision {
        if self.allows_destination(host, port) {
            Decision::allow("destination allowed")
        } else {
            Decision::deny("destination denied")
        }
    }
}
impl<P: Policy + ?Sized> Policy for Arc<P> {
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        (**self).allows_destination(host, port)
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        (**self).allows_ip(ip)
    }
    fn snapshot(&self) -> Option<Arc<dyn Policy>> {
        (**self).snapshot()
    }
    fn authorize(&self, context: &RequestContext, host: &str, port: u16) -> Decision {
        (**self).authorize(context, host, port)
    }
}

pub trait Resolver: Send + Sync + 'static {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, std::io::Result<Vec<SocketAddr>>>;
}
pub struct SystemResolver;
impl Resolver for SystemResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        port: u16,
    ) -> BoxFuture<'a, std::io::Result<Vec<SocketAddr>>> {
        Box::pin(async move { Ok(tokio::net::lookup_host((host, port)).await?.collect()) })
    }
}

pub enum RequestAction {
    Forward(Request<Body>),
    Respond(Response<Body>),
}

/// Hooks run in registration order. The final forwarded URI is always authorized.
/// Response hooks run on local, error and upstream responses. CONNECT 200 hooks
/// may change headers or reject with a non-2xx status. A different successful status
/// is rejected with 502 so the client cannot see success without a live tunnel.
pub trait Middleware: Send + Sync + 'static {
    fn on_request<'a>(
        &'a self,
        _context: &'a mut RequestContext,
        request: Request<Body>,
    ) -> BoxFuture<'a, RequestAction> {
        Box::pin(async move { RequestAction::Forward(request) })
    }
    fn on_response<'a>(
        &'a self,
        _context: &'a mut RequestContext,
        response: Response<Body>,
    ) -> BoxFuture<'a, Response<Body>> {
        Box::pin(async move { response })
    }
}

pub trait CertificateIdentity: Send + Sync + 'static {
    /// Called only after rustls validates the client certificate chain.
    fn identity(&self, leaf: &[u8]) -> std::io::Result<Arc<str>>;
}
#[derive(Clone)]
pub struct TlsSettings {
    pub config: Arc<rustls::ServerConfig>,
    pub identity: Arc<dyn CertificateIdentity>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    pub connect_timeout: Duration,
    /// Absolute lifetime from request headers through response/tunnel completion.
    pub request_timeout: Duration,
    pub idle_timeout: Duration,
    pub header_read_timeout: Duration,
    pub tls_handshake_timeout: Duration,
    pub shutdown_grace: Duration,
    pub max_connections: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(10),
            request_timeout: Duration::from_secs(300),
            idle_timeout: Duration::from_secs(60),
            header_read_timeout: Duration::from_secs(10),
            tls_handshake_timeout: Duration::from_secs(10),
            shutdown_grace: Duration::from_secs(5),
            max_connections: 1024,
        }
    }
}

impl Limits {
    pub fn validate(&self) -> std::io::Result<()> {
        let now = tokio::time::Instant::now();
        let timeouts = [
            self.connect_timeout,
            self.request_timeout,
            self.idle_timeout,
            self.header_read_timeout,
            self.tls_handshake_timeout,
        ];
        if self.max_connections == 0
            || self.max_connections > tokio::sync::Semaphore::MAX_PERMITS
            || timeouts
                .iter()
                .any(|duration| duration.is_zero() || now.checked_add(*duration).is_none())
            || now.checked_add(self.shutdown_grace).is_none()
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid connection capacity or timeout (shutdown grace may be zero)",
            ));
        }
        Ok(())
    }
}

pub fn full_body(body: impl Into<Bytes>) -> Body {
    Full::new(body.into())
        .map_err(|never| match never {})
        .boxed_unsync()
}
pub fn response(status: hyper::StatusCode, body: impl Into<Bytes>) -> Response<Body> {
    let mut response = Response::new(full_body(body));
    *response.status_mut() = status;
    response
}
