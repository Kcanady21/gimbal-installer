// SPDX-License-Identifier: GPL-3.0-or-later
//! `gimbal-install run --events`: one JSON object per line (handoff 11
//! report, "Events"), and the state the Installing page shows.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Stage {
        id: String,
        #[serde(default)]
        title: Option<String>,
        state: String,
    },
    Progress {
        fraction: f64,
        #[serde(default)]
        detail: Option<String>,
    },
    Notice {
        message: String,
    },
    Log {
        line: String,
    },
    PointOfNoReturn,
    Done {
        ok: bool,
        #[serde(default)]
        code: Option<String>,
        #[serde(default)]
        message: Option<String>,
        #[serde(default)]
        log: Option<String>,
    },
}

/// A line the app can't read becomes a log line, so nothing is lost.
pub fn parse_line(line: &str) -> Event {
    serde_json::from_str(line).unwrap_or_else(|_| Event::Log {
        line: line.to_string(),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Running,
    Succeeded,
    Failed { code: String, message: String },
}

/// What the Installing page shows, built from the events in order.
#[derive(Debug, Clone)]
pub struct InstallState {
    /// The current step in plain words, for example "Downloading Gimbal OS".
    pub step: String,
    pub fraction: f64,
    /// Which app is compiling, when one is.
    pub detail: Option<String>,
    pub notices: Vec<String>,
    pub log: Vec<String>,
    pub log_path: Option<String>,
    /// The disk has been partitioned: cancelling now leaves it erased.
    pub erased: bool,
    pub outcome: Outcome,
}

/// Log lines kept for the Details view; the full log is in the log file.
pub const LOG_KEEP: usize = 5000;

impl Default for InstallState {
    fn default() -> Self {
        Self {
            step: "Starting".to_string(),
            fraction: 0.0,
            detail: None,
            notices: Vec::new(),
            log: Vec::new(),
            log_path: None,
            erased: false,
            outcome: Outcome::Running,
        }
    }
}

impl InstallState {
    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Stage {
                title: Some(title),
                state,
                ..
            } if state == "started" => self.step = title,
            Event::Stage { .. } => {}
            Event::Progress { fraction, detail } => {
                // The script never goes backwards; keep it that way here too.
                if fraction > self.fraction {
                    self.fraction = fraction.min(1.0);
                }
                self.detail = detail;
            }
            Event::Notice { message } => {
                if self.log_path.is_none()
                    && let Some(path) = message.strip_prefix("The install log is ")
                {
                    self.log_path = Some(path.trim_end_matches('.').to_string());
                }
                self.log.push(message.clone());
                self.notices.push(message);
            }
            Event::Log { line } => self.log.push(line),
            Event::PointOfNoReturn => self.erased = true,
            Event::Done {
                ok,
                code,
                message,
                log,
            } => {
                if log.is_some() {
                    self.log_path = log;
                }
                self.detail = None;
                if ok {
                    self.fraction = 1.0;
                    self.step = "Finished".to_string();
                    self.outcome = Outcome::Succeeded;
                } else {
                    self.outcome = Outcome::Failed {
                        code: code.unwrap_or_else(|| "install-failed".to_string()),
                        message: message.unwrap_or_else(|| "The install stopped.".to_string()),
                    };
                }
            }
        }
        if self.log.len() > LOG_KEEP {
            let drop = self.log.len() - LOG_KEEP;
            self.log.drain(..drop);
        }
    }

    /// The backend ended without a done event (it crashed or was killed).
    pub fn ended_without_done(&mut self) {
        if self.outcome == Outcome::Running {
            let message = if self.erased {
                "The installer stopped unexpectedly after the disk was erased, so this computer can't start Gimbal OS yet. Run the installer again."
            } else {
                "The installer stopped unexpectedly. Nothing on the disk was changed."
            };
            self.outcome = Outcome::Failed {
                code: "install-failed".into(),
                message: message.into(),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STREAM: &str = include_str!("../tests/fixtures/events-ok.jsonl");

    #[test]
    fn parses_every_event_type() {
        let events: Vec<Event> = STREAM.lines().map(parse_line).collect();
        assert!(events.iter().any(|e| matches!(e, Event::PointOfNoReturn)));
        assert!(matches!(events.last(), Some(Event::Done { ok: true, .. })));
        assert!(
            events
                .iter()
                .all(|e| !matches!(e, Event::Log { line } if line.starts_with('{')))
        );
    }

    #[test]
    fn state_follows_a_successful_install() {
        let mut s = InstallState::default();
        let mut seen_detail = false;
        let mut last = 0.0;
        for line in STREAM.lines() {
            s.apply(parse_line(line));
            assert!(s.fraction >= last);
            last = s.fraction;
            seen_detail |= s.detail.as_deref() == Some("Building Gimbal Text");
        }
        assert!(seen_detail);
        assert_eq!(s.outcome, Outcome::Succeeded);
        assert_eq!(s.fraction, 1.0);
        assert_eq!(
            s.log_path.as_deref(),
            Some("/tmp/gimbal-install-20261202T193510Z.log")
        );
        assert!(s.erased);
        assert!(s.detail.is_none());
    }

    #[test]
    fn failure_keeps_the_code_and_message() {
        let mut s = InstallState::default();
        s.apply(parse_line(r#"{"type":"done","ok":false,"code":"no-network","message":"Gimbal OS needs the internet to install.","log":"/tmp/x.log"}"#));
        assert_eq!(
            s.outcome,
            Outcome::Failed {
                code: "no-network".into(),
                message: "Gimbal OS needs the internet to install.".into()
            }
        );
    }

    #[test]
    fn a_line_that_is_not_an_event_becomes_log() {
        assert_eq!(
            parse_line("plain text"),
            Event::Log {
                line: "plain text".into()
            }
        );
        assert_eq!(
            parse_line(r#"{"type":"mystery"}"#),
            Event::Log {
                line: r#"{"type":"mystery"}"#.into()
            }
        );
    }

    #[test]
    fn ending_without_done_depends_on_the_erase() {
        let mut s = InstallState::default();
        s.ended_without_done();
        assert!(
            matches!(&s.outcome, Outcome::Failed { message, .. } if message.contains("Nothing on the disk"))
        );
        let mut s = InstallState::default();
        s.apply(Event::PointOfNoReturn);
        s.ended_without_done();
        assert!(
            matches!(&s.outcome, Outcome::Failed { message, .. } if message.contains("erased"))
        );
    }

    #[test]
    fn progress_never_goes_backwards() {
        let mut s = InstallState::default();
        s.apply(Event::Progress {
            fraction: 0.5,
            detail: None,
        });
        s.apply(Event::Progress {
            fraction: 0.4,
            detail: Some("x".into()),
        });
        assert_eq!(s.fraction, 0.5);
        assert_eq!(s.detail.as_deref(), Some("x"));
    }
}
