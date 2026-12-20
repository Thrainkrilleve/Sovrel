// SPDX-FileCopyrightText: 2026 Thrainkrilleve
// SPDX-License-Identifier: AGPL-3.0-only

//! Where a running task says what it's doing: the terminal, or a job the browser page polls.

use std::io::Write;
use std::sync::{Arc, Mutex};

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A new step, such as "Taking a backup".
    Step,
    Info,
    Ok,
    Warn,
    Error,
    /// A line from a command the step ran.
    Output,
}

pub trait Report: Send + Sync {
    fn emit(&self, kind: Kind, text: &str);

    fn step(&self, text: &str) {
        self.emit(Kind::Step, text);
    }
    fn info(&self, text: &str) {
        self.emit(Kind::Info, text);
    }
    fn ok(&self, text: &str) {
        self.emit(Kind::Ok, text);
    }
    fn warn(&self, text: &str) {
        self.emit(Kind::Warn, text);
    }
    fn error(&self, text: &str) {
        self.emit(Kind::Error, text);
    }
    fn output(&self, text: &str) {
        self.emit(Kind::Output, text);
    }
}

/// Prints to the terminal.
pub struct Terminal;

impl Report for Terminal {
    fn emit(&self, kind: Kind, text: &str) {
        let mut out = std::io::stdout().lock();
        let _ = match kind {
            Kind::Step => writeln!(out, "\n\x1b[1m== {text}\x1b[0m"),
            Kind::Info => writeln!(out, "   {text}"),
            Kind::Ok => writeln!(out, "\x1b[32m✓\x1b[0m  {text}"),
            Kind::Warn => writeln!(out, "\x1b[33m!\x1b[0m  {text}"),
            Kind::Error => writeln!(out, "\x1b[31m✗\x1b[0m  {text}"),
            Kind::Output => writeln!(out, "\x1b[2m   │ {text}\x1b[0m"),
        };
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Event {
    pub kind: Kind,
    pub text: String,
}

/// A task the browser page started. The page asks for new events every half second.
#[derive(Default)]
pub struct Job {
    pub events: Vec<Event>,
    /// `Some(true)` when it finished without an error.
    pub done: Option<bool>,
    /// What the task handed back for the page, such as the secrets to save.
    pub result: Option<serde_json::Value>,
}

#[derive(Clone, Default)]
pub struct JobHandle(pub Arc<Mutex<Job>>);

impl Report for JobHandle {
    fn emit(&self, kind: Kind, text: &str) {
        let mut job = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // A long command log can't grow without end. Steps and results always get in.
        if job.events.len() >= 5000 && kind == Kind::Output {
            return;
        }
        job.events.push(Event {
            kind,
            text: text.to_string(),
        });
    }
}

/// Drops everything: for small side tasks whose lines would only be noise, such as writing
/// the update record for the IT page.
pub struct Quiet;

impl Report for Quiet {
    fn emit(&self, _kind: Kind, _text: &str) {}
}

/// Keeps the ok and info lines, for a caller that shows them its own way.
#[derive(Default)]
pub struct Collect(Mutex<Vec<String>>);

impl Collect {
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Report for Collect {
    fn emit(&self, kind: Kind, text: &str) {
        if matches!(kind, Kind::Ok | Kind::Info) {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(text.to_string());
        }
    }
}
