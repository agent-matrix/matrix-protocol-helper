use super::*;
use std::fs;

const CATALOG: &str = include_str!("../tests/fixtures/catalog.json");

fn request() -> InstallRequest {
    parse_and_sanitize_link("matrix://install?id=hello-mcp&entity=hello-mcp").unwrap()
}

fn fixture(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("review-{}-{test}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::create_dir(dir.join("hello-mcp")).unwrap();
    fs::write(dir.join("catalog.json"), CATALOG).unwrap();
    fs::write(dir.join("review.lock"), []).unwrap();
    dir
}

#[test]
fn no_ambiguous_request() {
    for link in [
        "https://install?id=x",
        "matrix://run?id=x",
        "matrix://install?id=",
        "matrix://install?id=%20",
        "matrix://install?id=--force",
        "matrix://install?id=a&id=b",
        "matrix://install?id=a&entity=b",
        "matrix://install?id=a&alias=x&alias=y",
        "matrix://install?id=x&alias=--force",
        "matrix://install?id=a&hub=https://api.matrixhub.io.evil",
        "matrix://install?id=a&target=elsewhere",
        "matrix://install?id=a%0d%0a",
        "matrix://install?id=x&yes=1",
        "matrix://user@install?id=x",
    ] {
        assert!(parse_and_sanitize_link(link).is_err(), "{link}");
    }
    assert!(parse_and_sanitize_link("matrix://install?id=tool%3Ax&entity=tool:x&alias=").is_ok());
}

#[test]
fn cancel_leaves_config_untouched_and_unlocks() {
    let dir = fixture("cancel");
    let gate = Gate::default();
    let config = dir.join("aliases.json");
    fs::write(&config, b"{\"mine\":true}\n").unwrap();
    for _ in 0..2 {
        let result = gate.run(
            request(),
            &dir,
            || std::env::current_exe().ok(),
            |text| {
                assert!(text.contains("0.1.0") && text.contains("temporary-home/lm-hello"));
                let second = Gate::default().run(request(), &dir, || panic!(), |_| panic!(), |_| panic!());
                assert_eq!(second, Ok(Outcome::Busy));
                false
            },
            |_| panic!("cancelled"),
        );
        assert_eq!(result, Ok(Outcome::Cancelled));
    }
    assert_eq!(fs::read(config).unwrap(), b"{\"mine\":true}\n");
    assert_eq!(fs::read_to_string(dir.join("catalog.json")).unwrap(), CATALOG);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn updated_snapshot_requires_new_consent_and_only_one_dispatch() {
    let dir = fixture("changed");
    let gate = Gate::default();
    let mut reviews = Vec::new();
    let mut launches = Vec::new();
    let result = gate.review(
        || resolve(&request(), &dir, std::env::current_exe().ok()),
        |preview| {
            reviews.push(preview.release.version.clone());
            assert_eq!(gate.review(|| panic!(), |_| panic!(), |_| panic!()), Ok(Outcome::Busy));
            fs::write(dir.join("catalog.json"), CATALOG.replace("0.1.0", "0.2.0")).unwrap();
            true
        },
        |approved| {
            launches.push(approved.release.version.clone());
            assert_eq!(approved.install(|_| panic!()), Err(UNSUPPORTED));
            Ok(())
        },
    );
    assert_eq!(result, Ok(Outcome::Installed));
    assert_eq!(reviews, ["0.1.0", "0.2.0"]);
    assert_eq!(launches, ["0.2.0"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn changed_digest_can_be_declined() {
    let dir = fixture("digest");
    let mut count = 0;
    let result = Gate::default().review(
        || resolve(&request(), &dir, std::env::current_exe().ok()),
        |_| {
            count += 1;
            fs::write(dir.join("catalog.json"), CATALOG.replace("504ce", "00000")).unwrap();
            count == 1
        },
        |_| panic!("no consent for changed bytes"),
    );
    assert_eq!(result, Ok(Outcome::Cancelled));
    assert_eq!(count, 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pinned_or_missing_release_cannot_drift() {
    let dir = fixture("withdrawn");
    let req = parse_and_sanitize_link("matrix://install?id=hello-mcp@0.1.0").unwrap();
    let result = Gate::default().run(
        req,
        &dir,
        || std::env::current_exe().ok(),
        |_| {
            fs::write(dir.join("catalog.json"), CATALOG.replace("0.1.0", "0.2.0")).unwrap();
            true
        },
        |_| panic!(),
    );
    assert_eq!(result, Err(MISSING));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "requires an offline review directory and the paired CLI build"]
fn paired_first_call() {
    let dir = PathBuf::from(std::env::var_os("MATRIX_INSTALL_REVIEW_DIR").unwrap());
    let result = Gate::default().run(
        request(),
        &dir,
        || std::env::var_os("MATRIX_TEST_CLI").map(PathBuf::from),
        |text| text.contains(DIGEST),
        |path| Command::new(path),
    );
    assert_eq!(result, Ok(Outcome::Installed));
}

#[test]
fn accepts_entity_param() {
    let r = parse_and_sanitize_link(
        "matrix://install?entity=mcp.io-github-x.stdio.abc@1.0.1&alias=watsonx",
    )
    .unwrap();
    assert_eq!(r.entity, "mcp.io-github-x.stdio.abc@1.0.1");
    assert_eq!(r.alias.as_deref(), Some("watsonx"));
    assert!(r.hub.is_none());
}

#[test]
fn accepts_id_param_from_matrixhub_resultcard() {
    // matrixhub.io ResultCard / InstallCTA emit `id=` instead of `entity=`.
    let r = parse_and_sanitize_link("matrix://install?id=tool.io-github-x.abc@1.0.1&alias=my-tool")
        .unwrap();
    assert_eq!(r.entity, "tool.io-github-x.abc@1.0.1");
    assert_eq!(r.alias.as_deref(), Some("my-tool"));
}

#[test]
fn equivalent_entity_spellings_only() {
    assert!(parse_and_sanitize_link("matrix://install?entity=AAA&id=BBB&alias=a").is_err());
    assert!(parse_and_sanitize_link("matrix://install?entity=AAA&id=AAA&alias=a").is_ok());
}

#[test]
fn alias_is_optional() {
    // matrixhub.io InstallCTA omits alias entirely.
    let r = parse_and_sanitize_link("matrix://install?id=tool:x@1.0.0").unwrap();
    assert_eq!(r.entity, "tool:x@1.0.0");
    assert!(r.alias.is_none());
    // An explicitly empty alias is also treated as absent.
    let r2 = parse_and_sanitize_link("matrix://install?id=tool:x@1.0.0&alias=").unwrap();
    assert!(r2.alias.is_none());
}

#[test]
fn rejects_wrong_scheme_and_host() {
    assert!(parse_and_sanitize_link("https://install?id=x").is_err());
    assert!(parse_and_sanitize_link("matrix://run?id=x").is_err());
}

#[test]
fn rejects_missing_entity_and_id() {
    assert!(parse_and_sanitize_link("matrix://install?alias=a").is_err());
}

#[test]
fn rejects_alias_injection_and_overlong() {
    // Shell metacharacters / spaces are rejected (defense in depth — the
    // alias is also never passed through a shell).
    assert!(parse_and_sanitize_link("matrix://install?id=x&alias=a;rm%20-rf%20/").is_err());
    assert!(parse_and_sanitize_link("matrix://install?id=x&alias=a%20b").is_err());
    let long = "a".repeat(65);
    assert!(parse_and_sanitize_link(&format!("matrix://install?id=x&alias={long}")).is_err());
}

#[test]
fn validates_hub_override() {
    let ok =
        parse_and_sanitize_link("matrix://install?id=x&alias=a&hub=https://api.matrixhub.io")
            .unwrap();
    assert_eq!(ok.hub.as_deref(), Some("https://api.matrixhub.io"));
    assert!(parse_and_sanitize_link("matrix://install?id=x&alias=a&hub=ftp://evil").is_err());
}

#[test]
fn rejects_overlong_entity() {
    let long = "a".repeat(257);
    assert!(parse_and_sanitize_link(&format!("matrix://install?id={long}&alias=a")).is_err());
}

#[test]
fn lock_is_free_again_while_other_processes_start() {
    let dir = fixture("spawning");
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = Command::new(std::env::current_exe().unwrap()).arg("--list")
                        .stdout(Stdio::null()).stderr(Stdio::null()).status();
                }
            });
        }
        let gate = Gate::default();
        let results: Vec<_> = (0..300)
            .map(|_| gate.run(request(), &dir, || std::env::current_exe().ok(), |_| false, |_| panic!("cancelled")))
            .collect();
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(results.iter().all(|r| *r == Ok(Outcome::Cancelled)), "the lock outlived its owner");
    });
    fs::remove_dir_all(dir).unwrap();
}
