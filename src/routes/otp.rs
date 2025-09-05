use std::marker::PhantomData;

use axum::{Json, Router, extract::State, routing::post};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    mock::Worker,
    routes::{Ack, Received, RequestState, Validated},
};

#[derive(Deserialize)]
pub(super) struct Otp<S>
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
pub(super) enum ValidationError {
    #[error("OTP code must be exactly 6 digits")]
    InvalidLength,
    #[error("OTP code must contain only digits")]
    InvalidCharacters,
}

impl Otp<Received> {
    fn validate(self) -> Result<Otp<Validated>, ValidationError> {
        let code = self.code.trim().to_owned();

        if code.len() != 6 {
            return Err(ValidationError::InvalidLength);
        }

        if !code.chars().all(|c| c.is_ascii_digit()) {
            return Err(ValidationError::InvalidCharacters);
        }

        Ok(Otp {
            session_id: self.session_id,
            code,
            state: PhantomData,
        })
    }
}

#[axum::debug_handler]
async fn handler(State(mut worker): State<Worker>, Json(otp): Json<Otp<Received>>) -> Ack {
    let ack = Ack::from_session_id(otp.session_id);

    tokio::spawn(async move { worker.work(&ack.session_id).await });

    ack
}

pub(super) fn router() -> Router<Worker> {
    Router::new().route("/otp", post(handler))
}
