use kicad_monkey_core::{KiCadModelResolutionStatus, KiCadModelResolver, KiCadModelSearchContext};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// Tests run in parallel and the clock can repeat within one process, so each
/// folder also takes the next value of this counter.
static NEXT_ROOT: AtomicUsize = AtomicUsize::new(0);

fn root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "monkey-model-context-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    root
}

#[test]
fn explicit_snapshot_expansion_project_precedence_and_tail_policy() {
    let root = root();
    fs::write(root.join("body.step"), b"body").unwrap();
    let mut context = KiCadModelSearchContext {
        search_dirs: vec![root.clone()],
        resolve_wrl_siblings: false,
        ..Default::default()
    };
    context
        .variables
        .insert("MODELS".into(), root.to_string_lossy().into());
    context.variables.insert("KIPRJMOD".into(), "wrong".into());
    let resolver = KiCadModelResolver::from_context(&context).unwrap();
    context.variables.insert("MODELS".into(), "wrong".into());
    resolver
        .context()
        .variables
        .insert("MODELS".into(), "wrong".into());
    for locator in [
        "${MODELS}/body.step",
        "$MODELS/body.step",
        "%MODELS%/body.step",
        "${MISSING}/body.step",
        "${KIPRJMOD}/body.step",
    ] {
        let result = resolver.resolve(locator, Some(&root), 100).unwrap();
        assert_eq!(result.payload.as_deref(), Some(b"body".as_slice()));
        assert_eq!(result.resolved_name.as_deref(), Some("body.step"));
    }
    for locator in [
        "$MISSING/body.step",
        "%MISSING%/body.step",
        "${KIPRJMOD}/missing/body.step",
    ] {
        assert_ne!(
            resolver.resolve(locator, Some(&root), 100).unwrap().status,
            KiCadModelResolutionStatus::Resolved
        );
    }
    fs::remove_file(root.join("body.step")).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn recursive_search_exhausts_ambiguity_and_budget() {
    let root = root();
    for name in ["a", "b"] {
        fs::create_dir(root.join(name)).unwrap();
        fs::write(root.join(name).join("BODY.step"), b"body").unwrap();
    }
    let mut context = KiCadModelSearchContext {
        search_dirs: vec![root.clone()],
        ..Default::default()
    };
    let resolver = KiCadModelResolver::from_context(&context).unwrap();
    assert!(
        resolver
            .resolve("body.step", None, 100)
            .unwrap_err()
            .contains("Ambiguous")
    );
    context.max_search_entries = 1;
    let resolver = KiCadModelResolver::from_context(&context).unwrap();
    assert!(
        resolver
            .resolve("body.step", None, 100)
            .unwrap_err()
            .contains("entry limit")
    );
    for name in ["a", "b"] {
        fs::remove_file(root.join(name).join("BODY.step")).unwrap();
        fs::remove_dir(root.join(name)).unwrap();
    }
    fs::remove_dir(root).unwrap();
}

#[test]
fn byte_bounds_and_sibling_policy_are_explicit() {
    let root = root();
    fs::write(root.join("body.step"), b"body").unwrap();
    for siblings in [false, true] {
        let resolver = KiCadModelResolver::from_context(&KiCadModelSearchContext {
            resolve_wrl_siblings: siblings,
            ..Default::default()
        })
        .unwrap();
        let result = resolver.resolve("body.wrl", Some(&root), 100).unwrap();
        assert_eq!(
            result.status == KiCadModelResolutionStatus::Resolved,
            siblings
        );
        assert_eq!(result.via_sibling, siblings);
        assert!(
            resolver
                .resolve("body.step", Some(&root), 3)
                .unwrap_err()
                .contains("file limit")
        );
    }
    fs::write(root.join("body.step"), b"").unwrap();
    let resolver = KiCadModelResolver::from_context(&KiCadModelSearchContext::default()).unwrap();
    assert!(
        resolver
            .resolve("body.step", Some(&root), 100)
            .unwrap_err()
            .contains("empty")
    );
    fs::remove_file(root.join("body.step")).unwrap();
    fs::remove_dir(root).unwrap();
}
