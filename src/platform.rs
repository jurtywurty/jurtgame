//! What differs between the desktop and phone builds and the web build: background work,
//! where files are kept, and the browser's mouse lock.
//!
//! In a browser there are no threads, so background work runs on the main thread a frame
//! after it is asked for (the menu can show what is happening first), and files live in the
//! browser's own storage (IndexedDB) through the small JavaScript plugin in `web/`.

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::path::PathBuf;

    /// Work running on another thread.
    pub struct Task<T>(std::thread::JoinHandle<T>);

    impl<T: Send + 'static> Task<T> {
        pub fn spawn(f: impl FnOnce() -> T + Send + 'static) -> Self {
            Task(std::thread::spawn(f))
        }
        pub fn is_finished(&mut self) -> bool {
            self.0.is_finished()
        }
        /// Waits for the result. `None` if the work panicked.
        pub fn join(self) -> Option<T> {
            self.0.join().ok()
        }
    }

    pub fn dir() -> PathBuf {
        if cfg!(target_os = "android") {
            // The app's private folder. Nothing else can read it and no permission is needed.
            PathBuf::from("/data/data/com.jurtling.jurtgame/files/jurtgame")
        } else if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home).join(".velvetgame")
        } else {
            PathBuf::from("saves")
        }
    }

    pub fn read(name: &str) -> Option<Vec<u8>> {
        std::fs::read(dir().join(name)).ok()
    }

    /// Android's permission to see pictures other apps put in Downloads. `ask` shows the
    /// system's prompt; either way this says whether it is granted now. The answer to the
    /// prompt comes later, so ask again with `ask` false. Always granted elsewhere.
    pub fn downloads_permission(ask: bool) -> bool {
        #[cfg(target_os = "android")]
        // SAFETY: the activity outlives the game, and the local references are dropped
        // with the frame.
        unsafe {
            use macroquad::miniquad::native::android::{attach_jni_env, ndk_sys, ACTIVITY};
            use macroquad::miniquad::{call_int_method, call_void_method};
            let env = attach_jni_env();
            (**env).PushLocalFrame.unwrap()(env, 16);
            let name = (**env).NewStringUTF.unwrap()(env, c"android.permission.READ_EXTERNAL_STORAGE".as_ptr() as _);
            let granted = call_int_method!(env, ACTIVITY, "checkSelfPermission", "(Ljava/lang/String;)I", name) == 0;
            if ask && !granted {
                let string = (**env).FindClass.unwrap()(env, c"java/lang/String".as_ptr() as _);
                let names: ndk_sys::jobjectArray = (**env).NewObjectArray.unwrap()(env, 1, string, name);
                call_void_method!(env, ACTIVITY, "requestPermissions", "([Ljava/lang/String;I)V", names, 1);
            }
            (**env).PopLocalFrame.unwrap()(env, std::ptr::null_mut());
            return granted;
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = ask;
            true
        }
    }

    /// Writes to a temporary file first so a crash mid-save never destroys the old file.
    pub fn write(name: &str, bytes: &[u8]) -> Result<(), String> {
        std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
        let path = dir().join(name);
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    pub fn remove(name: &str) {
        let _ = std::fs::remove_file(dir().join(name));
    }

    /// Whether the browser still holds the mouse; always on outside a browser.
    pub fn pointer_locked() -> bool {
        true
    }

    /// Where exported worlds go and imports are looked for: the Downloads folder.
    pub fn downloads() -> PathBuf {
        if cfg!(target_os = "android") {
            // Apps may create files here without asking (Android 11 and newer).
            return PathBuf::from("/storage/emulated/0/Download");
        }
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
        // Linux desktops may name it differently (another language, another place).
        if let Some(home) = &home {
            if let Ok(dirs) = std::fs::read_to_string(home.join(".config/user-dirs.dirs")) {
                for line in dirs.lines() {
                    if let Some(v) = line.strip_prefix("XDG_DOWNLOAD_DIR=") {
                        let v = v.trim_matches('"').replace("$HOME", &home.to_string_lossy());
                        if std::path::Path::new(&v).is_dir() {
                            return PathBuf::from(v);
                        }
                    }
                }
            }
            if home.join("Downloads").is_dir() {
                return home.join("Downloads");
            }
            return home.clone();
        }
        PathBuf::from(".")
    }

    /// Writes an exported file into Downloads, never over another file. Returns its path.
    pub fn export_file(name: &str, bytes: &[u8]) -> Result<String, String> {
        let dir = downloads();
        let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
        let mut path = dir.join(name);
        let mut n = 2;
        while path.exists() {
            path = dir.join(format!("{stem}-{n}.{ext}"));
            n += 1;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("could not write to {}: {e}", dir.display()))?;
        Ok(path.display().to_string())
    }

    /// Files with this extension in Downloads, newest first.
    pub fn import_candidates(ext: &str) -> Vec<PathBuf> {
        let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(downloads())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().map_or(false, |x| x.eq_ignore_ascii_case(ext)))
            .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.path()))
            .collect();
        found.sort_by(|a, b| b.0.cmp(&a.0));
        found.into_iter().map(|f| f.1).collect()
    }

    /// The browser's file picker; outside a browser imports are listed instead.
    pub fn pick_file() {}

    /// A file chosen in the browser's file picker, once.
    pub fn take_picked() -> Option<Vec<u8>> {
        None
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    #[link(wasm_import_module = "env")]
    extern "C" {
        fn jurt_file_len(name: *const u8, name_len: usize) -> i32;
        fn jurt_file_read(name: *const u8, name_len: usize, out: *mut u8, out_len: usize);
        fn jurt_file_write(name: *const u8, name_len: usize, data: *const u8, data_len: usize) -> i32;
        fn jurt_file_remove(name: *const u8, name_len: usize);
        fn jurt_pointer_locked() -> i32;
        fn jurt_download(name: *const u8, name_len: usize, data: *const u8, data_len: usize);
        fn jurt_pick_file();
        fn jurt_picked_len() -> i32;
        fn jurt_picked_read(out: *mut u8, out_len: usize);
    }

    /// Work that runs on the main thread: on the second `is_finished` check, so the frame
    /// in between can show that it is coming.
    pub struct Task<T> {
        work: Option<Box<dyn FnOnce() -> T>>,
        result: Option<T>,
        checks: u32,
    }

    impl<T: 'static> Task<T> {
        pub fn spawn(f: impl FnOnce() -> T + Send + 'static) -> Self {
            Task { work: Some(Box::new(f)), result: None, checks: 0 }
        }
        pub fn is_finished(&mut self) -> bool {
            self.checks += 1;
            if self.checks >= 2 {
                self.run();
            }
            self.result.is_some()
        }
        fn run(&mut self) {
            if let Some(f) = self.work.take() {
                self.result = Some(f());
            }
        }
        pub fn join(mut self) -> Option<T> {
            self.run();
            self.result
        }
    }

    pub fn read(name: &str) -> Option<Vec<u8>> {
        unsafe {
            let n = jurt_file_len(name.as_ptr(), name.len());
            if n < 0 {
                return None;
            }
            let mut out = vec![0u8; n as usize];
            jurt_file_read(name.as_ptr(), name.len(), out.as_mut_ptr(), out.len());
            Some(out)
        }
    }

    pub fn write(name: &str, bytes: &[u8]) -> Result<(), String> {
        match unsafe { jurt_file_write(name.as_ptr(), name.len(), bytes.as_ptr(), bytes.len()) } {
            0 => Ok(()),
            _ => Err("the browser would not store it".into()),
        }
    }

    pub fn remove(name: &str) {
        unsafe { jurt_file_remove(name.as_ptr(), name.len()) }
    }

    /// The browser's picker needs no permission.
    pub fn downloads_permission(_ask: bool) -> bool {
        true
    }

    pub fn pointer_locked() -> bool {
        unsafe { jurt_pointer_locked() != 0 }
    }

    /// The browser saves it wherever it puts downloads.
    pub fn export_file(name: &str, bytes: &[u8]) -> Result<String, String> {
        unsafe { jurt_download(name.as_ptr(), name.len(), bytes.as_ptr(), bytes.len()) };
        Ok("YOUR DOWNLOADS".into())
    }

    /// Browsers keep downloads to themselves.
    pub fn downloads() -> std::path::PathBuf {
        std::path::PathBuf::from("your downloads")
    }

    /// Browsers cannot look into folders; `pick_file` asks instead.
    pub fn import_candidates(_ext: &str) -> Vec<std::path::PathBuf> {
        vec![]
    }

    pub fn pick_file() {
        unsafe { jurt_pick_file() }
    }

    pub fn take_picked() -> Option<Vec<u8>> {
        unsafe {
            let n = jurt_picked_len();
            if n < 0 {
                return None;
            }
            let mut out = vec![0u8; n as usize];
            jurt_picked_read(out.as_mut_ptr(), out.len());
            Some(out)
        }
    }
}

pub use imp::*;
