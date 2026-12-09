//! Default-deny hostname/port policy and conservative public-address filtering.
use egress_proxy_core::{Limits, Policy};
use ipnet::IpNet;
use serde::Deserialize;
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub listen: SocketAddr,
    pub allowed_domains: Vec<String>,
    pub allowed_ports: Vec<u16>,
    #[serde(default)]
    pub denied_cidrs: Vec<String>,
    #[serde(default = "connect_timeout")]
    pub connect_timeout_seconds: u64,
    #[serde(default = "request_timeout")]
    pub request_timeout_seconds: u64,
    #[serde(default = "max_connections")]
    pub max_connections: usize,
}
fn connect_timeout() -> u64 {
    10
}
fn request_timeout() -> u64 {
    300
}
fn max_connections() -> usize {
    1024
}

#[derive(Debug, thiserror::Error)]
#[error("invalid configuration: {0}")]
pub struct ConfigError(String);

impl Config {
    pub fn build_policy(&self) -> Result<EgressPolicy, ConfigError> {
        if self.max_connections == 0
            || self.connect_timeout_seconds == 0
            || self.request_timeout_seconds == 0
        {
            return Err(ConfigError("limits must be positive".into()));
        }
        if self.allowed_ports.contains(&0) {
            return Err(ConfigError("port zero is invalid".into()));
        }
        let mut domains = Vec::new();
        for pattern in &self.allowed_domains {
            let (wildcard, host) = pattern
                .strip_prefix("*.")
                .map(|host| (true, host))
                .unwrap_or((false, pattern));
            let host = canonical_host(host)
                .ok_or_else(|| ConfigError(format!("invalid domain pattern: {pattern}")))?;
            domains.push((wildcard, host));
        }
        let denied = self
            .denied_cidrs
            .iter()
            .map(|cidr| {
                cidr.parse()
                    .map_err(|_| ConfigError(format!("invalid CIDR: {cidr}")))
            })
            .collect::<Result<Vec<IpNet>, _>>()?;
        Ok(EgressPolicy {
            domains,
            ports: self.allowed_ports.clone(),
            denied,
        })
    }
    pub fn limits(&self) -> Limits {
        Limits {
            connect_timeout: Duration::from_secs(self.connect_timeout_seconds),
            request_timeout: Duration::from_secs(self.request_timeout_seconds),
            max_connections: self.max_connections,
        }
    }
}

#[derive(Debug)]
pub struct EgressPolicy {
    domains: Vec<(bool, String)>,
    ports: Vec<u16>,
    denied: Vec<IpNet>,
}
impl Policy for EgressPolicy {
    fn allows_destination(&self, host: &str, port: u16) -> bool {
        let Some(host) = canonical_host(host) else {
            return false;
        };
        self.ports.contains(&port)
            && self.domains.iter().any(|(wildcard, domain)| {
                if *wildcard {
                    host.strip_suffix(domain)
                        .is_some_and(|prefix| prefix.ends_with('.') && prefix.len() > 1)
                } else {
                    host == *domain
                }
            })
    }
    fn allows_ip(&self, ip: IpAddr) -> bool {
        is_public(ip) && !self.denied.iter().any(|range| range.contains(&ip))
    }
}
fn canonical_host(host: &str) -> Option<String> {
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.is_empty() || host.len() > 253 || host.parse::<IpAddr>().is_ok() {
        return None;
    }
    if !host.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    }) {
        return None;
    }
    Some(host.to_ascii_lowercase())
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
