//! How a running server speaks to its operator: the status lines on standard
//! output, and the explanations on standard error.

use std::io::Write;

/// Every status line carries the contract phrases, so a run that is missing
/// part of the contract says so every time it says anything.
#[derive(Clone)]
pub struct Status {
    /// What the audio thread's scheduling came to.
    pub real_time: String,
    /// What the memory lock came to.
    pub memory: String,
}

impl Status {
    /// Print one status line, with the contract phrases after it.
    pub fn say(&self, line: &str) {
        println!("chorus-server: {} {} {}", line, self.real_time, self.memory);
    }
}

/// Explain a refusal or a failure on standard error: what, then why.
pub fn report(what: &str, detail: &str) {
    let mut err = std::io::stderr();
    let _ = writeln!(err, "chorus-server: {}: {}", what, detail);
}
