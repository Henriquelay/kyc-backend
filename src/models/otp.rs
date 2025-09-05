    use std::marker::PhantomData;

use axum::{Json, Router, extract::State, routing::post};
use serde::Deserialize;
use uuid::Uuid;

use crate::routes::{Ack, Random, Received, RequestState, Validated};

#[derive(Deserialize)]
pub struct Otp<S>
where
    S: RequestState,
{
    /// The session ID from the phone verification
    pub session_id: Uuid,
    /// The 6-digit OTP code
    pub code: String,
    /// Metadata state of the request
    state: PhantomData<S>,
}

impl<S> std::fmt::Debug for Otp<S>
where
    S: RequestState,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Otp")
            .field("session_id", &self.session_id)
            .field("code", &"[redacted]")
            .field("state", &self.state)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ValidationError {
    #[error("OTP code must be exactly 6 digits")]
    InvalidLength,
    #[error("OTP code must contain only digits")]
    InvalidCharacters,
}

impl Otp<Received> {
    fn validate(mut self) -> Result<Otp<Validated>, ValidationError> {
        self.code = self.code.trim().to_string();
        
        if self.code.len() != 6 {
            return Err(ValidationError::InvalidLength);
        }
        
        if !self.code.chars().all(|c| c.is_ascii_digit()) {
            return Err(ValidationError::InvalidCharacters);
        }
        
        Ok(Otp {
            session_id: self.session_id,
            code: self.code,
            state: PhantomData,
        })
    }
}
