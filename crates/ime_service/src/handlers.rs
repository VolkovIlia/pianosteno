//! Protocol message handlers for the adapter and read-only UI roles.

use crate::state::{ContextInfo, RuntimeState};
use pianosteno_engine::SessionCommand;
use pianosteno_ime_proto::{AckStatus, AdapterCaps, Delivery, Message};
use pianosteno_midi_io::qwerty::QwertyKey;
use pianosteno_midi_io::{TransportEvent, SOURCE_QWERTY};
use pianosteno_model::{Clock, Micros, Sequence, SourceCaps, SourceIdRef};
use pianosteno_session_host::HostHandle;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};

pub(crate) fn handle_ui_message(
    msg: Message,
    tx: &SyncSender<Message>,
    state: &Arc<Mutex<RuntimeState>>,
    host: &Arc<Mutex<HostHandle>>,
    clock: &Arc<dyn Clock>,
) {
    let mut st = state.lock().unwrap();
    match msg {
        Message::Arm { .. } => handle_ui_arm(&mut st, tx, host, clock),
        Message::Disarm { .. } => {
            st.disarm("disarmed from UI");
            let _ = host.lock().unwrap().send(SessionCommand::CancelPending);
        }
        Message::SetSource { source, .. } => handle_ui_source(&mut st, tx, source),
        Message::Ping => {
            let _ = tx.try_send(Message::Pong);
        }
        other => {
            let _ = tx.try_send(Message::Reject {
                commit_id: None,
                reason: format!("UI role may not send {}", other.kind()),
            });
        }
    }
    st.broadcast();
}

pub(crate) fn handle_ui_arm(
    st: &mut RuntimeState,
    tx: &SyncSender<Message>,
    host: &Arc<Mutex<HostHandle>>,
    clock: &Arc<dyn Clock>,
) {
    match st.can_arm() {
        Ok(()) => {
            st.armed = true;
            st.adapter_nonce_of_arm = st.adapter.as_ref().map(|a| a.nonce);
            st.delivery = Delivery::None;
            st.delivery_message = "ввод включён из интерфейса".into();
            let _ = host.lock().unwrap().send(SessionCommand::Start {
                now: clock.now_us(),
                caps: SourceCaps::qwerty(),
            });
        }
        Err(reason) => {
            st.armed = false;
            let _ = tx.try_send(Message::Reject {
                commit_id: None,
                reason,
            });
        }
    }
}

pub(crate) fn handle_ui_source(st: &mut RuntimeState, tx: &SyncSender<Message>, source: String) {
    if st.armed {
        let _ = tx.try_send(Message::Reject {
            commit_id: None,
            reason: "disarm before changing the source".into(),
        });
    } else if source != "qwerty" {
        let _ = tx.try_send(Message::Reject {
            commit_id: None,
            reason: format!("source {source} is not available in this build"),
        });
    } else {
        st.source = source;
    }
}

pub(crate) fn handle_adapter_message(
    msg: Message,
    tx: &SyncSender<Message>,
    state: &Arc<Mutex<RuntimeState>>,
    host: &Arc<Mutex<HostHandle>>,
    clock: &Arc<dyn Clock>,
) {
    let mut st = state.lock().unwrap();
    let session = matches!(
        &msg,
        Message::Context { .. }
            | Message::Arm { .. }
            | Message::Disarm { .. }
            | Message::SetSource { .. }
            | Message::Ping
    );
    if session {
        handle_session_message(msg, &mut st, tx, host, clock);
    } else {
        handle_input_message(msg, &mut st, tx, host, clock);
    }
}

pub(crate) fn handle_session_message(
    msg: Message,
    st: &mut RuntimeState,
    tx: &SyncSender<Message>,
    host: &Arc<Mutex<HostHandle>>,
    clock: &Arc<dyn Clock>,
) {
    match msg {
        Message::Context {
            nonce,
            context_id,
            focus_epoch,
            active,
            editable,
            secure,
            program,
            caps,
        } => handle_context(
            st,
            tx,
            nonce,
            context_id,
            focus_epoch,
            active,
            editable,
            secure,
            program,
            caps,
        ),
        Message::Arm { nonce, focus_epoch } => handle_arm(st, tx, host, clock, nonce, focus_epoch),
        Message::Disarm { nonce, focus_epoch } => handle_disarm(st, host, nonce, focus_epoch),
        Message::SetSource { nonce, source } => handle_set_source(st, tx, nonce, source),
        Message::Ping => {
            let _ = tx.try_send(Message::Pong);
        }
        _ => {}
    }
}

pub(crate) fn handle_input_message(
    msg: Message,
    st: &mut RuntimeState,
    tx: &SyncSender<Message>,
    host: &Arc<Mutex<HostHandle>>,
    clock: &Arc<dyn Clock>,
) {
    match msg {
        Message::Key {
            nonce,
            focus_epoch,
            key,
            pressed,
            repeat,
            t_us,
        } => handle_key(
            st,
            host,
            clock,
            nonce,
            focus_epoch,
            key,
            pressed,
            repeat,
            t_us,
        ),
        Message::Ack {
            nonce,
            focus_epoch,
            commit_id,
            status,
        } => handle_ack(st, tx, nonce, focus_epoch, commit_id, status),
        other => {
            let _ = tx.try_send(Message::Reject {
                commit_id: None,
                reason: format!("unexpected {} from adapter", other.kind()),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_context(
    st: &mut RuntimeState,
    tx: &SyncSender<Message>,
    nonce: u64,
    context_id: u64,
    focus_epoch: u64,
    active: bool,
    editable: bool,
    secure: bool,
    program: String,
    caps: AdapterCaps,
) {
    let Some(adapter) = &st.adapter else { return };
    if adapter.nonce != nonce {
        let _ = tx.try_send(Message::ContextAck {
            accepted: false,
            reason: Some("wrong nonce".into()),
        });
        return;
    }
    let changed = st
        .context
        .as_ref()
        .map(|c| c.context_id != context_id || !active)
        .unwrap_or(true);
    if changed && st.armed {
        st.disarm("focus changed; commit queue cleared");
    }
    st.context = Some(ContextInfo {
        context_id,
        epoch: focus_epoch.max(1),
        active,
        editable,
        secure,
        program,
        caps,
    });
    st.broadcast();
    let _ = tx.try_send(Message::ContextAck {
        accepted: true,
        reason: None,
    });
}

pub(crate) fn handle_arm(
    st: &mut RuntimeState,
    tx: &SyncSender<Message>,
    host: &Arc<Mutex<HostHandle>>,
    clock: &Arc<dyn Clock>,
    nonce: u64,
    focus_epoch: u64,
) {
    if st.adapter.as_ref().map(|a| a.nonce) != Some(nonce) {
        return;
    }
    if focus_epoch != st.current_epoch() {
        let _ = tx.try_send(Message::Reject {
            commit_id: None,
            reason: "stale focus epoch".into(),
        });
        return;
    }
    match st.can_arm() {
        Ok(()) => {
            st.armed = true;
            st.adapter_nonce_of_arm = Some(nonce);
            st.delivery = Delivery::None;
            st.delivery_message = "ввод включён".into();
            let _ = host.lock().unwrap().send(SessionCommand::Start {
                now: clock.now_us(),
                caps: SourceCaps::qwerty(),
            });
        }
        Err(reason) => {
            st.armed = false;
            let _ = tx.try_send(Message::Reject {
                commit_id: None,
                reason,
            });
        }
    }
    st.broadcast();
}

pub(crate) fn handle_disarm(
    st: &mut RuntimeState,
    host: &Arc<Mutex<HostHandle>>,
    nonce: u64,
    focus_epoch: u64,
) {
    if st.adapter.as_ref().map(|a| a.nonce) != Some(nonce) || focus_epoch != st.current_epoch() {
        return;
    }
    st.disarm("disarmed");
    let _ = host.lock().unwrap().send(SessionCommand::CancelPending);
}

pub(crate) fn handle_set_source(
    st: &mut RuntimeState,
    tx: &SyncSender<Message>,
    nonce: u64,
    source: String,
) {
    if st.adapter.as_ref().map(|a| a.nonce) != Some(nonce) {
        return;
    }
    if st.armed {
        let _ = tx.try_send(Message::Reject {
            commit_id: None,
            reason: "disarm before changing the source".into(),
        });
        return;
    }
    if source != "qwerty" {
        let _ = tx.try_send(Message::Reject {
            commit_id: None,
            reason: format!("source {source} is not available in this build"),
        });
        return;
    }
    st.source = source;
    st.broadcast();
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_key(
    st: &mut RuntimeState,
    host: &Arc<Mutex<HostHandle>>,
    clock: &Arc<dyn Clock>,
    nonce: u64,
    focus_epoch: u64,
    key: String,
    pressed: bool,
    repeat: bool,
    t_us: u64,
) {
    let context_bad = st
        .context
        .as_ref()
        .map(|c| !c.active || c.secure || !c.editable)
        == Some(true);
    if !st.armed
        || repeat
        || st.adapter.as_ref().map(|a| a.nonce) != Some(nonce)
        || focus_epoch != st.current_epoch()
        || context_bad
    {
        return;
    }
    let Some(qk) = qwerty_key(&key) else {
        return;
    };
    let event = if pressed {
        st.qwerty.key_down(qk)
    } else {
        st.qwerty.key_up(qk)
    };
    let (base_adapter, base_service) =
        *st.key_clock.get_or_insert_with(|| (t_us, clock.now_us().0));
    let service_us = base_service + t_us.saturating_sub(base_adapter);
    if let Some((_, message)) = st.qwerty.to_midi(&event, Micros(service_us)) {
        st.seq += 1;
        let ev = TransportEvent {
            t_us: Micros(service_us),
            seq: Sequence(st.seq),
            source: SourceIdRef(SOURCE_QWERTY),
            message,
        };
        let _ = host.lock().unwrap().send_step(ev);
    }
}

pub(crate) fn handle_ack(
    st: &mut RuntimeState,
    tx: &SyncSender<Message>,
    nonce: u64,
    focus_epoch: u64,
    commit_id: u64,
    status: AckStatus,
) {
    if st.adapter.as_ref().map(|a| a.nonce) != Some(nonce) {
        return;
    }
    if !st.dedup.contains_key(&commit_id) {
        let _ = tx.try_send(Message::Reject {
            commit_id: Some(commit_id),
            reason: "unknown or expired commit id".into(),
        });
        return;
    }
    if focus_epoch < st.current_epoch() {
        return;
    }
    match status {
        AckStatus::SubmittedToClient => {
            st.delivery = Delivery::Submitted;
            st.delivery_message = "передано в приложение".into();
        }
        AckStatus::RejectedBeforeSubmit => {
            st.delivery = Delivery::Rejected;
            st.delivery_message = "приложение отклонило вставку".into();
        }
        AckStatus::UnknownDelivery => {
            st.delivery = Delivery::Unknown;
            st.delivery_message = "Проверьте документ. Автоповтор отключён.".into();
            st.disarm("неизвестная доставка; ввод остановлен");
        }
    }
    if st.pending_ack.as_ref().map(|p| p.commit_id) == Some(commit_id) {
        st.pending_ack = None;
    }
    st.broadcast();
}

pub(crate) fn qwerty_key(key: &str) -> Option<QwertyKey> {
    let mut chars = key.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return match key {
            "OctaveDown" | "[" => Some(QwertyKey::OctaveDown),
            "OctaveUp" | "]" => Some(QwertyKey::OctaveUp),
            "Space" => Some(QwertyKey::Pedal),
            _ => None,
        };
    }
    Some(QwertyKey::from_char(c.to_ascii_lowercase()))
}
