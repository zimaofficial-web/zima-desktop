//! Synced lyrics for the now-playing track, from lrclib.net (free, no API key). The raw LRC (and a
//! plain-text fallback) is handed to the frontend, which parses it and times it against playback
//! (see src/lib/lyricsParse.ts). Best-effort and privacy-light: only the track title, artist, album
//! and length are sent — never anything about the user — and any failure yields None rather than an
//! error the UI must handle.

use serde::Serialize;

use crate::providers::api_poller::CLIENT;

#[derive(Serialize, Default)]
pub struct Lyrics {
    /// LRC with timestamps, when the track has synced lyrics.
    pub synced: Option<String>,
    /// Plain (un-timed) lyrics, when only those exist.
    pub plain: Option<String>,
    /// The track is marked instrumental (no lyrics to show).
    pub instrumental: bool,
}

/// How far a search hit's length may be from the playing track and still count as the same recording.
const DURATION_TOLERANCE_SEC: i64 = 4;

#[tauri::command]
pub async fn fetch_lyrics(title: String, artist: String, album: Option<String>, duration_sec: Option<u32>) -> Result<Option<Lyrics>, String> {
    let title = title.trim();
    let artist = artist.trim();
    if title.is_empty() {
        return Ok(None);
    }

    // /api/search is forgiving (no exact-duration requirement like /api/get), so it finds a match even
    // when the player reports a slightly different length or no album.
    let mut req = CLIENT.get("https://lrclib.net/api/search").query(&[("track_name", title), ("artist_name", artist)]);
    if let Some(al) = album.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        req = req.query(&[("album_name", al)]);
    }

    let resp = req.send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("lrclib {}", resp.status()));
    }
    let hits: Vec<serde_json::Value> = resp.json().await.map_err(|e| e.to_string())?;
    if hits.is_empty() {
        return Ok(None);
    }

    // Prefer the closest-length recording, then one that actually has synced lyrics.
    let want = duration_sec.map(i64::from);
    let score = |h: &serde_json::Value| -> (bool, i64) {
        let has_synced = h.get("syncedLyrics").and_then(|x| x.as_str()).is_some_and(|s| !s.is_empty());
        let dur = h.get("duration").and_then(serde_json::Value::as_i64).unwrap_or(0);
        let gap = want.map_or(0, |w| (w - dur).abs());
        (has_synced, gap)
    };
    let best = hits.iter().min_by(|a, b| {
        let (sa, ga) = score(a);
        let (sb, gb) = score(b);
        // Synced first, then smallest length gap.
        sb.cmp(&sa).then(ga.cmp(&gb))
    });
    let Some(hit) = best else { return Ok(None) };

    // If we asked for a duration and the best hit is nowhere near it, it is a different recording.
    if let Some(w) = want {
        let dur = hit.get("duration").and_then(serde_json::Value::as_i64).unwrap_or(0);
        if dur > 0 && (w - dur).abs() > DURATION_TOLERANCE_SEC.max(3) + 30 {
            // Keep a wide net (players round oddly), but drop wildly different lengths.
            return Ok(None);
        }
    }

    let synced = hit.get("syncedLyrics").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let plain = hit.get("plainLyrics").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let instrumental = hit.get("instrumental").and_then(serde_json::Value::as_bool).unwrap_or(false);
    if synced.is_none() && plain.is_none() && !instrumental {
        return Ok(None);
    }
    Ok(Some(Lyrics { synced, plain, instrumental }))
}
