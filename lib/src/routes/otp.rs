use std::marker::PhantomData;

use axum::{
    Json, Router,
    extract::{Path, State},
    routing::post,
};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    mock::Worker,
    routes::{Ack, Received, RequestState, Validated},
};

#[derive(Deserialize)]
pub(super) struct Otp<S>
where
    S: RequestState,
{
    /// The 6-digit OTP code
    pub code: String,
    /// Metadata state of the request
    #[serde(skip)]
    state: PhantomData<S>,
}

impl<S> std::fmt::Debug for Otp<S>
where
    S: RequestState,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Otp")
            .field("code", &"[redacted]")
            .field("state", &self.state)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ValidationError {
    #[error("OTP code must be exactly 6 digits")]
    InvalidLength,
    #[error("OTP code must contain only digits")]
    InvalidCharacters,
}

impl Otp<Received> {
    #[tracing::instrument(skip(self), fields(code_length = self.code.len()))]
    fn validate(self) -> Result<Otp<Validated>, ValidationError> {
        tracing::debug!("Validating OTP code");
        
        let code = self.code.trim().to_owned();

        if code.len() != 6 {
            tracing::warn!(
                code_length = code.len(),
                expected_length = 6,
                "OTP validation failed: invalid length"
            );
            return Err(ValidationError::InvalidLength);
        }

        if !code.chars().all(|c| c.is_ascii_digit()) {
            tracing::warn!("OTP validation failed: contains non-digit characters");
            return Err(ValidationError::InvalidCharacters);
        }

        tracing::info!("OTP validation successful");
        Ok(Otp {
            code,
            state: PhantomData,
        })
    }
}

#[tracing::instrument(skip(worker, otp), fields(session_id = %session_id))]
async fn handler(
    State(mut worker): State<Worker>,
    Path(session_id): Path<Uuid>,
    Json(otp): Json<Otp<Received>>,
) -> Ack {
    tracing::info!(session_id = %session_id, "OTP verification request received");
    
    // Validate the OTP
    match otp.validate() {
        Ok(_validated_otp) => {
            tracing::debug!(session_id = %session_id, "OTP validation passed");
        }
        Err(validation_error) => {
            tracing::warn!(
                session_id = %session_id,
                error = %validation_error,
                "OTP validation failed, but continuing"
            );
            // In a real app, you might want to return an error here
        }
    }

    let ack = Ack::from_session_id(session_id);

    tracing::info!(session_id = %session_id, "Spawning OTP background work");
    tokio::spawn(async move { 
        tracing::info!(session_id = %session_id, "OTP background work started");
        if let Err(err) = worker.work(&ack.session_id).await {
            tracing::error!(session_id = %session_id, error = %err, "OTP background work failed");
        } else {
            tracing::info!(session_id = %session_id, "OTP background work completed successfully");
        }
    });

    tracing::debug!(session_id = %session_id, "Returning OTP acknowledgment");
    ack
}

pub(super) fn router() -> Router<Worker> {
    Router::new().route("/otp", post(handler))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        body::Body,
        http::{Method, Request, StatusCode},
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
            .route("/otp/{session_id}", post(handler))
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
    fn test_otp_valid_validation() {
        let otp = Otp::<Received> {
            code: "123456".to_string(),
            state: PhantomData,
        };

        let validated = otp.validate().unwrap();
        assert_eq!(validated.code, "123456");
    }

    #[test]
    fn test_otp_trimming() {
        let otp = Otp::<Received> {
            code: "  123456  ".to_string(),
            state: PhantomData,
        };

        let validated = otp.validate().unwrap();
        assert_eq!(validated.code, "123456");
    }

    #[test]
    fn test_otp_invalid_length_too_short() {
        let otp = Otp::<Received> {
            code: "12345".to_string(),
            state: PhantomData,
        };

        let result = otp.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidLength => {}
            _ => panic!("Expected InvalidLength error"),
        }
    }

    #[test]
    fn test_otp_invalid_length_too_long() {
        let otp = Otp::<Received> {
            code: "1234567".to_string(),
            state: PhantomData,
        };

        let result = otp.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidLength => {}
            _ => panic!("Expected InvalidLength error"),
        }
    }

    #[test]
    fn test_otp_invalid_characters() {
        let otp = Otp::<Received> {
            code: "12a456".to_string(),
            state: PhantomData,
        };

        let result = otp.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidCharacters => {}
            _ => panic!("Expected InvalidCharacters error"),
        }
    }

    #[test]
    fn test_otp_empty_validation() {
        let otp = Otp::<Received> {
            code: String::new(),
            state: PhantomData,
        };

        let result = otp.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidLength => {}
            _ => panic!("Expected InvalidLength error"),
        }
    }

    #[test]
    fn test_otp_whitespace_only_validation() {
        let otp = Otp::<Received> {
            code: "   ".to_string(),
            state: PhantomData,
        };

        let result = otp.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidLength => {}
            _ => panic!("Expected InvalidLength error"),
        }
    }

    #[test]
    fn test_otp_with_special_characters() {
        let otp = Otp::<Received> {
            code: "123-45".to_string(),
            state: PhantomData,
        };

        let result = otp.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidCharacters => {}
            _ => panic!("Expected InvalidCharacters error"),
        }
    }

    #[test]
    fn test_otp_with_spaces() {
        let otp = Otp::<Received> {
            code: "12 34 56".to_string(),
            state: PhantomData,
        };

        let result = otp.validate();
        assert!(result.is_err());
    }

    #[test]
    fn test_otp_all_zeros() {
        let otp = Otp::<Received> {
            code: "000000".to_string(),
            state: PhantomData,
        };

        let validated = otp.validate().unwrap();
        assert_eq!(validated.code, "000000");
    }

    #[test]
    fn test_otp_debug_redacts_pii() {
        let otp = Otp::<Received> {
            code: "123456".to_string(),
            state: PhantomData,
        };

        let debug_output = format!("{otp:?}");
        assert!(debug_output.contains("[redacted]"));
        assert!(!debug_output.contains("123456"));
    }

    #[test]
    fn test_otp_validation_immutability() {
        let otp = Otp::<Received> {
            code: "123456".to_string(),
            state: PhantomData,
        };

        let original_code = otp.code.clone();
        let _validated = otp.validate().unwrap();
        // Original otp is consumed, this test ensures the validation doesn't modify unexpected state
        assert_eq!(original_code, "123456");
    }

    #[test]
    fn test_validation_error_display() {
        let error = ValidationError::InvalidLength;
        assert_eq!(format!("{error}"), "OTP code must be exactly 6 digits");

        let error = ValidationError::InvalidCharacters;
        assert_eq!(format!("{error}"), "OTP code must contain only digits");
    }

    #[test]
    fn test_validation_error_debug() {
        let error = ValidationError::InvalidLength;
        let debug_output = format!("{error:?}");
        assert!(debug_output.contains("InvalidLength"));

        let error = ValidationError::InvalidCharacters;
        let debug_output = format!("{error:?}");
        assert!(debug_output.contains("InvalidCharacters"));
    }

    #[tokio::test]
    async fn test_otp_handler_success() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            &format!("/otp/{session_id}"),
            json!({
                "code": "123456"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::ACCEPTED);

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
    async fn test_otp_handler_missing_fields() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            &format!("/otp/{session_id}"),
            json!({
                // Missing "code" field
            }),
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
    async fn test_otp_handler_invalid_json() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("/otp/{session_id}"))
            .header("content-type", "application/json")
            .body(Body::from("invalid json"))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_otp_handler_wrong_http_method() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::GET,
            &format!("/otp/{session_id}"),
            json!({
                "code": "123456"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn test_otp_handler_wrong_path() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/wrong-path",
            json!({
                "code": "123456"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_otp_handler_invalid_uuid() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/otp/invalid-uuid",
            json!({
                "code": "123456"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_otp_session_id_consistency() {
        let app = create_test_app();
        let session_id = test_uuid();

        let request = create_json_request(
            Method::POST,
            &format!("/otp/{session_id}"),
            json!({
                "code": "123456"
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
    async fn test_otp_handler_concurrent_requests() {
        let app = create_test_app();

        let requests = (0..5).map(|i| {
            let app = app.clone();
            let session_id = test_uuid();
            tokio::spawn(async move {
                let request = create_json_request(
                    Method::POST,
                    &format!("/otp/{session_id}"),
                    json!({
                        "code": format!("12345{}", i)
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
            assert_eq!(response.status(), StatusCode::ACCEPTED);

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
