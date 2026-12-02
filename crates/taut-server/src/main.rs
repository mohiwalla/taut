use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use taut_server::auth::{AuthConfig, AuthService};
use taut_server::build_router;
use taut_server::state::AppState;
use taut_server::store::memory::MemoryStore;
use taut_server::store::postgres::PostgresStore;
use taut_server::store::Store;
use tokio::net::TcpListener;
use tracing::info;

#[derive(Debug)]
struct CliOptions {
    dev_memory: bool,
    seed_demo: bool,
    bind: String,
    upload_dir: PathBuf,
    database_url: Option<String>,
    public_url: Option<String>,
}

impl CliOptions {
    fn parse() -> Self {
        let mut dev_memory = false;
        let mut seed_demo = false;
        let mut bind = std::env::var("TAUT_BIND").unwrap_or_else(|_| "127.0.0.1:3030".to_string());
        let mut upload_dir = std::env::var("TAUT_UPLOAD_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join("taut-uploads"));
        let database_url = std::env::var("DATABASE_URL")
            .ok()
            .filter(|s| !s.trim().is_empty());
        let public_url = std::env::var("TAUT_PUBLIC_URL")
            .ok()
            .filter(|s| !s.trim().is_empty());

        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--dev-memory" => dev_memory = true,
                "--seed-demo" => seed_demo = true,
                "--bind" => {
                    if let Some(val) = args.next() {
                        bind = val;
                    }
                }
                "--upload-dir" => {
                    if let Some(val) = args.next() {
                        upload_dir = PathBuf::from(val);
                    }
                }
                _ => {}
            }
        }

        if database_url
            .as_deref()
            .is_some_and(|url| url.starts_with("memory://"))
        {
            dev_memory = true;
        }

        Self {
            dev_memory,
            seed_demo,
            bind,
            upload_dir,
            database_url,
            public_url,
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "taut_server=info,tower_http=info".into()),
        )
        .init();

    let opts = CliOptions::parse();
    let addr: SocketAddr = opts
        .bind
        .parse()
        .with_context(|| format!("invalid bind address '{}'", opts.bind))?;
    let public_url = opts
        .public_url
        .unwrap_or_else(|| format!("http://{addr}"));

    tokio::fs::create_dir_all(&opts.upload_dir)
        .await
        .with_context(|| format!("failed to create upload dir {:?}", opts.upload_dir))?;

    let use_memory = opts.dev_memory || opts.database_url.is_none();
    let store: Arc<dyn Store> = if use_memory {
        if opts.seed_demo {
            info!("starting taut-server with MemoryStore (demo workspace seeded)");
            Arc::new(MemoryStore::with_demo_seed(&public_url))
        } else {
            info!("starting taut-server with MemoryStore");
            Arc::new(MemoryStore::new())
        }
    } else {
        let url = opts
            .database_url
            .as_deref()
            .expect("checked database_url is Some");
        info!("connecting taut-server to PostgreSQL and running migrations");
        let pg = PostgresStore::connect(url)
            .await
            .context("failed to initialize PostgresStore")?;
        Arc::new(pg)
    };

    let auth_cfg = AuthConfig::from_env(public_url.clone(), use_memory);
    let auth = Arc::new(AuthService::new(auth_cfg));
    let state = AppState::new(store, auth, opts.upload_dir.clone());
    let app = build_router(state);

    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;
    info!(
        bind = %addr,
        public_url = %public_url,
        upload_dir = %opts.upload_dir.display(),
        "taut-server listening"
    );

    axum::serve(listener, app).await.context("server error")?;
    Ok(())
}
