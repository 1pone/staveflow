//! 界面语言：默认英文，可切换为中文。两种文案写在同一处，用 tr 或 t! 取当前语言的那份。

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ZH: AtomicBool = AtomicBool::new(false);
const FILE: &str = "language";

pub fn is_zh() -> bool {
    ZH.load(Relaxed)
}

/// 只认 en 和 zh，其他值不改变当前语言并返回 false。
pub fn set(code: &str) -> bool {
    match code.trim() {
        "en" => ZH.store(false, Relaxed),
        "zh" => ZH.store(true, Relaxed),
        _ => return false,
    }
    true
}

/// 读取上次的选择；没有或无效时保持默认。
pub fn load(home: &Path) {
    if let Ok(s) = std::fs::read_to_string(home.join(FILE)) {
        set(&s);
    }
}

pub fn save(home: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?;
    std::fs::write(home.join(FILE), if is_zh() { "zh\n" } else { "en\n" })
}

pub fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if is_zh() { zh } else { en }
}

/// 带参数的文案：t!("Loaded {n}", "已载入 {n}")
#[macro_export]
macro_rules! t {
    ($en:literal, $zh:literal $(, $a:expr)* $(,)?) => {
        if $crate::lang::is_zh() { format!($zh $(, $a)*) } else { format!($en $(, $a)*) }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_switch_and_remember() {
        let d = std::env::temp_dir().join(format!("staveflow-lang-{}", std::process::id()));
        load(&d);
        assert_eq!(tr("a", "甲"), "a", "默认英文");
        assert!(set("zh") && !set("fr"));
        let n = 3;
        assert_eq!(t!("{n} of {}", "{n}，共 {}", 5), "3，共 5");
        save(&d).unwrap();
        set("en");
        load(&d);
        assert!(is_zh(), "记住上次选择");
        set("en");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
