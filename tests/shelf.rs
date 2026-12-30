//! 曲库的整理：改名、难度、文件夹、搜索、删除和恢复内置乐曲。
use staveflow::{lang, library::*, shelf::*};
use std::path::{Path, PathBuf};

fn home(name: &str) -> PathBuf {
    lang::set("en");
    let d = std::env::temp_dir().join(format!("staveflow-shelf-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open(d: &Path) -> Library {
    Library::open(Some(d.into())).unwrap()
}

fn titles(l: &Library) -> Vec<&str> {
    l.items.iter().map(|i| i.title.as_str()).collect()
}

fn import(l: &mut Library, d: &Path, name: &str) -> usize {
    let src = d.join(name);
    std::fs::copy("assets/scores/minuet-in-g.mxl", &src).unwrap();
    l.import(&src).unwrap().0
}

#[test]
fn edits_are_remembered_and_can_be_undone() {
    let d = home("edit");
    let mut l = open(&d);
    let i = import(&mut l, &d, "a.mxl");
    let before = (l.items[i].title.clone(), l.items[i].composer.clone());
    let file = std::fs::read(l.items[i].path.as_ref().unwrap()).unwrap();
    l.edit(i, " 小步\t舞曲\n", "Petzold", 3, Some("练习"))
        .unwrap();
    l.edit(0, "Star", "", 0, None).unwrap();
    let mut l = open(&d);
    let it = &l.items[i];
    assert_eq!(
        (it.title.as_str(), it.composer.as_str(), it.level),
        ("小步 舞曲", "Petzold", Some(3))
    );
    assert_eq!(it.folder.as_deref(), Some("练习"));
    assert_eq!(
        (l.items[0].title.as_str(), l.items[0].composer.as_str()),
        ("Star", "")
    );
    assert_eq!(l.items[0].level, None);
    assert_eq!(
        std::fs::read(it.path.as_ref().unwrap()).unwrap(),
        file,
        "乐谱文件不变"
    );
    // 曲名留空就是原来的
    l.edit(i, "", &before.1, 0, None).unwrap();
    assert_eq!(
        (l.items[i].title.clone(), l.items[i].composer.clone()),
        before
    );
    assert!(!l.notes().contains("file:"), "{}", l.notes());
    assert!(l.edit(99, "x", "", 1, None).is_err());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn folders_can_be_made_renamed_and_removed() {
    let d = home("folders");
    let mut l = open(&d);
    assert_eq!(l.add_folder("Études").unwrap(), 0);
    assert_eq!(l.add_folder("  Bach ").unwrap(), 0, "按名称排序");
    for bad in ["", " \n", "bach", "etudes"] {
        assert!(l.add_folder(bad).is_err(), "{bad:?}");
    }
    let title = l.items[2].title.clone();
    // 选已有的文件夹时不分大小写，不会另建一个
    l.edit(2, &title, "Petzold", 2, Some("bach")).unwrap();
    assert_eq!(l.folders(), ["Bach", "Études"]);
    assert_eq!(l.rename_folder(0, "Petzold").unwrap(), 1);
    assert_eq!(l.items[2].folder.as_deref(), Some("Petzold"));
    assert!(l.rename_folder(1, "ÉTUDES").is_err());
    assert_eq!(l.rename_folder(0, "ÉTUDES").unwrap(), 0, "只改大小写");
    let mut l = open(&d);
    assert_eq!(l.folders(), ["ÉTUDES", "Petzold"], "空文件夹也留着");
    let n = l.items.len();
    l.remove_folder(1).unwrap();
    assert!(l.items.len() == n && l.items[2].folder.is_none());
    assert!(l.remove_folder(1).is_err() && l.rename_folder(9, "x").is_err());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn built_in_pieces_can_be_deleted_and_brought_back() {
    let d = home("hidden");
    let mut l = open(&d);
    let all: Vec<String> = titles(&l).iter().map(|s| s.to_string()).collect();
    let mine = import(&mut l, &d, "a.mxl");
    l.edit(3, "Rag", "Joplin", 4, None).unwrap();
    l.remove(3).unwrap();
    l.remove(0).unwrap();
    assert_eq!((l.items.len(), l.hidden()), (mine - 1, 2));
    let mut l = open(&d);
    assert_eq!((l.items.len(), l.hidden()), (mine - 1, 2));
    l.restore_builtins().unwrap();
    assert_eq!(titles(&l)[..mine], all, "次序不变，删掉时改动也清掉了");
    assert_eq!((l.items.len(), l.hidden()), (mine + 1, 0));
    // 全部删光也能用
    while !l.items.is_empty() {
        l.remove(0).unwrap();
    }
    assert_eq!(open(&d).items.len(), 0);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_new_file_does_not_inherit_the_edits_of_a_deleted_one() {
    let d = home("again");
    let mut l = open(&d);
    let i = import(&mut l, &d, "a.mxl");
    l.edit(i, "Old", "", 5, Some("F")).unwrap();
    // 文件被别处删掉，记录还在
    std::fs::remove_file(l.items[i].path.as_ref().unwrap()).unwrap();
    let mut l = open(&d);
    assert!(l.notes().contains("Old"));
    let i = import(&mut l, &d, "a.mxl");
    assert!(l.items[i].title != "Old" && l.items[i].folder.is_none());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn two_programs_share_one_library() {
    let d = home("two");
    let (mut a, mut b) = (open(&d), open(&d));
    a.add_folder("A").unwrap();
    b.add_folder("B").unwrap();
    assert_eq!(b.folders(), ["A", "B"]);
    // 存不了就不生效，也说明原因
    std::fs::remove_file(d.join("library.tsv")).unwrap();
    std::fs::create_dir(d.join("library.tsv")).unwrap();
    assert!(b.add_folder("C").is_err() && b.folders().len() == 2);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn search_ignores_case_and_accents() {
    let mut l = Library::detached().unwrap();
    l.edit(4, "Nocturne", "Frédéric Chopin", 5, Some("夜曲集"))
        .unwrap();
    let found = |q: &str| {
        (0..l.items.len())
            .filter(|&i| l.matches(i, q))
            .collect::<Vec<_>>()
    };
    assert_eq!(found("FREDERIC noct"), [4]);
    assert_eq!(found("夜曲"), [4]);
    assert_eq!(found("op 48"), [] as [usize; 0]);
    assert_eq!(found(" "), [0, 1, 2, 3, 4]);
    assert_eq!(fold("Dvořák – E\u{301}tude"), "dvorak - etude");
}

#[test]
fn damaged_notes_do_no_harm() {
    let text = "folder\tB\nfolder\tA\ntitle\nlevel\tfile:x\t9\nlevel\tfile:y\tz\nnew\tfile:x\t1\n\
                in\tfile:y\tC\ntitle\tfile:y\ta\tb\n";
    let s = Shelf::parse(text);
    assert_eq!(s.folders, ["A", "B", "C"]);
    assert_eq!(s.pieces.len(), 1);
    assert_eq!(s.pieces["file:y"].title.as_deref(), Some("a b"));
    assert_eq!(Shelf::parse(&s.text()), s);
}
