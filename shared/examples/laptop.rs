//! A pretend laptop, to try the phone app without one:
//! `cargo run --example laptop http://127.0.0.1:8787#TOKEN laptop.json`
//!
//! Writes the memory of a phone that has just scanned the code, answers every
//! request, and sends an alert when a file named `laptop.json.alert` appears.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use notivago_shared::crypto::{Direction, Secret};
use notivago_shared::message::{Command, Envelope};
use notivago_shared::relay::Relay;
use serde_json::{Value, json};

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

fn state() -> Value {
    json!({
        "computer": "Notebook de teste",
        "metrics": { "cpu_percent": 23.0, "zone_c": 61.0, "gpu_percent": 8.0, "gpu_c": 52.0, "battery_percent": 84.0, "on_ac": true, "disk_c": 39.0, "battery_c": 31.0 },
        "screen": { "on": true, "remaining": null },
        "lid": { "on": true, "remaining": 5400 },
        "lid_closed": false,
        "top": [
            { "pid": 4242, "start_time": 1, "name": "node", "cpu": 12.0, "protected": false, "ports": [3000, 5173] },
            { "pid": 4, "start_time": 1, "name": "System", "cpu": 2.0, "protected": true, "ports": [] }
        ]
    })
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (place, file) = (args.next().expect("server"), PathBuf::from(args.next().expect("file")));
    let secret = Secret::generate();
    let memory = json!({
        "pairing": { "secret": secret.encode(), "servers": [place], "device": "test" },
        "confirmed": false, "state": null, "state_at": 0, "last_seen": 0, "history": [], "quiet": false, "seen": {}
    });
    std::fs::write(&file, memory.to_string()).unwrap();

    let say = |body: Value| {
        let text = serde_json::to_vec(&Envelope { id: Secret::generate().encode(), at: now(), body }).unwrap();
        let out = secret.channel(Direction::ToPhone);
        Relay::new(&place).publish(&out.topic, &out.seal(&text), true).unwrap();
    };
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let alert = file.with_extension("json.alert");
            while !alert.exists() {
                std::thread::sleep(Duration::from_millis(200));
            }
            say(json!({ "is": "alert", "alert": "on_battery", "state": state() }));
            println!("sent the alert");
        });
        say(json!({ "is": "alive", "state": state() }));
        println!("ready");
        let requests = secret.channel(Direction::ToPc);
        let mut since = (now() / 1000).to_string();
        loop {
            let _ = Relay::new(&place).listen(&requests.topic, &mut since, |message| {
                let opened = message.and_then(|m| requests.open(m)).and_then(|m| serde_json::from_slice::<Envelope<Command>>(&m).ok());
                if let Some(request) = opened {
                    println!("asked {:?}", request.body);
                    say(json!({ "is": "state", "re": request.id, "error": null, "state": state() }));
                }
                true
            });
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}
