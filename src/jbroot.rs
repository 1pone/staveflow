//! 隐根（roothide）越狱的路径换算。
//!
//! 那里的 shell 以随机命名的 jbroot 为根：终端里的 /var/mobile 实际在 jbroot 下面，系统原来的根
//! 则显示为 /rootfs。本程序看到的是系统真实路径，所以用户给的路径要先换算；数据目录也要放进
//! jbroot，否则会在系统目录里留下越狱痕迹。其他环境一律原样返回。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 把 shell 里的路径换成真实路径。只能换算一次，用在路径进入程序的地方。
pub fn real(p: PathBuf) -> PathBuf {
    static ROOT: OnceLock<Option<PathBuf>> = OnceLock::new();
    match ROOT.get_or_init(find) {
        Some(root) => convert(p, root),
        None => p,
    }
}

/// 安装时，每个可执行文件的目录里都会生成指向 jbroot 的 .jbroot 链接。
fn find() -> Option<PathBuf> {
    if !cfg!(target_os = "ios") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    exe.parent()?.join(".jbroot").canonicalize().ok()
}

fn convert(p: PathBuf, root: &Path) -> PathBuf {
    if p.starts_with(root) {
        return p;
    }
    if let Ok(r) = p.strip_prefix("/rootfs") {
        return Path::new("/").join(r);
    }
    match p.strip_prefix("/") {
        Ok(r) => root.join(r),
        Err(_) => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_paths_map_into_jbroot() {
        let root = Path::new("/private/var/containers/Bundle/Application/.jbroot-1A2B");
        let c = |p: &str| convert(p.into(), root);
        assert_eq!(c("/var/mobile/a.mid"), root.join("var/mobile/a.mid"));
        assert_eq!(
            c("/rootfs/var/mobile/a.mid"),
            Path::new("/var/mobile/a.mid")
        );
        assert_eq!(c("a.mid"), Path::new("a.mid"));
        assert_eq!(c("../a.mid"), Path::new("../a.mid"));
        let inside = root.join("var/x");
        assert_eq!(convert(inside.clone(), root), inside);
    }
}
