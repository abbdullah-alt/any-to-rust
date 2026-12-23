use crate::pipeline::{run_transpile, TranspileMode, TranspileOptions};
use axum::{
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use oxidize_check::{check_rust, rustc_version};
use oxidize_ir::SourceLang;
use oxidize_llm::{LlmConfig, LlmProvider};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::SocketAddr;
use tower_http::cors::{Any, CorsLayer};

#[derive(Debug, Deserialize)]
struct TranspileRequest {
    source: String,
    language: String,
    #[serde(default = "default_mode")]
    mode: String,
    provider: Option<String>,
    model: Option<String>,
    api_key: Option<String>,
    base_url: Option<String>,
    #[serde(default)]
    auto_check: bool,
    #[serde(default = "default_rounds")]
    max_repair_rounds: usize,
}

fn default_mode() -> String {
    "deterministic".to_string()
}

fn default_rounds() -> usize {
    2
}

#[derive(Debug, Deserialize)]
struct CheckRequest {
    rust_code: String,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    error: String,
}

pub async fn start_server(host: &str, port: u16) -> anyhow::Result<()> {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/api/health", get(health))
        .route("/api/languages", get(languages))
        .route("/api/providers", get(providers))
        .route("/api/transpile", post(transpile))
        .route("/api/check", post(check))
        .layer(cors);

    let addr: SocketAddr = format!("{}:{}", host, port).parse()?;
    println!("Oxidize API server listening on http://{}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn health() -> Json<Value> {
    let ver = rustc_version();
    Json(json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "rustc_available": ver.is_some(),
        "rustc_version": ver,
    }))
}

async fn languages() -> Json<Value> {
    Json(json!({
        "languages": [
            { "id": "python", "label": "Python", "extension": ".py", "deterministic": true },
            { "id": "javascript", "label": "JavaScript", "extension": ".js", "deterministic": true },
            { "id": "typescript", "label": "TypeScript", "extension": ".ts", "deterministic": true },
            { "id": "c", "label": "C", "extension": ".c", "deterministic": true },
            { "id": "go", "label": "Go", "extension": ".go", "deterministic": true },
            { "id": "java", "label": "Java", "extension": ".java", "deterministic": true },
            { "id": "ruby", "label": "Ruby (LLM)", "extension": ".rb", "deterministic": false },
            { "id": "php", "label": "PHP (LLM)", "extension": ".php", "deterministic": false },
            { "id": "csharp", "label": "C# (LLM)", "extension": ".cs", "deterministic": false },
            { "id": "kotlin", "label": "Kotlin (LLM)", "extension": ".kt", "deterministic": false },
            { "id": "swift", "label": "Swift (LLM)", "extension": ".swift", "deterministic": false },
            { "id": "cpp", "label": "C++ (LLM)", "extension": ".cpp", "deterministic": false }
        ]
    }))
}

async fn providers() -> Json<Value> {
    let list = [
        LlmProvider::Ollama,
        LlmProvider::Gemini,
        LlmProvider::OpenAi,
        LlmProvider::Anthropic,
    ]
    .into_iter()
    .map(|p| {
        let env_configured = p
            .env_var()
            .map(|v| std::env::var(v).map(|val| !val.trim().is_empty()).unwrap_or(false))
            .unwrap_or(true);
        json!({
            "id": p,
            "default_model": p.default_model(),
            "env_var": p.env_var(),
            "env_configured": env_configured,
        })
    })
    .collect::<Vec<_>>();

    Json(json!({ "providers": list }))
}

async fn transpile(
    Json(req): Json<TranspileRequest>,
) -> Result<Json<Value>, (StatusCode, Json<ErrorBody>)> {
    let lang = SourceLang::from_name(&req.language);
    let mode = TranspileMode::from_name(&req.mode);
    let llm = req
        .provider
        .as_deref()
        .and_then(LlmProvider::from_name)
        .map(|provider| LlmConfig {
            provider,
            model: req.model.clone(),
            api_key: req.api_key.clone(),
            base_url: req.base_url.clone(),
        });

    let opts = TranspileOptions {
        source: req.source,
        language: lang,
        mode,
        llm,
        auto_check: req.auto_check,
        max_repair_rounds: req.max_repair_rounds,
    };

    match run_transpile(opts).await {
        Ok(out) => serde_json::to_value(out).map(Json).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ErrorBody {
                    error: format!("Serialization error: {}", e),
                }),
            )
        }),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(ErrorBody {
                error: e.to_string(),
            }),
        )),
    }
}

async fn check(Json(req): Json<CheckRequest>) -> Json<Value> {
    let result = check_rust(&req.rust_code);
    Json(serde_json::to_value(result).unwrap())
}
