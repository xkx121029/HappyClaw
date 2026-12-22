//! Shared application state for every handler.
//!
//! The local owner is resolved once at startup (like `OwnerIdentityService`,
//! which caches its result) and every request is served as that owner.

use std::sync::Arc;

use hc_auth::LocalOwner;
use hc_core::{Config, PathLayout, Result};
use hc_db::Db;
use hc_gateway::{EchoProcessor, TurnPipeline};

use crate::hub::TurnHub;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    /// SQLite control plane; wrapped in `Arc` so clones stay cheap.
    pub db: Arc<Db>,
    /// Turn execution strategy (echo by default, Python sidecar from M2 on).
    pub pipeline: Arc<dyn TurnPipeline>,
    /// The one local owner of this installation.
    pub owner: Arc<LocalOwner>,
    /// In-process turn registry: liveness, fan-out, cancel.
    pub hub: Arc<TurnHub>,
    /// Pending HITL pauses: written by the chat socket, read by the Home inbox.
    pub hitl: Arc<crate::hitl::PendingStore>,
    /// Epoch seconds, the unit `GET /api/health` reports for `started_at`.
    pub started_at: i64,
}

impl AppState {
    pub fn new(
        config: Config,
        db: Arc<Db>,
        pipeline: Arc<dyn TurnPipeline>,
        owner: LocalOwner,
    ) -> Self {
        AppState {
            config: Arc::new(config),
            db,
            pipeline,
            owner: Arc::new(owner),
            hub: Arc::new(TurnHub::new()),
            hitl: Arc::new(crate::hitl::PendingStore::new()),
            started_at: hc_core::now_secs(),
        }
    }

    /// Resolve the owner, then build the state. Used by `hc run`.
    pub fn bootstrap(config: Config, db: Arc<Db>, pipeline: Arc<dyn TurnPipeline>) -> Result<Self> {
        let owner = hc_auth::resolve_owner(&db)?;
        Ok(AppState::new(config, db, pipeline, owner))
    }

    /// In-memory database + echo pipeline. Used by the integration tests and by
    /// smoke runs that must not touch `$HAPPYCLAW_HOME`.
    pub fn in_memory(config: Config) -> Result<Self> {
        AppState::bootstrap(
            config,
            Arc::new(Db::open_in_memory()?),
            Arc::new(EchoProcessor::default()),
        )
    }

    /// Test helper: in-memory database under a throwaway home.
    pub fn for_tests() -> Self {
        let config = Config::default().with_bind(Some("127.0.0.1".to_string()), Some(0));
        let config = config.with_home(PathLayout::new(
            std::env::temp_dir().join("hc-api-tests-home"),
        ));
        AppState::in_memory(config).expect("build in-memory app state")
    }
}
