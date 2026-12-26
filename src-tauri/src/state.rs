use std::path::PathBuf;
use std::sync::Arc;

use ugc_db::Database;
use ugc_platform::ProcessInspector;

use crate::tracker_service::TrackerController;

pub struct AppState {
    pub db: Database,
    pub db_path: PathBuf,
    pub assets_dir: PathBuf,
    pub inspector: Arc<dyn ProcessInspector>,
    pub tracker: Arc<TrackerController>,
    pub recovered_sessions_on_boot: usize,
}
