//! Compiled service ACLs, conservative address filtering and atomic policy reloads.
mod acl;
pub mod admin;
mod glob;
mod startup;
pub use startup::Startup;
pub mod tls;
pub use acl::{Action, RuleConfig};

use arc_swap::ArcSwap;
use egress_proxy_core::{Decision, Limits, Policy, RequestContext};
use ipnet::IpNet;
use serde::Deserialize;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub listen: SocketAddr,
    #[serde(skip)]
    require_role: bool,
    #[serde(default)]
    pub allowed_domains: Vec<String>,
    #[serde(default = "allowed_ports")]
    pub allowed_ports: Vec<u16>,
    #[serde(default)]
    pub denied_cidrs: Vec<String>,
    #[serde(default)]
    pub services: HashMap<String, RuleConfig>,
    #[serde(default)]
    pub default: Option<RuleConfig>,
    #[serde(default)]
    pub global_allow_list: Vec<String>,
    #[serde(default)]
    pub global_deny_list: Vec<String>,
    #[serde(default)]
    pub unsafe_allow_wildcards_across_public_suffixes: bool,
    #[serde(default)]
    pub acl_file: Option<PathBuf>,
    #[serde(default)]
    pub tls: Option<tls::TlsConfig>,
    #[serde(default)]
    pub admin_listen: Option<SocketAddr>,
    #[serde(default = "connect_timeout")]
    pub connect_timeout_seconds: u64,
    #[serde(default = "request_timeout")]
    pub request_timeout_seconds: u64,
    #[serde(default = "idle_timeout")]
    pub idle_timeout_seconds: u64,
    #[serde(default = "shutdown_grace")]
    pub shutdown_grace_seconds: u64,
    #[serde(default = "connect_timeout")]
    pub header_read_timeout_seconds: u64,
    #[serde(default = "connect_timeout")]
    pub tls_handshake_timeout_seconds: u64,
    #[serde(default = "max_connections")]
    pub max_connections: usize,
}
fn allowed_ports() -> Vec<u16> {
    vec![80, 443]
}
fn connect_timeout() -> u64 {
    10
}
fn request_timeout() -> u64 {
    300
}
fn idle_timeout() -> u64 {
    60
}
fn shutdown_grace() -> u64 {
    5
}
fn max_connections() -> usize {
    1024
}

#[derive(Debug, thiserror::Error)]
#[error("invalid configuration: {0}")]
pub struct ConfigError(pub(crate) String);

impl Config {
    /// Blocking configuration I/O belongs at startup or in spawn_blocking on reload.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let input = std::fs::read_to_string(path)
            .map_err(|err| ConfigError(format!("{}: {err}", path.display())))?;
        let mut config: Self =
            toml::from_str(&input).map_err(|err| ConfigError(err.to_string()))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        if let Some(acl_file) = &mut config.acl_file
            && acl_file.is_relative()
        {
            *acl_file = base.join(&*acl_file);
        }
        if let Some(tls) = &mut config.tls {
            tls.resolve_paths(base);
        }
        Ok(config)
    }
    pub fn build_policy(&self) -> Result<EgressPolicy, ConfigError> {
        self.limits()
            .validate()
            .map_err(|error| ConfigError(error.to_string()))?;
        if self.allowed_ports.contains(&0) {
            return Err(ConfigError("port zero is invalid".into()));
        }
        if self
            .admin_listen
            .is_some_and(|address| !address.ip().is_loopback())
        {
            return Err(ConfigError(
                "admin_listen must bind to a loopback address".into(),
            ));
        }
        let acl = if let Some(path) = &self.acl_file {
            if !self.allowed_domains.is_empty()
                || !self.services.is_empty()
                || self.default.is_some()
                || !self.global_allow_list.is_empty()
                || !self.global_deny_list.is_empty()
                || self.unsafe_allow_wildcards_across_public_suffixes
            {
                return Err(ConfigError(
                    "acl_file cannot be combined with inline ACL settings".into(),
                ));
            }
            let input = std::fs::read_to_string(path)
                .map_err(|err| ConfigError(format!("{}: {err}", path.display())))?;
            acl::Acl::from_yaml(&input)?
        } else {
            if self.default.is_some() && !self.allowed_domains.is_empty() {
                return Err(ConfigError(
                    "allowed_domains cannot be combined with an explicit default rule".into(),
                ));
            }
            let default = self.default.clone().or_else(|| {
                (!self.allowed_domains.is_empty()).then(|| RuleConfig {
                    action: Action::Enforce,
                    project: String::new(),
                    allowed_domains: self.allowed_domains.clone(),
                })
            });
            acl::Acl::compile(
                self.services
                    .iter()
                    .map(|(name, rule)| (name.clone(), rule.clone()))
                    .collect(),
                default,
                &self.global_allow_list,
                &self.global_deny_list,
                self.unsafe_allow_wildcards_across_public_suffixes,
            )?
        };
        let denied = self
            .denied_cidrs
            .iter()
            .map(|cidr| {
                cidr.parse()
                    .map_err(|_| ConfigError(format!("invalid CIDR: {cidr}")))
            })
            .collect::<Result<Vec<IpNet>, _>>()?;
        let mut ports = self.allowed_ports.clone();
        ports.sort_unstable();
        ports.dedup();
        Ok(EgressPolicy {
            acl,
            ports,
            denied,
            require_role: self.require_role,
        })
    }
    /// Only policy changes take effect live; transport changes require restart.
    pub fn validate_reload(&self, next: &Self) -> Result<(), ConfigError> {
        if self.listen != next.listen
            || self.admin_listen != next.admin_listen
            || self.tls != next.tls
            || self.connect_timeout_seconds != next.connect_timeout_seconds
            || self.request_timeout_seconds != next.request_timeout_seconds
            || self.idle_timeout_seconds != next.idle_timeout_seconds
            || self.shutdown_grace_seconds != next.shutdown_grace_seconds
            || self.header_read_timeout_seconds != next.header_read_timeout_seconds
            || self.tls_handshake_timeout_seconds != next.tls_handshake_timeout_seconds
            || self.max_connections != next.max_connections
        {
            return Err(ConfigError(
                "reload may only change ACL policy; listener, TLS and limits require restart"
                    .into(),
            ));
        }
        Ok(())
    }
    pub fn limits(&self) -> Limits {
        Limits {
            connect_timeout: Duration::from_secs(self.connect_timeout_seconds),
            request_timeout: Duration::from_secs(self.request_timeout_seconds),
            idle_timeout: Duration::from_secs(self.idle_timeout_seconds),
            shutdown_grace: Duration::from_secs(self.shutdown_grace_seconds),
            header_read_timeout: Duration::from_secs(self.header_read_timeout_seconds),
            tls_handshake_timeout: Duration::from_secs(self.tls_handshake_timeout_seconds),
            max_connections: self.max_connections,
        }
    }
}

#[derive(Debug)]
pub struct EgressPolicy {
    acl: acl::Acl,
    require_role: bool,
    ports: Vec<u16>,
    denied: Vec<IpNet>,
}
impl EgressPolicy {
    fn decide(&self, identity: Option<&str>, host: &str, port: u16) -> Decision {
        if self.require_role && identity.is_none_or(str::is_empty) {
            return Decision::deny("missing client role");
        }
        if self.ports.binary_search(&port).is_err() {
            return Decision::deny("port is not allowed");
        }
        let Some(host) = glob::canonical_host(host) else {
            return Decision::deny("invalid destination hostname");
        };
        self.acl.decide(identity, &host)
    }
}
impl Policy for EgressPolicy {
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        self.decide(None, host, port).allowed
    }
    fn authorize(&self, context: &RequestContext, host: &str, port: u16) -> Decision {
        self.decide(context.identity.as_deref(), host, port)
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        is_public(ip) && !self.denied.iter().any(|range| range.contains(&ip))
    }
}

/// Readers hold an immutable compiled policy; replacement never blocks a request.
pub struct ReloadablePolicy {
    current: ArcSwap<EgressPolicy>,
}
impl ReloadablePolicy {
    pub fn new(policy: EgressPolicy) -> Self {
        Self {
            current: ArcSwap::from_pointee(policy),
        }
    }
    pub fn replace(&self, policy: EgressPolicy) {
        self.current.store(Arc::new(policy));
    }
}
impl Policy for ReloadablePolicy {
    fn snapshot(&self) -> Option<Arc<dyn Policy>> {
        Some(self.current.load_full())
    }
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        self.current.load().allows_destination(host, port)
    }
    fn authorize(&self, context: &RequestContext, host: &str, port: u16) -> Decision {
        self.current.load().authorize(context, host, port)
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        self.current.load().allows_ip(ip)
    }
}
/// Conservative: special-purpose blocks stay denied, including public exceptions.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(matches!(a, 0 | 10 | 127 | 224..=255)
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192
                    && (b == 168 || (b == 0 && matches!(c, 0 | 2)) || (b == 88 && c == 99)))
                || (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(ip) => {
            let s = ip.segments();
            (s[0] & 0xe000) == 0x2000
                && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8))
                && s[0] != 0x2002
                && !(s[0] == 0x3fff && s[1] < 0x1000)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> Config {
        toml::from_str(include_str!("../../../config.example.toml")).unwrap()
    }
    fn context(identity: Option<&str>) -> RequestContext {
        RequestContext {
            request_id: 1,
            peer: "127.0.0.1:1234".parse().unwrap(),
            identity: identity.map(Arc::from),
            extensions: http::Extensions::new(),
        }
    }
    #[test]
    fn native_roles_use_authenticated_context_and_always_enforce_ip_policy() {
        let cfg: Config = toml::from_str(
            r#"
listen = "127.0.0.1:4750"
[services.billing]
action = "enforce"
allowed_domains = ["api.example.com"]
[services.observer]
action = "report"
[services.automation]
action = "open"
"#,
        )
        .unwrap();
        let policy = cfg.build_policy().unwrap();
        assert!(
            policy
                .authorize(&context(Some("billing")), "api.example.com", 443)
                .allowed
        );
        assert!(
            !policy
                .authorize(&context(Some("billing")), "other.example.com", 443)
                .allowed
        );
        assert!(
            !policy
                .authorize(&context(None), "api.example.com", 443)
                .allowed
        );
        assert!(
            policy
                .authorize(&context(Some("observer")), "other.example.com", 443)
                .would_deny
        );
        assert!(
            policy
                .authorize(&context(Some("automation")), "other.example.com", 443)
                .allowed
        );
        assert!(
            !policy
                .authorize(&context(Some("automation")), "other.example.com", 22)
                .allowed
        );
        assert!(!policy.allows_ip("127.0.0.1".parse().unwrap()));
    }
    #[test]
    fn reload_snapshot_stays_consistent_and_rejects_runtime_changes() {
        let original = config();
        let reloadable = ReloadablePolicy::new(original.build_policy().unwrap());
        let snapshot = Policy::snapshot(&reloadable).unwrap();
        let mut next = config();
        next.allowed_domains = vec!["new.example.com".into()];
        original.validate_reload(&next).unwrap();
        reloadable.replace(next.build_policy().unwrap());
        assert!(snapshot.allows_destination("example.com", 443));
        assert!(!snapshot.allows_destination("new.example.com", 443));
        assert!(!reloadable.allows_destination("example.com", 443));
        assert!(reloadable.allows_destination("new.example.com", 443));
        next.idle_timeout_seconds += 1;
        assert!(original.validate_reload(&next).is_err());
    }
    #[test]
    fn config_file_resolves_acl_and_tls_paths() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("proxy.toml");
        std::fs::write(directory.path().join("acl.yaml"), "version: v1\nservices: []\ndefault:\n  action: enforce\n  allowed_domains: [example.com]\n").unwrap();
        std::fs::write(
            &path,
            r#"
listen = "127.0.0.1:4750"
acl_file = "acl.yaml"
[tls]
certificate = "server.pem"
key = "server.key"
client_ca = "ca.pem"
"#,
        )
        .unwrap();
        let cfg = Config::load(&path).unwrap();
        assert_eq!(
            cfg.acl_file.as_deref(),
            Some(directory.path().join("acl.yaml").as_path())
        );
        assert_eq!(
            cfg.tls.as_ref().unwrap().certificate,
            directory.path().join("server.pem")
        );
        assert!(
            cfg.build_policy()
                .unwrap()
                .allows_destination("example.com", 80)
        );
    }
    #[test]
    fn rejects_ambiguous_or_unsafe_configuration() {
        let mut cfg = config();
        cfg.default = Some(RuleConfig {
            action: Action::Open,
            project: String::new(),
            allowed_domains: Vec::new(),
        });
        assert!(cfg.build_policy().is_err());
        cfg.default = None;
        cfg.acl_file = Some("ignored.yaml".into());
        assert!(cfg.build_policy().is_err());
        cfg.acl_file = None;
        cfg.idle_timeout_seconds = 0;
        assert!(cfg.build_policy().is_err());
        cfg.idle_timeout_seconds = 10;
        cfg.admin_listen = Some("0.0.0.0:9090".parse().unwrap());
        assert!(cfg.build_policy().is_err());
    }
    #[test]
    fn domain_boundaries_and_ports() {
        let policy = config().build_policy().unwrap();
        for host in [
            "example.com",
            "EXAMPLE.COM.",
            "a.example.org",
            "a.b.example.org",
        ] {
            assert!(policy.allows_destination(host, 443), "{host}");
        }
        for host in [
            "example.org",
            "evilexample.com",
            "example.com.evil",
            "example.org.evil",
            "aexample.org",
            "127.0.0.1",
            "a..example.org",
            "user@example.com",
        ] {
            assert!(!policy.allows_destination(host, 443), "{host}");
        }
        assert!(!policy.allows_destination("example.com", 22));
    }
    #[test]
    fn special_use_addresses_are_denied() {
        for ip in [
            "0.0.0.0",
            "10.1.2.3",
            "127.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "172.31.0.1",
            "192.168.0.1",
            "192.0.0.9",
            "192.0.2.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::ffff:127.0.0.1",
            "64:ff9b::a00:1",
            "fc00::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "2001::1",
            "2002:7f00:1::",
            "3fff::1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "1.1.1.1",
            "8.8.8.8",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
    }
    #[test]
    fn invalid_config_fails_closed() {
        let mut cfg = config();
        cfg.allowed_domains = vec!["*".into()];
        assert!(cfg.build_policy().is_err());
        cfg.allowed_domains.clear();
        assert!(
            !cfg.build_policy()
                .unwrap()
                .allows_destination("example.com", 80)
        );
        cfg.denied_cidrs = vec!["invalid".into()];
        assert!(cfg.build_policy().is_err());
    }
    #[test]
    fn explicit_denies_and_unknown_config_keys() {
        let mut cfg = config();
        cfg.denied_cidrs = vec!["8.8.8.0/24".into()];
        assert!(
            !cfg.build_policy()
                .unwrap()
                .allows_ip("8.8.8.8".parse().unwrap())
        );
        assert!(
            toml::from_str::<Config>(&format!(
                "{}\nallow_everything = true",
                include_str!("../../../config.example.toml")
            ))
            .is_err()
        );
    }
}
