//! `pianosteno-ime-service --profiles DIR [--socket PATH] [--source qwerty]`.

use std::path::PathBuf;

fn main() {
    let mut socket = None;
    let mut source = None;
    let mut profiles = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => socket = args.next().map(PathBuf::from),
            "--source" => source = args.next(),
            "--profiles" => profiles = args.next().map(PathBuf::from),
            "--help" | "-h" => {
                println!(
                    "pianosteno-ime-service [--profiles DIR] [--socket PATH] [--source qwerty]"
                );
                return;
            }
            other => {
                eprintln!("unknown argument {other}");
                std::process::exit(2);
            }
        }
    }
    if let Some(dir) = profiles {
        std::env::set_var("PIANOSTENO_PROFILES_DIR", dir);
    }
    let config = match pianosteno_ime_service::ServiceConfig::resolve(socket, source) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("pianosteno-ime-service: {e}");
            std::process::exit(2);
        }
    };
    if let Err(e) = pianosteno_ime_service::run(config) {
        eprintln!("pianosteno-ime-service: {e}");
        std::process::exit(1);
    }
}
