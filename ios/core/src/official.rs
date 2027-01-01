//! 官方曲库的 C 接口。下载由应用来做，这里只收下载好的文件。

use super::*;
use staveflow::official::{Query, index_url};

#[repr(C)]
pub struct SFOfficial {
    pub title: *const c_char,
    pub composer: *const c_char,
    pub collection: *const c_char,
    pub license: *const c_char,
    pub credit: *const c_char,
    pub path: *const c_char,
    pub url: *const c_char,
    pub bytes: u64,
    pub level: u8,
    pub piece: i64,
}

#[derive(Default)]
pub struct Browsing {
    official: Official,
    /// 最近一次 sf_official_item 借给 C 端的文字
    lent: Vec<CString>,
}

impl Browsing {
    pub fn new(official: Official) -> Browsing {
        Browsing {
            official,
            lent: vec![],
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn sf_official_url() -> *mut c_char {
    cstring(&index_url()).into_raw()
}

/// 读出下载好的文件并删掉它。
unsafe fn read(path: *const c_char) -> anyhow::Result<Vec<u8>> {
    let p = Path::new(unsafe { text(path) }.unwrap_or_default());
    let bytes = std::fs::read(p);
    let _ = std::fs::remove_file(p);
    Ok(bytes?)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_official_receive(
    app: *mut SFApp,
    path: *const c_char,
    error: *mut *mut c_char,
) -> bool {
    let r = guard(Err(panicked()), || {
        let Some(app) = (unsafe { app.as_mut() }) else {
            return Err(String::new());
        };
        unsafe { read(path) }
            .and_then(|b| app.official.official.receive(&b))
            .map_err(|e| format!("{e:#}"))
    });
    r.map_err(|e| unsafe { fail(error, &e) }).is_ok()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_official_count(app: *const SFApp) -> usize {
    view!(app, 0, app.official.official.list.len())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_official_item(
    app: *mut SFApp,
    index: usize,
    out: *mut SFOfficial,
) -> bool {
    with!(app, false, {
        let st = &mut app.official;
        let Some(e) = st.official.list.get(index) else {
            return false;
        };
        st.lent = [
            e.title(),
            e.composer(),
            e.collection(),
            &e.license,
            &e.credit,
            &e.path,
            &e.url(),
        ]
        .map(cstring)
        .into();
        let item = SFOfficial {
            title: st.lent[0].as_ptr(),
            composer: st.lent[1].as_ptr(),
            collection: st.lent[2].as_ptr(),
            license: st.lent[3].as_ptr(),
            credit: st.lent[4].as_ptr(),
            path: st.lent[5].as_ptr(),
            url: st.lent[6].as_ptr(),
            bytes: e.bytes,
            level: e.level,
            piece: app.lib.official(e).map_or(-1, |i| i as i64),
        };
        unsafe { put(out, item) };
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_official_matches(
    app: *const SFApp,
    index: usize,
    query: *const c_char,
) -> bool {
    let query = unsafe { text(query) }.unwrap_or("");
    view!(app, false, {
        let list = &app.official.official.list;
        list.get(index)
            .is_some_and(|e| e.matches(&Query::new(query)))
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_official_install(
    app: *mut SFApp,
    index: usize,
    path: *const c_char,
    error: *mut *mut c_char,
) -> i64 {
    let mut found = None;
    view!(app, {
        found = app.official.official.list.get(index).cloned();
    });
    let add = |l: &mut Library| {
        let bytes = unsafe { read(path) }?;
        let e = found.ok_or_else(|| anyhow::anyhow!(t!("No such piece", "没有这首乐曲")))?;
        l.download(&e, &bytes)
    };
    unsafe { edit(app, error, add) }.map_or(-1, |i| i as i64)
}
