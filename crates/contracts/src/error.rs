use std::fmt;

/// A validation error in a contract file, with a 1-based line number.
/// Displays as `file:line: message`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ContractError {
    pub file: String,
    pub line: usize,
    pub message: String,
}

impl ContractError {
    pub fn new(file: &str, line: usize, message: impl Into<String>) -> Self {
        ContractError { file: file.to_string(), line, message: message.into() }
    }
}

impl fmt::Display for ContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.file, self.line, self.message)
    }
}

impl std::error::Error for ContractError {}
