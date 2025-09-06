//! All routes for the web server

use axum::{
    Json, Router,
    body::Body,
    http::{Response, StatusCode},
    response::IntoResponse,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use tower_http::trace::TraceLayer;
use uuid::Uuid;

use crate::mock::Worker;

mod details;
mod document_scan;
mod health;
mod liveness;
mod otp;
mod phonenumber;
mod result;

/// Composed router with all routes
pub fn router() -> axum::Router {
    Router::new()
        .nest(
            "/session",
            phonenumber::router()
                .merge(health::router().with_state(()))
                .nest(
                    "/{id}",
                    otp::router()
                        .merge(details::router())
                        .merge(document_scan::router())
                        .merge(liveness::router())
                        .merge(result::router()),
                )
                .with_state(Worker::new()),
        )
        .layer(TraceLayer::new_for_http())
}

/// The typestate parameter pattern is used to differentiate between raw
/// received requests and validated requests. We can guarantee we won't operate
/// on non-validated data by specifying the typestate requirement as the type.
/// This also this is flexible to edit validation logic, and keep compatibility
/// with older versions of the validation engine.
trait RequestState {}

/// As it is received, before any validation.
struct Received;
/// After it has been validated.
struct Validated;
/// The stage has finished processing.
struct Finished;
impl RequestState for Received {}
impl RequestState for Validated {}
impl RequestState for Finished {}

/// Acknowledgment response
#[derive(Debug, Serialize)]
#[allow(clippy::struct_field_names)]
struct Ack {
    ack: bool,
    session_id: Uuid,
    received_at: DateTime<Utc>,
}

impl Ack {
    pub(crate) fn from_session_id(session_id: Uuid) -> Self {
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
        *res.status_mut() = StatusCode::ACCEPTED;
        res
    }
}
