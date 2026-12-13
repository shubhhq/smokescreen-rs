use crate::ConfigError;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    net::IpAddr,
};

/// Exact names are hashed; wildcard patterns are compiled once at configuration load.
#[derive(Debug, Default)]
pub(crate) struct Domains {
    exact: HashSet<Box<str>>,
    subdomains: HashSet<Box<str>>,
    // Index both literal sides of a wildcard label. For "api.*.example.org",
    // the keys are "example.org" and "api". Only the middle label varies.
    labels: HashMap<Box<str>, LabelGroup>,
}
type LabelGroup = HashMap<Box<str>, Vec<Label>>;
#[derive(Debug)]
struct Label {
    prefix: Box<str>,
    suffix: Box<str>,
    registrable: Box<str>,
}
impl Domains {
    pub fn compile(patterns: &[String]) -> Result<Self, ConfigError> {
        let mut result = Self::default();
        for pattern in patterns {
            if !pattern.contains('*') {
                let host = canonical_host(pattern).ok_or_else(|| invalid(pattern))?;
                result.exact.insert(host.into_owned().into_boxed_str());
                continue;
            }
            if pattern.bytes().filter(|&b| b == b'*').count() != 1 {
                return Err(invalid(pattern));
            }
            if let Some(suffix) = pattern.strip_prefix("*.") {
                let host = canonical_host(suffix).ok_or_else(|| invalid(pattern))?;
                result.subdomains.insert(host.into_owned().into_boxed_str());
                continue;
            }
            // Label wildcards require normalized ASCII and a literal registrable suffix.
            let pattern = pattern.strip_suffix('.').unwrap_or(pattern);
            let labels: Vec<_> = pattern.split('.').collect();
            let index = labels
                .iter()
                .position(|label| label.contains('*'))
                .ok_or_else(|| invalid(pattern))?;
            let (prefix, suffix) = labels[index]
                .split_once('*')
                .ok_or_else(|| invalid(pattern))?;
            if index == labels.len() - 1
                || labels
                    .last()
                    .is_some_and(|label| label.bytes().all(|b| b.is_ascii_digit()))
                || (prefix.is_empty() && (index == 0 || !suffix.is_empty()))
                || labels[index].starts_with("xn--")
                || labels[index].len() > 63
                || !prefix.bytes().chain(suffix.bytes()).all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                })
            {
                return Err(invalid(pattern));
            }
            let rest = labels[index + 1..].join(".");
            let Some(registrable) = psl::domain_str(&rest) else {
                return Err(invalid(pattern));
            };
            if canonical_host(&rest).as_deref() != Some(rest.as_str()) {
                return Err(invalid(pattern));
            }
            let before = labels[..index].join(".");
            if index > 0 && canonical_host(&before).as_deref() != Some(before.as_str()) {
                return Err(invalid(pattern));
            }
            let example = pattern.replacen('*', "x", 1);
            if canonical_host(&example).as_deref() != Some(example.as_str())
                || psl::domain_str(&example) != Some(registrable)
            {
                return Err(invalid(pattern));
            }
            let label = Label {
                prefix: prefix.into(),
                suffix: suffix.into(),
                registrable: registrable.into(),
            };
            result
                .labels
                .entry(rest.into_boxed_str())
                .or_default()
                .entry(before.into_boxed_str())
                .or_default()
                .push(label);
        }
        Ok(result)
    }
    // v2 permits literal IP entries. They never bypass the application's
    // independent numeric destination check.
    pub fn compile_v2(patterns: Vec<String>) -> Result<Self, ConfigError> {
        let (ips, names): (Vec<_>, Vec<_>) = patterns
            .into_iter()
            .partition(|value| value.parse::<IpAddr>().is_ok());
        let mut result = Self::compile(&names)?;
        result
            .exact
            .extend(ips.into_iter().map(String::into_boxed_str));
        Ok(result)
    }
    pub fn matches(&self, host: &str, cross_public_suffix: bool) -> bool {
        if self.exact.contains(host) {
            return true;
        }
        if self.subdomains.is_empty() && self.labels.is_empty() {
            return false;
        }
        // Canonical hosts contain only nonempty ASCII labels. Borrow each
        // suffix at a dot boundary, so "*.example.org" excludes the apex.
        for (dot, _) in host.match_indices('.') {
            let rest = &host[dot + 1..];
            if self.subdomains.contains(rest) {
                return true;
            }
            let Some(group) = self.labels.get(rest) else {
                continue;
            };
            let left = &host[..dot];
            let (before, label) = left.rsplit_once('.').unwrap_or(("", left));
            let Some(patterns) = group.get(before) else {
                continue;
            };
            if patterns.iter().any(|p| {
                label.len() > p.prefix.len() + p.suffix.len()
                    && label.starts_with(p.prefix.as_ref())
                    && label.ends_with(p.suffix.as_ref())
                    && (cross_public_suffix
                        || psl::domain_str(host) == Some(p.registrable.as_ref()))
            }) {
                return true;
            }
        }
        false
    }
}
fn invalid(pattern: &str) -> ConfigError {
    ConfigError(format!("invalid domain pattern: {pattern}"))
}

/// Common normalized ASCII hosts borrow the input and allocate nothing.
pub(crate) fn canonical_host(host: &str) -> Option<Cow<'_, str>> {
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.is_empty() || host.parse::<IpAddr>().is_ok() {
        return None;
    }
    let normalized = if host.is_ascii() {
        if host.bytes().any(|b| b.is_ascii_uppercase()) {
            Cow::Owned(host.to_ascii_lowercase())
        } else {
            Cow::Borrowed(host)
        }
    } else {
        Cow::Owned(idna::domain_to_ascii(host).ok()?)
    };
    if normalized.len() > 253
        || normalized.parse::<IpAddr>().is_ok()
        || !normalized.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
    {
        return None;
    }
    Some(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn compile(pattern: &str) -> Domains {
        Domains::compile(&[pattern.to_owned()]).unwrap()
    }
    #[test]
    fn wildcard_forms_and_label_boundaries() {
        let domains = compile("*.example.com");
        assert!(domains.matches("a.b.example.com", false));
        assert!(!domains.matches("example.com", false));
        assert!(!domains.matches("evilexample.com", false));
        let domains = compile("api*-canary.example.com");
        assert!(domains.matches("api1-canary.example.com", false));
        assert!(!domains.matches("api-canary.example.com", false));
        assert!(!domains.matches("api1.x-canary.example.com", false));
        let domains = compile("access-analyzer.*.amazonaws.com");
        assert!(domains.matches("access-analyzer.us-west-2.amazonaws.com", false));
        assert!(!domains.matches("access-analyzer.us.east.amazonaws.com", false));
    }
    #[test]
    fn indexed_wildcards_keep_literal_sides_and_label_counts() {
        let patterns = [
            "*.Example.org",
            "api.*.example.net",
            "other.*.example.net",
            "svc.a*-dev.example.net",
            "svc.a*-prod.example.net",
            "svc*.example.com",
            "exact.test",
        ];
        let domains = Domains::compile(&patterns.map(String::from)).unwrap();
        for host in [
            "a.b.example.org",
            "api.x.example.net",
            "other.y.example.net",
            "svc.ab-dev.example.net",
            "svc.a1-prod.example.net",
            "svc1.example.com",
            "exact.test",
        ] {
            assert!(domains.matches(host, false), "{host}");
        }
        for host in [
            "example.org",
            "notexample.org",
            "api.example.net",
            "api.x.y.example.net",
            "z.api.x.example.net",
            "other.x.example.com",
            "svc.a-dev.example.net",
            "svc.ab-test.example.net",
            "svc.example.com",
            "svc1.example.net",
            "a.exact.test",
        ] {
            assert!(!domains.matches(host, false), "{host}");
        }
    }
    #[test]
    fn public_suffix_boundary_applies_to_allows_but_not_denies() {
        let domains = compile("access-analyzer.*.amazonaws.com");
        assert!(!domains.matches("access-analyzer.s3.amazonaws.com", false));
        assert!(domains.matches("access-analyzer.s3.amazonaws.com", true));
        for bad in [
            "*",
            "*.",
            "a*.*.example.com",
            "*api.example.com",
            "foo*.com",
            "foo*.github.io",
            "api*.compute.amazonaws.com",
            "xn--api*.example.com",
            "api*.127.0.0.1",
        ] {
            assert!(Domains::compile(&[bad.into()]).is_err(), "{bad}");
        }
    }
    #[test]
    fn canonical_ascii_borrows_and_idna_normalizes() {
        assert!(matches!(
            canonical_host("example.com"),
            Some(Cow::Borrowed(_))
        ));
        assert_eq!(
            canonical_host("EXAMPLE.COM.").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            canonical_host("bücher.example").as_deref(),
            Some("xn--bcher-kva.example")
        );
        assert!(canonical_host("127.0.0.1").is_none());
        assert!(canonical_host("１２７.０.０.１").is_none());
    }
}
