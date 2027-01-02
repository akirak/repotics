//! One application instance per project root, and focus handoff between instances.

use std::{
    fs::{self, File, OpenOptions, TryLockError},
    future::Future,
    io::{self, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Waker},
    thread,
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};

use crate::project;

const LOCKS_DIRECTORY: &str = "locks";
const FOCUS_MESSAGE: &[u8] = b"focus\n";
const FOCUS_RETRY_WINDOW: Duration = Duration::from_millis(800);
const FOCUS_RETRY_INTERVAL: Duration = Duration::from_millis(20);

#[derive(Default)]
struct FocusWakeState {
    pending: bool,
    waker: Option<Waker>,
}

/// Wakes a foreground task when another instance asks to bring this window forward.
pub struct FocusWake {
    state: Mutex<FocusWakeState>,
}

impl FocusWake {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(FocusWakeState::default()),
        })
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, FocusWakeState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn notify(&self) {
        let waker = {
            let mut state = self.lock_state();
            state.pending = true;
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub(crate) fn waiter(self: &Arc<Self>) -> FocusWaiter {
        FocusWaiter { wake: self.clone() }
    }
}

/// Resolves on the next focus request, coalescing requests that arrive while running.
pub struct FocusWaiter {
    wake: Arc<FocusWake>,
}

impl Future for FocusWaiter {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let mut state = self.wake.lock_state();
        if state.pending {
            state.pending = false;
            return Poll::Ready(());
        }
        state.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// The held lock for one project root, owning its focus-request listener.
pub struct ProjectInstanceLock {
    root: PathBuf,
    _lock_file: File,
    socket_path: PathBuf,
    listening: Option<Arc<AtomicBool>>,
}

impl ProjectInstanceLock {
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    fn start_listening(&mut self, wake: Arc<FocusWake>) -> io::Result<()> {
        if self.listening.is_some() {
            return Ok(());
        }
        if let Some(directory) = self.socket_path.parent() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(directory)?;
        }
        match fs::remove_file(&self.socket_path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let listener = UnixListener::bind(&self.socket_path)?;
        if let Err(error) =
            fs::set_permissions(&self.socket_path, fs::Permissions::from_mode(0o600))
        {
            let _ = fs::remove_file(&self.socket_path);
            return Err(error);
        }
        if let Err(error) = listener.set_nonblocking(true) {
            let _ = fs::remove_file(&self.socket_path);
            return Err(error);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let spawned = thread::Builder::new()
            .name("repotics-focus-listener".into())
            .spawn(move || listen_for_focus(listener, thread_stop, wake));
        match spawned {
            Ok(_) => {
                self.listening = Some(stop);
                Ok(())
            }
            Err(error) => {
                let _ = fs::remove_file(&self.socket_path);
                Err(error)
            }
        }
    }
}

impl Drop for ProjectInstanceLock {
    fn drop(&mut self) {
        if let Some(stop) = self.listening.take() {
            stop.store(true, Ordering::Release);
            let _ = fs::remove_file(&self.socket_path);
        }
    }
}

/// The outcome of opening a project root in this process.
pub(crate) enum ProjectAccess {
    Acquired(ProjectInstanceLock),
    HandedOff,
    Unguarded,
}

/// State prepared for the first window before the GUI starts.
pub struct StartupInstance {
    pub(crate) wake: Arc<FocusWake>,
    pub(crate) lock: Option<ProjectInstanceLock>,
}

/// Whether the startup launch should open the window or hand off to another instance.
pub enum StartupOutcome {
    Open(StartupInstance),
    HandedOff,
}

/// Guards the CLI startup project before any window opens.
pub fn prepare_startup(project: Option<&Path>) -> Result<StartupOutcome, String> {
    let wake = FocusWake::new();
    let lock = match project {
        Some(project) if project.is_dir() => match project.canonicalize() {
            Ok(canonical) => match acquire_project(&canonical, wake.clone())? {
                ProjectAccess::Acquired(lock) => Some(lock),
                ProjectAccess::HandedOff => return Ok(StartupOutcome::HandedOff),
                ProjectAccess::Unguarded => None,
            },
            Err(_) => None,
        },
        _ => None,
    };
    Ok(StartupOutcome::Open(StartupInstance { wake, lock }))
}

/// Acquires the lock for a project root, or hands off to the instance holding it.
pub(crate) fn acquire_project(
    canonical_root: &Path,
    wake: Arc<FocusWake>,
) -> Result<ProjectAccess, String> {
    let attempt = try_lock_project(canonical_root).map_err(|error| {
        format!(
            "Could not check whether {} is already open: {error}",
            canonical_root.display()
        )
    })?;
    match attempt {
        LockAttempt::Acquired(mut lock) => {
            if let Err(error) = lock.start_listening(wake) {
                log::warn!(
                    "Could not listen for focus requests for {}: {error}",
                    canonical_root.display()
                );
            }
            Ok(ProjectAccess::Acquired(lock))
        }
        LockAttempt::Busy { socket_path } => {
            request_focus(&socket_path).map_err(|error| {
                format!(
                    "Project {} is already open in another Repotics instance, but its window could not be brought to the front: {error}",
                    canonical_root.display()
                )
            })?;
            Ok(ProjectAccess::HandedOff)
        }
        LockAttempt::Unguarded => Ok(ProjectAccess::Unguarded),
    }
}

enum LockAttempt {
    Acquired(ProjectInstanceLock),
    Busy { socket_path: PathBuf },
    Unguarded,
}

fn try_lock_project(canonical_root: &Path) -> io::Result<LockAttempt> {
    let Some(data_dir) = project::data_dir() else {
        log::warn!(
            "No data directory is available; allowing multiple instances for {}",
            canonical_root.display()
        );
        return Ok(LockAttempt::Unguarded);
    };
    try_lock_project_in(&data_dir, canonical_root)
}

fn try_lock_project_in(data_dir: &Path, canonical_root: &Path) -> io::Result<LockAttempt> {
    let (lock_path, socket_path) = lock_and_socket_paths_in(data_dir, canonical_root);
    if let Some(directory) = lock_path.parent() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(directory)?;
    }
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&lock_path)?;
    match lock_file.try_lock() {
        Ok(()) => Ok(LockAttempt::Acquired(ProjectInstanceLock {
            root: canonical_root.to_path_buf(),
            _lock_file: lock_file,
            socket_path,
            listening: None,
        })),
        Err(TryLockError::WouldBlock) => Ok(LockAttempt::Busy { socket_path }),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

fn lock_and_socket_paths_in(data_dir: &Path, canonical_root: &Path) -> (PathBuf, PathBuf) {
    let digest = Sha256::digest(canonical_root.as_os_str().as_encoded_bytes());
    let digest = format!("{digest:x}");
    let stem = &digest[..16];
    let directory = data_dir.join("repotics").join(LOCKS_DIRECTORY);
    (
        directory.join(format!("{stem}.lock")),
        directory.join(format!("{stem}.sock")),
    )
}

fn request_focus(socket_path: &Path) -> io::Result<()> {
    request_focus_within(socket_path, FOCUS_RETRY_WINDOW)
}

fn request_focus_within(socket_path: &Path, retry_window: Duration) -> io::Result<()> {
    let deadline = Instant::now() + retry_window;
    loop {
        match UnixStream::connect(socket_path) {
            Ok(mut stream) => {
                let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                stream.write_all(FOCUS_MESSAGE)?;
                stream.flush()?;
                return Ok(());
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::ConnectionRefused
                        | io::ErrorKind::Interrupted
                ) && Instant::now() < deadline =>
            {
                thread::sleep(FOCUS_RETRY_INTERVAL);
            }
            Err(error) => return Err(error),
        }
    }
}

fn listen_for_focus(listener: UnixListener, stop: Arc<AtomicBool>, wake: Arc<FocusWake>) {
    let mut buffer = [0u8; 64];
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                let mut received = 0;
                while received < buffer.len() {
                    match stream.read(&mut buffer[received..]) {
                        Ok(0) => break,
                        Ok(count) => {
                            received += count;
                            if buffer[..received].contains(&b'\n') {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                if std::str::from_utf8(&buffer[..received]).ok().map(str::trim) == Some("focus") {
                    wake.notify();
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(FOCUS_RETRY_INTERVAL);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => thread::sleep(FOCUS_RETRY_INTERVAL),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_base(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!(
            "repotics-instance-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&base).unwrap();
        base
    }

    fn project_dir(base: &Path, name: &str) -> PathBuf {
        let path = base.join("projects").join(name);
        fs::create_dir_all(&path).unwrap();
        path.canonicalize().unwrap()
    }

    fn acquired(data_dir: &Path, project: &Path) -> ProjectInstanceLock {
        match try_lock_project_in(data_dir, project).unwrap() {
            LockAttempt::Acquired(lock) => lock,
            _ => panic!("expected an acquired lock"),
        }
    }

    fn wait_for_focus(wake: &Arc<FocusWake>, timeout: Duration) -> bool {
        let mut waiter = Box::pin(wake.waiter());
        let mut cx = Context::from_waker(Waker::noop());
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if waiter.as_mut().poll(&mut cx).is_ready() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn lock_is_exclusive_per_project_root_and_released_on_drop() {
        let base = temp_base("exclusive");
        let alpha = project_dir(&base, "alpha");
        let beta = project_dir(&base, "beta");
        let first = acquired(&base, &alpha);
        assert!(matches!(
            try_lock_project_in(&base, &alpha).unwrap(),
            LockAttempt::Busy { .. }
        ));
        let second = acquired(&base, &beta);
        drop(second);
        drop(first);
        let _reacquired = acquired(&base, &alpha);
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn focus_request_wakes_holder_and_drop_unlinks_socket_and_lock() {
        let base = temp_base("focus");
        let project = project_dir(&base, "gamma");
        let wake = FocusWake::new();
        let mut lock = acquired(&base, &project);
        lock.start_listening(wake.clone()).unwrap();
        let mode = fs::metadata(&lock.socket_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);

        request_focus_within(&lock.socket_path, Duration::from_secs(1)).unwrap();
        assert!(wait_for_focus(&wake, Duration::from_secs(1)));
        assert!(!wait_for_focus(&wake, Duration::from_millis(30)));

        let socket_path = lock.socket_path.clone();
        drop(lock);
        assert!(!socket_path.exists());
        let _reacquired = acquired(&base, &project);
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn starting_a_listener_replaces_a_stale_socket_file() {
        let base = temp_base("stale");
        let project = project_dir(&base, "delta");
        let wake = FocusWake::new();
        let mut lock = acquired(&base, &project);
        fs::write(&lock.socket_path, "stale").unwrap();
        lock.start_listening(wake.clone()).unwrap();
        request_focus_within(&lock.socket_path, Duration::from_secs(1)).unwrap();
        assert!(wait_for_focus(&wake, Duration::from_secs(1)));
        drop(lock);
        fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn focus_request_fails_when_no_holder_listens() {
        let base = temp_base("missing");
        let socket = base.join("repotics").join("locks").join("missing.sock");
        let error = request_focus_within(&socket, Duration::from_millis(60)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        fs::remove_dir_all(&base).ok();
    }
}
