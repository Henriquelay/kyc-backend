//! All routes for the web server

use std::time::Duration;

use axum::{
    Json, Router,
    body::Body,
    http::{Response, StatusCode},
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use rand::{Rng, SeedableRng, rngs::SmallRng};
use serde::Serialize;
use uuid::Uuid;

mod details;
mod document_scan;
mod health;
mod liveness;
mod otp;
mod phonenumber;
mod result;

pub fn router() -> axum::Router {
    Router::new()
        .merge(health::router())
        .merge(phonenumber::router())
        .merge(otp::router())
        .merge(details::router())
        .merge(document_scan::router())
        .merge(liveness::router())
        .with_state(Random::new())
}

/// As it is received, before any validation.
struct Received;
/// After it has been validated.
struct Validated;
/// The stage has finished processing.
struct Finished;

/// The typestate parameter pattern is used to differentiate between raw
/// received requests and validated requests. We can guarantee we won't operate
/// on non-validated data by specifying the typestate requirement as the type.
/// This also this is flexible to edit validation logic, and keep compatibility
/// with older versions of the validation engine.
trait RequestState {}
impl RequestState for Received {}
impl RequestState for Validated {}

#[derive(Clone)]
struct Random {
    rng: SmallRng,
}
impl Random {
    pub(crate) fn new() -> Self {
        Self {
            rng: SmallRng::from_rng(&mut rand::rng()),
        }
    }
    pub(crate) async fn simulate_work(&mut self) {
        let secs = self.rng.random_range(0..=(9 * 60));
        tokio::time::sleep(Duration::from_secs(secs)).await;
    }
}

#[derive(Debug, Serialize)]
struct Ack {
    ack: bool,
    session_id: Uuid,
    received_at: DateTime<Utc>,
}

impl Ack {
    pub(crate) fn new_session() -> Self {
        Self {
            ack: true,
            session_id: Uuid::new_v4(),
            received_at: Utc::now(),
        }
    }

    pub(crate) fn from_session(session_id: Uuid) -> Self {
        Self {
            ack: true,
            session_id,
            received_at: Utc::now(),
        }
    }
}

impl IntoResponse for Ack {
    fn into_response(self) -> Response<Body> {
        let mut res = Json(self).into_response();
        *res.status_mut() = StatusCode::CREATED;
        res
    }
}
