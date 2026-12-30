//! 音色：内置一套，其余选中时才下载，也可以导入自己的 .sf2。文件和选择都记在数据目录里。

use crate::lang::{is_zh, tr};
use crate::t;
use anyhow::{Context, Result, bail};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// 记录当前音色的文件；没有就是内置音色。
const CHOICE: &str = "sound";
const MAX_FILE: u64 = 512 << 20;
const SITE: &str = "https://1pone.github.io/staveflow/sounds";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Builtin,
    Download,
    Imported,
}

pub struct Sound {
    /// 文件名，也用来认出这套音色；内置音色为空
    pub file: String,
    pub kind: Kind,
    pub bytes: u64,
    /// 已经在这台设备上
    pub ready: bool,
    name: [String; 2],
    about: [String; 2],
}

impl Sound {
    pub fn name(&self) -> &str {
        &self.name[usize::from(is_zh())]
    }
    pub fn about(&self) -> &str {
        &self.about[usize::from(is_zh())]
    }
}

pub struct Sounds {
    home: PathBuf,
    dir: PathBuf,
    pub list: Vec<Sound>,
    pub current: usize,
}

/// 可以下载的音色，三个版本共用这一份。
fn catalogue() -> impl Iterator<Item = Sound> {
    include_str!("../assets/sounds.tsv")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let [file, bytes, en, zh, about, about_zh] = f[..] else {
                return None;
            };
            Some(Sound {
                file: file.into(),
                kind: Kind::Download,
                bytes: bytes.parse().ok()?,
                ready: false,
                name: [en, zh].map(String::from),
                about: [about, about_zh].map(String::from),
            })
        })
}

fn is_sf2(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sf2"))
}

/// 拖进来的是不是音色库，而不是乐谱。
pub fn is_soundfont(p: &Path) -> bool {
    is_sf2(p) || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sf3"))
}

impl Sounds {
    pub fn open(home: &Path) -> Sounds {
        let mut s = Sounds {
            home: home.into(),
            dir: home.join("sounds"),
            list: vec![],
            current: 0,
        };
        s.refresh();
        if let Ok(f) = fs::read_to_string(home.join(CHOICE)) {
            s.current = s.find(f.trim()).unwrap_or(0);
        }
        s
    }

    fn find(&self, file: &str) -> Option<usize> {
        self.list.iter().position(|s| s.file == file)
    }

    /// 重新看一遍磁盘；当前音色保持不变。
    fn refresh(&mut self) {
        let now = self.list.get(self.current).map(|s| s.file.clone());
        self.list = vec![Sound {
            file: String::new(),
            kind: Kind::Builtin,
            bytes: 0,
            ready: true,
            name: ["Upright piano", "立式钢琴"].map(String::from),
            about: ["Kawai upright, always available", "Kawai，随程序自带"].map(String::from),
        }];
        self.list.extend(catalogue());
        let known = self.list.len();
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            let Some(bytes) = fs::metadata(e.path())
                .ok()
                .filter(|m| m.is_file())
                .map(|m| m.len())
            else {
                continue;
            };
            if let Some(i) = self.find(&file) {
                // 大小对不上的是旧版本，要重新下载
                self.list[i].ready = self.list[i].bytes == bytes;
            } else if is_sf2(Path::new(&file)) && !file.starts_with('.') {
                let stem = file[..file.len() - 4].to_string();
                self.list.push(Sound {
                    file,
                    kind: Kind::Imported,
                    bytes,
                    ready: true,
                    name: [stem.clone(), stem],
                    about: ["Imported", "导入"].map(String::from),
                });
            }
        }
        self.list[known..].sort_by(|a, b| a.file.cmp(&b.file));
        self.current = now.and_then(|f| self.find(&f)).unwrap_or(0);
    }

    /// 音色文件的位置；内置音色没有文件。
    pub fn path(&self, i: usize) -> Option<PathBuf> {
        let s = self.list.get(i)?;
        (s.kind != Kind::Builtin).then(|| self.dir.join(&s.file))
    }

    /// 下载地址。STAVEFLOW_SOUNDS_URL 可以换成别的站点。
    pub fn url(&self, i: usize) -> Option<String> {
        let s = self.list.get(i).filter(|s| s.kind == Kind::Download)?;
        let site = std::env::var("STAVEFLOW_SOUNDS_URL").unwrap_or_else(|_| SITE.into());
        Some(format!("{}/{}", site.trim_end_matches('/'), s.file))
    }

    /// 下载时先写到这里，断了可以接着下。
    pub fn part(&self, i: usize) -> Result<PathBuf> {
        self.make_dir()?;
        Ok(self.dir.join(format!("{}.part", self.list[i].file)))
    }

    fn make_dir(&self) -> Result<()> {
        fs::create_dir_all(&self.dir)
            .with_context(|| t!("Cannot create {}", "无法创建 {}", self.dir.display()))
    }

    /// 收下载好的文件。大小不对说明没下完或中途被换成了别的内容。
    pub fn install(&mut self, i: usize, from: &Path) -> Result<()> {
        let (want, got) = (self.list[i].bytes, fs::metadata(from)?.len());
        if want != got {
            let _ = fs::remove_file(from);
            bail!(t!(
                "The download is damaged ({got} of {want} bytes)",
                "下载的文件不完整（{got} / {want} 字节）"
            ));
        }
        self.make_dir()?;
        let to = self.dir.join(&self.list[i].file);
        // 不在同一个磁盘上时不能直接改名
        if fs::rename(from, &to).is_err() {
            self.copy(from, &to)?;
            let _ = fs::remove_file(from);
        }
        self.refresh();
        Ok(())
    }

    fn copy(&self, from: &Path, to: &Path) -> Result<()> {
        let part = to.with_extension("sf2.part");
        fs::copy(from, &part)
            .and_then(|_| fs::rename(&part, to))
            .inspect_err(|_| drop(fs::remove_file(&part)))
            .with_context(|| t!("Cannot write {}", "无法写入 {}", to.display()))
    }

    /// 把自己的音色库复制进来，返回条目下标；已有相同文件时返回旧条目。内容能不能用由调用者
    /// 先试着载入。
    pub fn import(&mut self, src: &Path) -> Result<(usize, bool)> {
        let bytes = fs::metadata(src)
            .with_context(|| t!("File not found: {}", "找不到文件 {}", src.display()))?
            .len();
        if bytes > MAX_FILE {
            bail!(tr("The file is larger than 512 MB", "文件超过 512MB"));
        }
        self.make_dir()?;
        let stem = src.file_stem().unwrap_or_default().to_string_lossy();
        let stem = stem.trim_start_matches('.');
        for n in 1.. {
            let file = if n == 1 {
                format!("{stem}.sf2")
            } else {
                format!("{stem}-{n}.sf2")
            };
            let to = self.dir.join(&file);
            // 目录里的名字留给下载的音色
            if catalogue().any(|s| s.file == file) {
                continue;
            }
            if to.exists() {
                if same(src, &to) {
                    self.refresh();
                    return Ok((self.find(&file).unwrap_or(0), false));
                }
                continue;
            }
            self.copy(src, &to)?;
            self.refresh();
            return Ok((self.find(&file).unwrap_or(0), true));
        }
        unreachable!()
    }

    /// 换成这一套并记住。
    pub fn choose(&mut self, i: usize) -> Result<()> {
        let s = &self.list[i];
        let f = self.home.join(CHOICE);
        if s.kind == Kind::Builtin {
            if f.exists() {
                fs::remove_file(f)?;
            }
        } else {
            fs::create_dir_all(&self.home)?;
            fs::write(f, format!("{}\n", s.file))?;
        }
        self.current = i;
        Ok(())
    }

    /// 从这台设备上删掉。正在用的删掉后回到内置音色。
    pub fn remove(&mut self, i: usize) -> Result<()> {
        let Some(p) = self.path(i) else {
            bail!(tr(
                "The built-in sound cannot be deleted",
                "内置音色不能删除"
            ))
        };
        fs::remove_file(p)?;
        if i == self.current {
            self.choose(0)?;
        }
        self.refresh();
        Ok(())
    }

    /// 启动时载入上次选的音色。用不了就退回内置音色，并说明原因。
    #[cfg(feature = "terminal")]
    pub fn start(&mut self, sr: u32) -> Result<(crate::audio::Voice, Option<String>)> {
        use crate::audio::{builtin, load_voice};
        let i = self.current;
        let Some(p) = self.path(i) else {
            return Ok((builtin(sr)?, None));
        };
        let e = if self.list[i].ready {
            match load_voice(&p, sr) {
                Ok(v) => return Ok((v, None)),
                Err(e) => format!("{e:#}"),
            }
        } else {
            tr("it has to be downloaded again", "需要重新下载").into()
        };
        let name = self.list[i].name().to_string();
        let _ = self.choose(0);
        Ok((
            builtin(sr)?,
            Some(t!(
                "Using the built-in sound instead of {name}: {e}",
                "已改用内置音色，“{name}”用不了：{e}"
            )),
        ))
    }
}

fn same(a: &Path, b: &Path) -> bool {
    let open = |p| -> std::io::Result<_> {
        let f = fs::File::open(p)?;
        Ok((f.metadata()?.len(), std::io::BufReader::new(f)))
    };
    let (Ok((n, a)), Ok((m, b))) = (open(a), open(b)) else {
        return false;
    };
    n == m
        && a.bytes()
            .zip(b.bytes())
            .all(|x| matches!(x, (Ok(a), Ok(b)) if a == b))
}

pub fn megabytes(n: u64) -> String {
    format!("{:.0} MB", (n as f64 / 1e6).max(1.0))
}
