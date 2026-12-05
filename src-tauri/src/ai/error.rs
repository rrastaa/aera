#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AIError {
    Timeout,
    RateLimited,
    Network,
    Server { status: u16 },
    Authentication,
    InvalidRequest { status: u16 },
    Cancelled,
    Unknown(String),
}

impl AIError {
    pub fn is_retryable(&self) -> bool {
        match self {
            AIError::Timeout => true,
            AIError::RateLimited => true,
            AIError::Network => true,
            AIError::Server { status } => (500..=599).contains(status),
            AIError::Authentication => false,
            AIError::InvalidRequest { .. } => false,
            AIError::Cancelled => false,
            AIError::Unknown(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_retryable_errors() {
        assert!(AIError::Timeout.is_retryable());
        assert!(AIError::RateLimited.is_retryable());
        assert!(AIError::Network.is_retryable());
        assert!(AIError::Server { status: 500 }.is_retryable());
        assert!(AIError::Server { status: 503 }.is_retryable());
    }

    #[test]
    fn identifies_non_retryable_errors() {
        assert!(!AIError::Authentication.is_retryable());
        assert!(!AIError::InvalidRequest { status: 400 }.is_retryable());
        assert!(!AIError::Server { status: 404 }.is_retryable());
        assert!(!AIError::Cancelled.is_retryable());
        assert!(!AIError::Unknown("Unknown error".to_string()).is_retryable());
    }
}
