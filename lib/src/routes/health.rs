use axum::{Json, Router, routing::get};
use chrono::Utc;
use serde_json::json;

async fn handler() -> Json<serde_json::Value> {
    Json(json!({
        "status": "healthy",
        "timestamp": Utc::now(),
        "version": env!("CARGO_PKG_VERSION")
    }))
}

pub(super) fn router() -> Router<()> {
    Router::new().route("/health", get(handler))
}
