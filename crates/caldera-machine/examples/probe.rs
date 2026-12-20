//! A raw terminal for checking a roaster's protocol.
//!
//!   cargo run -p caldera-machine --example probe -- --list
//!   cargo run -p caldera-machine --example probe -- [--roaster ID|FILE] [--port NAME] [--poll]
//!   cargo run -p caldera-machine --example probe -- --bluetooth [ADDRESS] [--roaster ID|FILE] [--poll]
//!
//! `--roaster` takes a built-in id or the path of a definition file (default: the first built in).
//! `--bluetooth` connects to a paired roaster directly (macOS), the way the app does. Close
//! other roasting software before connecting.
//!
//! Nothing is sent unless you ask. `--poll` runs the file's connect lines, then polls twice a
//! second. Type a tag and value to send it, for example `HP 10`. **That may turn the heater
//! on.** Stay at the machine. Everything is also written to `probe.log`. Press Ctrl+D to stop.

use caldera_bluetooth::pump_main;
use caldera_machine::definition::{built_in, Definition};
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

fn roaster(chosen: Option<String>) -> Result<Definition, Problem> {
    let mut built_in = built_in().into_iter();
    Ok(match chosen {
        None => built_in.next().ok_or("no roasters built in")?,
        Some(name) => match built_in.find(|d| d.id == name) {
            Some(definition) => definition,
            None => Definition::parse(&std::fs::read_to_string(&name)?)?,
        },
    })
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

    let definition = roaster(after("--roaster"))?;
    let direct = args.iter().any(|a| a == "--bluetooth");
    let port = if direct {
        let chosen = after("--bluetooth").filter(|a| !a.starts_with("--"));
        let names: Vec<&str> = definition.bluetooth.iter().flat_map(|b| &b.names).map(String::as_str).collect();
        bluetooth_targets(&names, chosen.as_deref()).into_iter().next().ok_or("no paired roaster found")?
    } else {
        let vendors: Vec<u16> = definition
            .usb
            .iter()
            .flat_map(|u| &u.vendor_ids)
            .filter_map(|id| u16::from_str_radix(id, 16).ok())
            .collect();
        after("--port")
            .or_else(|| candidate_ports(&vendors).into_iter().next())
            .ok_or("no USB serial port found; try --list")?
    };
    let baud = definition.usb.as_ref().map_or(115_200, |u| u.baud);
    let poll = args.iter().any(|a| a == "--poll");
    let mut link: Box<dyn Transport> =
        if direct { open_bluetooth(&port, baud)? } else { Box::new(SerialTransport::open(&port, baud)?) };
    let mut log = File::create("probe.log")?;
    let start = Instant::now();
    let mut note = |dir: &str, text: &str| {
        let line = format!("{:8.3} {dir} {}", start.elapsed().as_secs_f64(), text.trim());
        println!("{line}");
        let _ = writeln!(log, "{line}");
    };
    note("--", &format!("{} on {port} at {baud} baud, poll={poll}", definition.name));

    let (tx, typed) = mpsc::channel::<Option<String>>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = tx.send(Some(line));
        }
        let _ = tx.send(None);
    });

    let protocol = &definition.protocol;
    let mut queue: Vec<String> = Vec::new();
    if poll {
        queue.extend(protocol.connect.iter().map(|m| definition.frame(&m.tag, m.value.as_deref())));
    }
    let mut next_poll = Instant::now() + Duration::from_secs(1);
    loop {
        match typed.try_recv() {
            Ok(None) => return Ok(()),
            Ok(Some(text)) => {
                let text = text.trim();
                if !text.is_empty() {
                    let (tag, value) = text.split_once(' ').map_or((text, None), |(t, v)| (t, Some(v.trim())));
                    queue.push(definition.frame(&tag.to_uppercase(), value));
                }
            }
            Err(_) => {}
        }
        if poll && Instant::now() >= next_poll {
            queue.push(definition.frame(&protocol.poll.tag, protocol.poll.value.as_deref()));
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
