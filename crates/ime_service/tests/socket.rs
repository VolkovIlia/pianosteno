//! Real Unix-socket tests with a fake adapter: framing, focus epochs, arm
//! security, commit order, deduplication and disconnect.

use pianosteno_carrier::{Carrier, CarrierKind};
use pianosteno_ime_proto::{
    read_frame, write_frame, AckStatus, AdapterCaps, Message, Platform, Role, PROTOCOL_VERSION,
};
use pianosteno_stenocode::Codec;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Once;
use std::time::{Duration, Instant};

const KEYS: [char; 24] = [
    'z', 's', 'x', 'd', 'c', 'v', 'g', 'b', 'h', 'n', 'j', 'm', 'q', '2', 'w', '3', 'e', 'r', '5',
    't', '6', 'y', '7', 'u',
];

static ENV: Once = Once::new();

fn init_env() {
    ENV.call_once(|| {
        std::env::set_var(
            "PIANOSTENO_PROFILES_DIR",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../profiles"),
        );
    });
}

struct Service {
    socket: PathBuf,
    _dir: tempfile::TempDir,
}

impl Service {
    fn start(tag: &str) -> Self {
        init_env();
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join(format!("{tag}.sock"));
        let config = pianosteno_ime_service::ServiceConfig {
            socket: socket.clone(),
            source: "qwerty".into(),
            bpm: 72,
        };
        std::thread::spawn(move || {
            if let Err(e) = pianosteno_ime_service::run(config) {
                eprintln!("service failed: {e}");
            }
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if socket.exists() {
                return Self { socket, _dir: dir };
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("service socket did not appear");
    }

    fn connect(&self) -> UnixStream {
        let stream = UnixStream::connect(&self.socket).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_millis(150)))
            .unwrap();
        stream
    }
}

fn send(stream: &mut UnixStream, msg: &Message) {
    write_frame(stream, msg).unwrap();
}

fn recv(stream: &mut UnixStream) -> Option<Message> {
    read_frame(stream).ok()
}

fn recv_matching(
    stream: &mut UnixStream,
    timeout: Duration,
    mut pred: impl FnMut(&Message) -> bool,
) -> Option<Message> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(msg) = recv(stream) {
            if pred(&msg) {
                return Some(msg);
            }
        }
    }
    None
}

fn hello(stream: &mut UnixStream, nonce: u64, role: Role) -> Message {
    send(
        stream,
        &Message::Hello {
            version: PROTOCOL_VERSION,
            role,
            adapter_nonce: nonce,
            pid: std::process::id(),
            platform: Platform::LinuxFcitx5,
        },
    );
    recv_matching(stream, Duration::from_secs(2), |m| {
        matches!(m, Message::HelloAck { .. })
    })
    .expect("hello ack")
}

fn context(stream: &mut UnixStream, nonce: u64, epoch: u64, secure: bool) {
    send(
        stream,
        &Message::Context {
            nonce,
            context_id: 1,
            focus_epoch: epoch,
            active: true,
            editable: true,
            secure,
            program: "kate".into(),
            caps: AdapterCaps {
                preedit: true,
                ..AdapterCaps::default()
            },
        },
    );
    recv_matching(stream, Duration::from_secs(2), |m| {
        matches!(m, Message::ContextAck { .. })
    })
    .expect("context ack");
}

fn arm(stream: &mut UnixStream, nonce: u64, epoch: u64) {
    send(
        stream,
        &Message::Arm {
            nonce,
            focus_epoch: epoch,
        },
    );
    recv_matching(stream, Duration::from_secs(2), |m| {
        matches!(m, Message::Status { armed: true, .. })
    })
    .expect("armed status");
}

fn key(stream: &mut UnixStream, nonce: u64, epoch: u64, pitch: u8, pressed: bool, t_us: u64) {
    let index = pitch.wrapping_sub(48);
    assert!(index < 24, "test key out of the two-octave bed");
    send(
        stream,
        &Message::Key {
            nonce,
            focus_epoch: epoch,
            key: KEYS[index as usize].to_string(),
            pressed,
            repeat: false,
            t_us,
        },
    );
}

/// Play the plan for the chosen text through protocol key messages at exact
/// slot times, then close the last cell with one extra attack.
fn play_plan_keys(stream: &mut UnixStream, nonce: u64, epoch: u64, text: &str) -> String {
    let vocabulary = pianosteno_vocabulary::load_vocabulary(|k| std::env::var_os(k)).unwrap();
    let codec = Codec::new(vocabulary.bundle.lexicon.clone()).unwrap();
    let (digits, _) = codec.encode_body(text, 0).unwrap();
    let carrier = Carrier::new(CarrierKind::R3);
    let slot_us = 30_000_000u64 / 72;
    let cell_us = slot_us * 6;
    let base = 2_000_000u64;
    for (i, digit) in digits.chars().enumerate() {
        let d = pianosteno_model::Digit::from_hex(digit).unwrap();
        let phase = pianosteno_model::Phase((i % 4) as u8);
        let cell = carrier.cell(phase, d).unwrap();
        let t0 = base + i as u64 * cell_us;
        for slot in 0..6u32 {
            let mut pitches = Vec::new();
            if let Some(p) = cell.right.get(slot as usize) {
                pitches.push(*p);
            }
            if cell.left_attacks.contains(&(slot as u8)) {
                pitches.push(cell.bass);
            }
            for pitch in pitches {
                let t = t0 + slot as u64 * slot_us;
                key(stream, nonce, epoch, pitch, true, t);
                key(stream, nonce, epoch, pitch, false, t + 1500);
            }
        }
    }
    let t = base + digits.len() as u64 * cell_us;
    key(stream, nonce, epoch, 60, true, t);
    key(stream, nonce, epoch, 60, false, t + 1500);
    digits
}

fn read_commit(stream: &mut UnixStream) -> (u64, String) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(Message::Commit {
            commit_id, text, ..
        }) = recv(stream)
        {
            return (commit_id, text);
        }
    }
    panic!("a commit was produced");
}

#[test]
fn commit_is_ordered_acknowledged_and_deduplicated() {
    let service = Service::start("commit");
    let mut stream = service.connect();
    hello(&mut stream, 7, Role::Adapter);
    context(&mut stream, 7, 4, false);
    arm(&mut stream, 7, 4);

    play_plan_keys(&mut stream, 7, 4, "я");
    let (commit_id, text) = read_commit(&mut stream);
    assert_eq!(text, "я");

    send(
        &mut stream,
        &Message::Ack {
            nonce: 7,
            focus_epoch: 4,
            commit_id,
            status: AckStatus::SubmittedToClient,
        },
    );
    let status = recv_matching(
        &mut stream,
        Duration::from_secs(2),
        |m| matches!(m, Message::Status { delivery, .. } if *delivery == pianosteno_ime_proto::Delivery::Submitted),
    );
    assert!(status.is_some(), "delivery is acknowledged");

    // Duplicate ack: idempotent, and it never produces a second commit.
    send(
        &mut stream,
        &Message::Ack {
            nonce: 7,
            focus_epoch: 4,
            commit_id,
            status: AckStatus::SubmittedToClient,
        },
    );
    send(&mut stream, &Message::Ping);
    let pong = recv_matching(&mut stream, Duration::from_secs(2), |m| {
        matches!(m, Message::Pong)
    });
    assert!(pong.is_some());
    assert!(
        recv_matching(&mut stream, Duration::from_millis(300), |m| {
            matches!(m, Message::Commit { .. })
        })
        .is_none(),
        "no second commit"
    );
}

#[test]
fn secure_context_and_stale_epoch_are_rejected() {
    let service = Service::start("secure");
    let mut stream = service.connect();
    hello(&mut stream, 11, Role::Adapter);

    context(&mut stream, 11, 2, true);
    send(
        &mut stream,
        &Message::Arm {
            nonce: 11,
            focus_epoch: 2,
        },
    );
    let rejected = recv_matching(&mut stream, Duration::from_secs(2), |m| {
        matches!(m, Message::Reject { .. })
    })
    .expect("secure context rejected");
    match rejected {
        Message::Reject { reason, .. } => assert!(reason.contains("secure"), "{reason}"),
        _ => unreachable!(),
    }

    context(&mut stream, 11, 3, false);
    send(
        &mut stream,
        &Message::Arm {
            nonce: 11,
            focus_epoch: 2,
        },
    );
    let rejected = recv_matching(&mut stream, Duration::from_secs(2), |m| {
        matches!(m, Message::Reject { .. })
    })
    .expect("stale epoch rejected");
    match rejected {
        Message::Reject { reason, .. } => assert!(reason.contains("stale"), "{reason}"),
        _ => unreachable!(),
    }

    arm(&mut stream, 11, 3);
    // A stale key is ignored: no commit appears, but the connection still works.
    key(&mut stream, 11, 2, 60, true, 5_000_000);
    key(&mut stream, 11, 2, 60, false, 5_001_000);
    send(&mut stream, &Message::Ping);
    let pong = recv_matching(&mut stream, Duration::from_secs(2), |m| {
        matches!(m, Message::Pong)
    });
    assert!(pong.is_some());
}

#[test]
fn adapter_disconnect_hands_disarmed_status_to_ui() {
    let service = Service::start("disconnect");
    let mut stream = service.connect();
    hello(&mut stream, 12, Role::Adapter);
    context(&mut stream, 12, 1, false);
    arm(&mut stream, 12, 1);
    drop(stream);
    std::thread::sleep(Duration::from_millis(150));
    let mut ui = service.connect();
    hello(&mut ui, 13, Role::Ui);
    let status = recv_matching(&mut ui, Duration::from_secs(2), |m| {
        matches!(m, Message::Status { armed: false, .. })
    });
    assert!(status.is_some(), "UI sees the disarmed state");
}

#[test]
fn ui_role_cannot_commit_or_key() {
    let service = Service::start("uirole");
    let mut stream = service.connect();
    hello(&mut stream, 21, Role::Ui);
    send(
        &mut stream,
        &Message::Commit {
            nonce: 21,
            focus_epoch: 1,
            commit_id: 1,
            text: "злом".into(),
            token_kind: "word".into(),
        },
    );
    let rejected = recv_matching(&mut stream, Duration::from_secs(2), |m| {
        matches!(m, Message::Reject { .. })
    })
    .expect("UI commit rejected");
    match rejected {
        Message::Reject { reason, .. } => assert!(reason.contains("UI role"), "{reason}"),
        _ => unreachable!(),
    }
    send(
        &mut stream,
        &Message::Key {
            nonce: 21,
            focus_epoch: 1,
            key: "z".into(),
            pressed: true,
            repeat: false,
            t_us: 1,
        },
    );
    let rejected = recv_matching(&mut stream, Duration::from_secs(2), |m| {
        matches!(m, Message::Reject { .. })
    });
    assert!(rejected.is_some());
}

#[test]
fn oversized_frame_closes_only_that_connection() {
    use std::io::Write;
    let service = Service::start("oversize");
    let mut bad = service.connect();
    let mut bytes = pianosteno_ime_proto::MAGIC.to_be_bytes().to_vec();
    bytes.extend_from_slice(&((pianosteno_ime_proto::MAX_FRAME + 1) as u32).to_be_bytes());
    bad.write_all(&bytes).unwrap();
    bad.flush().unwrap();
    std::thread::sleep(Duration::from_millis(100));

    let mut good = service.connect();
    hello(&mut good, 31, Role::Ui);
    send(&mut good, &Message::Ping);
    let pong = recv_matching(&mut good, Duration::from_secs(2), |m| {
        matches!(m, Message::Pong)
    });
    assert!(pong.is_some(), "service still accepts valid frames");
}
