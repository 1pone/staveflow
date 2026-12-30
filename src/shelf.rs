//! 用户对曲库的整理：改过的曲名、作者、难度，文件夹，以及删掉的内置乐曲。
//! 乐谱文件本身从不改动，这些单独记在一个文本文件里，每行一项，用制表符分隔：
//!
//! ```text
//! folder   肖邦
//! title    file:a.mid                夜曲
//! composer file:a.mid                肖邦
//! level    file:a.mid                4
//! in       file:a.mid                肖邦
//! hidden   builtin:twinkle.musicxml
//! ```

use crate::lang::tr;
use anyhow::{Result, bail};
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub title: Option<String>,
    pub composer: Option<String>,
    /// 0 表示没有难度
    pub level: Option<u8>,
    pub folder: Option<String>,
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    /// 按名称排序，不重名
    pub folders: Vec<String>,
    /// 只有改动过的乐曲才在这里；键见 library::Item::key
    pub pieces: BTreeMap<String, Note>,
}

/// 名称只占一行：控制字符换成空格，去掉首尾空白。
pub fn clean(s: &str) -> String {
    s.replace(char::is_control, " ").trim().to_string()
}

impl Shelf {
    /// 不认识的行跳过。
    pub fn parse(text: &str) -> Shelf {
        let mut s = Shelf::default();
        for l in text.lines() {
            let mut f = l.splitn(3, '\t');
            let (kind, key, value) = (f.next(), f.next().unwrap_or(""), f.next());
            if key.is_empty() {
                continue;
            }
            if kind == Some("folder") {
                s.insert(clean(key));
                continue;
            }
            let mut n = s.pieces.remove(key).unwrap_or_default();
            match (kind, value.map(clean)) {
                (Some("title"), Some(v)) if !v.is_empty() => n.title = Some(v),
                (Some("composer"), Some(v)) => n.composer = Some(v),
                (Some("level"), Some(v)) => n.level = v.parse().ok().filter(|l| *l <= 5),
                (Some("in"), Some(v)) if !v.is_empty() => {
                    s.insert(v.clone());
                    n.folder = Some(v);
                }
                (Some("hidden"), _) => n.hidden = true,
                _ => {}
            }
            s.put(key, n);
        }
        s
    }

    pub fn text(&self) -> String {
        let mut o = String::new();
        for f in &self.folders {
            let _ = writeln!(o, "folder\t{f}");
        }
        for (k, n) in &self.pieces {
            for (kind, v) in [
                ("title", &n.title),
                ("composer", &n.composer),
                ("level", &n.level.map(|l| l.to_string())),
                ("in", &n.folder),
            ] {
                if let Some(v) = v {
                    let _ = writeln!(o, "{kind}\t{k}\t{v}");
                }
            }
            if n.hidden {
                let _ = writeln!(o, "hidden\t{k}");
            }
        }
        o
    }

    pub fn put(&mut self, key: &str, n: Note) {
        if n == Note::default() {
            self.pieces.remove(key);
        } else {
            self.pieces.insert(key.into(), n);
        }
    }

    fn insert(&mut self, name: String) {
        if !name.is_empty() && !self.folders.contains(&name) {
            self.folders.push(name);
            self.folders
                .sort_by_cached_key(|f| (fold(f), f.to_string()));
        }
    }

    /// 返回整理过的名称。
    pub fn add_folder(&mut self, name: &str) -> Result<String> {
        let name = self.free_name(name, None)?;
        self.insert(name.clone());
        Ok(name)
    }

    pub fn rename_folder(&mut self, old: &str, name: &str) -> Result<String> {
        let name = self.free_name(name, Some(old))?;
        self.folders.retain(|f| f != old);
        self.insert(name.clone());
        for n in self.pieces.values_mut() {
            if n.folder.as_deref() == Some(old) {
                n.folder = Some(name.clone());
            }
        }
        Ok(name)
    }

    /// 里面的乐曲回到曲库首页。
    pub fn remove_folder(&mut self, name: &str) {
        self.folders.retain(|f| f != name);
        for (k, mut n) in std::mem::take(&mut self.pieces) {
            if n.folder.as_deref() == Some(name) {
                n.folder = None;
            }
            self.put(&k, n);
        }
    }

    fn free_name(&self, name: &str, but: Option<&str>) -> Result<String> {
        let name = clean(name);
        if name.is_empty() {
            bail!(tr("The folder needs a name", "文件夹要有名称"));
        }
        let same = |f: &String| Some(f.as_str()) != but && fold(f) == fold(&name);
        if self.folders.iter().any(same) {
            bail!(tr(
                "There is already a folder with this name",
                "已有同名的文件夹"
            ));
        }
        Ok(name)
    }
}

/// 搜索时不分大小写和变音符号：Dvořák 与 dvorak 相同。
pub fn fold(s: &str) -> String {
    const PLAIN: [(&str, &str); 24] = [
        ("àáâãäåāăą", "a"),
        ("çćĉċč", "c"),
        ("ďđð", "d"),
        ("èéêëēĕėęě", "e"),
        ("ĝğġģ", "g"),
        ("ĥħ", "h"),
        ("ìíîïĩīĭįı", "i"),
        ("ĵ", "j"),
        ("ķ", "k"),
        ("ĺļľŀł", "l"),
        ("ñńņňŋ", "n"),
        ("òóôõöøōŏő", "o"),
        ("ŕŗř", "r"),
        ("śŝşšș", "s"),
        ("ţťŧț", "t"),
        ("ùúûüũūŭůűų", "u"),
        ("ŵ", "w"),
        ("ýÿŷ", "y"),
        ("źżž", "z"),
        ("æ", "ae"),
        ("œ", "oe"),
        ("ß", "ss"),
        ("’‘", "'"),
        ("–—", "-"),
    ];
    let mut o = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        match PLAIN.iter().find(|(from, _)| from.contains(c)) {
            Some((_, to)) => o.push_str(to),
            // 单独的组合符号（拆开写的 é）
            _ if ('\u{300}'..='\u{36f}').contains(&c) => {}
            _ => o.push(c),
        }
    }
    o
}
