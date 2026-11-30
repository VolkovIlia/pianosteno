//! Socket lifecycle: permissions, peer credentials, connection threads.

use crate::handlers::{handle_adapter_message, handle_ui_message};
use crate::state::{AdapterLink, RuntimeState, ADAPTER_QUEUE};
use pianosteno_ime_proto::{
    read_frame, write_frame, Message, Platform, Role, ServiceState, PROTOCOL_VERSION,
};
use pianosteno_model::Clock;
use pianosteno_session_host::HostHandle;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex};

pub(crate) fn bind_socket(path: &Path) -> Result<UnixListener, String> {
    let dir = path.parent().ok_or("socket path has no directory")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    let lock_path = dir.join("ime.lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| format!("lock {}: {e}", lock_path.display()))?;
    let rc = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        return Err(format!("another IME service holds {}", lock_path.display()));
    }
    // Keep the lock file descriptor alive for the process lifetime.
    std::mem::forget(lock);
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_socket() {
            std::fs::remove_file(path).map_err(|e| format!("remove stale socket: {e}"))?;
        } else {
            return Err(format!(
                "{} exists and is not a socket; refusing to remove it",
                path.display()
            ));
        }
    }
    let listener = UnixListener::bind(path).map_err(|e| format!("bind {}: {e}", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("chmod socket: {e}"))?;
    Ok(listener)
}

pub(crate) fn peer_is_ours(stream: &UnixStream) -> bool {
    let mut cred = std::mem::MaybeUninit::<libc::ucred>::uninit();
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            cred.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if rc != 0 {
        return false;
    }
    let cred = unsafe { cred.assume_init() };
    let uid = unsafe { libc::getuid() };
    cred.uid == uid
}

pub(crate) fn nonce() -> u64 {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    t ^ (SEQ.fetch_add(1, Ordering::Relaxed) << 32)
}

pub(crate) fn spawn_connection(
    stream: UnixStream,
    state: Arc<Mutex<RuntimeState>>,
    host: Arc<Mutex<HostHandle>>,
    clock: Arc<dyn Clock>,
) {
    let read_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let (tx, rx) = sync_channel::<Message>(ADAPTER_QUEUE);
    let write_stream = stream;
    std::thread::Builder::new()
        .name("pianosteno-ime-writer".into())
        .spawn(move || {
            let mut stream = write_stream;
            while let Ok(msg) = rx.recv() {
                if write_frame(&mut stream, &msg).is_err() {
                    break;
                }
            }
        })
        .ok();
    std::thread::Builder::new()
        .name("pianosteno-ime-reader".into())
        .spawn(move || {
            read_loop(read_stream, tx, state, host, clock);
        })
        .ok();
}

pub(crate) fn read_loop(
    mut stream: UnixStream,
    tx: SyncSender<Message>,
    state: Arc<Mutex<RuntimeState>>,
    host: Arc<Mutex<HostHandle>>,
    clock: Arc<dyn Clock>,
) {
    let mut role = None;
    let mut my_nonce = 0u64;
    let mut my_conn = 0u64;
    while let Ok(msg) = read_frame(&mut stream) {
        if !handle_frame(
            msg,
            &tx,
            &state,
            &host,
            &clock,
            &mut role,
            &mut my_nonce,
            &mut my_conn,
        ) {
            break;
        }
    }
    cleanup_connection(&state, role, my_nonce, my_conn);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_frame(
    msg: Message,
    tx: &SyncSender<Message>,
    state: &Arc<Mutex<RuntimeState>>,
    host: &Arc<Mutex<HostHandle>>,
    clock: &Arc<dyn Clock>,
    role: &mut Option<Role>,
    my_nonce: &mut u64,
    my_conn: &mut u64,
) -> bool {
    match msg {
        Message::Hello {
            version,
            role: r,
            adapter_nonce,
            platform,
            ..
        } => register_hello(
            version,
            r,
            adapter_nonce,
            platform,
            tx,
            state,
            role,
            my_nonce,
            my_conn,
        ),
        other => {
            let Some(r) = *role else {
                let _ = tx.try_send(Message::Reject {
                    commit_id: None,
                    reason: "Hello required first".into(),
                });
                return false;
            };
            if r == Role::Ui {
                handle_ui_message(other, tx, state, host, clock);
            } else {
                handle_adapter_message(other, tx, state, host, clock);
            }
            true
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn register_hello(
    version: u16,
    role: Role,
    adapter_nonce: u64,
    platform: Platform,
    tx: &SyncSender<Message>,
    state: &Arc<Mutex<RuntimeState>>,
    slot: &mut Option<Role>,
    my_nonce: &mut u64,
    my_conn: &mut u64,
) -> bool {
    if version != PROTOCOL_VERSION {
        let _ = tx.try_send(Message::Reject {
            commit_id: None,
            reason: format!("protocol {version} unsupported"),
        });
        return false;
    }
    let service_nonce = {
        let mut st = state.lock().unwrap();
        match role {
            Role::Adapter => {
                st.adapter = Some(AdapterLink {
                    nonce: adapter_nonce,
                    tx: tx.clone(),
                });
                st.adapter_platform = Some(platform);
                *my_nonce = adapter_nonce;
            }
            Role::Ui => {
                let id = st.next_conn;
                st.next_conn += 1;
                st.ui_tx.push((id, tx.clone()));
                *my_conn = id;
            }
        }
        st.service_nonce
    };
    let _ = tx.try_send(Message::HelloAck {
        version: PROTOCOL_VERSION,
        service_nonce,
        state: ServiceState::Ready,
    });
    if role == Role::Ui {
        let _ = tx.try_send(state.lock().unwrap().status());
    }
    *slot = Some(role);
    true
}

pub(crate) fn cleanup_connection(
    state: &Arc<Mutex<RuntimeState>>,
    role: Option<Role>,
    my_nonce: u64,
    my_conn: u64,
) {
    let mut st = state.lock().unwrap();
    if role == Some(Role::Adapter) {
        if st.adapter.as_ref().map(|a| a.nonce) == Some(my_nonce) {
            st.adapter = None;
            st.adapter_platform = None;
            st.disarm("adapter disconnected; input stopped");
            st.broadcast();
        }
    } else if role == Some(Role::Ui) {
        st.ui_tx.retain(|(id, _)| *id != my_conn);
    }
}
