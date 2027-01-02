use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::{Arc, Barrier};
use std::thread;

use xcpc_domain::{
    BoundProblem, ContestBinding, Patch, PracticeGroup, PracticeGroups, TemplateOptionValue,
    TemplateOptionsPatch, TrainingBindings, TrainingLogEntry, TrainingLogStatus,
};
use xcpc_storage::{
    Error, Workspace, WorkspaceAppearanceProfile, WorkspaceExtensionPlugin,
    WorkspaceExtensionsProfile, WorkspaceInfoConfig, WorkspacePracticeProfile, WorkspaceProfile,
    init_workspace,
};

#[test]
fn concurrent_update_training_bindings_preserves_all_contests() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(init_workspace(dir.path()).unwrap());
    let threads = 8;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::with_capacity(threads);

    for i in 0..threads {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let contest_id = format!("contest-{i}");
            let mut problems = BTreeMap::new();
            problems.insert(
                "A".to_owned(),
                BoundProblem {
                    url: format!("https://codeforces.com/contest/{}/problem/A", 1900 + i),
                    platform: Some("codeforces".to_owned()),
                    id: Some(format!("{}A", 1900 + i)),
                    manual: true,
                },
            );
            ws.update_training_bindings(|bindings| -> Result<(), Infallible> {
                bindings.contests.insert(
                    contest_id,
                    ContestBinding {
                        url: format!("https://codeforces.com/contest/{}", 1900 + i),
                        problems,
                    },
                );
                Ok(())
            })
            .unwrap()
            .unwrap();
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let final_bindings = ws.read_training_bindings().unwrap();
    assert_eq!(final_bindings.contests.len(), threads);
    for i in 0..threads {
        let cid = format!("contest-{i}");
        assert!(
            final_bindings.contests.contains_key(&cid),
            "missing contest binding {cid}"
        );
    }
}

#[test]
fn concurrent_update_practice_groups_preserves_all_groups() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(init_workspace(dir.path()).unwrap());
    let threads = 8;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::with_capacity(threads);

    for i in 0..threads {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let group_name = format!("Group {i}");
            ws.update_practice_groups(|groups| -> Result<(), Infallible> {
                groups.groups.push(PracticeGroup {
                    name: group_name,
                    keys: vec![format!("codeforces:{}a", 1900 + i)],
                });
                Ok(())
            })
            .unwrap()
            .unwrap();
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let final_groups = ws.read_practice_groups().unwrap();
    assert_eq!(final_groups.groups.len(), threads);
    for i in 0..threads {
        let expected = format!("Group {i}");
        assert!(
            final_groups.groups.iter().any(|g| g.name == expected),
            "missing practice group {expected}"
        );
    }
}

#[test]
fn read_only_workspace_rejects_locks_and_updates_without_creating_lock_dir() {
    let dir = tempfile::tempdir().unwrap();
    init_workspace(dir.path()).unwrap();
    let locks_dir = dir.path().join(".xcpc/cache/locks");
    assert!(!locks_dir.exists());

    let ro = Workspace::open(dir.path(), true).unwrap();
    assert!(matches!(ro.lock_scope("any-scope"), Err(Error::ReadOnly)));
    assert!(matches!(
        ro.write_training_bindings(&TrainingBindings::default()),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        ro.update_training_bindings(|_| -> Result<(), Infallible> { Ok(()) }),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        ro.write_practice_groups(&PracticeGroups::default()),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        ro.update_practice_groups(|_| -> Result<(), Infallible> { Ok(()) }),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(ro.create_group("dp"), Err(Error::ReadOnly)));
    assert!(matches!(
        ro.ensure_group_registered("dp"),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        ro.update_workspace_templates(
            &Patch::Set("olymp-classic".to_owned()),
            &Patch::Keep,
            &BTreeMap::new()
        ),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        ro.write_workspace_profile(&WorkspaceProfile::default()),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        ro.update_workspace_profile(|_| -> Result<(), Infallible> { Ok(()) }),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        ro.write_workspace_info_config(&WorkspaceInfoConfig::default()),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        ro.append_training_log_with(|_| TrainingLogEntry {
            at: "2026-06-01T00:00:00Z".to_owned(),
            status: TrainingLogStatus::Todo,
            problem_id: None,
            source: None,
            title: Some("A+B".to_owned()),
            platform: None,
            url: None,
            difficulty: None,
            tags: Vec::new(),
            note: None,
        }),
        Err(Error::ReadOnly)
    ));
    assert!(!ro.write_snippets_header_filtered(&[], &[]).unwrap());
    assert!(
        !locks_dir.exists(),
        "read-only workspace must not create .xcpc/cache/locks/"
    );
}

#[test]
fn concurrent_create_group_preserves_all_groups() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(init_workspace(dir.path()).unwrap());
    let threads = 16;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::with_capacity(threads);

    for i in 0..threads {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            ws.create_group(&format!("Group-{i:02}")).unwrap();
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let groups = ws.workspace_groups();
    assert_eq!(groups.len(), threads);
    for i in 0..threads {
        let expected = format!("Group-{i:02}");
        assert!(
            groups.iter().any(|g| g == &expected),
            "missing group {expected}"
        );
    }
}

#[test]
fn concurrent_update_workspace_templates_preserves_all_options() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(init_workspace(dir.path()).unwrap());
    let threads = 8;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::with_capacity(threads);

    for i in 0..threads {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let mut opts = BTreeMap::new();
            let mut patch = TemplateOptionsPatch::default();
            patch.insert(
                format!("opt-{i}"),
                Patch::Set(TemplateOptionValue::String(format!("val-{i}"))),
            );
            opts.insert("olymp-classic".to_owned(), patch);
            ws.update_workspace_templates(&Patch::Keep, &Patch::Keep, &opts)
                .unwrap();
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let raw = ws.read_text("workspace.toml").unwrap();
    for i in 0..threads {
        assert!(
            raw.contains(&format!("opt-{i}")) && raw.contains(&format!("val-{i}")),
            "missing option opt-{i} in workspace.toml:\n{raw}"
        );
    }
}

#[test]
fn concurrent_update_workspace_profile_preserves_all_sections() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(init_workspace(dir.path()).unwrap());
    let barrier = Arc::new(Barrier::new(4));
    let mut handles = Vec::new();

    {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            ws.update_workspace_profile(|p| -> Result<(), Infallible> {
                p.appearance = Some(WorkspaceAppearanceProfile {
                    language: Some("en".to_owned()),
                    theme_preset: Some("paper".to_owned()),
                    ..Default::default()
                });
                Ok(())
            })
            .unwrap()
            .unwrap();
        }));
    }
    {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            ws.update_workspace_profile(|p| -> Result<(), Infallible> {
                p.practice = Some(WorkspacePracticeProfile {
                    source_file_template: Some("{problem}.cpp".to_owned()),
                    ..Default::default()
                });
                Ok(())
            })
            .unwrap()
            .unwrap();
        }));
    }
    {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            ws.update_workspace_profile(|p| -> Result<(), Infallible> {
                p.accounts
                    .insert("codeforces".to_owned(), "tourist".to_owned());
                Ok(())
            })
            .unwrap()
            .unwrap();
        }));
    }
    {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            ws.update_workspace_profile(|p| -> Result<(), Infallible> {
                p.extensions = Some(WorkspaceExtensionsProfile {
                    repos: Vec::new(),
                    plugins: vec![WorkspaceExtensionPlugin {
                        id: "demo-plugin".to_owned(),
                        enabled: true,
                    }],
                });
                Ok(())
            })
            .unwrap()
            .unwrap();
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let profile = ws.read_workspace_profile().unwrap().unwrap();
    assert_eq!(
        profile
            .appearance
            .as_ref()
            .and_then(|a| a.language.as_deref()),
        Some("en")
    );
    assert_eq!(
        profile
            .practice
            .as_ref()
            .and_then(|p| p.source_file_template.as_deref()),
        Some("{problem}.cpp")
    );
    assert_eq!(
        profile.accounts.get("codeforces").map(String::as_str),
        Some("tourist")
    );
    assert_eq!(
        profile.extensions.as_ref().map(|e| e.plugins.len()),
        Some(1)
    );
}

#[test]
fn concurrent_append_training_log_with_sees_all_prior_appends() {
    let dir = tempfile::tempdir().unwrap();
    let ws = Arc::new(init_workspace(dir.path()).unwrap());
    let threads = 12;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::with_capacity(threads);

    for i in 0..threads {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            ws.append_training_log_with(|logs| TrainingLogEntry {
                at: format!("2026-06-01T00:00:{i:02}Z"),
                status: TrainingLogStatus::Todo,
                problem_id: None,
                source: None,
                title: Some(format!("seq-{}", logs.len())),
                platform: None,
                url: None,
                difficulty: None,
                tags: Vec::new(),
                note: None,
            })
            .unwrap();
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let logs = ws.read_training_logs().unwrap();
    assert_eq!(logs.len(), threads);
    for (idx, entry) in logs.iter().enumerate() {
        assert_eq!(
            entry.title.as_deref(),
            Some(format!("seq-{idx}").as_str()),
            "append_training_log_with must see every preceding append under the lock"
        );
    }
}
