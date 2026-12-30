//! 音色的 C 接口。载入很慢（几十兆），所以单独成一步，放在别的线程做。

use super::*;
use staveflow::{
    audio::{Voice, builtin, load_voice, swap},
    sounds::{Kind, Sounds},
};

pub struct SFVoice(Voice);

#[repr(C)]
pub struct SFSound {
    pub name: *const c_char,
    pub about: *const c_char,
    pub path: *const c_char,
    pub url: *const c_char,
    pub bytes: u64,
    pub kind: u8,
    pub ready: bool,
    pub current: bool,
}

pub struct State {
    pub sounds: Sounds,
    /// 上次选的音色为什么没用上
    pub problem: Option<String>,
    /// 最近一次 sf_sound_item 借给 C 端的文字
    lent: Vec<CString>,
}

impl State {
    pub fn new(sounds: Sounds, problem: Option<String>) -> State {
        State {
            sounds,
            problem,
            lent: vec![],
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_sound_count(app: *const SFApp) -> usize {
    view!(
        app,
        0,
        app.sound.as_ref().map_or(0, |s| s.sounds.list.len())
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_sound_item(app: *mut SFApp, index: usize, out: *mut SFSound) -> bool {
    with!(app, false, {
        let Some(st) = &mut app.sound else {
            return false;
        };
        let Some(s) = st.sounds.list.get(index) else {
            return false;
        };
        let path = st.sounds.path(index);
        let url = st.sounds.url(index);
        st.lent = vec![
            cstring(s.name()),
            cstring(s.about()),
            cstring(&path.as_ref().map_or("".into(), |p| p.to_string_lossy())),
            cstring(url.as_deref().unwrap_or_default()),
        ];
        let or_null = |there: bool, s: &CString| if there { s.as_ptr() } else { std::ptr::null() };
        let item = SFSound {
            name: st.lent[0].as_ptr(),
            about: st.lent[1].as_ptr(),
            path: or_null(path.is_some(), &st.lent[2]),
            url: or_null(url.is_some(), &st.lent[3]),
            bytes: s.bytes,
            kind: match s.kind {
                Kind::Builtin => 0,
                Kind::Download => 1,
                Kind::Imported => 2,
            },
            ready: s.ready,
            current: index == st.sounds.current,
        };
        unsafe { put(out, item) };
        true
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_sound_problem(app: *mut SFApp) -> *mut c_char {
    with!(app, std::ptr::null_mut(), {
        app.sound
            .as_mut()
            .and_then(|s| s.problem.take())
            .map_or(std::ptr::null_mut(), |p| cstring(&p).into_raw())
    })
}

/// 对音色列表做一件可能失败的事。
unsafe fn change<R>(
    app: *mut SFApp,
    error: *mut *mut c_char,
    f: impl FnOnce(&mut SFApp, &mut State) -> anyhow::Result<R>,
) -> Option<R> {
    let r = guard(Err(panicked()), || {
        let none = || t!("No such sound", "没有这个音色");
        let app = unsafe { app.as_mut() }.ok_or_else(none)?;
        let mut st = app.sound.take().ok_or_else(none)?;
        let r = catch_unwind(AssertUnwindSafe(|| f(app, &mut st)));
        app.sound = Some(st);
        r.map_err(|_| panicked())?.map_err(|e| format!("{e:#}"))
    });
    r.map_err(|e| unsafe { fail(error, &e) }).ok()
}

fn check(st: &State, index: usize) -> anyhow::Result<()> {
    anyhow::ensure!(
        index < st.sounds.list.len(),
        t!("No such sound", "没有这个音色")
    );
    Ok(())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_sound_install(
    app: *mut SFApp,
    index: usize,
    path: *const c_char,
    error: *mut *mut c_char,
) -> bool {
    let p = unsafe { text(path) }.unwrap_or_default();
    unsafe {
        change(app, error, |_, st| {
            check(st, index)?;
            st.sounds.install(index, Path::new(p))
        })
    }
    .is_some()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_sound_import(
    app: *mut SFApp,
    path: *const c_char,
    error: *mut *mut c_char,
) -> i64 {
    let p = unsafe { text(path) }.unwrap_or_default();
    unsafe { change(app, error, |_, st| st.sounds.import(Path::new(p))) }
        .map_or(-1, |(i, _)| i as i64)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_sound_remove(
    app: *mut SFApp,
    index: usize,
    error: *mut *mut c_char,
) -> bool {
    unsafe {
        change(app, error, |_, st| {
            check(st, index)?;
            st.sounds.remove(index)
        })
    }
    .is_some()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_voice_load(
    path: *const c_char,
    sample_rate: u32,
    error: *mut *mut c_char,
) -> *mut SFVoice {
    let r = guard(Err(panicked()), || {
        match unsafe { text(path) } {
            Some(p) => load_voice(Path::new(p), sample_rate),
            None => builtin(sample_rate),
        }
        .map_err(|e| format!("{e:#}"))
    });
    match r {
        Ok(v) => Box::into_raw(Box::new(SFVoice(v))),
        Err(e) => {
            unsafe { fail(error, &e) };
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_voice_free(voice: *mut SFVoice) {
    unsafe { free(voice) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn sf_sound_use(
    app: *mut SFApp,
    index: usize,
    voice: *mut SFVoice,
    error: *mut *mut c_char,
) -> bool {
    if voice.is_null() {
        return false;
    }
    let voice = unsafe { Box::from_raw(voice) };
    unsafe {
        change(app, error, |app, st| {
            check(st, index)?;
            app.link.send(swap(voice.0));
            app.preview();
            st.sounds.choose(index)
        })
    }
    .is_some()
}
