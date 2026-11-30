//! Port listing and live monitoring commands.

use serde_json::json;

/// List ALSA ports. The `json` flag is accepted for compatibility; port listing
/// has always emitted JSON on success.
pub fn ports() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        match pianosteno_midi_io::alsa::list_ports() {
            Ok(ports) => {
                println!("{}", serde_json::to_string_pretty(&ports).unwrap());
                Ok(())
            }
            Err(e) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({"error": e.to_string()})).unwrap()
                );
                Err(e.to_string())
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err("ALSA ports are only implemented on Linux".into())
    }
}

pub fn monitor(port: &str, seconds: u64, json_out: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let target = if port == "virtual" {
            None
        } else {
            let (client, p) = port
                .split_once(':')
                .ok_or_else(|| "port must be client:port or virtual".to_string())?;
            Some((
                client.parse::<u8>().map_err(|_| "bad client id")?,
                p.parse::<u8>().map_err(|_| "bad port id")?,
            ))
        };
        let (tx, mut rx) = pianosteno_midi_io::bounded_queue(4096);
        let clock: std::sync::Arc<dyn pianosteno_model::Clock> =
            std::sync::Arc::new(pianosteno_model::SystemClock::new());
        let mut session =
            pianosteno_midi_io::alsa::open_input(target, tx, clock).map_err(|e| e.to_string())?;
        let start = std::time::Instant::now();
        let mut seen = 0usize;
        while start.elapsed().as_secs() < seconds {
            for ev in rx.drain(256) {
                seen += 1;
                if json_out {
                    println!("{}", serde_json::to_string(&ev).unwrap());
                } else {
                    println!("{:>10} {:?}", ev.t_us.0, ev.message);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let metrics = rx.metrics();
        session.stop();
        eprintln!("captured {seen} events; queue metrics {metrics:?}");
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (port, seconds, json_out);
        Err("ALSA monitor is only implemented on Linux".into())
    }
}
