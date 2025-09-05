use std::marker::PhantomData;

use axum::{Json, Router, extract::State, routing::post};
use serde::Deserialize;

use crate::routes::{Ack, Random, Received, RequestState, Validated};

#[derive(Deserialize)]
pub struct PhoneNumber<S>
where
    S: RequestState,
{
    /// The phone number in E.164 format
    pub number: String,
    /// Metadata state of the request
    state: PhantomData<S>,
}

impl<S> std::fmt::Debug for PhoneNumber<S>
where
    S: RequestState,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneNumber")
            .field("number", &"[redacted]")
            .field("state", &self.state)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ValidationError {
    #[error("Invalid country code: {0}")]
    InvalidCountryCode(String),
}

impl PhoneNumber<Received> {
    fn validate(mut self) -> Result<PhoneNumber<Validated>, ValidationError> {
        self.number = self.number.trim().to_string();
        // Basic validation: check if the number starts with '+' and is followed by digits
        if self.number.starts_with('+') && self.number[1..].chars().all(|c| c.is_ascii_digit()) {
            Ok(PhoneNumber {
                number: self.number,
                state: PhantomData,
            })
        } else {
            Err(ValidationError::InvalidCountryCode(self.number))
        }
    }
}

#[axum::debug_handler]
async fn handler(
    State(mut rng): State<Random>,
    Json(phone): Json<PhoneNumber<Received>>,
) -> Json<Ack> {
    let ack = Ack::new_session();
    tokio::spawn(async move { rng.simulate_work().await });

    Json(ack)
}

pub(super) fn router() -> Router<Random> {
    Router::new().route("/phonenumber", post(handler))
}
