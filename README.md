# SURT Web Backend Assessment

## Overview

This project implements a Rust-based backend service for a staged KYC (Know Your Customer) flow. The architecture follows a stateful session model where each endpoint acknowledges immediately while the actual processing happens asynchronously.

> **Note:** I'll be transparent and say that this implementation is sadly **not complete**. In a production environment, I would use Redis, RabbitMQ, or PostgreSQL for robust state management. Due to time constraints for integrating these tools, I've demonstrated how the typestate pattern can be applied for compile-time state validation, making it impossible to create invalid states. I'd also implement pipelining for queuing tasks to run sequentially after the previous one in the chain finished.

## Architecture

The application is built as a Rust web service with the following components:

- **Session Management**: Uses an in-memory state machine with compile-time validation
- **Async Processing**: Background tasks simulate work with randomized timers
- **API Layer**: Fast-responding endpoints for each KYC stage
- **Monitoring**: Health endpoint and structured logging

### Docker Architecture

The application includes a multi-stage Docker build:

1. **Chef Stage**: Uses `cargo-chef` for optimal dependency caching
2. **Planner Stage**: Generates dependency recipes for caching
3. **Builder Stage**: Builds dependencies (cached) and application
4. **Runtime Stage**: Minimal `scratch` image with only the binary and CA certificates

This approach provides:
- **Fast builds**: Dependencies are cached and only rebuilt when Cargo.toml changes
- **Minimal image size**: Final image is ~10MB using scratch base
- **Security**: No shell, package manager, or unnecessary binaries in production image

### State Management

The core innovation in this implementation is using Rust's type system to enforce stage progression rules at compile time. The typestate pattern ensures:

1. Stages must be completed in the correct order
2. Invalid state transitions are caught at compile time, not runtime
3. Session progression is tracked with zero runtime overhead

### Scaling Considerations

For the 20,000 requests/second target:

- **Current implementation**: In-memory state with fast acknowledgments (<10ms)
- **Production recommendation**: Redis cluster for session state, with RabbitMQ for work queues

The production architecture would use:
1. **API Tier**: Stateless Rust services (multiple instances)
2. **State Store**: Redis cluster for session state
3. **Work Queue**: RabbitMQ for processing tasks 
4. **Persistence**: PostgreSQL for completed session data

### Container Orchestration

The Docker Compose setup includes:
- **Development**: Single application container
- **Production profile**: Application + Redis + PostgreSQL + Nginx reverse proxy
- **Horizontal scaling**: `docker-compose up --scale surt-backend=N`
- **Rate limiting**: Nginx configured for 100 req/s per IP with burst allowance

## API Specification

### Endpoints

| Endpoint | Method | Description |
|----------|--------|-------------|
| `/health` | GET | Service health check |
| `/session/new` | POST | Create a new session with phone number |
| `/session/{id}/liveness` | POST | Confirm user liveness |
| `/session/{id}/otp` | POST | Submit OTP verification code |
| `/session/{id}/details` | POST | Submit personal details |
| `/session/{id}/document-scan` | POST | Submit document scan information |
| `/session/{id}/result` | POST | Get current verification status |

### Example Requests/Responses

#### Create Session

```sh
curl -X POST http://127.0.0.1:3000/session/new \
  -H "Content-Type: application/json" \
  -d '{"number": "+1234567890"}'
```

Response:
```json
{
  "ack": true,
  "session_id": "e8b5a7f9-c592-4eac-b3f8-91f2d3ef5fc2",
  "received_at": "2023-09-05T15:30:45Z"
}
```

#### Submit OTP

```sh
curl -X POST http://127.0.0.1:3000/session/e8b5a7f9-c592-4eac-b3f8-91f2d3ef5fc2/otp \
  -H "Content-Type: application/json" \
  -d '{"code": "123456"}'
```

Response:
```json
{
  "ack": true,
  "session_id": "e8b5a7f9-c592-4eac-b3f8-91f2d3ef5fc2",
  "received_at": "2023-09-05T15:32:10Z"
}
```

#### Submit Personal Details

```sh
curl -X POST http://127.0.0.1:3000/session/e8b5a7f9-c592-4eac-b3f8-91f2d3ef5fc2/details \
  -H "Content-Type: application/json" \
  -d '{
    "full_name": "John Doe",
    "day_of_birth": "1990-01-01",
    "ssn": "123-45-6789"
  }'
```

#### Submit Liveness Check

```sh
curl -X POST http://127.0.0.1:3000/session/e8b5a7f9-c592-4eac-b3f8-91f2d3ef5fc2/liveness \
  -H "Content-Type: application/json" \
  -d '{"confirmed": true}'
```

#### Submit Document Scan

```sh
curl -X POST http://127.0.0.1:3000/session/e8b5a7f9-c592-4eac-b3f8-91f2d3ef5fc2/document-scan \
  -H "Content-Type: application/json" \
  -d '{
    "full_name": "John Doe",
    "day_of_birth": "1990-01-01",
    "ssn": "123-45-6789"
  }'
```

#### Get Session Status

```sh
curl -X POST http://127.0.0.1:3000/session/e8b5a7f9-c592-4eac-b3f8-91f2d3ef5fc2/result
```

Response:
```json
{
  "session_id": "e8b5a7f9-c592-4eac-b3f8-91f2d3ef5fc2",
  "complete": false,
  "stages": {
    "phone_verification": {
      "status": "completed",
      "started_at": "2023-09-05T15:30:45Z",
      "completed_at": "2023-09-05T15:35:12Z"
    },
    "otp_verification": {
      "status": "in_progress",
      "started_at": "2023-09-05T15:32:10Z",
      "completed_at": null
    },
    "details_submission": {
      "status": "pending",
      "started_at": null,
      "completed_at": null
    }
  }
}
```

#### Health Check

```sh
curl http://127.0.0.1:3000/health
```

Response:
```json
{
  "status": "healthy",
  "timestamp": "2023-09-05T15:30:45Z"
}
```

## Running the Application

### Prerequisites

- Rust (latest stable) and Cargo, OR
- Docker and Docker Compose

### Option 1: Local Development with Cargo

```sh
# Clone the repository
git clone https://github.com/yourusername/surt_web_backend.git
cd surt_web_backend

# Build the project
cargo build --release

# Run the server
cargo run --release --package runner

# Or run in development mode with logs
RUST_LOG=debug cargo run --package runner
```

### Option 2: Docker Development

```sh
# Build and run with Docker Compose
docker-compose up --build

# Or run in detached mode
docker-compose up -d --build

# View logs
docker-compose logs -f surt-backend

# Stop the service
docker-compose down
```

### Option 3: Docker with Production Services

```sh
# Run with Redis and PostgreSQL for production-like environment
docker-compose --profile production up --build

# This starts:
# - The main application
# - Redis for state management
# - PostgreSQL for persistence
# - Nginx reverse proxy with rate limiting
```

### Option 4: Manual Docker Build

```sh
# Build the Docker image
docker build -t surt-backend .

# Run the container
docker run -p 3000:3000 -e RUST_LOG=info surt-backend
```

The server will start on `http://127.0.0.1:3000` (or `http://localhost` if using nginx).

### Quick Test Flow

Here's a complete example workflow using curl:

```sh
# Option A: Using Cargo
cargo run --release --package runner &

# Option B: Using Docker
docker-compose up -d --build

# Wait a moment for startup, then test:

# 1. Check health
curl http://127.0.0.1:3000/health

# 2. Create a new session
SESSION_ID=$(curl -s -X POST http://127.0.0.1:3000/session/new \
  -H "Content-Type: application/json" \
  -d '{"number": "+1234567890"}' | jq -r '.session_id')

echo "Session ID: $SESSION_ID"

# 3. Submit liveness (can be done anytime)
curl -X POST http://127.0.0.1:3000/session/$SESSION_ID/liveness \
  -H "Content-Type: application/json" \
  -d '{"confirmed": true}'

# 4. Submit OTP (must be after phone verification completes)
curl -X POST http://127.0.0.1:3000/session/$SESSION_ID/otp \
  -H "Content-Type: application/json" \
  -d '{"code": "123456"}'

# 5. Submit details (must be after OTP completes)
curl -X POST http://127.0.0.1:3000/session/$SESSION_ID/details \
  -H "Content-Type: application/json" \
  -d '{
    "full_name": "John Doe",
    "day_of_birth": "1990-01-01",
    "ssn": "123-45-6789"
  }'

# 6. Submit document scan (can be done anytime)
curl -X POST http://127.0.0.1:3000/session/$SESSION_ID/document-scan \
  -H "Content-Type: application/json" \
  -d '{
    "full_name": "John Doe",
    "day_of_birth": "1990-01-01",
    "ssn": "123-45-6789"
  }'

# 7. Check status periodically
curl -X POST http://127.0.0.1:3000/session/$SESSION_ID/result | jq '.'

# 8. Cleanup (if using Docker)
# docker-compose down
```

## Load Testing

The project includes comprehensive load testing to measure latency and throughput under the target 20,000 RPS load.

### Running the Load Tests

```sh
# Run all benchmarks
cargo bench --bench load_test

# Run only latency tests
cargo bench --bench load_test latency_benchmark

# Run only throughput tests  
cargo bench --bench load_test throughput_test

# Test specific endpoints
cargo bench --bench load_test health_endpoint
cargo bench --bench load_test session_new_endpoint
```

### Load Test Results

The benchmarks test:
- Individual endpoint latency (p50, p95, p99)
- Full session lifecycle throughput
- Concurrent request handling

Results are saved to `target/criterion/` with detailed HTML reports.

### Simple Load Test with curl

```sh
# Start the server
cargo run --release --package runner &

# Simple concurrent test (requires GNU parallel)
seq 1 100 | parallel -j 50 "curl -s http://127.0.0.1:3000/health > /dev/null"
```

## Development Commands

### Building

```sh
# Debug build
cargo build

# Release build (optimized)
cargo build --release

# Check for compilation errors without building
cargo check

# Format code
cargo fmt

# Run linter
cargo clippy
```

### Testing

```sh
# Run unit tests
cargo test

# Run tests with output
cargo test -- --nocapture

# Run specific test
cargo test test_name

# Run integration tests
cargo test --test integration_tests
```

### Docker Commands

```sh
# Build the Docker image
docker build -t surt-backend .

# Run with Docker Compose
docker-compose up --build

# Run in production mode (with Redis, PostgreSQL, Nginx)
docker-compose --profile production up --build

# View logs
docker-compose logs -f surt-backend

# Scale the application (run multiple instances)
docker-compose up --scale surt-backend=3

# Stop all services
docker-compose down

# Remove volumes (clears database data)
docker-compose down -v

# Check container resource usage
docker stats

# Execute commands in running container
docker-compose exec surt-backend sh
```

### Documentation

```sh
# Generate and open documentation
cargo doc --open

# Generate documentation for dependencies too
cargo doc --open --document-private-items
```

## Implementation Details

### Session Flow and Dependencies

The session flow follows these rules:

1. **Strict Chain**: Phone → OTP → Details → SSN
   - Each stage must complete before the next can begin

2. **Independent Stages**: Document scan and liveness checks can run at any time

3. **Completion**: A session is complete only when all triggered stages have finished

### Security and Validation

- Input shape validation on all endpoints
- PII (Personally Identifiable Information) is redacted in logs
- Session IDs are random UUIDs v4

## Future Improvements

1. **Persistence**: Replace in-memory state with Redis or PostgreSQL
2. **Message Queue**: Use RabbitMQ for reliable background task processing
3. **Pipelining**: Implement request pipelining for improved throughput
