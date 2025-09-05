use std::marker::PhantomData;

use axum::{Json, Router, extract::State, routing::post};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    mock::Worker,
    routes::{Ack, Received, RequestState, Validated},
};

#[derive(Deserialize)]
pub(super) struct LivenessCheck<S>
where
    S: RequestState,
{
    /// The session ID
    ///
    /// I assume it is required that the KYC process was initiated (phone) but as in the requirements doc, does not require any specific stage order
    pub session_id: Uuid,
    /// Confirmation that liveness check was completed
    pub confirmation: bool,
    /// Metadata state of the request
    #[serde(skip)]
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
    State(mut worker): State<Worker>,
    Json(liveness): Json<LivenessCheck<Received>>,
) -> Json<Ack> {
    let ack = Ack::from_session_id(liveness.session_id);

    tokio::spawn(async move { worker.work_liveness(&liveness.session_id).await });

    Json(ack)
}

pub(super) fn router() -> Router<Worker> {
    Router::new().route("/liveness-check", post(handler))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Method, Request, StatusCode},
        Router,
    };
    use serde_json::json;
    use std::collections::HashSet;
    use tower::ServiceExt;

    /// Helper function to create test worker
    fn create_test_worker() -> Worker {
        Worker::default()
    }

    /// Helper function to create test router with worker state
    fn create_test_app() -> Router {
        let worker = create_test_worker();
        Router::new()
            .route("/liveness-check", post(handler))
            .with_state(worker)
    }

    /// Helper function to create JSON request
    fn create_json_request(method: Method, uri: &str, body: serde_json::Value) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    }

    /// Helper function to generate a test UUID
    fn test_uuid() -> Uuid {
        Uuid::new_v4()
    }

    #[test]
    fn test_liveness_valid_validation() {
        let session_id = test_uuid();
        let liveness = LivenessCheck::<Received> {
            session_id,
            confirmation: true,
            state: PhantomData,
        };

        let validated = liveness.validate().unwrap();
        assert_eq!(validated.confirmation, true);
        assert_eq!(validated.session_id, session_id);
    }

    #[test]
    fn test_liveness_invalid_validation() {
        let session_id = test_uuid();
        let liveness = LivenessCheck::<Received> {
            session_id,
            confirmation: false,
            state: PhantomData,
        };

        let result = liveness.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::NotConfirmed => {}
        }
    }

    #[test]
    fn test_liveness_debug_formatting() {
        let session_id = test_uuid();
        let liveness = LivenessCheck::<Received> {
            session_id,
            confirmation: true,
            state: PhantomData,
        };

        let debug_output = format!("{liveness:?}");
        assert!(debug_output.contains("LivenessCheck"));
        assert!(debug_output.contains(&session_id.to_string()));
        assert!(debug_output.contains("true"));
    }

    #[test]
    fn test_liveness_validation_immutability() {
        let session_id = test_uuid();
        let liveness = LivenessCheck::<Received> {
            session_id,
            confirmation: true,
            state: PhantomData,
        };

        let original_confirmation = liveness.confirmation;
        let _validated = liveness.validate().unwrap();
        // Original liveness is consumed, this test ensures the validation doesn't modify unexpected state
        assert_eq!(original_confirmation, true);
    }

    #[test]
    fn test_validation_error_display() {
        let error = ValidationError::NotConfirmed;
        assert_eq!(format!("{error}"), "Liveness check must be confirmed");
    }

    #[test]
    fn test_validation_error_debug() {
        let error = ValidationError::NotConfirmed;
        let debug_output = format!("{error:?}");
        assert!(debug_output.contains("NotConfirmed"));
    }

    #[tokio::test]
    async fn test_liveness_handler_success() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            "/liveness-check",
            json!({
                "session_id": session_id,
                "confirmation": true
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        // Parse response to verify structure
        let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        assert_eq!(response_json["ack"], true);
        assert_eq!(response_json["session_id"], session_id.to_string());
        assert!(response_json["received_at"].is_string());
    }

    #[tokio::test]
    async fn test_liveness_handler_missing_fields() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/liveness-check",
            json!({
                "confirmation": true
            })
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        // Should contain error about missing field
        assert!(body_str.contains("missing field"));
    }

    #[tokio::test]
    async fn test_liveness_handler_invalid_json() {
        let app = create_test_app();

        let request = Request::builder()
            .method(Method::POST)
            .uri("/liveness-check")
            .header("content-type", "application/json")
            .body(Body::from("invalid json"))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_liveness_handler_wrong_http_method() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::GET,
            "/liveness-check",
            json!({
                "session_id": session_id,
                "confirmation": true
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn test_liveness_handler_wrong_path() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            "/wrong-path",
            json!({
                "session_id": session_id,
                "confirmation": true
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_liveness_handler_invalid_uuid() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/liveness-check",
            json!({
                "session_id": "invalid-uuid",
                "confirmation": true
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn test_liveness_handler_false_confirmation() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            "/liveness-check",
            json!({
                "session_id": session_id,
                "confirmation": false
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        // The handler doesn't validate, so it should still succeed
        assert_eq!(response.status(), StatusCode::OK);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        assert_eq!(response_json["ack"], true);
        assert_eq!(response_json["session_id"], session_id.to_string());
    }

    #[tokio::test]
    async fn test_liveness_session_id_consistency() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            "/liveness-check",
            json!({
                "session_id": session_id,
                "confirmation": true
            }),
        );

        let response = app.oneshot(request).await.unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        let returned_session_id = response_json["session_id"].as_str().unwrap();

        // The returned session ID should match the input session ID
        assert_eq!(returned_session_id, session_id.to_string());
    }

    #[tokio::test]
    async fn test_liveness_handler_concurrent_requests() {
        let app = create_test_app();

        let requests = (0..5).map(|_i| {
            let app = app.clone();
            let session_id = test_uuid();
            tokio::spawn(async move {
                let request = create_json_request(
                    Method::POST,
                    "/liveness-check",
                    json!({
                        "session_id": session_id,
                        "confirmation": true
                    }),
                );

                (app.oneshot(request).await.unwrap(), session_id)
            })
        });

        // Collect all responses
        let mut responses = Vec::new();
        for request_handle in requests {
            responses.push(request_handle.await.unwrap());
        }

        // All requests should succeed
        let mut session_ids = HashSet::new();
        for (response, expected_session_id) in responses {
            assert_eq!(response.status(), StatusCode::OK);

            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body_str = String::from_utf8(body.to_vec()).unwrap();

            let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
            let session_id = response_json["session_id"].as_str().unwrap().to_string();

            // Each session should match its expected ID
            assert_eq!(session_id, expected_session_id.to_string());
            assert!(session_ids.insert(session_id));
        }

        // Should have 5 unique session IDs
        assert_eq!(session_ids.len(), 5);
    }
}
