use std::path::PathBuf;
use std::sync::Arc;

use ugc_db::Database;
use ugc_platform::ProcessInspector;

use crate::p2p_service::P2pController;
use crate::tracker_service::TrackerController;

pub struct AppState {
    pub db: Database,
    pub db_path: PathBuf,
    pub data_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub inspector: Arc<dyn ProcessInspector>,
    pub tracker: Arc<TrackerController>,
    pub p2p: Arc<P2pController>,
    pub recovered_sessions_on_boot: usize,
}
