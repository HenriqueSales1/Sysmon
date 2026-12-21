use super::*;
use std::time::{Duration, SystemTime};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("sysmon-orphan-test-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn folder(&self, name: &str, days: Option<u64>) -> PathBuf {
        let dir = self.0.join(name);
        fs::create_dir(&dir).unwrap();
        if let Some(days) = days {
            let f = dir.join("sample.dat");
            fs::write(&f, [42; 512]).unwrap();
            fs::File::options()
                .write(true)
                .open(f)
                .unwrap()
                .set_modified(SystemTime::now() - Duration::from_secs(days * 86400))
                .unwrap();
        }
        dir
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn review_only_candidates_and_moves_selected_to_disposable_destination() {
    let f = Fixture::new();
    let destination = Fixture::new();
    let old = f.folder("OldExample", Some(200));
    let stale = f.folder("OtherExample", Some(200));
    let empty = f.folder("EmptyExample", None);
    let recent = f.folder("RecentApp", Some(0));
    let installed = f.folder("RegisteredApp", Some(200));
    let reserved = f.folder("Microsoft", Some(200));
    let junction = f.folder("HasJunction", Some(200));
    junction::create(&destination.0, junction.join("link")).unwrap();
    let names = vec![filesystem::norm("Registered App")];
    let roots = [f.0.clone()];
    let candidates = find(&roots, &names).unwrap();
    assert_eq!(candidates.len(), 3);
    assert!(old.exists() && stale.exists() && empty.exists() && recent.exists());
    let selected = candidates.iter().position(|c| c.path == old).unwrap();
    let review = Review {
        revision: 4,
        scanned: true,
        candidates,
        ..Default::default()
    };
    assert!(review.targets(3, &[selected]).is_err());
    assert!(review.targets(4, &[selected, selected]).is_err());
    assert!(review.targets(4, &[99]).is_err());
    assert!(review.targets(4, &[]).is_err());
    let targets = review.targets(4, &[selected]).unwrap();
    let result = move_one(&targets[0], &roots, &names, |source| {
        fs::rename(source, destination.0.join("OldExample")).is_ok()
    });
    assert!(result.moved);
    assert!(!old.exists());
    assert_eq!(
        fs::read(destination.0.join("OldExample/sample.dat")).unwrap(),
        [42; 512]
    );
    assert!(
        stale.exists()
            && empty.exists()
            && recent.exists()
            && installed.exists()
            && reserved.exists()
    );
    let stale_item = review.candidates.iter().find(|c| c.path == stale).unwrap();
    fs::write(stale.join("new.dat"), [1; 17]).unwrap();
    assert!(!move_one(stale_item, &roots, &names, |_| panic!("changed folder")).moved);
    let empty_item = review.candidates.iter().find(|c| c.path == empty).unwrap();
    assert!(
        !move_one(
            empty_item,
            &roots,
            &[filesystem::norm("EmptyExample")],
            |_| panic!("registered now")
        )
        .moved
    );
    assert!(!move_one(empty_item, &[], &names, |_| panic!("outside roots")).moved);
    junction::delete(junction.join("link")).unwrap();
}

#[test]
fn changed_empty_folder_and_same_size_replacement_are_rejected() {
    let f = Fixture::new();
    let path = f.folder("AbandonedApp", Some(350));
    let item = candidate(&path, &[]).unwrap();
    fs::File::options()
        .write(true)
        .open(path.join("sample.dat"))
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(300 * 86400))
        .unwrap();
    assert!(candidate(&path, &[]).is_some());
    assert!(
        !move_one(&item, std::slice::from_ref(&f.0), &[], |_| panic!(
            "modified"
        ))
        .moved
    );
    let empty = f.folder("EmptyCandidate", None);
    let item = candidate(&empty, &[]).unwrap();
    fs::create_dir(empty.join("new")).unwrap();
    assert!(
        !move_one(&item, std::slice::from_ref(&f.0), &[], |_| panic!(
            "modified"
        ))
        .moved
    );
}

#[test]
#[ignore = "Moves one uniquely named disposable folder into the Windows Recycle Bin"]
fn disposable_windows_recycle_bin() {
    let f = Fixture::new();
    let name = format!("SysmonRecycleProof{}", std::process::id());
    let old = f.folder(&name, Some(200));
    let item = candidate(&old, &[]).unwrap();
    let result = move_one(
        &item,
        std::slice::from_ref(&f.0),
        &[],
        crate::sysutil::move_to_recycle_bin,
    );
    assert!(result.moved, "{0}", result.note);
    println!("RECYCLED_FROM={}", f.0.display());
    println!("RECYCLED_NAME={name}");
}
