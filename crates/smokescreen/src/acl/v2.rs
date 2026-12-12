//! v2 uses nested allow entries and service-specific denials. Reject options
//! without a matching implementation instead of discarding them.
use super::{Acl, Action, ConfigError, Domains, Rule};
use serde::Deserialize;
use std::{collections::HashMap, sync::Arc};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Policy {
    version: String,
    #[serde(default)]
    services: Vec<Service>,
    default: Option<Service>,
    #[serde(default)]
    global: Global,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Global {
    #[serde(default)]
    allow: Vec<Entry>,
    #[serde(default)]
    deny: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Service {
    #[serde(default)]
    name: String,
    #[serde(default)]
    project: String,
    action: Action,
    #[serde(default)]
    allow: Vec<Entry>,
    #[serde(default)]
    deny: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    domains: Vec<String>,
}

fn allows(entries: Vec<Entry>) -> Result<Domains, ConfigError> {
    if entries.iter().any(|e| e.domains.is_empty()) {
        return Err(ConfigError("v2 allow entries require domains".into()));
    }
    Domains::compile_v2(
        entries
            .into_iter()
            .flat_map(|entry| entry.domains)
            .collect(),
    )
}

impl Service {
    fn compile(self) -> Result<Rule, ConfigError> {
        Ok(Rule {
            action: self.action,
            project: (!self.project.is_empty()).then(|| Arc::from(self.project)),
            domains: allows(self.allow)?,
            deny: Domains::compile_v2(self.deny)?,
        })
    }
}

pub(super) fn parse(input: &str) -> Result<Acl, ConfigError> {
    let policy: Policy = serde_yaml_ng::from_str(input)
        .map_err(|e| ConfigError(format!("invalid v2 ACL YAML: {e}")))?;
    if policy.version != "v2" || (policy.services.is_empty() && policy.default.is_none()) {
        return Err(ConfigError(
            "v2 ACL requires a service or default rule".into(),
        ));
    }
    if policy.default.as_ref().is_some_and(|s| !s.name.is_empty()) {
        return Err(ConfigError("v2 default cannot have a name".into()));
    }
    let mut services = HashMap::new();
    for service in policy.services {
        if service.name.is_empty() || services.contains_key(&service.name) {
            return Err(ConfigError(format!(
                "empty or duplicate v2 service name: {}",
                service.name
            )));
        }
        services.insert(service.name.clone(), service.compile()?);
    }
    Ok(Acl {
        services,
        default: policy.default.map(Service::compile).transpose()?,
        allow: allows(policy.global.allow)?,
        deny: Domains::compile_v2(policy.global.deny)?,
        cross_public_suffix: false,
        global_deny_first: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_deny_precedes_global_allow_and_default_is_separate() {
        let acl = parse(
            r#"
version: v2
services:
  - name: billing
    project: payments
    action: enforce
    allow: [{domains: [api.example.org, 127.0.0.1]}]
    deny: [blocked.example.org]
global:
  allow: [{domains: [blocked.example.org, shared.example.org]}]
  deny: [denied.example.org]
default: {action: report}
"#,
        )
        .unwrap();
        let decision = acl.decide(Some("billing"), "api.example.org");
        assert!(decision.allowed);
        assert_eq!(decision.project.as_deref(), Some("payments"));
        assert!(!acl.decide(Some("billing"), "blocked.example.org").allowed);
        assert!(acl.decide(Some("billing"), "shared.example.org").allowed);
        assert!(!acl.decide(Some("billing"), "other.example.org").allowed);
        assert!(!acl.decide(None, "denied.example.org").allowed);
        assert!(acl.decide(None, "other.example.org").would_deny);
    }

    #[test]
    fn rejects_unsupported_or_ambiguous_rules() {
        for rule in [
            "name: x",
            "allow: [{domains: []}]",
            "proxies: [proxy.example.org]",
            "allow: [{domains: [example.org], mitm: {}}]",
            "allow: [{domains: [example.org], override_global_policy: true}]",
            "allowed_domains: [example.org]",
        ] {
            assert!(
                Acl::from_yaml(&format!(
                    "version: v2\ndefault:\n  action: enforce\n  {rule}"
                ))
                .is_err(),
                "{rule}"
            );
        }
    }
}
