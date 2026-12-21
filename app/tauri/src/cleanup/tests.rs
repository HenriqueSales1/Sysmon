use super::*;
use catalog::Target;
use std::{
    cell::Cell,
    fs,
    os::windows::fs::OpenOptionsExt,
    path::PathBuf,
    time::{Duration, SystemTime},
};
use walk::Filter;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("sysmon-test-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn category(&self, id: &'static str) -> Category {
        let path = self.0.join(id);
        fs::create_dir(&path).unwrap();
        Category {
            id,
            name: id,
            desc: "",
            default_on: false,
            needs_admin: false,
            kind: Kind::Folders(vec![Target {
                path,
                filter: Filter::All,
                min_age: None,
            }]),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn review_is_read_only_and_only_selected_measured_files_are_removed() {
    let f = Fixture::new();
    let first = f.category("first");
    let other = f.category("other");
    let path = f.0.join("first");
    let keep = f.0.join("other/keep");
    fs::write(&keep, [7; 1024]).unwrap();
    fs::write(path.join("remove"), [1; 8192]).unwrap();
    fs::write(path.join("changed"), [2; 32]).unwrap();
    let scan = Scan::default();
    scan.begin(None).unwrap();
    assert!(scan.begin(None).is_err());
    scan.analyze(vec![first.clone(), other], false, 0);
    scan.finish(false);
    assert_eq!(scan.lock().view.rows[0].bytes, Some(8224));
    assert!(path.join("remove").exists());
    let ids = ["first".to_owned()];
    for invalid in [
        vec![],
        vec!["bad".into()],
        vec!["first".into(), "first".into()],
    ] {
        assert!(scan.begin(Some((1, &invalid))).is_err());
    }
    assert!(scan.begin(Some((0, &ids))).is_err());
    fs::write(path.join("changed"), [3; 64]).unwrap();
    fs::write(path.join("new"), [4; 512]).unwrap();
    let plans = scan.begin(Some((1, &ids))).unwrap();
    assert_eq!(plans.len(), 1);
    assert!(scan.begin(Some((1, &ids))).is_err());
    assert!(scan.request_exit());
    let result = plans[0].execute(false, None);
    assert_eq!(
        (result.estimated, result.bytes, result.items, result.skipped),
        (8224, 8192, 1, 1)
    );
    assert!(!path.join("remove").exists());
    assert_eq!(fs::read(path.join("changed")).unwrap(), [3; 64]);
    assert_eq!(fs::read(path.join("new")).unwrap(), [4; 512]);
    assert_eq!(fs::read(keep).unwrap(), [7; 1024]);
    scan.analyze(vec![first], false, 0);
    assert!(scan.finish(false));
    assert_eq!(scan.lock().view.rows[0].bytes, Some(576));
    assert!(scan.begin(None).is_err());
}

#[test]
fn locked_readonly_junction_and_hardlink_are_preserved() {
    let f = Fixture::new();
    let category = f.category("temp");
    let path = f.0.join("temp");
    let outside = f.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("safe"), [1; 16]).unwrap();
    junction::create(&outside, path.join("junction")).unwrap();
    fs::hard_link(outside.join("safe"), path.join("linked")).unwrap();
    for file in ["locked", "readonly", "ok"] {
        fs::write(path.join(file), [0; 128]).unwrap();
    }
    let guard = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(path.join("locked"))
        .unwrap();
    let original = fs::metadata(path.join("readonly")).unwrap().permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    fs::set_permissions(path.join("readonly"), read_only).unwrap();
    let plan = measure(category, false, 0);
    let result = plan.execute(false, None);
    drop(guard);
    fs::set_permissions(path.join("readonly"), original).unwrap();
    assert_eq!(
        (result.estimated, result.bytes, result.items, result.skipped),
        (400, 128, 1, 3)
    );
    assert_eq!(fs::read(outside.join("safe")).unwrap(), [1; 16]);
    for file in ["locked", "readonly", "linked", "junction"] {
        assert!(path.join(file).exists());
    }
    assert!(!path.join("ok").exists());
    junction::delete(path.join("junction")).unwrap();
}

#[test]
fn skip_or_failed_close_preserves_cache_other_categories_still_run() {
    let f = Fixture::new();
    let browser = f.category(BROWSER_CACHE);
    let temp = f.category("temp");
    let cache = f.0.join("browsers/cache");
    fs::write(&cache, [1; 2048]).unwrap();
    fs::write(f.0.join("temp/ok"), [2; 256]).unwrap();
    let plan = measure(browser, false, 0);
    for close in [None, Some((|| false) as fn() -> bool)] {
        let outcome = plan.execute(false, close);
        assert_eq!((outcome.bytes, outcome.items, outcome.skipped), (0, 0, 1));
        assert!(outcome.note.is_some());
        assert_eq!(fs::read(&cache).unwrap(), [1; 2048]);
    }
    assert_eq!(measure(temp, false, 0).execute(false, None).bytes, 256);
    assert_eq!(plan.execute(false, Some(|| true)).bytes, 2048);
    assert!(!cache.exists());
}

#[test]
fn protected_categories_age_and_prefix_filters() {
    let f = Fixture::new();
    let mut category = f.category("filtered");
    let path = f.0.join("filtered");
    fs::write(path.join("thumbcache_1"), [1; 64]).unwrap();
    fs::write(path.join("private"), [2; 128]).unwrap();
    category.needs_admin = true;
    assert!(measure(category.clone(), false, 0).row.bytes.is_none());
    assert_eq!(
        measure(category.clone(), true, 0)
            .execute(false, None)
            .bytes,
        0
    );
    let Kind::Folders(targets) = &mut category.kind else {
        unreachable!()
    };
    targets[0].filter = Filter::NamePrefix(&["thumbcache_"]);
    targets[0].min_age = Some(Duration::from_secs(86400));
    let recent = measure(category.clone(), true, 0);
    assert_eq!(recent.row.bytes, Some(0));
    let Kind::Folders(targets) = &mut category.kind else {
        unreachable!()
    };
    targets[0].min_age = None;
    assert_eq!(measure(category, true, 0).execute(true, None).bytes, 64);
    assert_eq!(fs::read(path.join("private")).unwrap(), [2; 128]);
    assert_eq!(measure(f.category(BROWSER_CACHE), false, 1).row.bytes, None);
}

#[test]
fn recycle_bin_is_simulated_and_requires_verified_counts() {
    let expected = (4096, 5);
    for before in [None, Some((4100, 5)), Some((4096, 4))] {
        assert!(empty_bin(expected, || before, || panic!("must not empty")).is_err());
    }
    assert!(empty_bin(expected, || Some(expected), || false).is_err());
    assert!(empty_bin(expected, || Some(expected), || true).is_err());
    let state = Cell::new(expected);
    let stats = empty_bin(
        expected,
        || Some(state.get()),
        || {
            state.set((0, 0));
            true
        },
    )
    .unwrap();
    assert_eq!((stats.bytes, stats.files), expected);
}

#[test]
fn system_access_uses_one_review_and_only_disposable_targets() {
    use std::io::Write;
    let f = Fixture::new();
    let categories = ["temp_windows", "winupdate", "wer_system"].map(|id| {
        let mut cat = f.category(id);
        cat.needs_admin = true;
        fs::write(f.0.join(id).join("sample.tmp"), [7; 1024]).unwrap();
        cat
    });
    const PARENT: &str = "SYSMON_CLEAN_FIXTURE_PARENT";
    if let Ok(pid) = std::env::var(PARENT) {
        let pipe = channel::connect(pid.parse().unwrap()).unwrap();
        system::serve(pipe, categories).unwrap();
        assert!(!f.0.join("winupdate/sample.tmp").exists());
        assert!(f.0.join("wer_system/sample.tmp").exists());
        return;
    }
    let ordinary = f.category("common");
    fs::write(f.0.join("common/keep.tmp"), [2; 256]).unwrap();
    let mut cats = categories.to_vec();
    cats.push(ordinary);
    let scan = Scan::default();
    scan.begin(None).unwrap();
    scan.analyze(cats, false, 0);
    scan.finish(false);
    scan.lock().install(Err(crate::elevation::DECLINED));
    assert_eq!(scan.lock().view.notice, Some(crate::elevation::DECLINED));
    assert_eq!(scan.lock().view.rows[3].bytes, Some(256));
    assert!(scan.begin(Some((1, &["temp_windows".into()]))).is_err());
    let (mut client, mut helper) = channel::pair();
    assert!(channel::selection(&mut helper, Duration::ZERO).is_err());
    client.write_all(&[8]).unwrap();
    assert!(channel::selection(&mut helper, Duration::from_secs(1)).is_err());
    drop(client);
    drop(helper);

    let (client, helper) = channel::pair();
    let first = categories.clone();
    let worker = std::thread::spawn(move || system::serve(helper, first));
    let measured = system::Access::open(client).unwrap();
    scan.lock().install(Ok(measured));
    assert_eq!(scan.lock().view.rows[1].bytes, Some(1024));
    assert!(scan.lock().view.system_ms > 0);
    scan.lock().access.as_mut().unwrap().expire_for_test();
    scan.lock().expire();
    assert!(scan.lock().view.rows[0].bytes.is_none());
    assert!(worker.join().unwrap().is_err());
    assert!(f.0.join("temp_windows/sample.tmp").exists());

    let (client, helper) = channel::pair();
    let worker = std::thread::spawn(move || system::serve(helper, categories));
    let measured = system::Access::open(client).unwrap();
    scan.lock().install(Ok(measured));
    fs::write(f.0.join("temp_windows/late.tmp"), [8; 64]).unwrap();
    let revision = scan.lock().view.revision;
    let ids = ["wer_system".to_owned(), "temp_windows".to_owned()];
    assert!(scan.begin(Some((revision - 1, &ids))).is_err());
    let plans = scan.begin(Some((revision, &ids))).unwrap();
    let access = scan.lock().access.take();
    let report = system::Access::apply(access, &plans);
    worker.join().unwrap().unwrap();
    assert_eq!(report.len(), 2);
    assert_eq!(report.iter().map(|row| row.bytes).sum::<u64>(), 2048);
    assert!(!f.0.join("temp_windows/sample.tmp").exists());
    assert!(!f.0.join("wer_system/sample.tmp").exists());
    assert!(f.0.join("temp_windows/late.tmp").exists());
    assert!(f.0.join("winupdate/sample.tmp").exists());
    assert!(f.0.join("common/keep.tmp").exists());
    let offline = system::Access::apply(None, &plans);
    assert!(offline
        .iter()
        .all(|item| item.bytes == 0 && item.note.is_some()));

    let mut child = None;
    let mut pipe = channel::launch_with(|| {
        use std::os::windows::io::AsHandle;
        let worker = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "cleanup::tests::system_access_uses_one_review_and_only_disposable_targets",
            ])
            .env(PARENT, std::process::id().to_string())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let handle = worker.as_handle().try_clone_to_owned().unwrap();
        child = Some(worker);
        Ok(handle)
    })
    .unwrap();
    for _ in 0..3 {
        assert_eq!(channel::receive(&mut pipe).unwrap().bytes, 1024);
    }
    pipe.write_all(&[2]).unwrap();
    let result = channel::receive(&mut pipe).unwrap();
    assert_eq!((result.bytes, result.files), (1024, 1));
    drop(pipe);
    assert!(child.unwrap().wait().unwrap().success());
}
