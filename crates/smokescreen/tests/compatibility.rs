//! Independently expected ACL fixtures shared with the pinned Go adapter.
use egress_proxy_core::{Policy, RequestContext};
use serde::Deserialize;
use smokescreen_rs::Config;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Corpus {
    policies: HashMap<String, String>,
    cases: Vec<Case>,
}
#[derive(Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Expected {
    result: String,
    project: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    policy: String,
    service: Option<String>,
    host: String,
    expected_go: Expected,
    expected_rust: Expected,
    difference: Option<String>,
}

#[test]
fn shared_upstream_acl_corpus() {
    // JSON is a YAML subset; use the application's existing parser dependency.
    let corpus: Corpus = serde_yaml_ng::from_str(include_str!("fixtures/acl.json")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("acl.yaml");
    let config: Config = toml::from_str(&format!(
        "listen = \"127.0.0.1:0\"\nacl_file = {:?}\n",
        path
    ))
    .unwrap();
    let mut ids = HashSet::new();
    let mut lines = Vec::new();
    for case in &corpus.cases {
        assert!(ids.insert(&case.id), "duplicate case: {}", case.id);
        if case.expected_go != case.expected_rust {
            assert!(
                case.difference
                    .as_ref()
                    .is_some_and(|text| !text.is_empty()),
                "unexplained exception: {}",
                case.id
            );
        } else {
            assert!(case.difference.is_none(), "stale exception: {}", case.id);
        }
        std::fs::write(&path, &corpus.policies[&case.policy]).unwrap();
        let actual = match config.build_policy() {
            Err(_) => Expected {
                result: "load_error".into(),
                project: String::new(),
            },
            Ok(policy) => {
                let context = RequestContext {
                    request_id: 1,
                    peer: "127.0.0.1:1234".parse().unwrap(),
                    identity: case.service.as_deref().map(Arc::from),
                    extensions: http::Extensions::new(),
                };
                let decision = policy.authorize(&context, &case.host, 443);
                Expected {
                    result: if !decision.allowed {
                        "deny"
                    } else if decision.would_deny {
                        "report"
                    } else {
                        "allow"
                    }
                    .into(),
                    project: decision.project.as_deref().unwrap_or("").into(),
                }
            }
        };
        assert_eq!(actual, case.expected_rust, "{}", case.id);
        lines.push(format!(
            "{}\t{}\t{}",
            case.id, actual.result, actual.project
        ));
    }
    if let Some(output) = std::env::var_os("SMOKESCREEN_RUST_ACL_RESULTS") {
        std::fs::write(output, lines.join("\n") + "\n").unwrap();
    }
}
