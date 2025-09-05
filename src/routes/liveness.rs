use std::marker::PhantomData;

use axum::{Json, Router, extract::State, routing::post};
use serde::Deserialize;
use uuid::Uuid;

use crate::routes::{Ack, Random, Received, RequestState, Validated};

#[derive(Deserialize)]
pub(super) struct LivenessCheck<S>
where
    S: RequestState,
{
    /// The session ID (optional for liveness check)
    pub session_id: Option<Uuid>,
    /// Confirmation that liveness check was completed
    pub confirmation: bool,
    /// Metadata state of the request
    state: PhantomData<S>,
}

impl<S> std::fmt::Debug for LivenessCheck<S>
where
    S: RequestState,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LivenessCheck")
            .field("session_id", &self.session_id)
            .field("confirmation", &self.confirmation)
            .field("state", &self.state)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ValidationError {
    #[error("Liveness check must be confirmed")]
    NotConfirmed,
}

impl LivenessCheck<Received> {
    fn validate(self) -> Result<LivenessCheck<Validated>, ValidationError> {
        if !self.confirmation {
            return Err(ValidationError::NotConfirmed);
        }

        Ok(LivenessCheck {
            session_id: self.session_id,
            confirmation: self.confirmation,
            state: PhantomData,
        })
    }
}

#[axum::debug_handler]
async fn handler(
    State(mut rng): State<Random>,
    Json(liveness): Json<LivenessCheck<Received>>,
) -> Json<Ack> {
    let ack = match liveness.session_id {
        Some(session_id) => Ack::from_session(session_id),
        None => Ack::new_session(),
    };
    tokio::spawn(async move { rng.simulate_work().await });

    Json(ack)
}

pub(super) fn router() -> Router<Random> {
    Router::new().route("/liveness-check", post(handler))
}
