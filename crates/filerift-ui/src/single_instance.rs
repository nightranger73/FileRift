use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

/// Cross-platform single-instance guard.
/// When a second instance starts, it signals the primary instance to focus its window and exits.
pub struct SingleInstanceGuard {
    raise_flag: Arc<AtomicBool>,
    #[cfg(unix)]
    socket_path: std::path::PathBuf,
}

impl SingleInstanceGuard {
    /// Try to become the primary instance.
    /// Returns `Some(guard)` if we are the primary instance, or `None` if an existing instance
    /// was already running (and has been signaled to raise its window).
    pub fn try_acquire() -> Option<Self> {
        #[cfg(unix)]
        {
            Self::try_acquire_unix()
        }
        #[cfg(windows)]
        {
            Self::try_acquire_windows()
        }
    }

    pub fn take_raise_request(&self) -> bool {
        self.raise_flag.swap(false, Ordering::AcqRel)
    }

    #[cfg(unix)]
    fn socket_path() -> std::path::PathBuf {
        if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR")
            && !runtime.is_empty()
        {
            return std::path::PathBuf::from(runtime).join("filerift.sock");
        }
        std::env::temp_dir().join("filerift.sock")
    }

    #[cfg(unix)]
    fn try_acquire_unix() -> Option<Self> {
        use std::io::Write;
        use std::os::unix::net::{UnixListener, UnixStream};

        let path = Self::socket_path();

        // If another live instance is listening, signal it to raise and exit.
        if let Ok(mut stream) = UnixStream::connect(&path) {
            let _ = stream.write_all(b"RAISE\n");
            return None;
        }

        // Remove stale socket file if left behind by a crash.
        let _ = std::fs::remove_file(&path);
        let listener = match UnixListener::bind(&path) {
            Ok(l) => l,
            Err(_) => {
                // Race condition: another instance just bound it.
                if let Ok(mut stream) = UnixStream::connect(&path) {
                    let _ = stream.write_all(b"RAISE\n");
                    return None;
                }
                return Some(Self {
                    raise_flag: Arc::new(AtomicBool::new(false)),
                    socket_path: path,
                });
            }
        };

        let raise_flag = Arc::new(AtomicBool::new(false));
        let flag_worker = Arc::clone(&raise_flag);
        thread::spawn(move || {
            for conn in listener.incoming() {
                if conn.is_ok() {
                    flag_worker.store(true, Ordering::Release);
                }
            }
        });

        Some(Self {
            raise_flag,
            socket_path: path,
        })
    }

    #[cfg(windows)]
    fn try_acquire_windows() -> Option<Self> {
        use std::io::Write;
        use std::net::{TcpListener, TcpStream};

        const ADDR: &str = "127.0.0.1:47391";
        match TcpListener::bind(ADDR) {
            Ok(listener) => {
                let raise_flag = Arc::new(AtomicBool::new(false));
                let flag_worker = Arc::clone(&raise_flag);
                thread::spawn(move || {
                    for conn in listener.incoming() {
                        if conn.is_ok() {
                            flag_worker.store(true, Ordering::Release);
                        }
                    }
                });
                Some(Self { raise_flag })
            }
            Err(_) => {
                if let Ok(mut stream) = TcpStream::connect(ADDR) {
                    let _ = stream.write_all(b"RAISE\n");
                    return None;
                }
                Some(Self {
                    raise_flag: Arc::new(AtomicBool::new(false)),
                })
            }
        }
    }
}

#[cfg(unix)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket_path);
    }
}
