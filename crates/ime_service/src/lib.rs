//! PianoSteno IME service: one user-only Unix socket, one engine session, one
//! commit queue. The adapter validates focus epochs; this service never guesses
//! text and never retries an unknown delivery.

mod handlers;
mod pump;
mod socket;
mod state;

use pianosteno_carrier::CarrierKind;
use pianosteno_engine::{Engine, EngineConfig, SessionRuntime};
use pianosteno_midi_io::SOURCE_QWERTY;
use pianosteno_model::{Clock, SourceCaps, SourceIdRef, SystemClock};
use pianosteno_session_host::HostHandle;
use pianosteno_stenocode::Lexicon;
use std::path::Path;
use std::sync::{Arc, Mutex};

use crate::pump::{spawn_ack_watchdog, spawn_engine_pump};
use crate::socket::{bind_socket, nonce, peer_is_ours, spawn_connection};
use crate::state::{RuntimeState, ServiceConfig as Config};
pub use state::{ContextInfo, ServiceConfig, DEFAULT_SOURCE};

pub fn run(config: Config) -> Result<(), String> {
    let vocabulary = pianosteno_vocabulary::load_vocabulary(|k| std::env::var_os(k))?;
    let lexicon: Lexicon = vocabulary.bundle.lexicon;
    let carrier = CarrierKind::R3;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let mut engine_config = EngineConfig::elastic(carrier, config.bpm);
    engine_config.source_filter = Some(SOURCE_QWERTY);
    let mut engine = Engine::new(engine_config, lexicon).map_err(|e| e.to_string())?;
    engine.start(clock.now_us(), SourceCaps::qwerty());
    let runtime = SessionRuntime::new(engine, clock.clone(), SourceIdRef(SOURCE_QWERTY));
    let host = HostHandle::spawn(runtime, None)?;

    let listener = bind_socket(&config.socket)?;
    let nonce = nonce();
    let state = Arc::new(Mutex::new(RuntimeState::new(nonce, config.source.clone())));
    let host = Arc::new(Mutex::new(host));

    spawn_engine_pump(host.clone(), state.clone());
    spawn_ack_watchdog(state.clone());

    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(e) => return Err(format!("accept: {e}")),
        };
        if !peer_is_ours(&stream) {
            continue;
        }
        spawn_connection(stream, state.clone(), host.clone(), clock.clone());
    }
    Ok(())
}

pub fn cleanup(socket: &Path) {
    let _ = std::fs::remove_file(socket);
}
