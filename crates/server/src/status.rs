//! How a running server speaks to its operator: the status lines on standard
//! output, and the explanations on standard error.

use std::io::Write;

use chorus_control::catalog::one_line;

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
        println!("{}", self.line(line));
    }

    /// What [`Status::say`] prints: one line, whatever a speaker or a phone
    /// app put in it.
    fn line(&self, line: &str) -> String {
        format!(
            "chorus-server: {} {} {}",
            one_line(line),
            self.real_time,
            self.memory
        )
    }
}

/// Explain a refusal or a failure on standard error: what, then why.
pub fn report(what: &str, detail: &str) {
    let mut err = std::io::stderr();
    let _ = writeln!(err, "chorus-server: {}: {}", what, detail);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_line_is_one_line_whatever_was_put_in_it() {
        let status = Status {
            real_time: "rt=on".to_string(),
            memory: "mem=locked".to_string(),
        };
        assert_eq!(
            status.line("client session id=den software=\"1.0\nbeta\""),
            "chorus-server: client session id=den software=\"1.0\\nbeta\" rt=on mem=locked"
        );
    }
}
