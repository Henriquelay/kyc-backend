use surt_web_backend::router;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = router();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    
    println!("Server starting on http://127.0.0.1:3000");
    axum::serve(listener, app).await?;
    
    Ok(())
}
