use super::*;
use tempfile::TempDir;

struct Store {
    _tmp: TempDir,
    lib: Skills,
    key: SkillKey,
    dest: Operation,
    path: PathBuf,
}
impl Store {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let source = Root::user("codex", &tmp.path().join("codex"));
        let target = Root::user("claude", &tmp.path().join("claude"));
        let system = Root {
            app: "codex-system",
            path: source.path.join(".system"),
            builtin: true,
        };
        let path = source.path.join("fixture");
        fs::create_dir_all(path.join("scripts")).unwrap();
        fs::create_dir_all(path.join("empty")).unwrap();
        fs::write(
            path.join("SKILL.md"),
            "---\r\nname: fixture\r\ndescription: >-\r\n  Run the\r\n  sample\r\n---\r\n# Sample",
        )
        .unwrap();
        fs::write(path.join("scripts/run"), [0, 1, 255]).unwrap();
        fs::write(path.join(".config"), "hidden").unwrap();
        let key = SkillKey {
            app: "codex".into(),
            dir: "fixture".into(),
            disabled: false,
        };
        Self {
            _tmp: tmp,
            lib: Skills {
                roots: vec![source, target, system],
                warnings: vec![],
            },
            key,
            dest: Operation::Copy {
                to: "claude".into(),
            },
            path,
        }
    }
}
#[test]
fn copy_whole_tree_then_disable_and_restore() {
    let f = Store::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(
            f.path.join("scripts/run"),
            fs::Permissions::from_mode(0o750),
        )
        .unwrap();
    }
    let p = f.lib.preview(&f.key).unwrap();
    assert_eq!(p.skill.description, "Run the sample");
    assert_eq!(p.files.len(), 3);
    assert_eq!(p.targets, ["claude"]);
    let to = f.lib.apply(&f.key, &f.dest, &p.version).unwrap();
    assert!(to.join("empty").is_dir());
    assert!(to.join(".config").is_file());
    assert_eq!(fs::read(to.join("scripts/run")).unwrap(), [0, 1, 255]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(to.join("scripts/run"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o750
        );
    }
    assert!(f.lib.preview(&f.key).unwrap().targets.is_empty());
    assert!(f.lib.apply(&f.key, &f.dest, &p.version).is_err());
    let key = SkillKey {
        app: "claude".into(),
        ..f.key.clone()
    };
    let moved = f.lib.apply(&key, &Operation::Disable, &p.version).unwrap();
    assert!(!to.exists() && moved.exists() && f.path.exists());
    assert!(f.lib.apply(&f.key, &f.dest, &p.version).is_err());
    let disabled = SkillKey {
        disabled: true,
        ..key
    };
    let restored = f
        .lib
        .apply(&disabled, &Operation::Enable, &p.version)
        .unwrap();
    assert_eq!(restored, to);
    assert_eq!(f.lib.list().items.len(), 2);
}
#[test]
fn rejects_changed_input_and_never_replaces_foreign_directories() {
    let f = Store::new();
    let p = f.lib.preview(&f.key).unwrap();
    let to = f.lib.destination(&p.skill, &f.dest).unwrap();
    fs::write(f.path.join("scripts/run"), [4, 5, 6]).unwrap();
    assert!(f.lib.apply(&f.key, &f.dest, &p.version).is_err());
    assert!(!to.exists());
    assert_eq!(fs::read_dir(to.parent().unwrap()).unwrap().count(), 0);
    fs::create_dir(&to).unwrap();
    assert!(publish(&f.path, &to).is_err());
    assert!(f.path.join("SKILL.md").is_file());
    assert_eq!(fs::read_dir(&to).unwrap().count(), 0);
}
#[test]
fn rejects_traversal_and_protects_builtins() {
    let f = Store::new();
    for dir in [
        "",
        "..",
        "../fixture",
        "/tmp",
        ".system",
        "a/b",
        "a\\b",
        "a:bad",
    ] {
        assert!(f
            .lib
            .preview(&SkillKey {
                dir: dir.into(),
                ..f.key.clone()
            })
            .is_err());
    }
    let system = f.lib.root("codex-system").unwrap().path.join("builtin");
    fs::create_dir_all(&system).unwrap();
    fs::write(system.join("SKILL.md"), "test").unwrap();
    let key = SkillKey {
        app: "codex-system".into(),
        dir: "builtin".into(),
        disabled: false,
    };
    let p = f.lib.preview(&key).unwrap();
    assert!(p.skill.builtin);
    assert!(f.lib.apply(&key, &Operation::Disable, &p.version).is_err());
    assert!(f
        .lib
        .apply(
            &f.key,
            &Operation::Copy {
                to: "codex-system".into()
            },
            &p.version
        )
        .is_err());
}
#[cfg(unix)]
#[test]
fn rejects_links_in_packages_or_at_destination() {
    use std::os::unix::fs::symlink;
    let f = Store::new();
    let p = f.lib.preview(&f.key).unwrap();
    let to = f.lib.destination(&p.skill, &f.dest).unwrap();
    symlink("SKILL.md", f.path.join("pointer")).unwrap();
    assert!(f.lib.preview(&f.key).is_err());
    assert!(f.lib.apply(&f.key, &f.dest, &p.version).is_err());
    fs::remove_file(f.path.join("pointer")).unwrap();
    symlink("absent", &to).unwrap();
    assert!(f.lib.apply(&f.key, &f.dest, &p.version).is_err());
    assert!(to.is_symlink());
}

#[test]
fn renamed_folder_with_same_manifest_name_blocks_copy_even_when_disabled() {
    let f = Store::new();
    let preview = f.lib.preview(&f.key).unwrap();
    let target = f.lib.root("claude").unwrap();
    for disabled in [false, true] {
        let other = target.directory(disabled).join("another-folder");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("SKILL.md"), "---\nname: Fixture\n---\n").unwrap();
        assert!(f.lib.preview(&f.key).unwrap().targets.is_empty());
        assert!(f.lib.apply(&f.key, &f.dest, &preview.version).is_err());
        assert!(!target.path.join("fixture").exists());
        fs::remove_dir_all(&other).unwrap();
    }
}
