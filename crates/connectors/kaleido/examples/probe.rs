//! A raw terminal for checking the protocol against a real roaster.
//!
//!   cargo run -p caldera-kaleido --example probe -- --list
//!   cargo run -p caldera-kaleido --example probe -- [--port NAME] [--baud 57600] [--poll]
//!   cargo run -p caldera-kaleido --example probe -- --bluetooth [ADDRESS] [--poll]
//!
//! `--bluetooth` connects to a paired roaster directly (macOS), the way the app does. Close
//! other roasting software before connecting.
//!
//! Nothing is sent unless you ask. `--poll` sends `PI`, `TU C`, then `RD A0` twice a second.
//! Type a tag and value to send it, for example `HP 10`, `SC AR` or `RD A0`.
//! **`HP` turns the heater on.** Stay at the machine. Everything is also written to
//! `kaleido-probe.log`. Press Ctrl+D to stop.

use caldera_bluetooth::pump_main;
use caldera_kaleido::codec::frame;
use caldera_kaleido::{BAUD, BLUETOOTH_NAMES, USB_VENDORS};
use caldera_machine::transport::{bluetooth_targets, candidate_ports, open_bluetooth, SerialTransport, Transport};
use std::fs::File;
use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant};

type Problem = Box<dyn std::error::Error + Send + Sync>;

fn main() -> Result<(), Problem> {
    // A Bluetooth channel is used off the main thread while the main one runs its run loop.
    let worker = std::thread::spawn(run);
    while !worker.is_finished() {
        pump_main(Duration::from_millis(20));
    }
    worker.join().map_err(|_| "the probe crashed")?
}

fn run() -> Result<(), Problem> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let after = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();

    if args.iter().any(|a| a == "--list") {
        for p in serialport::available_ports()? {
            println!("{}  {:?}", p.port_name, p.port_type);
        }
        return Ok(());
    }

    let direct = args.iter().any(|a| a == "--bluetooth");
    let port = if direct {
        let chosen = after("--bluetooth").filter(|a| !a.starts_with("--"));
        bluetooth_targets(&BLUETOOTH_NAMES, chosen.as_deref()).into_iter().next().ok_or("no paired roaster found")?
    } else {
        after("--port")
            .or_else(|| candidate_ports(&USB_VENDORS).into_iter().next())
            .ok_or("no USB serial port found; try --list")?
    };
    let baud = after("--baud").map(|b| b.parse()).transpose()?.unwrap_or(BAUD);
    let poll = args.iter().any(|a| a == "--poll");
    let mut link: Box<dyn Transport> =
        if direct { open_bluetooth(&port, baud)? } else { Box::new(SerialTransport::open(&port, baud)?) };
    let mut log = File::create("kaleido-probe.log")?;
    let start = Instant::now();
    let mut note = |dir: &str, text: &str| {
        let line = format!("{:8.3} {dir} {}", start.elapsed().as_secs_f64(), text.trim());
        println!("{line}");
        let _ = writeln!(log, "{line}");
    };
    note("--", &format!("{port} at {baud} baud, poll={poll}"));

    let (tx, typed) = mpsc::channel::<Option<String>>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = tx.send(Some(line));
        }
        let _ = tx.send(None);
    });

    let mut queue: Vec<String> = if poll { vec![frame("PI", None), frame("TU", Some("C"))] } else { Vec::new() };
    let mut next_poll = Instant::now() + Duration::from_secs(1);
    loop {
        match typed.try_recv() {
            Ok(None) => return Ok(()),
            Ok(Some(text)) => {
                let text = text.trim();
                if !text.is_empty() {
                    let (tag, value) = text.split_once(' ').map_or((text, None), |(t, v)| (t, Some(v.trim())));
                    queue.push(frame(&tag.to_uppercase(), value));
                }
            }
            Err(_) => {}
        }
        if poll && Instant::now() >= next_poll {
            queue.push(frame("RD", Some("A0")));
            next_poll = Instant::now() + Duration::from_millis(500);
        }
        if !queue.is_empty() {
            let out = queue.remove(0);
            link.send(&out)?;
            note("->", &out);
        }
        if let Some(line) = link.read_line(Duration::from_millis(100))? {
            note("<-", &line);
        }
    }
}
