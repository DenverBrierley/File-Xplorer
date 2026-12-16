use super::*;
use std::os::windows::fs::MetadataExt;
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub key: String,
    pub dir: bool,
    pub size: u64,
    pub kind: String,
    pub modified: Option<std::time::SystemTime>,
}

impl Entry {
    pub fn new(path: PathBuf, m: fs::Metadata, name: String, key: String) -> Self {
        let dir = m.file_attributes() & 16 != 0;
        let kind = if dir {
            "Folder".to_owned()
        } else {
            path.extension()
                .map(|e| e.to_string_lossy().to_uppercase())
                .unwrap_or("File".to_owned())
        };
        Self {
            key,
            name,
            path,
            dir,
            kind,
            size: m.len(),
            modified: m.modified().ok(),
        }
    }
}
pub struct Tab {
    pub everywhere: bool,
    pub scan: Option<search::Scan>,
    pub path: PathBuf,
    pub back: Vec<PathBuf>,
    pub forward: Vec<PathBuf>,
    pub rows: Vec<Entry>,
    pub selected: BTreeSet<usize>,
    pub anchor: usize,
    pub query: String,
    pub filter: String,
    pub visible: Vec<usize>,
    pub sort: usize,
    pub reverse: bool,
    pub hidden: bool,
    pub loading: Option<Receiver<Result<Vec<Entry>, String>>>,
    pub error: String,
    pub reset: bool,
}
impl Tab {
    pub fn new(path: PathBuf, ctx: &Context) -> Self {
        let mut t = Self {
            everywhere: false,
            scan: None,
            path,
            back: vec![],
            forward: vec![],
            rows: vec![],
            selected: BTreeSet::new(),
            anchor: 0,
            query: String::new(),
            filter: String::new(),
            visible: vec![],
            sort: 0,
            reverse: false,
            hidden: false,
            loading: None,
            error: String::new(),
            reset: true,
        };
        t.reload(ctx);
        t
    }
    pub fn go(&mut self, p: PathBuf, ctx: &Context) {
        if self.everywhere {
            self.everywhere = false;
            self.query.clear();
        }
        if self.path != p {
            self.back.push(self.path.clone());
            self.forward.clear();
            self.path = p;
            self.query.clear();
        }
        self.reload(ctx)
    }
    pub fn set_scope(&mut self, everywhere: bool, ctx: &Context) {
        self.everywhere = everywhere;
        self.reload(ctx);
    }
    pub fn query_changed(&mut self, ctx: &Context) {
        if self.everywhere {
            self.reload(ctx)
        } else {
            self.apply()
        }
    }
    pub fn reload(&mut self, ctx: &Context) {
        self.scan = None;
        let (tx, rx) = mpsc::channel();
        let path = self.path.clone();
        let hidden = self.hidden;
        self.loading = Some(rx);
        self.error.clear();
        self.rows.clear();
        self.visible.clear();
        self.selected.clear();
        self.anchor = 0;
        self.reset = true;
        if self.everywhere {
            self.loading = None;
            self.filter = self.query.to_lowercase();
            if !self.filter.is_empty() {
                self.scan = Some(search::Scan::start(ctx, self.filter.clone(), hidden));
            }
            ctx.request_repaint();
            return;
        }
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> std::io::Result<Vec<Entry>> {
                let mut rows = vec![];
                for item in fs::read_dir(path)? {
                    let e = item?;
                    let m = e.metadata()?;
                    if !hidden && m.file_attributes() & 6 != 0 {
                        continue;
                    }

                    let name = e.file_name().to_string_lossy().into_owned();
                    let key = name.to_lowercase();
                    rows.push(Entry::new(e.path(), m, name, key));
                }
                Ok(rows)
            })();
            let _ = tx.send(result.map_err(|e| e.to_string()));
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self) {
        if let Some(scan) = &self.scan {
            if scan.drain(&mut self.rows, &mut self.visible) {
                self.scan = None;
                if self.selected.is_empty() {
                    self.order();
                }
            }
        }
        if let Some(Ok(result)) = self.loading.as_ref().map(|rx| rx.try_recv()) {
            self.loading = None;
            match result {
                Ok(rows) => {
                    self.rows = rows;
                    self.apply()
                }
                Err(e) => self.error = e,
            }
        }
    }
    pub fn apply(&mut self) {
        self.filter = self.query.to_lowercase();
        self.selected.clear();
        self.anchor = 0;
        self.reset = true;
        self.visible = (0..self.rows.len())
            .filter(|i| self.rows[*i].key.contains(&self.filter))
            .collect();
        self.order();
    }
    fn order(&mut self) {
        self.visible.sort_unstable_by(|&i, &j| {
            let (a, b) = (&self.rows[i], &self.rows[j]);
            let ord = match self.sort {
                1 => a.modified.cmp(&b.modified),
                2 => a.kind.cmp(&b.kind),
                3 => a.size.cmp(&b.size),
                _ => a.key.cmp(&b.key),
            }
            .then(a.key.cmp(&b.key))
            .then_with(|| a.path.cmp(&b.path));
            b.dir
                .cmp(&a.dir)
                .then(if self.reverse { ord.reverse() } else { ord })
        })
    }
    pub fn selection(&self) -> Vec<PathBuf> {
        self.selected
            .iter()
            .map(|&i| self.rows[self.visible[i]].path.clone())
            .collect()
    }
    pub fn select(&mut self, i: usize, ctrl: bool, shift: bool) {
        if !ctrl {
            self.selected.clear()
        }
        if shift {
            self.selected
                .extend(i.min(self.anchor)..=i.max(self.anchor))
        } else {
            self.anchor = i;
            if !self.selected.insert(i) {
                self.selected.remove(&i);
            }
        }
    }
}
