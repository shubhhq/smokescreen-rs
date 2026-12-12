//! Startup and SIGHUP use the same immutable command-line overrides.
use crate::{Config, ConfigError, tls::TlsConfig};
use clap::Parser;
use serde::Deserialize;
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default, Parser)]
#[command(version, about = "Experimental Rust egress proxy")]
pub struct Startup {
    /// Native TOML file (defaults to config.toml).
    #[arg(short, long, conflicts_with_all=["config_file","egress_acl_file","listen_ip","listen_port","timeout","deny_range","tls_server_bundle_file","tls_client_ca_file","tls_crl_file"])]
    pub config: Option<PathBuf>,
    /// Go Smokescreen YAML. Relative paths use the process working directory.
    #[arg(long)]
    pub config_file: Option<PathBuf>,
    /// Override the ACL file using a working-directory-relative or absolute path.
    #[arg(long)]
    pub egress_acl_file: Option<PathBuf>,
    /// Listener IP (defaults to loopback).
    #[arg(long)]
    pub listen_ip: Option<IpAddr>,
    /// Listener port (defaults to 4750).
    #[arg(long)]
    pub listen_port: Option<u16>,
    /// Go connection timeout, e.g. 10s or 1m30s.
    #[arg(long, value_parser=seconds)]
    pub timeout: Option<u64>,
    /// Append a denied CIDR. May be repeated.
    #[arg(long, value_delimiter = ',')]
    pub deny_range: Vec<String>,
    /// PEM server certificate and private key bundle.
    #[arg(long, requires = "tls_client_ca_file")]
    pub tls_server_bundle_file: Option<PathBuf>,
    /// PEM trust roots for required client certificates.
    #[arg(long, requires = "tls_server_bundle_file")]
    pub tls_client_ca_file: Option<PathBuf>,
    /// PEM client certificate revocation list.
    #[arg(long)]
    pub tls_crl_file: Option<PathBuf>,
    /// Validate configuration, ACLs and TLS material without opening listeners.
    #[arg(long)]
    pub check: bool,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct GoConfig {
    ip: Option<IpAddr>,
    port: Option<u16>,
    acl_file: Option<PathBuf>,
    #[serde(default)]
    allow_missing_role: bool,
    #[serde(default)]
    deny_ranges: Vec<String>,
    connect_timeout: Option<String>,
    idle_timeout: Option<String>,
    exit_timeout: Option<String>,
    read_header_timeout: Option<String>,
    tls: Option<GoTls>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GoTls {
    cert_file: PathBuf,
    key_file: Option<PathBuf>,
    client_ca_files: [PathBuf; 1],
    #[serde(default)]
    crl_files: Vec<PathBuf>,
}

impl GoTls {
    fn convert(self) -> Result<TlsConfig, ConfigError> {
        if self.crl_files.len() > 1 {
            return Err(ConfigError("only one CRL file is supported".into()));
        }
        let [client_ca] = self.client_ca_files;
        Ok(TlsConfig {
            key: self.key_file.unwrap_or_else(|| self.cert_file.clone()),
            certificate: self.cert_file,
            client_ca,
            client_crl: self.crl_files.into_iter().next(),
        })
    }
}

impl Startup {
    pub fn load(&self) -> Result<Config, ConfigError> {
        let mut yaml = if let Some(path) = &self.config_file {
            let input = std::fs::read_to_string(path)
                .map_err(|err| ConfigError(format!("{}: {err}", path.display())))?;
            serde_yaml_ng::from_str::<GoConfig>(&input)
                .map_err(|err| ConfigError(format!("{}: {err}", path.display())))?
        } else if self.egress_acl_file.is_some() {
            GoConfig::default()
        } else {
            if self.listen_ip.is_some()
                || self.listen_port.is_some()
                || self.timeout.is_some()
                || !self.deny_range.is_empty()
                || self.tls_server_bundle_file.is_some()
                || self.tls_client_ca_file.is_some()
                || self.tls_crl_file.is_some()
            {
                return Err(ConfigError(
                    "Go options require --config-file or --egress-acl-file".into(),
                ));
            }
            return Config::load(self.config.as_deref().unwrap_or(Path::new("config.toml")));
        };
        let acl_file = self
            .egress_acl_file
            .clone()
            .or(yaml.acl_file)
            .ok_or_else(|| {
                ConfigError("Go configuration requires acl_file or --egress-acl-file".into())
            })?;
        let listen = SocketAddr::new(
            self.listen_ip
                .or(yaml.ip)
                .unwrap_or(Ipv4Addr::LOCALHOST.into()),
            self.listen_port.or(yaml.port).unwrap_or(4750),
        );
        yaml.deny_ranges.extend(self.deny_range.iter().cloned());
        let mut tls = yaml.tls.map(GoTls::convert).transpose()?;
        if let (Some(bundle), Some(ca)) = (&self.tls_server_bundle_file, &self.tls_client_ca_file) {
            tls = Some(TlsConfig {
                certificate: bundle.clone(),
                key: bundle.clone(),
                client_ca: ca.clone(),
                client_crl: tls.and_then(|t| t.client_crl),
            });
        }
        if let Some(crl) = &self.tls_crl_file {
            tls.as_mut()
                .ok_or_else(|| ConfigError("--tls-crl-file requires TLS".into()))?
                .client_crl = Some(crl.clone());
        }
        let duration = |name: &str, value: Option<String>, default| {
            value.map_or(Ok(default), |v| {
                seconds(&v).map_err(|e| ConfigError(format!("{name}: {e}")))
            })
        };
        Ok(Config {
            listen,
            acl_file: Some(acl_file),
            require_role: !yaml.allow_missing_role,
            tls,
            denied_cidrs: yaml.deny_ranges,
            allowed_ports: crate::allowed_ports(),
            connect_timeout_seconds: self.timeout.unwrap_or(duration(
                "connect_timeout",
                yaml.connect_timeout,
                crate::connect_timeout(),
            )?),
            idle_timeout_seconds: duration(
                "idle_timeout",
                yaml.idle_timeout,
                crate::idle_timeout(),
            )?,
            shutdown_grace_seconds: duration(
                "exit_timeout",
                yaml.exit_timeout,
                crate::shutdown_grace(),
            )?,
            header_read_timeout_seconds: duration(
                "read_header_timeout",
                yaml.read_header_timeout,
                300,
            )?,
            request_timeout_seconds: crate::request_timeout(),
            tls_handshake_timeout_seconds: crate::connect_timeout(),
            max_connections: crate::max_connections(),
            admin_listen: None,
            allowed_domains: vec![],
            services: Default::default(),
            default: None,
            global_allow_list: vec![],
            global_deny_list: vec![],
            unsafe_allow_wildcards_across_public_suffixes: false,
        })
    }
}

// Native limits have whole-second precision. Never round a deadline.
fn seconds(input: &str) -> Result<u64, String> {
    let invalid =
        || format!("expected a whole-second Go duration (e.g. 10s or 1m30s), got {input:?}");
    if input == "0" {
        return Ok(0);
    }
    let mut rest = input;
    let mut ms = 0u64;
    if rest.is_empty() {
        return Err(invalid());
    }
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .ok_or_else(invalid)?;
        let amount = rest[..end].parse::<u64>().map_err(|_| invalid())?;
        rest = &rest[end..];
        let (unit, scale) = [("ms", 1), ("s", 1000), ("m", 60000), ("h", 3600000)]
            .into_iter()
            .find(|(unit, _)| rest.starts_with(unit))
            .ok_or_else(invalid)?;
        rest = &rest[unit.len()..];
        ms = ms
            .checked_add(amount.checked_mul(scale).ok_or_else(invalid)?)
            .ok_or_else(invalid)?;
    }
    if !ms.is_multiple_of(1000) || ms > i64::MAX as u64 / 1_000_000 {
        return Err(invalid());
    }
    Ok(ms / 1000)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egress_proxy_core::Policy;

    #[test]
    fn go_overrides_survive_reload_and_denials_accumulate() {
        let dir = tempfile::tempdir().unwrap();
        let acl = dir.path().join("acl.yaml");
        std::fs::write(
            &acl,
            "version: v2\ndefault: {action: enforce, allow: [{domains: [example.org, 127.0.0.1]}]}",
        )
        .unwrap();
        let path = dir.path().join("go.yaml");
        let source = Startup::parse_from([
            "proxy",
            "--config-file",
            path.to_str().unwrap(),
            "--listen-ip",
            "::1",
            "--listen-port",
            "0",
            "--timeout",
            "1m30s",
            "--deny-range",
            "1.1.1.0/24",
            "--egress-acl-file",
            acl.to_str().unwrap(),
        ]);
        let write = |port, allow| {
            std::fs::write(&path,format!(
            "ip: 127.0.0.1\nport: {port}\nallow_missing_role: {allow}\nacl_file: other.yaml\nconnect_timeout: 3s\nidle_timeout: 2000ms\nexit_timeout: 0s\nread_header_timeout: 10s\ndeny_ranges: [8.8.8.0/24]\n")).unwrap()
        };
        write(1234, false);
        let cfg = source.load().unwrap();
        assert_eq!(cfg.listen, "[::1]:0".parse().unwrap());
        assert_eq!(cfg.connect_timeout_seconds, 90);
        assert_eq!(cfg.idle_timeout_seconds, 2);
        assert_eq!(cfg.header_read_timeout_seconds, 10);
        assert_eq!(cfg.shutdown_grace_seconds, 0);
        let policy = cfg.build_policy().unwrap();
        assert!(!policy.allows_destination("example.org", 443));
        assert!(policy.decide(Some("user"), "example.org", 443).allowed);
        assert!(!policy.allows_ip("8.8.8.8".parse().unwrap()));
        assert!(!policy.allows_ip("1.1.1.1".parse().unwrap()));
        write(5678, true);
        let next = source.load().unwrap();
        cfg.validate_reload(&next).unwrap();
        let policy = next.build_policy().unwrap();
        assert!(policy.allows_destination("example.org", 443));
        assert!(!policy.allows_destination("127.0.0.1", 443));
        assert!(!policy.allows_destination("example.org", 8080));
    }

    #[test]
    fn invalid_or_inexact_durations_fail() {
        for value in [
            "",
            "5",
            "-1s",
            "1s2",
            "100ms",
            "18446744073709551615h",
            "9999999999s",
        ] {
            assert!(seconds(value).is_err(), "{value}");
        }
    }

    #[test]
    fn go_tls_paths_and_bundle_defaults() {
        let tls: GoTls = serde_yaml_ng::from_str(
            "cert_file: server.pem\nclient_ca_files: [ca.pem]\ncrl_files: [crl.pem]",
        )
        .unwrap();
        let cfg = tls.convert().unwrap();
        assert_eq!(cfg.key, Path::new("server.pem"));
        assert_eq!(cfg.client_ca, Path::new("ca.pem"));
        assert_eq!(cfg.client_crl.unwrap(), Path::new("crl.pem"));
        for invalid in [
            "client_ca_files: []",
            "client_ca_files: [a,b]",
            "client_ca_files: [a]\ncrl_reload_interval: 1m",
        ] {
            assert!(
                serde_yaml_ng::from_str::<GoTls>(&format!("cert_file: bundle.pem\n{invalid}"))
                    .is_err()
            );
        }
    }
}
