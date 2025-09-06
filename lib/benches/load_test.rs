//! Load test for the session lifecycle
#![allow(unused_crate_dependencies)]

use std::process::{Child, Command};
use std::time::Duration;
use tokio::time::sleep;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use reqwest::Client;
use tokio::runtime::Runtime;

const TARGET_RPS: u64 = 20_000;
const BASE_URL: &str = "http://127.0.0.1:3000";

struct ServerGuard(Child);

impl Drop for ServerGuard {
    fn drop(&mut self) {
        if let Err(e) = self.0.kill() {
            eprintln!("Failed to kill server process: {e}");
        }
    }
}

fn load_test(c: &mut Criterion) {
    let rt = Runtime::new().unwrap();
    let client = Client::new();

    // Start the server and wait for it to be ready
    let server_process = Command::new("cargo")
        .args(["run", "--release", "--package", "runner"])
        .spawn()
        .expect("Failed to start server");

    let _server_guard = ServerGuard(server_process);

    rt.block_on(async {
        for _ in 0..20 {
            if client
                .get(format!("{BASE_URL}/health"))
                .send()
                .await
                .is_ok()
            {
                return;
            }
            sleep(Duration::from_millis(250)).await;
        }
        panic!("Server did not start within 5 seconds");
    });

    let mut group = c.benchmark_group("Session Lifecycle Load Test");
    group.sample_size(300);
    group.measurement_time(Duration::from_secs(60));
    group.throughput(Throughput::Elements(TARGET_RPS));

    group.bench_function("Full Session Lifecycle awaiting", |b| {
        b.to_async(&rt).iter(|| async {
            // Simulate a full session lifecycle
            let json: serde_json::Value= client
                .post(format!("{BASE_URL}/session/new"))
                .json(&serde_json::json!({ "number": "+1234567890" }))
                .send()
                .await
                .unwrap().json().await.expect("Failed to parse response");

            let session_id = json["session_id"].as_str().unwrap();

            client
                .post(format!("{BASE_URL}/session/{session_id}/liveness"))
                .json(&serde_json::json!({  "confirmed": true }))
                .send()
                .await
                .unwrap();


            client
                .post(format!("{BASE_URL}/session/{session_id}/otp"))
                .json(&serde_json::json!({  "code": "123456"}))
                .send()
                .await
                .unwrap();


            client
                .post(format!("{BASE_URL}/session/{session_id}/details"))
                .json(&serde_json::json!({ "full_name": "John Doe", "day_of_birth": "1990-01-01", "ssn": "123-45-6789" }))
                .send()
                .await
                .unwrap();

            client
                .post(format!("{BASE_URL}/session/{session_id}/document-scan"))
                .json(&serde_json::json!({ "full_name": "John Doe", "day_of_birth": "1990-01-01", "ssn": "123-45-6789" }))
                .send()
                .await
                .unwrap();

            client.post(format!("{BASE_URL}/session/{session_id}/result"))
                .send()
                .await
                .unwrap();
        });
    });

    group.finish();
}

criterion_group!(benches, load_test);
criterion_main!(benches);
