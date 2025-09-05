use axum::{Json, Router, routing::get};
use chrono::Utc;
use serde_json::json;

use crate::routes::Random;

async fn handler() -> Json<serde_json::Value> {
    Json(json!({
        "status": "healthy",
        "timestamp": Utc::now()
    }))
}

pub(super) fn router() -> Router<Random> {
    Router::new().route("/health", get(handler))
}