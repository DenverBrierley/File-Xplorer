use super::*;
use std::time::{Duration, Instant, SystemTime};

// Every test gets a private directory, even when test binaries run concurrently.
struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str) -> Self {
        let nonce = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("xplorer-{name}-{}-{nonce}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn file(&self, name: &str, data: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, data).unwrap();
        p
    }
    fn folder(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::create_dir_all(&p).unwrap();
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait(tab: &mut Tab) {
    let start = Instant::now();
    while tab.loading.is_some() {
        tab.poll();
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "folder read timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn names(tab: &Tab) -> Vec<&str> {
    tab.visible
        .iter()
        .map(|&i| tab.rows[i].name.as_str())
        .collect()
}

#[test]
fn folders_stay_first_and_size_sort_breaks_ties_by_name() {
    let root = Fixture::new("sort");
    root.folder("zzz");
    root.file("a.txt", "12345");
    root.file("B.txt", "1");
    root.file("c.txt", "2");
    let mut tab = Tab::new(root.0.clone(), &Context::default());
    wait(&mut tab);
    assert_eq!(names(&tab), ["zzz", "a.txt", "B.txt", "c.txt"]);
    tab.sort = 3;
    tab.apply();
    assert_eq!(names(&tab), ["zzz", "B.txt", "c.txt", "a.txt"]);
    tab.reverse = true;
    tab.apply();
    assert_eq!(names(&tab), ["zzz", "a.txt", "c.txt", "B.txt"]);
}

#[test]
fn filter_clears_old_selection_and_uses_visible_indices() {
    let root = Fixture::new("filter");
    root.file("first.txt", "");
    let a = root.file("Résumé.JPG", "");
    let b = root.file("Summer.jpg", "");
    let mut tab = Tab::new(root.0.clone(), &Context::default());
    wait(&mut tab);
    tab.select(0, false, false);
    tab.query = ".jPg".into();
    tab.apply();
    assert!(tab.selection().is_empty());
    tab.select(1, false, false);
    tab.select(0, false, true);
    assert_eq!(tab.selection(), [a, b.clone()]);
    tab.select(0, true, false);
    assert_eq!(tab.selection(), [b]);
    tab.query = "RÉSUMÉ".into();
    tab.apply();
    assert_eq!(names(&tab), ["Résumé.JPG"]);
    assert!(tab.selection().is_empty());
}

#[test]
fn hidden_toggle_reads_windows_attributes() {
    use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN};
    let root = Fixture::new("hidden");
    let path = root.file("private.txt", "");
    root.file("visible.txt", "");
    let wide = ops::wide(&path);
    unsafe {
        SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_ATTRIBUTE_HIDDEN).unwrap();
    }
    let ctx = Context::default();
    let mut tab = Tab::new(root.0.clone(), &ctx);
    wait(&mut tab);
    assert_eq!(names(&tab), ["visible.txt"]);
    tab.hidden = true;
    tab.reload(&ctx);
    wait(&mut tab);
    assert_eq!(names(&tab), ["private.txt", "visible.txt"]);
}

#[test]
fn failed_navigation_clears_stale_rows_and_recovers() {
    let root = Fixture::new("navigation");
    root.file("keep.txt", "data");
    let ctx = Context::default();
    let mut tab = Tab::new(root.0.clone(), &ctx);
    wait(&mut tab);
    tab.select(0, false, false);
    tab.go(root.0.join("missing"), &ctx);
    wait(&mut tab);
    assert!(!tab.error.is_empty());
    assert!(tab.rows.is_empty() && tab.selection().is_empty());
    tab.go(root.0.clone(), &ctx);
    wait(&mut tab);
    assert!(tab.error.is_empty());
    assert_eq!(names(&tab), ["keep.txt"]);
}

#[test]
fn paste_refuses_descendants_before_copying_other_items() {
    let root = Fixture::new("recursive");
    let src = root.folder("source");
    let dest = root.folder("source/nested/destination");
    let items = [root.file("other.txt", "untouched"), src];
    for moving in [true, false] {
        let job = ops::Progress::default();
        assert!(job.paste(&items, &dest, moving).is_err());
        assert_eq!(job.done.load(Relaxed), 0);
        assert_eq!(fs::read_to_string(&items[0]).unwrap(), "untouched");
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    }
}

#[test]
fn folder_collision_never_merges_or_overwrites() {
    let root = Fixture::new("collision");
    let src = root.folder("source");
    let dest = root.folder("out");
    root.folder("out/source");
    let original = root.file("source/item.txt", "new");
    let existing = root.file("out/source/item.txt", "existing");
    for moving in [false, true] {
        let job = ops::Progress::default();
        assert!(job
            .paste(std::slice::from_ref(&src), &dest, moving)
            .is_err());
        assert_eq!(fs::read_to_string(&original).unwrap(), "new");
        assert_eq!(fs::read_to_string(&existing).unwrap(), "existing");
        assert_eq!(job.done.load(Relaxed), 0);
    }
}
