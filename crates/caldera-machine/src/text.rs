//! The wire format a definition describes. No I/O happens here.

use crate::definition::{Definition, When, Write};
use crate::line::{LineProtocol, Step};
use caldera_core::model::Channel;
use caldera_core::session::Reading;
use std::sync::Arc;

pub struct TextProtocol {
    definition: Arc<Definition>,
    bt: Option<f64>,
    et: Option<f64>,
    controls: Reading,
}

/// `value` with at most `decimals` places and no trailing zeros.
pub(crate) fn number(value: f64, decimals: u8) -> String {
    let s = format!("{value:.*}", usize::from(decimals));
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

impl TextProtocol {
    pub fn new(definition: Arc<Definition>) -> Self {
        TextProtocol { definition, bt: None, et: None, controls: Reading::default() }
    }
}

impl LineProtocol for TextProtocol {
    fn handshake(&self) -> Vec<Step> {
        let d = &self.definition;
        let step = |m: &crate::definition::Message| Step {
            frame: d.frame(&m.tag, m.value.as_deref()),
            wait_for_reply: m.await_reply,
        };
        d.protocol.connect.iter().map(step).collect()
    }

    fn poll_frame(&self) -> String {
        let poll = &self.definition.protocol.poll;
        self.definition.frame(&poll.tag, poll.value.as_deref())
    }

    fn write_frames(&self, channel: Channel, value: f64) -> Vec<String> {
        let d = &self.definition;
        let Some(control) = d.control(channel) else { return Vec::new() };
        let text = number(value, control.decimals);
        let on = text != "0";
        let applies = |w: &&Write| {
            let when = w.when.is_none_or(|when| (when == When::On) == on);
            when && w.if_reads.iter().all(|(&c, &v)| self.controls.control(c) == Some(v))
        };
        if control.write.is_empty() {
            return vec![d.frame(&control.tag, Some(&text))];
        }
        control
            .write
            .iter()
            .filter(applies)
            .map(|w| d.frame(&w.tag, Some(w.value.as_deref().unwrap_or(&text))))
            .collect()
    }

    fn shutdown_frames(&self) -> Vec<String> {
        let d = &self.definition;
        d.protocol.disconnect.iter().map(|m| d.frame(&m.tag, m.value.as_deref())).collect()
    }

    fn decode(&mut self, line: &str) -> bool {
        let p = &self.definition.protocol;
        let Some(body) =
            line.trim().strip_prefix(p.reply.start.as_str()).and_then(|s| s.strip_suffix(p.reply.end.as_str()))
        else {
            return false;
        };
        let mut fields = body.split(p.reply.separator.as_str());
        if p.reply.numbered_status && fields.next().and_then(|s| s.trim().parse::<f64>().ok()).is_none() {
            return false;
        }
        let mut recognised = false;
        for field in fields {
            let Some((key, value)) = field.split_once(p.reply.assign.as_str()) else { continue };
            let Some(value) = value.trim().parse::<f64>().ok().filter(|v| v.is_finite()) else { continue };
            let key = key.trim();
            if key == p.bean_temp {
                self.bt = Some(value);
            } else if key == p.air_temp {
                self.et = Some(value);
            } else if let Some(control) = self.definition.controls.iter().find(|c| c.tag == key) {
                self.controls.set_control(control.channel, value);
            } else {
                continue;
            }
            recognised = true;
        }
        // Without a status number, only a known field tells a reply from noise.
        recognised || p.reply.numbered_status
    }

    fn reading(&self) -> Option<Reading> {
        Some(Reading { bt: self.bt?, et: self.et?, ..self.controls })
    }

    fn reset(&mut self) {
        (self.bt, self.et, self.controls) = (None, None, Reading::default());
    }
}
