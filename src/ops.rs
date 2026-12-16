use rayon::prelude::*;
use std::{
    fs, io,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
};
#[link(name = "kernel32")]
extern "system" {
    fn CopyFileW(from: *const u16, to: *const u16, fail: i32) -> i32;
    fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    pub fn GetLogicalDrives() -> u32;
}
pub fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
pub fn child(base: &Path, name: &str) -> io::Result<PathBuf> {
    let stem = name.split('.').next().unwrap().trim().to_uppercase();
    let reserved = matches!(
        stem.as_str(),
        "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix)
            .is_some_and(|s| s.chars().count() == 1 && "123456789¹²³".contains(s))
    });
    if reserved
        || name.trim().is_empty()
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
    {
        return Err(io::Error::other("Choose a valid Windows file name."));
    }
    Ok(base.join(name))
}
pub fn transfer(src: &Path, dst: &Path, moving: bool) -> io::Result<()> {
    let a = wide(src);
    let b = wide(dst);
    // Both calls fail if the destination already exists.
    let ok = unsafe {
        if moving {
            MoveFileW(a.as_ptr(), b.as_ptr())
        } else {
            CopyFileW(a.as_ptr(), b.as_ptr(), 1)
        }
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub cancel: AtomicBool,
}
impl Progress {
    fn check(&self) -> io::Result<()> {
        if self.cancel.load(Relaxed) {
            Err(io::Error::other("Cancelled. Completed items were kept."))
        } else {
            Ok(())
        }
    }
    fn visit(&self, src: &Path, dst: &Path, moving: bool) -> io::Result<()> {
        self.check()?;
        let meta = src.symlink_metadata()?;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other(
                "Links and cloud placeholders are skipped for safety",
            ));
        }
        if moving || !meta.is_dir() {
            transfer(src, dst, moving)?;
        } else {
            fs::create_dir(dst)?;
            let items = fs::read_dir(src)?.collect::<io::Result<Vec<_>>>()?;
            items.par_iter().try_for_each(|e| {
                self.visit(&e.path(), &dst.join(e.file_name()), false)
                    .map_err(|err| {
                        io::Error::other(format!("{}: {err}", e.file_name().to_string_lossy()))
                    })
            })?;
        }
        self.done.fetch_add(1, Relaxed);
        Ok(())
    }
    pub fn paste(&self, items: &[PathBuf], to: &Path, moving: bool) -> io::Result<()> {
        let dest = to.canonicalize()?;
        for p in items {
            if p.is_dir()
                && Path::new(&dest.to_string_lossy().to_lowercase())
                    .starts_with(p.canonicalize()?.to_string_lossy().to_lowercase())
            {
                return Err(io::Error::other("Cannot paste a folder into itself"));
            }
            if p.file_name().is_none() {
                return Err(io::Error::other("Cannot copy a drive"));
            }
        }
        rayon::ThreadPoolBuilder::new()
            .num_threads(4)
            .build()
            .map_err(io::Error::other)?
            .install(|| {
                items.par_iter().try_for_each(|p| {
                    self.visit(p, &dest.join(p.file_name().unwrap()), moving)
                        .map_err(|e| io::Error::other(format!("{}: {e}", p.display())))
                })
            })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        for bad in ["", "..", "a:b", "CON.txt", "D:\\x", "b.", "a/b", "LPT1"] {
            assert!(child(Path::new("."), bad).is_err())
        }
    }
    #[test]
    fn files() {
        let root = std::env::temp_dir().join(format!("xplorer-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let x = a.join("sample");
        fs::write(&x, "first").unwrap();
        let run = Progress::default();
        assert!(run.paste(std::slice::from_ref(&a), &a, false).is_err());
        run.paste(&[a], &b, false).unwrap();
        fs::write(&x, "second").unwrap();
        let y = b.join("a/sample");
        for mv in [true, false] {
            assert!(transfer(&x, &y, mv).is_err())
        }
        assert_eq!(fs::read_to_string(y).unwrap(), "first");
        run.paste(std::slice::from_ref(&x), &b, true).unwrap();
        assert!(!x.exists());
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn small_file_batch_and_cancel() {
    let root = std::env::temp_dir().join(format!("xplorer-batch-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let source = root.join("batch");
    let dest = root.join("destination");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&dest).unwrap();
    for n in 0..512 {
        fs::write(source.join(n.to_string()), format!("sample {n}")).unwrap();
    }
    let job = Progress::default();
    job.cancel.store(true, Relaxed);
    assert!(job
        .paste(std::slice::from_ref(&source), &dest, false)
        .is_err());
    assert!(!dest.join("batch").exists());
    job.cancel.store(false, Relaxed);
    job.paste(&[source], &dest, false).unwrap();
    for n in 0..512 {
        assert_eq!(
            fs::read_to_string(dest.join("batch").join(n.to_string())).unwrap(),
            format!("sample {n}")
        );
    }
    assert_eq!(job.done.load(Relaxed), 513);
    fs::remove_dir_all(root).unwrap();
}
