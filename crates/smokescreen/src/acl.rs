mod v2;
use crate::{ConfigError, glob::Domains};
use egress_proxy_core::Decision;
use serde::Deserialize;
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Enforce,
    Report,
    Open,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleConfig {
    pub action: Action,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub allowed_domains: Vec<String>,
}
#[derive(Debug)]
struct Rule {
    action: Action,
    project: Option<Arc<str>>,
    domains: Domains,
    deny: Domains,
}
impl Rule {
    fn compile(config: RuleConfig) -> Result<Self, ConfigError> {
        Ok(Self {
            action: config.action,
            project: (!config.project.is_empty()).then(|| Arc::from(config.project)),
            domains: Domains::compile(&config.allowed_domains)?,
            deny: Domains::default(),
        })
    }
}
#[derive(Debug)]
pub(crate) struct Acl {
    services: HashMap<String, Rule>,
    default: Option<Rule>,
    allow: Domains,
    deny: Domains,
    cross_public_suffix: bool,
    global_deny_first: bool,
}
impl Acl {
    pub fn compile(
        services: HashMap<String, RuleConfig>,
        default: Option<RuleConfig>,
        allow: &[String],
        deny: &[String],
        cross_public_suffix: bool,
    ) -> Result<Self, ConfigError> {
        let mut compiled = HashMap::with_capacity(services.len());
        for (name, rule) in services {
            if name.is_empty() {
                return Err(ConfigError("service name must not be empty".into()));
            }
            compiled.insert(name, Rule::compile(rule)?);
        }
        Ok(Self {
            services: compiled,
            default: default.map(Rule::compile).transpose()?,
            allow: Domains::compile(allow)?,
            deny: Domains::compile(deny)?,
            cross_public_suffix,
            global_deny_first: false,
        })
    }
    pub fn decide(&self, identity: Option<&str>, host: &str) -> Decision {
        let Some(rule) = identity
            .and_then(|name| self.services.get(name))
            .or(self.default.as_ref())
        else {
            return Decision::deny("no rule matched");
        };
        // v1 service allows override global denies. v2 exceptions must be explicit
        // and are currently rejected by the parser.
        let mut decision = if rule.deny.matches(host, true) {
            Decision::deny("host matched denied domain in rule")
        } else if self.global_deny_first && self.deny.matches(host, true) {
            Decision::deny("host matched rule in global deny list")
        } else if rule.domains.matches(host, self.cross_public_suffix) {
            Decision::allow("host matched allowed domain in rule")
        } else if !self.global_deny_first && self.deny.matches(host, true) {
            Decision::deny("host matched rule in global deny list")
        } else if self.allow.matches(host, self.cross_public_suffix) {
            Decision::allow("host matched rule in global allow list")
        } else {
            match rule.action {
                Action::Enforce => Decision::deny("rule has enforce policy"),
                Action::Report => {
                    let mut decision = Decision::allow("rule has allow and report policy");
                    decision.would_deny = true;
                    decision
                }
                Action::Open => Decision::allow("rule has open enforcement policy"),
            }
        };
        decision.project = rule.project.clone();
        decision
    }
    pub fn from_yaml(input: &str) -> Result<Self, ConfigError> {
        #[derive(Deserialize)]
        struct Header {
            version: String,
        }
        let header: Header = serde_yaml_ng::from_str(input)
            .map_err(|err| ConfigError(format!("invalid ACL YAML: {err}")))?;
        if header.version == "v2" {
            return v2::parse(input);
        }
        let yaml: YamlAcl = serde_yaml_ng::from_str(input)
            .map_err(|err| ConfigError(format!("invalid v1 ACL YAML: {err}")))?;
        if yaml.version != "v1" {
            return Err(ConfigError("ACL version must be v1 or v2".into()));
        }
        let services = yaml
            .services
            .ok_or_else(|| ConfigError("v1 ACL requires services list".into()))?;
        let mut rules = HashMap::with_capacity(services.len());
        for service in services {
            let name = service.name.clone();
            let rule = service.into_rule()?;
            if rules.insert(name.clone(), rule).is_some() {
                return Err(ConfigError(format!("duplicate ACL service: {name}")));
            }
        }
        Self::compile(
            rules,
            yaml.default.map(YamlRule::into_rule).transpose()?,
            &yaml.global_allow_list,
            &yaml.global_deny_list,
            yaml.unsafe_allow_wildcards_across_public_suffixes,
        )
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct YamlAcl {
    version: String,
    services: Option<Vec<YamlRule>>,
    #[serde(default)]
    default: Option<YamlRule>,
    #[serde(default)]
    global_allow_list: Vec<String>,
    #[serde(default)]
    global_deny_list: Vec<String>,
    #[serde(default)]
    unsafe_allow_wildcards_across_public_suffixes: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct YamlRule {
    #[serde(default)]
    name: String,
    action: Action,
    #[serde(default)]
    project: String,
    #[serde(default)]
    allowed_domains: Vec<String>,
    #[serde(default)]
    mitm_domains: Vec<serde_yaml_ng::Value>,
    #[serde(default)]
    allowed_external_proxies: Vec<String>,
}
impl YamlRule {
    fn into_rule(self) -> Result<RuleConfig, ConfigError> {
        if !self.mitm_domains.is_empty() || !self.allowed_external_proxies.is_empty() {
            return Err(ConfigError(
                "MITM and external proxy ACL settings are not implemented".into(),
            ));
        }
        Ok(RuleConfig {
            action: self.action,
            project: self.project,
            allowed_domains: self.allowed_domains,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn acl() -> Acl {
        Acl::from_yaml(
            r#"
version: v1
services:
  - name: enforced
    project: billing
    action: enforce
    allowed_domains: [override.example.com]
  - name: reported
    action: report
  - name: opened
    action: open
global_allow_list: [global.example.com, both.example.com]
global_deny_list: [override.example.com, both.example.com, blocked.example.com]
"#,
        )
        .unwrap()
    }
    #[test]
    fn upstream_priority_and_modes() {
        let acl = acl();
        let allowed = acl.decide(Some("enforced"), "override.example.com");
        assert!(allowed.allowed);
        assert_eq!(allowed.project.as_deref(), Some("billing"));
        assert!(!acl.decide(Some("enforced"), "both.example.com").allowed);
        assert!(acl.decide(Some("enforced"), "global.example.com").allowed);
        assert!(!acl.decide(Some("enforced"), "missing.example.com").allowed);
        let reported = acl.decide(Some("reported"), "missing.example.com");
        assert!(reported.allowed && reported.would_deny);
        assert!(!acl.decide(Some("reported"), "blocked.example.com").allowed);
        let opened = acl.decide(Some("opened"), "missing.example.com");
        assert!(opened.allowed && !opened.would_deny);
        assert!(!acl.decide(Some("opened"), "blocked.example.com").allowed);
        assert!(!acl.decide(Some("unknown"), "global.example.com").allowed);
        assert!(!acl.decide(None, "global.example.com").allowed);
    }
    #[test]
    fn default_rule_applies_to_unknown_and_anonymous_clients() {
        let acl =
            Acl::from_yaml("version: v1\nservices: []\ndefault:\n  action: report\n").unwrap();
        assert!(acl.decide(None, "example.com").would_deny);
        assert!(acl.decide(Some("unknown"), "example.com").would_deny);
    }
    #[test]
    fn rejects_invalid_or_unsupported_yaml() {
        for yaml in [
            "version: v2\nservices: []",
            "version: v1",
            "version: v1\nservices: [{name: a, action: bad}]",
            "version: v1\nservices: [{name: a, action: open}, {name: a, action: report}]",
            "version: v1\nservices: [{name: '', action: open}]",
            "version: v1\nservices: [{name: a, action: open, mitm_domains: [{domain: example.com}]}]",
            "version: v1\nservices: [{name: a, action: open, allowed_external_proxies: [proxy.example.com]}]",
            "version: v1\nservices: []\nunknown: true",
        ] {
            assert!(Acl::from_yaml(yaml).is_err(), "{yaml}");
        }
    }
}
