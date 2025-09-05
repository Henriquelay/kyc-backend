//! All routes for the web server

use std::time::Duration;

use axum::Router;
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

/// The type as it is received, before any validation.
struct Received;
/// The type after it has been validated.
struct Validated;

/// The typestate parameter pattern is used to differentiate between raw
/// received requests and validated requests. It would be more type-strict
/// to use different types altogether and have them parsed as the request is
/// read, but we would have to add a lot of code to interface with other libs
/// (i.e. interfacing with postgres). This also this makes it more flexible to
/// edit validation logic, and keep compatibility with older versions of the
/// validation engine.
trait RequestState {}
impl RequestState for Received {}
impl RequestState for Validated {}

#[derive(Clone)]
struct Random {
    rng: SmallRng,
}
impl Random {
    pub fn new() -> Self {
        Self {
            rng: SmallRng::from_rng(&mut rand::rng()),
        }
    }
    pub async fn simulate_work(&mut self) {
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
    pub fn new_session() -> Self {
        Self {
            ack: true,
            session_id: Uuid::new_v4(),
            received_at: Utc::now(),
        }
    }

    pub fn from_session(session_id: Uuid) -> Self {
        Self {
            ack: true,
            session_id,
            received_at: Utc::now(),
        }
    }
}
