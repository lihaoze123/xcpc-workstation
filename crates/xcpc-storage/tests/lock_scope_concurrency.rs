use std::collections::BTreeMap;
use std::convert::Infallible;
use std::sync::{Arc, Barrier};
use std::thread;

use xcpc_domain::{BoundProblem, ContestBinding, PracticeGroup, PracticeGroups, TrainingBindings};
use xcpc_storage::{Error, Workspace, init_workspace};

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
    assert!(
        !locks_dir.exists(),
        "read-only workspace must not create .xcpc/cache/locks/"
    );
}
