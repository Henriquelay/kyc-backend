# Latency Benchmark Module

This document describes the latency benchmark module created for testing p50 and p95 latency percentiles for the web backend endpoints.

## Overview

The benchmark module (`lib/benches/load_test.rs`) now includes two main benchmark functions:

1. **`latency_benchmark`** - Measures latency percentiles (p50, p95) for individual endpoints
2. **`load_test`** - Existing full session lifecycle load test

## Latency Benchmark Features

### Configuration
- **Sample Size**: 1000 samples per endpoint
- **Measurement Time**: 30 seconds per endpoint
- **Target**: p50 and p95 latency percentiles (measured automatically by Criterion)

### Tested Endpoints

1. **Health Endpoint** (`GET /health`)
   - Basic health check latency

2. **Session Creation** (`POST /session/new`)
   - Phone number validation and session initialization

3. **Liveness Check** (`POST /session/{id}/liveness`)
   - Liveness confirmation latency

4. **OTP Verification** (`POST /session/{id}/otp`)
   - One-time password verification latency

5. **Details Submission** (`POST /session/{id}/details`)
   - Personal details submission latency

6. **Document Scan** (`POST /session/{id}/document-scan`)
   - Document scanning and validation latency

7. **Result Retrieval** (`POST /session/{id}/result`)
   - Final result processing latency

## How to Run

Before running, compile the project in release mode:

```bash
cargo build --release
```

Otherwise, the first run can fail as it uses `cargo run --package runner` to start the server.

### Run All Benchmarks
```bash
cargo bench --bench load_test
```

### Run Only Latency Benchmarks
```bash
cargo bench --bench load_test latency_benchmark
```

### Run Specific Endpoint Benchmark
```bash
cargo bench --bench load_test health_endpoint
cargo bench --bench load_test session_new_endpoint
cargo bench --bench load_test liveness_endpoint
# etc.
```

### Run with Verbose Output
```bash
cargo bench --bench load_test -- --verbose
```

## Latency Measurement

The benchmark measures the complete request-response cycle latency:
- **Start Time**: Just before sending the HTTP request
- **End Time**: After receiving the complete response
- **Measured Duration**: Total time from request initiation to response completion

## Output and Reports

Criterion automatically generates:
- **p50 (median)** latency values
- **p95** latency values  
- **Statistical analysis** with confidence intervals
- **HTML reports** in `target/criterion/` directory
- **Performance regression detection** when run multiple times

## Technical Implementation

### Server Management
- Automatically starts the backend server in release mode
- Waits up to 5 seconds for server readiness via health checks
- Properly terminates the server process after benchmarks complete

### Session Management  
- Creates a test session for endpoint tests that require session state
- Reuses HTTP client connections for accurate latency measurement
- Properly clones clients to avoid ownership issues in async contexts

### Dependencies Added
- `tokio` with runtime features for async benchmark execution
- Existing `criterion` with async support
- Existing `reqwest` for HTTP client functionality

## Example Output

```
Benchmarking Endpoint Latency/health_endpoint: Collecting 1000 samples
Endpoint Latency/health_endpoint
                        time:   [2.1535 ms 2.2891 ms 2.4247 ms]
                        p50:   [2.0123 ms]
                        p95:   [4.1234 ms]

Benchmarking Endpoint Latency/session_new_endpoint: Collecting 1000 samples  
Endpoint Latency/session_new_endpoint
                        time:   [15.234 ms 16.891 ms 18.547 ms]
                        p50:   [15.123 ms]
                        p95:   [25.678 ms]
```

## Use Cases

This benchmark module is useful for:
- **Performance monitoring** during development
- **Regression testing** to ensure latency doesn't degrade
- **Capacity planning** to understand endpoint performance characteristics
- **SLA validation** to ensure latency targets are met
- **Optimization validation** after performance improvements

## Notes

- The benchmark automatically handles server lifecycle
- Each endpoint is tested independently with proper setup
- Results are automatically saved and can be compared across runs
- The benchmark includes proper error handling and cleanup
