use axum::{Json, Router, routing::get};
use chrono::Utc;
use serde_json::json;

#[tracing::instrument]
async fn handler() -> Json<serde_json::Value> {
    tracing::debug!("Health check requested");
    let response = Json(json!({
        "status": "healthy",
        "timestamp": Utc::now(),
        "version": env!("CARGO_PKG_VERSION")
    }));
    tracing::debug!("Health check response prepared");
    response
}

pub(super) fn router() -> Router<()> {
    Router::new().route("/health", get(handler))
}
