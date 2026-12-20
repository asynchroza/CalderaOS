//! Announcements read by one of the Mac's own voices, through `/usr/bin/say`. Works offline.

use std::collections::VecDeque;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::OnceLock;
use std::time::Duration;

const SAY: &str = "/usr/bin/say";
/// The English women's voices macOS ships or offers to download.
const VOICES: [&str; 13] = [
    "Samantha", "Ava", "Allison", "Susan", "Zoe", "Karen", "Serena", "Kate", "Moira", "Tessa", "Fiona", "Veena",
    "Kathy",
];
/// Announcements waiting their turn; beyond this the oldest is out of date.
const BACKLOG: usize = 4;
const LONGEST: usize = 200;

#[derive(Debug, Clone, PartialEq)]
struct Phrase {
    text: String,
    voice: String,
    /// Cuts off whatever is being said.
    urgent: bool,
}

pub struct Speaker {
    queue: Sender<Phrase>,
    voices: OnceLock<Vec<String>>,
}

impl Speaker {
    pub fn start() -> Speaker {
        let (queue, rx) = mpsc::channel();
        std::thread::spawn(move || read_aloud(rx));
        Speaker { queue, voices: OnceLock::new() }
    }

    /// The voices installed on this computer; none where there is no `say`.
    pub fn voices(&self) -> Vec<String> {
        self.voices
            .get_or_init(|| match Command::new(SAY).args(["-v", "?"]).output() {
                Ok(out) => installed(&String::from_utf8_lossy(&out.stdout)),
                Err(_) => Vec::new(),
            })
            .clone()
    }

    pub fn say(&self, text: &str, voice: &str, urgent: bool) {
        let text: String = text.chars().take(LONGEST).collect();
        // A voice that has since been removed falls back to the system's.
        let voice = self.voices().into_iter().find(|v| v == voice).unwrap_or_default();
        let _ = self.queue.send(Phrase { text, voice, urgent });
    }
}

/// Picks the known voices out of `say -v ?`, whose lines are `name  locale  # sample`.
fn installed(listing: &str) -> Vec<String> {
    let names: Vec<String> = listing
        .lines()
        .filter_map(|line| line.split('#').next()?.trim_end().rsplit_once(char::is_whitespace))
        .map(|(name, _locale)| name.trim().to_string())
        .collect();
    VOICES
        .iter()
        .flat_map(|known| names.iter().filter(move |n| *n == known || n.starts_with(&format!("{known} ("))))
        .cloned()
        .collect()
}

fn enqueue(queue: &mut VecDeque<Phrase>, phrase: Phrase) {
    if queue.iter().any(|p| p.text == phrase.text) {
        return;
    }
    if phrase.urgent {
        // Ahead of the ordinary ones, after any other urgent one.
        let at = queue.iter().take_while(|p| p.urgent).count();
        queue.insert(at, phrase);
    } else {
        queue.push_back(phrase);
    }
    while queue.len() > BACKLOG {
        let oldest = queue.iter().position(|p| !p.urgent).unwrap_or(0);
        queue.remove(oldest);
    }
}

fn speak(phrase: &Phrase) -> std::io::Result<Child> {
    let mut say = Command::new(SAY);
    if !phrase.voice.is_empty() {
        say.args(["-v", &phrase.voice]);
    }
    // Through stdin, so that no wording can be mistaken for an option.
    let mut child = say.stdin(Stdio::piped()).spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(phrase.text.as_bytes())?;
    }
    Ok(child)
}

/// One at a time, so announcements do not talk over each other.
fn read_aloud(rx: Receiver<Phrase>) {
    let mut queue = VecDeque::new();
    loop {
        let phrase = match queue.pop_front() {
            Some(p) => p,
            None => match rx.recv() {
                Ok(p) => p,
                Err(_) => return,
            },
        };
        let Ok(mut child) = speak(&phrase) else { continue };
        while matches!(child.try_wait(), Ok(None)) {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(next) => {
                    if next.urgent && !phrase.urgent {
                        let _ = child.kill();
                    }
                    enqueue(&mut queue, next);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    let _ = child.kill();
                    return;
                }
            }
        }
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_only_the_known_voices_that_are_installed() {
        let listing = "Albert              en_US    # Hello!\n\
                       Karen               en_AU    # Hello! My name is Karen.\n\
                       Eddy (English (US)) en_US    # Hello!\n\
                       Samantha            en_US    # Hello! My name is Samantha.\n\
                       Ava (Premium)       en_US    # Hello!\n";
        assert_eq!(installed(listing), ["Samantha", "Ava (Premium)", "Karen"]);
    }

    #[test]
    fn urgent_goes_first_repeats_are_dropped_and_the_backlog_is_short() {
        let p = |text: &str, urgent| Phrase { text: text.into(), voice: String::new(), urgent };
        let mut q = VecDeque::new();
        for text in ["one", "two", "two", "three"] {
            enqueue(&mut q, p(text, false));
        }
        enqueue(&mut q, p("fire", true));
        enqueue(&mut q, p("smoke", true));
        enqueue(&mut q, p("four", false));
        let texts: Vec<_> = q.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(texts, ["fire", "smoke", "three", "four"]);
    }
}
