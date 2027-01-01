//! 官方曲库：索引、搜索、下载到自己的曲库。
use staveflow::{lang, library::*, official::*};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

/// 界面语言是全局的，换语言的测试不能同时跑。
static LANG: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    LANG.lock().unwrap_or_else(|e| e.into_inner())
}

const HEAD: &str = "# 索引\npath\tbytes\ttitle\ttitle_zh\tcomposer\tcomposer_zh\tcollection\tcollection_zh\tlevel\taliases\tlicense\tcredit\tsource\n";

fn row(path: &str, titles: [&str; 2], names: [&str; 4], aliases: &str) -> String {
    let bytes = std::fs::metadata(SCORE).unwrap().len();
    let ([t, tz], [c, cz, k, kz]) = (titles, names);
    format!(
        "{path}\t{bytes}\t{t}\t{tz}\t{c}\t{cz}\t{k}\t{kz}\t4\t{aliases}\tCC BY 4.0\tSomeone\thttps://example.org\n"
    )
}

const SCORE: &str = "assets/scores/minuet-in-g.mxl";
const CHOPIN: [&str; 4] = ["Frédéric Chopin", "肖邦", "Nocturnes", "夜曲"];
const BEETHOVEN: [&str; 4] = [
    "Ludwig van Beethoven",
    "贝多芬",
    "Piano Sonatas",
    "钢琴奏鸣曲",
];

fn index() -> String {
    [
        HEAD,
        &row(
            "scores/chopin/nocturnes/op-09-no-2.mxl",
            [
                "Nocturne in E-flat major, Op. 9 No. 2",
                "降E大调夜曲 Op. 9 No. 2",
            ],
            CHOPIN,
            "",
        ),
        &row(
            "scores/chopin/nocturnes/op-27-no-2.mxl",
            [
                "Nocturne in D-flat major, Op. 27 No. 2",
                "降D大调夜曲 Op. 27 No. 2",
            ],
            CHOPIN,
            "",
        ),
        &row(
            "scores/beethoven/piano-sonatas/no-14-op-27-no-2-mvt-1.mxl",
            [
                "Sonata No. 14 in C-sharp minor, Op. 27 No. 2, 1st movement",
                "第14号钢琴奏鸣曲 Op. 27 No. 2 第一乐章",
            ],
            BEETHOVEN,
            "Moonlight; 月光",
        ),
        &row(
            "scores/beethoven/piano-sonatas/no-02-op-02-no-9.mxl",
            ["Made up, Op. 2 No. 9", "虚构 Op. 2 No. 9"],
            BEETHOVEN,
            "",
        ),
    ]
    .concat()
}

fn home(name: &str) -> PathBuf {
    lang::set("en");
    let d = std::env::temp_dir().join(format!("staveflow-official-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn loaded(d: &Path) -> Official {
    let mut o = Official::open(d);
    o.receive(index().as_bytes()).unwrap();
    o
}

#[test]
fn searching_is_forgiving() {
    let _alone = alone();
    let d = home("search");
    let o = loaded(&d);
    let find = |q: &str| -> Vec<&str> {
        let short = |p: &str| o.list.iter().position(|e| e.path == p).unwrap();
        o.find(q)
            .into_iter()
            .map(|i| {
                assert_eq!(short(&o.list[i].path), i);
                ["beethoven 2-9", "moonlight", "chopin 9-2", "chopin 27-2"][i]
            })
            .collect()
    };
    assert_eq!(find("").len(), 4, "没有搜索词时是全部");
    assert_eq!(find(" .-").len(), 4);
    for q in [
        "op9 no2",
        "op.9-2",
        "9 2",
        "Op. 9, No. 2",
        "no2 op9",
        "opus 09 nr 2",
        "作品9第2",
        "夜曲 9-2",
        "chopin e-flat",
        "FREDERIC op.9",
        "降E大调",
    ] {
        assert_eq!(find(q), ["chopin 9-2"], "{q}");
    }
    for q in [
        "moonlight",
        "月光",
        "sonata 14",
        "第14号",
        "beethoven 27/2",
        "27 no 2 贝多芬",
        "c sharp",
        "奏鸣曲 14 op27",
    ] {
        assert_eq!(find(q), ["moonlight"], "{q}");
    }
    assert_eq!(find("frederic"), ["chopin 9-2", "chopin 27-2"]);
    assert_eq!(find("Frédéric NOCTURNES"), ["chopin 9-2", "chopin 27-2"]);
    assert_eq!(find("27-2"), ["moonlight", "chopin 27-2"]);
    assert_eq!(find("2 9"), ["beethoven 2-9"]);
    for q in ["7", "op 14", "no 27", "chopin moonlight", "zzz", "9 27"] {
        assert_eq!(find(q), [""; 0], "{q}");
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn the_index_is_checked_and_kept() {
    let _alone = alone();
    let d = home("index");
    let mut o = loaded(&d);
    let e = &o.list[1];
    assert_eq!(
        (e.title(), e.composer(), e.collection(), e.level),
        (
            "Sonata No. 14 in C-sharp minor, Op. 27 No. 2, 1st movement",
            "Ludwig van Beethoven",
            "Piano Sonatas",
            4
        )
    );
    assert_eq!(
        (e.license.as_str(), e.credit.as_str(), e.source.as_str()),
        ("CC BY 4.0", "Someone", "https://example.org")
    );
    assert!(e.url().ends_with(&format!("/{}", e.path)));

    // 坏的不要，原来的还在，下次离线打开也还在
    let whole = index();
    let cut = &whole[..whole.len() - 20];
    let short_row = whole.replace("\tSomeone", "");
    let no_path = whole.replacen("path", "file", 1);
    for bad in ["", "<html>\n", cut, &short_row, &no_path] {
        assert!(o.receive(bad.as_bytes()).is_err(), "{bad}");
    }
    assert!(o.receive(b"\xff\xfe\n").is_err());
    assert_eq!((o.list.len(), Official::open(&d).list.len()), (4, 4));

    // 还没有乐曲；列的顺序变了，多了不认识的列；没有中文名
    o.receive(HEAD.as_bytes()).unwrap();
    assert!(o.list.is_empty());
    o.receive(
        b"new\ttitle\tpath\tbytes\tcomposer\tcredit\tlicense\n?\tA\tscores/a/b/c.mxl\t5\tB\tC\tCC0 1.0\n",
    )
    .unwrap();
    lang::set("zh");
    assert_eq!(
        (o.list[0].title(), o.list[0].license.as_str()),
        ("A", "CC0 1.0")
    );
    lang::set("en");

    // 想跑到别处去的路径一律不收
    for bad in [
        "../../etc/passwd",
        "scores/../../x.mxl",
        "scores/a/../c.mxl",
        "/scores/a/b/c.mxl",
        "scores/a/b/c.mxl/..",
        "scores/a/b/.mxl",
        "scores//b/c.mxl",
        "scores/a/b\\..\\c/d.mxl",
        "scores/a/b/c%2f.mxl",
        "scores/a/b/c.mxl?x",
        "https://example.org/a/b/c.mxl",
        "scores/a/b/c.sf2",
    ] {
        let one = [HEAD, &row(bad, ["T", ""], CHOPIN, "")].concat();
        o.receive(one.as_bytes()).unwrap();
        assert!(o.list.is_empty(), "{bad}");
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_piece_goes_to_the_folder_of_its_composer() {
    let _alone = alone();
    let d = home("download");
    let o = loaded(&d);
    let mut l = Library::open(Some(d.clone())).unwrap();
    let bytes = std::fs::read(SCORE).unwrap();
    let e = &o.list[2];
    assert!(l.official(e).is_none());

    // 没下完的、不是乐谱的都不留下任何东西
    assert!(l.download(e, &bytes[..100]).is_err());
    assert!(l.download(e, &vec![b'x'; bytes.len()]).is_err());
    let files = || std::fs::read_dir(d.join("scores")).unwrap().count();
    assert_eq!((l.items.len(), files(), l.folders().len()), (5, 0, 0));

    let i = l.download(e, &bytes).unwrap();
    assert_eq!((l.official(e), files()), (Some(i), 1));
    assert_eq!(l.download(e, &bytes).unwrap(), i, "不会有第二份");
    // 换了语言，还是放在原来那个文件夹
    lang::set("zh");
    let j = l.download(&o.list[3], &bytes).unwrap();
    lang::set("en");
    let l = Library::open(Some(d.clone())).unwrap();
    assert_eq!(l.folders(), ["Frédéric Chopin"]);
    let (a, b) = (&l.items[l.official(e).unwrap()], &l.items[j]);
    assert_eq!(
        (a.title.as_str(), a.composer.as_str(), a.level),
        (e.title(), "Frédéric Chopin", Some(4))
    );
    assert_eq!(
        (b.title.as_str(), b.composer.as_str()),
        ("降D大调夜曲 Op. 27 No. 2", "肖邦")
    );
    assert_eq!(b.folder, a.folder);
    assert!(l.official(&o.list[0]).is_none());
    std::fs::remove_dir_all(d).unwrap();
}
