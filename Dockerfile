# Use the official Rust image as a parent image for building
FROM rust:1 as chef
RUN cargo install cargo-chef
WORKDIR /app


# Prepare the dependency list
FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json


# Build dependencies - this is the caching Docker layer!
FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json

# Build application
COPY . .
RUN cargo build --release --bin runner


# Runtime stage - use scratch for minimal image size
FROM scratch AS runtime

# Copy our build
COPY --from=builder /app/target/release/runner /app/runner

# Expose port
EXPOSE 3000

# Set the binary as the entrypoint of the container
ENTRYPOINT ["/app/runner"]

## Unfinished! For some unknown reason, it is not finding /app/runner
