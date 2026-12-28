//! Preferences: one small JSON file the interface owns. No names of files or folders are kept, apart from servers saved
//! by the person (never with a password).

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use zima_files_engine::error::{Error, Result};
use zima_files_engine::{paths, sys};

use crate::App;

fn file() -> std::path::PathBuf {
    paths::config_home().join("zima-files/settings.json")
}

pub fn load() -> Value {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| serde_json::json!({}))
}

pub fn save(v: &Value) -> Result<()> {
    let text = serde_json::to_vec_pretty(v).map_err(|e| Error::invalid(e.to_string()))?;
    if !v.is_object() || text.len() > 256 << 10 {
        return Err(Error::invalid("These settings can't be saved"));
    }
    let f = file();
    let dir = f.parent().expect("has a folder");
    std::fs::create_dir_all(dir)?;
    // Written beside, then renamed: a crash never leaves half a file.
    let tmp = dir.join(sys::part_name());
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &f)?;
    Ok(())
}

pub fn index_on() -> bool {
    load().get("index").and_then(Value::as_bool).unwrap_or(true)
}

/// The search index is rebuilt shortly after start and then every ten minutes, reading only folders that changed.
pub fn keep_index_fresh(app: Arc<App>) {
    std::thread::spawn(move || {
        sys::lower_priority();
        std::thread::sleep(Duration::from_secs(3));
        loop {
            if index_on() {
                let _ = app.index.refresh();
            }
            std::thread::sleep(Duration::from_secs(600));
        }
    });
}
