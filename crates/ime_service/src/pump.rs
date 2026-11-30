//! Engine pump, delivery queue and acknowledgement watchdog.

use crate::state::{RuntimeState, ACK_TIMEOUT};
use pianosteno_engine::EngineEffect;
use pianosteno_ime_proto::{Delivery, Message};
use pianosteno_model::Action;
use pianosteno_session_host::HostHandle;
use std::sync::mpsc::TrySendError;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub(crate) fn spawn_engine_pump(host: Arc<Mutex<HostHandle>>, state: Arc<Mutex<RuntimeState>>) {
    std::thread::Builder::new()
        .name("pianosteno-ime-engine".into())
        .spawn(move || loop {
            if !pump_once(&host, &state) {
                std::thread::sleep(Duration::from_millis(2));
            }
        })
        .ok();
}

/// One engine drain. Returns false when there was nothing to publish.
pub(crate) fn pump_once(host: &Arc<Mutex<HostHandle>>, state: &Arc<Mutex<RuntimeState>>) -> bool {
    let updates = host.lock().unwrap().poll(64);
    if updates.is_empty() {
        return false;
    }
    let mut st = state.lock().unwrap();
    let mut outgoing: Vec<Message> = Vec::new();
    for update in updates {
        absorb_update(&mut st, update, &mut outgoing);
    }
    broadcast_status(&mut st);
    deliver(&mut st, &outgoing);
    true
}

pub(crate) fn absorb_update(
    st: &mut RuntimeState,
    update: pianosteno_session_host::HostUpdate,
    outgoing: &mut Vec<Message>,
) {
    st.phase = update.snapshot.phase;
    st.pending_outline = update.snapshot.pending.clone();
    for effect in update.effects {
        apply_effect(st, effect, outgoing);
    }
}

pub(crate) fn apply_effect(
    st: &mut RuntimeState,
    effect: EngineEffect,
    outgoing: &mut Vec<Message>,
) {
    match effect {
        EngineEffect::Text {
            action, token_kind, ..
        } => apply_text(st, action, token_kind, outgoing),
        EngineEffect::RecoveryRequired { reason } => {
            st.delivery = Delivery::Rejected;
            st.delivery_message = format!("жест отклонён: {reason}");
            if st.armed {
                st.disarm("");
            }
        }
        EngineEffect::Finished { .. } => {
            st.delivery_message = "партитура завершена".into();
        }
        _ => {}
    }
}

pub(crate) fn apply_text(
    st: &mut RuntimeState,
    action: Action,
    token_kind: pianosteno_model::TokenKind,
    outgoing: &mut Vec<Message>,
) {
    match action {
        Action::InsertLiteral { text, .. } => {
            if let Some(msg) = st.accept_commit(text, &format!("{token_kind:?}")) {
                outgoing.push(msg);
            }
        }
        Action::FinishParagraph { newline } => {
            if let Some(msg) = st.accept_commit(newline.as_str().to_string(), "Control") {
                outgoing.push(msg);
            }
        }
        Action::UndoToken | Action::DeleteGrapheme | Action::CancelPrefix => {
            st.delivery = Delivery::Rejected;
            st.delivery_message = "внешняя отмена принадлежит редактору".into();
        }
        _ => {}
    }
}

pub(crate) fn broadcast_status(st: &mut RuntimeState) {
    let status = st.status();
    for (_, ui) in &st.ui_tx {
        let _ = ui.try_send(status.clone());
    }
}

/// Send queued commits in order. A full channel is an explicit disarm, never a
/// silent drop or a retry.
pub(crate) fn deliver(st: &mut RuntimeState, outgoing: &[Message]) {
    let Some(adapter) = st.adapter.clone() else {
        return;
    };
    for msg in outgoing {
        match adapter.tx.try_send(msg.clone()) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                st.disarm("очередь доставки переполнена; ввод остановлен");
                break;
            }
        }
    }
}

pub(crate) fn spawn_ack_watchdog(state: Arc<Mutex<RuntimeState>>) {
    std::thread::Builder::new()
        .name("pianosteno-ime-ack".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_millis(50));
            let mut st = state.lock().unwrap();
            let timed_out = st
                .pending_ack
                .as_ref()
                .is_some_and(|p| p.started.elapsed() > ACK_TIMEOUT);
            if timed_out {
                st.delivery = Delivery::Unknown;
                st.delivery_message =
                    "Нет подтверждения вставки. Проверьте документ. Автоповтор отключён.".into();
                st.disarm("");
                st.broadcast();
            }
        })
        .ok();
}
