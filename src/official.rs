//! 官方曲库：放在另一个仓库里的公版乐谱。先取索引来浏览和搜索，选中的才下载到自己的曲库。
//! 这里管索引、搜索和地址，三个版本共用；下载由各个版本自己做。

use crate::lang::{is_zh, tr};
use crate::shelf::{clean, fold};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

const SITE: &str = "https://1pone.github.io/staveflow-scores";
/// 上次的索引，离线时也能浏览。
const CACHE: &str = "official.tsv";
/// 索引最多这么大，再大就不是索引了。
pub const MAX_INDEX: u64 = 16 << 20;
const MAX_FILE: u64 = 32 << 20;

/// 索引里的一首。
#[derive(Clone)]
pub struct Entry {
    /// 相对曲库的根地址，也用来认出这一首
    pub path: String,
    pub bytes: u64,
    /// 0 表示没有难度
    pub level: u8,
    pub license: String,
    pub credit: String,
    pub source: String,
    title: [String; 2],
    composer: [String; 2],
    collection: [String; 2],
    /// 搜索用：曲名、俗称、作曲家、作品集各占一行，写法见 words
    text: String,
}

impl Entry {
    pub fn title(&self) -> &str {
        &self.title[usize::from(is_zh())]
    }
    pub fn composer(&self) -> &str {
        &self.composer[usize::from(is_zh())]
    }
    pub fn collection(&self) -> &str {
        &self.collection[usize::from(is_zh())]
    }
    /// 作曲家的英文名和中文名。
    pub fn composers(&self) -> &[String; 2] {
        &self.composer
    }

    /// 在自己曲库里的文件名。路径里没有下划线，所以不同的乐谱不会同名。
    pub fn file(&self) -> String {
        self.path["scores/".len()..].replace('/', "_")
    }

    pub fn url(&self) -> String {
        url(&self.path)
    }

    pub fn matches(&self, q: &Query) -> bool {
        q.words.iter().all(|w| self.text.contains(w.as_str()))
            && q.numbers
                .iter()
                .all(|run| self.text.lines().any(|l| in_order(l, run)))
    }
}

/// 索引或乐谱的地址。STAVEFLOW_SCORES_URL 可以换成别的站点；网页里没有环境变量，用编译时的。
fn url(path: &str) -> String {
    let site = std::env::var("STAVEFLOW_SCORES_URL").ok();
    let site = site
        .as_deref()
        .or(option_env!("STAVEFLOW_SCORES_URL"))
        .unwrap_or(SITE);
    format!("{}/{path}", site.trim_end_matches('/'))
}

pub fn index_url() -> String {
    url("index.tsv")
}

#[derive(Default)]
pub struct Official {
    pub list: Vec<Entry>,
    cache: Option<PathBuf>,
}

impl Official {
    /// 先列出上次存下的索引。
    pub fn open(home: &Path) -> Official {
        let cache = home.join(CACHE);
        let old = std::fs::read_to_string(&cache).ok();
        Official {
            list: old.and_then(|t| parse(&t)).unwrap_or_default(),
            cache: Some(cache),
        }
    }

    /// 换成刚下载的索引并存下来。内容不对就保持原样。
    pub fn receive(&mut self, index: &[u8]) -> Result<()> {
        self.list = std::str::from_utf8(index).ok().and_then(parse).context(tr(
            "The list of the official library is damaged",
            "官方曲库的列表已损坏",
        ))?;
        if let Some(p) = &self.cache {
            // 存不下来也无妨，只是下次离线时看不到
            let part = p.with_extension("part");
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(Path::new(".")))
                .and_then(|_| std::fs::write(&part, index))
                .and_then(|_| std::fs::rename(&part, p));
        }
        Ok(())
    }

    /// 与搜索词相符的下标；没有搜索词时是全部。
    pub fn find(&self, query: &str) -> Vec<usize> {
        let q = Query::new(query);
        (0..self.list.len())
            .filter(|&i| self.list[i].matches(&q))
            .collect()
    }
}

/// 路径来自网络，又要拼成地址和文件名，所以只认「scores/作曲家/作品集/曲目.mxl」这一种写法。
fn is_safe(path: &str) -> bool {
    let name = |s: &str| {
        let ok = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        !s.is_empty() && s.bytes().all(ok)
    };
    let parts: Vec<&str> = path.split('/').collect();
    path.len() < 200
        && matches!(parts[..], ["scores", a, b, c]
            if name(a) && name(b) && c.strip_suffix(".mxl").is_some_and(name))
}

/// 按列名取值，不认识的列不管。缺了要用的列、有一行列数不对或没有传完，整份都不要。
fn parse(text: &str) -> Option<Vec<Entry>> {
    let mut rows = text
        .strip_suffix('\n')?
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split('\t').collect::<Vec<_>>());
    let head = rows.next()?;
    let at = |name: &str| head.iter().position(|h| *h == name);
    for name in ["path", "bytes", "title", "composer", "license", "credit"] {
        at(name)?;
    }
    let mut list = vec![];
    for row in rows {
        if row.len() != head.len() {
            return None;
        }
        let get = |name: &str| at(name).map(|i| clean(row[i])).unwrap_or_default();
        // 缺一种语言时用另一种
        let both = |name: &str| {
            let (en, zh) = (get(name), get(&format!("{name}_zh")));
            match (en.is_empty(), zh.is_empty()) {
                (false, true) => [en.clone(), en],
                (true, false) => [zh.clone(), zh],
                _ => [en, zh],
            }
        };
        let (path, bytes) = (get("path"), get("bytes").parse().unwrap_or(0));
        if !is_safe(&path) || !(1..=MAX_FILE).contains(&bytes) {
            continue;
        }
        let [title, composer, collection] = ["title", "composer", "collection"].map(both);
        let aliases = get("aliases");
        let text = title
            .iter()
            .chain(&composer)
            .chain(&collection)
            .map(String::as_str)
            .chain(aliases.split(';'))
            .map(|s| format!(" {} \n", words(s).join(" ")))
            .collect();
        list.push(Entry {
            path,
            bytes,
            level: get("level").parse().ok().filter(|l| *l <= 5).unwrap_or(0),
            license: get("license"),
            credit: get("credit"),
            source: get("source"),
            title,
            composer,
            collection,
            text,
        });
    }
    // 同一作曲家、同一作品集的排在一起
    list.sort_by(|a, b| a.path.cmp(&b.path));
    list.dedup_by(|a, b| a.path == b.path);
    Some(list)
}

/// 拆成词：不分大小写和重音，标点只起分隔作用；数字单独成词，去掉开头的 0。
/// 作品号的各种写法都变成 op 9 no 2。
fn words(s: &str) -> Vec<String> {
    const LABELS: [(&str, &str); 6] = [
        ("作品第", "op"),
        ("作品", "op"),
        ("opus", "op"),
        ("第", "no"),
        ("number", "no"),
        ("nr", "no"),
    ];
    let mut v: Vec<String> = vec![];
    let mut last = None;
    for c in fold(s).chars() {
        let digit = c.is_alphanumeric().then_some(c.is_ascii_digit());
        if digit.is_some() && digit != last {
            // 数字前面的编号词；中文的可能连着别的字：夜曲作品9
            if digit == Some(true)
                && let Some(w) = v.last_mut()
                && let Some((label, short)) = LABELS.iter().find(|l| w.ends_with(l.0))
                && (*w == *label || !label.is_ascii())
            {
                w.truncate(w.len() - label.len());
                if w.is_empty() {
                    v.pop();
                }
                v.push((*short).into());
            }
            v.push(String::new());
        }
        if digit.is_some()
            && let Some(w) = v.last_mut()
        {
            w.push(c);
        }
        last = digit;
    }
    for w in &mut v {
        if is_number(w) {
            *w = Some(w.trim_start_matches('0'))
                .filter(|n| !n.is_empty())
                .unwrap_or("0")
                .into();
        }
    }
    v
}

fn is_number(w: &str) -> bool {
    w.starts_with(|c: char| c.is_ascii_digit())
}

/// 拆开的搜索词，全部符合才算找到。
pub struct Query {
    /// 出现在任何地方都行；单个字母要自成一词（C 大调的 C）
    words: Vec<String>,
    /// 每组数字要在同一行里依次出现：9 2 是 Op. 9 No. 2，不是 Op. 2 No. 9。写明 op 或 no 的
    /// 连着编号词一起找，并且另起一组，所以 no 2 op 9 也找得到
    numbers: Vec<Vec<String>>,
}

impl Query {
    pub fn new(query: &str) -> Query {
        let mut q = Query {
            words: vec![],
            numbers: vec![],
        };
        let mut all = words(query).into_iter().peekable();
        let mut after_number = false;
        while let Some(w) = all.next() {
            if is_number(&w) {
                let w = format!(" {w} ");
                match q.numbers.last_mut().filter(|_| after_number) {
                    Some(run) => run.push(w),
                    None => q.numbers.push(vec![w]),
                }
                after_number = true;
            } else if (w == "op" || w == "no")
                && let Some(n) = all.next_if(|n| is_number(n))
            {
                q.numbers.push(vec![format!(" {w} {n} ")]);
                after_number = true;
            } else {
                let letter = w.len() == 1;
                q.words.push(if letter { format!(" {w} ") } else { w });
                after_number = false;
            }
        }
        q
    }
}

fn in_order(line: &str, run: &[String]) -> bool {
    let mut rest = line;
    run.iter().all(|w| match rest.find(w.as_str()) {
        Some(i) => {
            // 末尾的空格也是下一个词的开头
            rest = &rest[i + w.len() - 1..];
            true
        }
        None => false,
    })
}
