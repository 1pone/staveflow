//! 曲库：内置乐曲 + 用户导入的乐谱文件。

use crate::audio;
use crate::lang::tr;
use crate::score::{Score, TimeMap};
use crate::{import_midi, import_xml, jbroot, t};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::rc::Rc;

const MAX_FILE: u64 = 32 << 20;

macro_rules! builtin {
    ($($f:literal, $t:literal, $c:literal, $l:literal;)*) => {
        &[$(($t, $c, $l, include_bytes!(concat!("../assets/scores/", $f)).as_slice())),*]
    };
}

/// 标题、作曲、难度（1–5）、文件内容
static BUILTIN: &[(&str, &str, u8, &[u8])] = builtin! {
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
    /// 用户导入的文件；内置乐曲为 None
    pub path: Option<PathBuf>,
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

/// 曲库里的文件存放在哪里：命令行和 iPad 上是磁盘，浏览器里是内存（由网页另存）。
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
        std::fs::write(p, b).with_context(|| t!("Cannot write {}", "无法写入 {}", p.display()))
    }
    fn delete(&mut self, p: &Path) -> Result<()> {
        Ok(std::fs::remove_file(p)?)
    }
}

pub fn item(score: Score, path: Option<PathBuf>) -> Item {
    let secs = audio::events(&score, &TimeMap::new(&score.tempos)).1;
    Item {
        title: score.title.clone(),
        composer: score.composer.clone(),
        level: None,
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

pub struct Library {
    pub dir: PathBuf,
    pub items: Vec<Item>,
    pub broken: Vec<String>,
}

impl Library {
    pub fn open(dir: Option<PathBuf>) -> Result<Library> {
        let dir = dir.map_or_else(home, Ok)?.join("scores");
        let mut l = Library {
            dir,
            items: vec![],
            broken: vec![],
        };
        for &(t, c, lv, b) in BUILTIN {
            let mut it = item(
                parse(b)
                    .with_context(|| t!("Built-in piece is corrupt: {t}", "内置乐曲损坏：{t}"))?,
                None,
            );
            (it.title, it.composer, it.level) = (t.into(), c.into(), Some(lv));
            l.items.push(it);
        }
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
                Ok((_, s)) => l.items.push(item(s, Some(p))),
                Err(_) => l.broken.push(name),
            }
        }
        Ok(l)
    }

    /// 解析成功后把原文件复制进曲库，返回条目下标；已存在相同文件时直接返回旧条目。
    pub fn import(&mut self, src: &Path) -> Result<(usize, bool)> {
        let (bytes, score) = load_file(src)?;
        std::fs::create_dir_all(&self.dir)
            .with_context(|| t!("Cannot create {}", "无法创建 {}", self.dir.display()))?;
        self.add(src, &bytes, score, &mut Disk)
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
            self.items.push(item(score, Some(dst)));
            break;
        }
        Ok((self.items.len() - 1, true))
    }

    /// 只删曲库里的副本，不动用户原来的文件。
    pub fn remove(&mut self, i: usize) -> Result<()> {
        self.remove_from(i, &mut Disk)
    }

    pub fn remove_from(&mut self, i: usize, store: &mut impl Store) -> Result<()> {
        let Some(p) = self.items.get(i).and_then(|i| i.path.clone()) else {
            bail!(tr("Built-in pieces cannot be deleted", "内置乐曲不能删除"))
        };
        store.delete(&p)?;
        self.items.remove(i);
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
