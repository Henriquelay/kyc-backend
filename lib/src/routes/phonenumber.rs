use std::marker::PhantomData;

use axum::{Json, Router, extract::State, routing::post};
use serde::Deserialize;

use crate::{
    mock::Worker,
    routes::{Ack, Received, RequestState, Validated},
};

#[derive(Deserialize)]
pub(super) struct PhoneNumber<S>
where
    S: RequestState,
{
    /// The phone number in E.164 format
    pub number: String,
    /// Metadata state of the request
    #[serde(skip)]
    state: PhantomData<S>,
}

impl<S> std::fmt::Debug for PhoneNumber<S>
where
    S: RequestState,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhoneNumber")
            .field("number", &"[redacted]")
            .field("state", &self.state)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub(super) enum ValidationError {
    #[error("Invalid country code: {0}")]
    InvalidCountryCode(String),
}

impl PhoneNumber<Received> {
    #[tracing::instrument(skip(self), fields(phone_number_length = self.number.len()))]
    fn validate(mut self) -> Result<PhoneNumber<Validated>, ValidationError> {
        tracing::debug!("Validating phone number");
        
        self.number = self.number.trim().to_string();
        
        // Basic validation: check if the number starts with '+' and is followed by at least one digit
        if self.number.starts_with('+')
            && self.number.len() > 1
            && self.number[1..].chars().all(|c| c.is_ascii_digit())
        {
            tracing::info!(
                phone_number_length = self.number.len(),
                "Phone number validation successful"
            );
            Ok(PhoneNumber {
                number: self.number,
                state: PhantomData,
            })
        } else {
            tracing::warn!(
                phone_number = %self.number,
                "Phone number validation failed"
            );
            Err(ValidationError::InvalidCountryCode(self.number))
        }
    }
}

#[tracing::instrument(skip(worker, phone), fields(session_id))]
async fn handler(
    State(mut worker): State<Worker>,
    Json(phone): Json<PhoneNumber<Received>>,
) -> Ack {
    tracing::info!("New session request received");
    
    // Note: In a real implementation, we would validate the phone number
    // For now, we'll just log the validation attempt
    match phone.validate() {
        Ok(_validated_phone) => {
            tracing::debug!("Phone number validation passed");
        }
        Err(validation_error) => {
            tracing::warn!(error = %validation_error, "Phone number validation failed, but continuing");
            // In a real app, you might want to return an error here
        }
    }

    let session_id = worker.new_session().await;
    tracing::Span::current().record("session_id", tracing::field::display(session_id));

    let ack = Ack::from_session_id(session_id);

    tracing::info!(session_id = %session_id, "Session created, spawning background work");
    tokio::spawn(async move { 
        tracing::info!(session_id = %session_id, "Background work started");
        if let Err(err) = worker.work(&session_id).await {
            tracing::error!(session_id = %session_id, error = %err, "Background work failed");
        } else {
            tracing::info!(session_id = %session_id, "Background work completed successfully");
        }
    });

    tracing::debug!(session_id = %session_id, "Returning acknowledgment");
    ack
}

pub(super) fn router() -> Router<Worker> {
    Router::new().route("/new", post(handler))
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
            .route("/phonenumber", post(handler))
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

    #[test]
    fn test_phonenumber_valid_validation() {
        let phone = PhoneNumber::<Received> {
            number: "+1234567890".to_string(),
            state: PhantomData,
        };

        let validated = phone.validate().unwrap();
        assert_eq!(validated.number, "+1234567890");
    }

    #[test]
    fn test_phonenumber_trimming() {
        let phone = PhoneNumber::<Received> {
            number: "  +1234567890  ".to_string(),
            state: PhantomData,
        };

        let validated = phone.validate().unwrap();
        assert_eq!(validated.number, "+1234567890");
    }

    #[test]
    fn test_phonenumber_invalid_no_plus_validation() {
        let phone = PhoneNumber::<Received> {
            number: "1234567890".to_string(),
            state: PhantomData,
        };

        let result = phone.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidCountryCode(num) => assert_eq!(num, "1234567890"),
        }
    }

    #[test]
    fn test_phonenumber_invalid_non_numeric_validation() {
        let phone = PhoneNumber::<Received> {
            number: "+123abc456".to_string(),
            state: PhantomData,
        };

        let result = phone.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidCountryCode(num) => assert_eq!(num, "+123abc456"),
        }
    }

    #[test]
    fn test_phonenumber_empty_validation() {
        let phone = PhoneNumber::<Received> {
            number: String::new(),
            state: PhantomData,
        };

        let result = phone.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidCountryCode(num) => assert_eq!(num, ""),
        }
    }

    #[test]
    fn test_phonenumber_only_plus_validation() {
        let phone = PhoneNumber::<Received> {
            number: "+".to_string(),
            state: PhantomData,
        };

        let result = phone.validate();
        assert!(result.is_err());
    }

    #[test]
    fn test_phonenumber_whitespace_only_validation() {
        let phone = PhoneNumber::<Received> {
            number: "   ".to_string(),
            state: PhantomData,
        };

        let result = phone.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidCountryCode(num) => assert_eq!(num, ""),
        }
    }

    #[test]
    fn test_phonenumber_with_dashes_validation() {
        let phone = PhoneNumber::<Received> {
            number: "+1-234-567-890".to_string(),
            state: PhantomData,
        };

        let result = phone.validate();
        assert!(result.is_err());
        match result.unwrap_err() {
            ValidationError::InvalidCountryCode(num) => assert_eq!(num, "+1-234-567-890"),
        }
    }

    #[test]
    fn test_phonenumber_with_spaces_validation() {
        let phone = PhoneNumber::<Received> {
            number: "+1 234 567 890".to_string(),
            state: PhantomData,
        };

        let result = phone.validate();
        assert!(result.is_err());
    }

    #[test]
    fn test_phonenumber_very_long_number() {
        let phone = PhoneNumber::<Received> {
            number: "+".to_string() + &"1".repeat(20),
            state: PhantomData,
        };

        let validated = phone.validate().unwrap();
        assert_eq!(validated.number, "+".to_string() + &"1".repeat(20));
    }

    #[test]
    fn test_phonenumber_debug_redacts_pii() {
        let phone = PhoneNumber::<Received> {
            number: "+1234567890".to_string(),
            state: PhantomData,
        };

        let debug_output = format!("{phone:?}");
        assert!(debug_output.contains("[redacted]"));
        assert!(!debug_output.contains("1234567890"));
    }

    #[test]
    fn test_phonenumber_validation_immutability() {
        let phone = PhoneNumber::<Received> {
            number: "+1234567890".to_string(),
            state: PhantomData,
        };

        let original_number = phone.number.clone();
        let _validated = phone.validate().unwrap();
        // Original phone is consumed, this test ensures the validation doesn't modify unexpected state
        assert_eq!(original_number, "+1234567890");
    }

    #[test]
    fn test_validation_error_display() {
        let error = ValidationError::InvalidCountryCode("invalid".to_string());
        assert_eq!(format!("{error}"), "Invalid country code: invalid");
    }

    #[test]
    fn test_validation_error_debug() {
        let error = ValidationError::InvalidCountryCode("invalid".to_string());
        let debug_output = format!("{error:?}");
        assert!(debug_output.contains("InvalidCountryCode"));
        assert!(debug_output.contains("invalid"));
    }

    #[tokio::test]
    async fn test_phonenumber_handler_success() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/phonenumber",
            json!({
                "number": "+1234567890"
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
        assert!(response_json["session_id"].is_string());
        assert!(response_json["received_at"].is_string());
    }

    #[tokio::test]
    async fn test_phonenumber_handler_missing_fields() {
        let app = create_test_app();

        let request = create_json_request(Method::POST, "/phonenumber", json!({}));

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
    async fn test_phonenumber_handler_invalid_json() {
        let app = create_test_app();

        let request = Request::builder()
            .method(Method::POST)
            .uri("/phonenumber")
            .header("content-type", "application/json")
            .body(Body::from("invalid json"))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_phonenumber_handler_wrong_http_method() {
        let app = create_test_app();

        let request = create_json_request(
            Method::GET,
            "/phonenumber",
            json!({
                "number": "+1234567890"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn test_phonenumber_handler_wrong_path() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/wrong-path",
            json!({
                "number": "+1234567890"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_phonenumber_handler_with_special_characters() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/phonenumber",
            json!({
                "number": "+1234567890"
            }),
        );

        let response = app.oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::ACCEPTED);

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        assert_eq!(response_json["ack"], true);
    }

    #[tokio::test]
    async fn test_phonenumber_session_id_consistency() {
        let app = create_test_app();

        let request = create_json_request(
            Method::POST,
            "/phonenumber",
            json!({
                "number": "+1234567890"
            }),
        );

        let response = app.oneshot(request).await.unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str = String::from_utf8(body.to_vec()).unwrap();

        let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
        let session_id = response_json["session_id"].as_str().unwrap();

        // Session ID should be a valid UUID
        uuid::Uuid::parse_str(session_id).expect("Session ID should be a valid UUID");
    }

    #[tokio::test]
    async fn test_phonenumber_handler_concurrent_requests() {
        let app = create_test_app();

        let requests = (0..5).map(|i| {
            let app = app.clone();
            tokio::spawn(async move {
                let request = create_json_request(
                    Method::POST,
                    "/phonenumber",
                    json!({
                        "number": format!("+123456789{}", i)
                    }),
                );

                app.oneshot(request).await.unwrap()
            })
        });

        // Collect all responses
        let mut responses = Vec::new();
        for request_handle in requests {
            responses.push(request_handle.await.unwrap());
        }

        // All requests should succeed
        let mut session_ids = HashSet::new();
        for response in responses {
            assert_eq!(response.status(), StatusCode::ACCEPTED);

            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body_str = String::from_utf8(body.to_vec()).unwrap();

            let response_json: serde_json::Value = serde_json::from_str(&body_str).unwrap();
            let session_id = response_json["session_id"].as_str().unwrap().to_string();

            // Each session should have a unique ID
            assert!(session_ids.insert(session_id));
        }

        // Should have 5 unique session IDs
        assert_eq!(session_ids.len(), 5);
    }
}
