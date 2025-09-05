use std::marker::PhantomData;

use axum::{Json, Router, extract::State, routing::post};
use chrono::NaiveDate;
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    mock::Worker,
    routes::{Ack, Received, RequestState, Validated},
};

#[derive(Deserialize)]
pub(super) struct Details<S>
where
    S: RequestState,
{
    /// The session ID from the OTP verification
    pub session_id: Uuid,
    /// Full legal name
    pub full_name: String,
    /// Date of birth
    pub day_of_birth: NaiveDate,
    /// Social Security Number
    pub ssn: String,
    /// Metadata state of the request
    state: PhantomData<S>,
}

impl<S> std::fmt::Debug for Details<S>
where
    S: RequestState,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Details")
            .field("session_id", &self.session_id)
            .field("full_name", &"[redacted]")
            .field("day_of_birth", &"[redacted]")
            .field("ssn", &"[redacted]")
            .field("state", &self.state)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ValidationError {
    #[error("Date of birth must be in the past")]
    DateInFuture,
}

impl Details<Received> {
    fn validate(self) -> Result<Details<Validated>, ValidationError> {
        // Validate that the date is in the past
        let today = chrono::Local::now().date_naive();
        if self.day_of_birth > today {
            return Err(ValidationError::DateInFuture);
        }

        Ok(Details {
            session_id: self.session_id,
            full_name: self.full_name,
            day_of_birth: self.day_of_birth,
            ssn: self.ssn,
            state: PhantomData,
        })
    }
}

#[axum::debug_handler]
async fn handler(
    State(mut worker): State<Worker>,
    Json(details): Json<Details<Received>>,
) -> Json<Ack> {
    let ack = Ack::from_session_id(details.session_id);

    tokio::spawn(async move { worker.work(&details.session_id).await });

    Json(ack)
}

pub(super) fn router() -> Router<Worker> {
    Router::new().route("/details", post(handler))
}
