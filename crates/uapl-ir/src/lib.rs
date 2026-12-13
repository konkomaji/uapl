#![forbid(unsafe_code)]
use anyhow::Result;
use regex::Regex;
use std::sync::LazyLock;

pub const VERSION: i64 = 1;
pub struct Message<'a> {
    pub entry: usize,
    pub conversation: usize,
    pub sequence: usize,
    pub role: &'a str,
    pub text: &'a str,
    pub session: Option<&'a str>,
    pub native: Option<&'a str>,
    pub parent: Option<&'a str>,
}
pub type Sink<'a> = dyn FnMut(Message<'_>) -> Result<()> + 'a;

#[derive(Default)]
pub struct Coverage {
    pub invalid: u64,
    pub deferred: u64,
    pub unsupported: u64,
    pub opaque_files: u64,
    pub withheld: u64,
    pub indexed: u64,
}

// Exclude the complete message. Never index fragments of recognised secrets.
pub fn sensitive(text: &str) -> bool {
    static RISK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
 r"(?ix)https?://|www\.|@|password|passwd|passphrase|private[\s_-]*key|api[\s_-]*key|access[\s_-]*key|authorization|cookie|bearer|secret|token|credential|session[\s_-]*id|sk-[\w-]+|gh[pousr]_|github_pat_|AKIA[A-Z0-9]+|eyJ[A-Za-z0-9_-]+\.|[0-9]{7,}|[A-Za-z0-9_+/=-]{24,}|(?:\d[\s().+-]*){10,}|[a-z]:\\|/(?:home|users)/"
 ).unwrap()
    });
    RISK.is_match(text)
}
pub fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}\p{M}_]+").unwrap());
    WORD.find_iter(text).map(|m| m.as_str().to_lowercase())
}
