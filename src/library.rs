//! 曲库：内置乐曲 + 用户导入的乐谱文件。

use crate::audio;
use crate::lang::tr;
use crate::official::Entry;
use crate::score::{Score, TimeMap};
use crate::shelf::{Note, Shelf, clean, fold};
use crate::{import_midi, import_xml, jbroot, t};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const MAX_FILE: u64 = 32 << 20;

macro_rules! builtin {
    ($($f:literal, $t:literal, $c:literal, $l:literal;)*) => {
        &[$(($f, $t, $c, $l, include_bytes!(concat!("../assets/scores/", $f)).as_slice())),*]
    };
}

/// 文件名、标题、作曲、难度（1–5）、文件内容
static BUILTIN: &[(&str, &str, &str, u8, &[u8])] = builtin! {
    "twinkle.musicxml", "Twinkle, Twinkle, Little Star", "Traditional", 1;
    "ode-to-joy.musicxml", "Ode to Joy (Easy)", "Beethoven", 1;
    "minuet-in-g.mxl", "Minuet in G major, BWV Anh. 114", "Petzold", 2;
    "entertainer.mxl", "The Entertainer", "Joplin", 4;
    "chopin-nocturne-48-1.mxl", "Nocturne in C minor, Op. 48 No. 1", "Chopin", 5;
};

pub struct Item {
    pub title: String,
    pub composer: String,
    pub level: Option<u8>,
    pub folder: Option<String>,
    /// 用户导入的文件；内置乐曲为 None
    pub path: Option<PathBuf>,
    /// 在 Shelf 里的名字：file:文件名 或 builtin:文件名
    pub key: String,
    /// 没改过时的标题、作曲、难度
    original: (String, String, Option<u8>),
    pub secs: f64,
    pub score: Rc<Score>,
}

pub fn parse(bytes: &[u8]) -> Result<Score> {
    if bytes.starts_with(b"MThd") {
        import_midi::parse(bytes)
    } else if bytes.starts_with(b"PK") {
        import_xml::parse_mxl(bytes)
    } else {
        let t = import_xml::decode(bytes)?;
        if !t.trim_start().starts_with('<') {
            bail!(tr(
                "Unknown format; use .mid .musicxml .xml or .mxl",
                "不认识的格式，支持 .mid .musicxml .xml .mxl"
            ));
        }
        import_xml::parse(&t)
    }
}

pub fn load_file(p: &Path) -> Result<(Vec<u8>, Score)> {
    let meta = std::fs::metadata(p)
        .with_context(|| t!("File not found: {}", "找不到文件 {}", p.display()))?;
    if !meta.is_file() {
        bail!(t!("{} is not a file", "{} 不是文件", p.display()));
    }
    if meta.len() > MAX_FILE {
        bail!(tr("The file is larger than 32 MB", "文件超过 32MB"));
    }
    let b = std::fs::read(p)?;
    let s = load_bytes(p, &b)?;
    Ok((b, s))
}

/// 解析已在内存里的文件；没有标题时用文件名。
pub fn load_bytes(name: &Path, b: &[u8]) -> Result<Score> {
    if b.len() as u64 > MAX_FILE {
        bail!(tr("The file is larger than 32 MB", "文件超过 32MB"));
    }
    let mut s = parse(b)?;
    if s.title.is_empty() {
        s.title = name
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
    }
    Ok(s)
}

/// 曲库里的文件存放在哪里：命令行和 iOS 上是磁盘，浏览器里是内存（由网页另存）。
pub trait Store {
    /// 同名文件的内容；没有则为 None
    fn read(&self, p: &Path) -> Option<Vec<u8>>;
    fn write(&mut self, p: &Path, b: &[u8]) -> Result<()>;
    fn delete(&mut self, p: &Path) -> Result<()>;
}

struct Disk;

impl Store for Disk {
    fn read(&self, p: &Path) -> Option<Vec<u8>> {
        // 读不出来也算占用了名字
        p.exists().then(|| std::fs::read(p).unwrap_or_default())
    }
    fn write(&mut self, p: &Path, b: &[u8]) -> Result<()> {
        // 先写到隐藏的文件里，中途出错不会在曲库里留下半份
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let part = p.with_file_name(format!(".{name}.part"));
        std::fs::write(&part, b)
            .and_then(|_| std::fs::rename(&part, p))
            .inspect_err(|_| drop(std::fs::remove_file(&part)))
            .with_context(|| t!("Cannot write {}", "无法写入 {}", p.display()))
    }
    fn delete(&mut self, p: &Path) -> Result<()> {
        Ok(std::fs::remove_file(p)?)
    }
}

fn file_key(p: &Path) -> String {
    format!(
        "file:{}",
        p.file_name().unwrap_or_default().to_string_lossy()
    )
}

pub fn item(score: Score, path: Option<PathBuf>) -> Item {
    let secs = audio::events(&score, &TimeMap::new(&score.tempos)).1;
    Item {
        title: score.title.clone(),
        composer: score.composer.clone(),
        level: None,
        folder: None,
        key: path.as_deref().map(file_key).unwrap_or_default(),
        original: (score.title.clone(), score.composer.clone(), None),
        path,
        secs,
        score: Rc::new(score),
    }
}

/// 存放曲库和设置的目录。
pub fn home() -> Result<PathBuf> {
    Ok(jbroot::real(match std::env::var_os("STAVEFLOW_HOME") {
        Some(d) => d.into(),
        None => dirs::data_dir()
            .context(tr("Cannot find the user data folder", "找不到用户数据目录"))?
            .join("staveflow"),
    }))
}

fn builtin(n: usize) -> Result<Item> {
    let (file, t, c, level, b) = BUILTIN[n];
    let score =
        parse(b).with_context(|| t!("Built-in piece is corrupt: {t}", "内置乐曲损坏：{t}"))?;
    let mut it = item(score, None);
    it.key = format!("builtin:{file}");
    it.original = (t.into(), c.into(), Some(level));
    Ok(it)
}

impl Item {
    fn apply(&mut self, n: &Note) {
        let (t, c, l) = &self.original;
        self.title = n.title.as_ref().unwrap_or(t).clone();
        self.composer = n.composer.as_ref().unwrap_or(c).clone();
        self.level = n.level.or(*l).filter(|l| *l > 0);
        self.folder = n.folder.clone();
    }
}

pub struct Library {
    pub dir: PathBuf,
    pub items: Vec<Item>,
    pub broken: Vec<String>,
    shelf: Shelf,
    /// 整理的结果记在哪里；None 表示由外面保存（网页）
    notes: Option<PathBuf>,
}

fn read_shelf(p: &Path) -> std::io::Result<Shelf> {
    match std::fs::read(p) {
        Ok(b) => Ok(Shelf::parse(&String::from_utf8_lossy(&b))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Shelf::default()),
        Err(e) => Err(e),
    }
}

impl Library {
    pub fn open(dir: Option<PathBuf>) -> Result<Library> {
        let home = dir.map_or_else(home, Ok)?;
        let notes = home.join("library.tsv");
        let mut l = Library {
            dir: home.join("scores"),
            items: vec![],
            broken: vec![],
            shelf: read_shelf(&notes).unwrap_or_default(),
            notes: Some(notes),
        };
        l.show_builtins()?;
        let mut files: Vec<PathBuf> = std::fs::read_dir(&l.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        for p in files {
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if name.starts_with('.') {
                continue;
            }
            match load_file(&p) {
                Ok((_, s)) => l.put(s, p),
                Err(_) => l.broken.push(name),
            }
        }
        Ok(l)
    }

    /// 不读写磁盘的曲库，只有内置乐曲；文件和整理的结果都由外面保存。
    pub fn detached() -> Result<Library> {
        let mut l = Library {
            dir: PathBuf::new(),
            items: vec![],
            broken: vec![],
            shelf: Shelf::default(),
            notes: None,
        };
        l.show_builtins()?;
        Ok(l)
    }

    /// 补上没显示的内置乐曲，它们总在最前面。
    fn show_builtins(&mut self) -> Result<()> {
        let mut at = 0;
        for (n, b) in BUILTIN.iter().enumerate() {
            let key = format!("builtin:{}", b.0);
            let note = self.shelf.pieces.get(&key).cloned().unwrap_or_default();
            if note.hidden {
                continue;
            }
            if self.items.get(at).is_none_or(|i| i.key != key) {
                let mut it = builtin(n)?;
                it.apply(&note);
                self.items.insert(at, it);
            }
            at += 1;
        }
        Ok(())
    }

    /// 列入一个已经存放好的文件。
    pub fn put(&mut self, score: Score, path: PathBuf) {
        let mut it = item(score, Some(path));
        if let Some(n) = self.shelf.pieces.get(&it.key) {
            it.apply(n);
        }
        self.items.push(it);
    }

    // ---------- 整理 ----------

    pub fn folders(&self) -> &[String] {
        &self.shelf.folders
    }

    /// 整理的结果，供网页保存；用 set_notes 放回。
    pub fn notes(&self) -> String {
        self.shelf.text()
    }

    pub fn set_notes(&mut self, text: &str) -> Result<()> {
        self.shelf = Shelf::parse(text);
        self.refresh()
    }

    fn refresh(&mut self) -> Result<()> {
        let hidden = |k: &String| self.shelf.pieces.get(k).is_some_and(|n| n.hidden);
        self.items.retain(|i| i.path.is_some() || !hidden(&i.key));
        for it in &mut self.items {
            it.apply(self.shelf.pieces.get(&it.key).unwrap_or(&Note::default()));
        }
        self.show_builtins()
    }

    /// 改动先存下来再生效；存不了就保持原样。
    fn change<R>(&mut self, f: impl FnOnce(&mut Shelf) -> Result<R>) -> Result<R> {
        // iOS 上命令行版和应用共用一个曲库，以磁盘上的为准
        let mut s = match &self.notes {
            Some(p) => {
                read_shelf(p).with_context(|| t!("Cannot read {}", "无法读取 {}", p.display()))?
            }
            None => self.shelf.clone(),
        };
        let r = f(&mut s)?;
        if let Some(p) = &self.notes {
            let save = || -> std::io::Result<()> {
                std::fs::create_dir_all(p.parent().unwrap_or(Path::new(".")))?;
                // 写到一半断电也不能丢掉原来的
                let part = p.with_extension("part");
                std::fs::write(&part, s.text())?;
                std::fs::rename(&part, p)
            };
            save().with_context(|| t!("Cannot write {}", "无法写入 {}", p.display()))?;
        }
        self.shelf = s;
        self.refresh()?;
        Ok(r)
    }

    /// 曲名留空则恢复原来的；难度 0 表示没有；文件夹不存在时新建，None 表示放在首页。
    pub fn edit(
        &mut self,
        i: usize,
        title: &str,
        composer: &str,
        level: u8,
        folder: Option<&str>,
    ) -> Result<()> {
        let Some(it) = self.items.get(i) else {
            bail!(tr("No such piece", "没有这首乐曲"))
        };
        let (key, original) = (it.key.clone(), it.original.clone());
        let (title, composer) = (clean(title), clean(composer));
        let folder = folder.map(clean).filter(|f| !f.is_empty());
        self.change(|s| {
            let folder = match folder {
                Some(f) => match s.folders.iter().find(|x| fold(x) == fold(&f)) {
                    Some(x) => Some(x.clone()),
                    None => Some(s.add_folder(&f)?),
                },
                None => None,
            };
            let n = Note {
                title: Some(title).filter(|t| !t.is_empty() && *t != original.0),
                composer: Some(composer).filter(|c| *c != original.1),
                level: Some(level.min(5)).filter(|l| *l != original.2.unwrap_or(0)),
                folder,
                hidden: false,
            };
            s.put(&key, n);
            Ok(())
        })
    }

    pub fn add_folder(&mut self, name: &str) -> Result<usize> {
        let name = self.change(|s| s.add_folder(name))?;
        Ok(self.folder(&name))
    }

    fn folder(&self, name: &str) -> usize {
        let at = self.shelf.folders.iter().position(|f| f == name);
        at.unwrap_or_default()
    }

    fn folder_name(&self, i: usize) -> Result<String> {
        match self.shelf.folders.get(i) {
            Some(f) => Ok(f.clone()),
            None => bail!(tr("No such folder", "没有这个文件夹")),
        }
    }

    /// 返回新的下标：文件夹按名称排序。
    pub fn rename_folder(&mut self, i: usize, name: &str) -> Result<usize> {
        let old = self.folder_name(i)?;
        let name = self.change(|s| s.rename_folder(&old, name))?;
        Ok(self.folder(&name))
    }

    /// 只删文件夹，里面的乐曲回到首页。
    pub fn remove_folder(&mut self, i: usize) -> Result<()> {
        let name = self.folder_name(i)?;
        self.change(|s| {
            s.remove_folder(&name);
            Ok(())
        })
    }

    /// 删掉了几首内置乐曲。
    pub fn hidden(&self) -> usize {
        let gone = |b: &&(&str, _, _, _, _)| {
            !self
                .items
                .iter()
                .any(|i| i.key == format!("builtin:{}", b.0))
        };
        BUILTIN.iter().filter(gone).count()
    }

    pub fn restore_builtins(&mut self) -> Result<()> {
        self.change(|s| {
            s.pieces.retain(|_, n| !n.hidden);
            Ok(())
        })
    }

    /// 每个词都要出现在曲名、作曲或文件夹名里。
    pub fn matches(&self, i: usize, query: &str) -> bool {
        self.items.get(i).is_some_and(|it| {
            let folder = it.folder.as_deref().unwrap_or_default();
            let text = fold(&format!("{}\n{}\n{folder}", it.title, it.composer));
            fold(query).split_whitespace().all(|w| text.contains(w))
        })
    }

    /// 解析成功后把原文件复制进曲库，返回条目下标；已存在相同文件时直接返回旧条目。
    pub fn import(&mut self, src: &Path) -> Result<(usize, bool)> {
        let (bytes, score) = load_file(src)?;
        self.make_dir()?;
        self.add(src, &bytes, score, &mut Disk)
    }

    fn make_dir(&self) -> Result<()> {
        std::fs::create_dir_all(&self.dir)
            .with_context(|| t!("Cannot create {}", "无法创建 {}", self.dir.display()))
    }

    /// 导入的后一半：给解析好的文件起名、存放并列入曲库。
    pub fn add(
        &mut self,
        src: &Path,
        bytes: &[u8],
        score: Score,
        store: &mut impl Store,
    ) -> Result<(usize, bool)> {
        let stem = src
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .trim_start_matches('.')
            .to_string();
        let ext = src
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        for n in 1.. {
            let dst = self.dir.join(if n == 1 {
                format!("{stem}{ext}")
            } else {
                format!("{stem}-{n}{ext}")
            });
            if let Some(old) = store.read(&dst) {
                if old == bytes
                    && let Some(i) = self
                        .items
                        .iter()
                        .position(|i| i.path.as_ref() == Some(&dst))
                {
                    return Ok((i, false));
                }
                continue;
            }
            store.write(&dst, bytes)?;
            // 可能留有以前同名文件的记录
            let key = file_key(&dst);
            if self.shelf.pieces.contains_key(&key) {
                self.change(|s| Ok(s.pieces.remove(&key)))?;
            }
            self.put(score, dst);
            break;
        }
        Ok((self.items.len() - 1, true))
    }

    /// 官方曲库的这一首下载过没有，是第几条。
    pub fn official(&self, e: &Entry) -> Option<usize> {
        let key = format!("file:{}", e.file());
        self.items.iter().position(|i| i.key == key)
    }

    /// 收下从官方曲库下载的一首，返回条目下标。
    pub fn download(&mut self, e: &Entry, bytes: &[u8]) -> Result<usize> {
        self.make_dir()?;
        self.download_to(e, bytes, &mut Disk)
    }

    /// 曲名、作曲、难度用索引里的，放进与作曲家同名的文件夹。
    pub fn download_to(
        &mut self,
        e: &Entry,
        bytes: &[u8],
        store: &mut impl Store,
    ) -> Result<usize> {
        let (want, got) = (e.bytes, bytes.len() as u64);
        if want != got {
            bail!(t!(
                "The download is damaged ({got} of {want} bytes)",
                "下载的文件不完整（{got} / {want} 字节）"
            ));
        }
        if let Some(i) = self.official(e) {
            return Ok(i);
        }
        let dst = self.dir.join(e.file());
        let score = load_bytes(&dst, bytes)?;
        store.write(&dst, bytes)?;
        self.put(score, dst);
        let i = self.items.len() - 1;
        // 用另一种语言下载过这位作曲家的，还放在那个文件夹
        let there = |c: &&String| self.folders().iter().any(|f| fold(f) == fold(c));
        let folder = e.composers().iter().find(there);
        let folder = folder.map_or(e.composer(), String::as_str);
        if let Err(why) = self.edit(i, e.title(), e.composer(), e.level, Some(folder)) {
            let _ = self.remove_from(i, store);
            return Err(why);
        }
        Ok(i)
    }

    /// 只删曲库里的副本，不动用户原来的文件。内置乐曲以后可以恢复。
    pub fn remove(&mut self, i: usize) -> Result<()> {
        self.remove_from(i, &mut Disk)
    }

    pub fn remove_from(&mut self, i: usize, store: &mut impl Store) -> Result<()> {
        let Some(it) = self.items.get(i) else {
            bail!(tr("No such piece", "没有这首乐曲"))
        };
        let key = it.key.clone();
        let Some(p) = it.path.clone() else {
            return self.change(|s| {
                let hidden = true;
                s.put(
                    &key,
                    Note {
                        hidden,
                        ..Default::default()
                    },
                );
                Ok(())
            });
        };
        store.delete(&p)?;
        self.items.remove(i);
        if self.shelf.pieces.contains_key(&key) {
            // 记不下来也无妨：同名文件再导入时会清掉
            let _ = self.change(|s| Ok(s.pieces.remove(&key)));
        }
        Ok(())
    }
}

/// 整理粘贴或拖进终端的路径：去引号、还原转义空格、展开 ~。
pub fn clean_path(s: &str) -> PathBuf {
    let s = s.trim();
    let quoted = s.len() >= 2
        && (s.starts_with('\'') && s.ends_with('\'') || s.starts_with('"') && s.ends_with('"'));
    let s = if quoted {
        s[1..s.len() - 1].to_string()
    } else {
        let mut o = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                o.extend(it.next());
            } else {
                o.push(c);
            }
        }
        o
    };
    jbroot::real(match s.strip_prefix("~/") {
        Some(r) => dirs::home_dir().unwrap_or_default().join(r),
        None => PathBuf::from(s),
    })
}

/// 路径补全：返回公共前缀补全后的文本和候选名。
pub fn complete(s: &str) -> (String, Vec<String>) {
    let (dir_txt, stem) = s.rfind('/').map_or(("", s), |i| s.split_at(i + 1));
    let dir = if dir_txt.is_empty() {
        PathBuf::from(".")
    } else {
        clean_path(dir_txt)
    };
    let ok = |n: &str| {
        ["mid", "midi", "xml", "musicxml", "mxl", "sf2"]
            .iter()
            .any(|e| n.to_lowercase().ends_with(&format!(".{e}")))
    };
    let mut c: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let d = e.path().is_dir();
            (n.starts_with(stem) && (!n.starts_with('.') || stem.starts_with('.')) && (d || ok(&n)))
                .then(|| if d { n + "/" } else { n })
        })
        .collect();
    c.sort();
    let Some(first) = c.first() else {
        return (s.into(), c);
    };
    let mut common: String = first.clone();
    for n in &c {
        common = common
            .chars()
            .zip(n.chars())
            .take_while(|(a, b)| a == b)
            .map(|x| x.0)
            .collect();
    }
    (format!("{dir_txt}{common}"), c)
}
