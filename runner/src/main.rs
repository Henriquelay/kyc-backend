//! Main entry point for the application

use backend::router;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();

    let app = router();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;

    tracing::info!("Server starting on http://127.0.0.1:3000");
    axum::serve(listener, app).await?;

    Ok(())
}
