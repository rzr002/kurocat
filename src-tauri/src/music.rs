use serde_json::{json, Value};

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlayerAction { Open, Permissions, Play, Pause, Previous, Next }

#[tauri::command]
pub async fn netease_control(action: PlayerAction) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return tauri::async_runtime::spawn_blocking(move || {
        use std::ffi::c_char;
        extern "C" { fn kuro_netease_press(button: *const c_char) -> bool; }
        let button = match action {
            PlayerAction::Open => {
                let status = std::process::Command::new("/usr/bin/open").args(["-b", "com.netease.163music"])
                    .status().map_err(|e| e.to_string())?;
                return status.success().then_some(()).ok_or_else(|| "open".into());
            }
            PlayerAction::Permissions => {
                crate::input_hook::macos_hook::open_macos_privacy_pane("accessibility");
                return Ok(());
            }
            PlayerAction::Play => c"play",
            PlayerAction::Pause => c"pause",
            PlayerAction::Previous => c"pre",
            PlayerAction::Next => c"next",
        };
        unsafe { kuro_netease_press(button.as_ptr()) }.then_some(()).ok_or_else(|| "transport".into())
    }).await.map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "macos"))]
    { let _ = action; Err("unsupported".into()) }
}

#[tauri::command]
pub fn set_lyric_bubble(window: tauri::WebviewWindow, text: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{c_char, c_void, CString};
        extern "C" {
            fn kuro_set_lyric_bubble(pet: *mut c_void, text: *const c_char);
        }
        let lyric = CString::new(text.replace('\0', "")).map_err(|e| e.to_string())?;
        let pet = window.clone();
        return window.run_on_main_thread(move || {
            if let Ok(native) = pet.ns_window() {
                unsafe { kuro_set_lyric_bubble(native, lyric.as_ptr()) }
            }
        }).map_err(|e| e.to_string());
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (window, text); Ok(()) }
}

#[tauri::command]
pub async fn netease_playback() -> Result<Value, String> {
    #[cfg(target_os = "macos")]
    {
        return tauri::async_runtime::spawn_blocking(|| {
            use std::ffi::{c_char, CStr};
            extern "C" {
                fn kuro_netease_snapshot() -> *mut c_char;
                fn kuro_free_snapshot(value: *mut c_char);
            }
            unsafe {
                let snapshot = kuro_netease_snapshot();
                if snapshot.is_null() {
                    return Err("读取播放栏失败".to_string());
                }
                let result = serde_json::from_slice(CStr::from_ptr(snapshot).to_bytes());
                kuro_free_snapshot(snapshot);
                result.map_err(|e| e.to_string())
            }
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "macos"))]
    Ok(json!({}))
}

#[cfg(target_os = "macos")]
fn netease_get(path: &str, params: &[(&str, String)]) -> Result<Value, String> {
    let mut cmd = std::process::Command::new("/usr/bin/curl");
    cmd.args(["-q", "--fail", "--silent", "--show-error", "--max-time", "7", "--get"]);
    for (key, value) in params {
        cmd.arg("--data-urlencode").arg(format!("{key}={value}"));
    }
    let response = cmd.arg(format!("https://music.163.com/api/{path}")).output().map_err(|e| e.to_string())?;
    if !response.status.success() { return Err("网易云歌词暂时无法连接".into()); }
    let data: Value = serde_json::from_slice(&response.stdout).map_err(|e| e.to_string())?;
    if data["code"].as_i64() != Some(200) { return Err("网易云歌词暂时无法读取".into()); }
    Ok(data)
}

#[cfg(target_os = "macos")]
fn matching_song(songs: &Value, title: &str, artist: &str, duration: f64) -> Option<i64> {
    fn normalize(s: &str) -> String {
        s.split_whitespace().collect::<String>().to_lowercase()
    }

    let artists: Vec<_> = artist.split(" / ").map(normalize).filter(|a| !a.is_empty()).collect();
    let wanted_title = normalize(title);
    let mut best: Option<(u64, i64)> = None;
    for song in songs.as_array().into_iter().flatten() {
        if normalize(song["name"].as_str().unwrap_or_default()) != wanted_title {
            continue;
        }
        let artist_matches = song["artists"].as_array().into_iter().flatten().any(|a| {
            artists.contains(&normalize(a["name"].as_str().unwrap_or_default()))
        });
        if !artist_matches {
            continue;
        }
        let Some(ms) = song["duration"].as_i64() else { continue };
        let Some(id) = song["id"].as_i64() else { continue };
        let diff = ms.abs_diff((duration * 1000.0).round() as i64);
        if diff <= 3000 && best.is_none_or(|(previous, _)| diff < previous) {
            best = Some((diff, id));
        }
    }

    best.map(|(_, id)| id)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn prefetched_tracks_must_match_the_playback_bar() {
        let candidates = json!([
            {"id": 1, "name": "另一首", "artists": [{"name": "小猫"}], "duration": 250000},
            {"id": 2, "name": "夜曲", "artists": [{"name": "同名翻唱"}], "duration": 250000},
            {"id": 3, "name": "夜曲", "artists": [{"name": "小猫"}], "duration": 290000},
            {"id": 4, "name": "夜曲", "artists": [{"name": "合唱者"}], "duration": 250226}
        ]);
        assert_eq!(matching_song(&candidates, "夜曲", "小猫 / 合唱者", 250.0), Some(4));
        assert_eq!(matching_song(&candidates, "夜曲", "小猫", 250.0), None);
    }
}

#[cfg(target_os = "macos")]
fn open_song_ids() -> Vec<i64> {
    use std::ffi::{c_char, CStr};
    extern "C" {
        fn kuro_netease_open_song_ids() -> *mut c_char;
        fn kuro_free_snapshot(value: *mut c_char);
    }
    unsafe {
        let raw = kuro_netease_open_song_ids();
        if raw.is_null() { return Vec::new(); }
        let ids = serde_json::from_slice(CStr::from_ptr(raw).to_bytes()).unwrap_or_default();
        kuro_free_snapshot(raw);
        ids
    }
}

#[cfg(target_os = "macos")]
fn lookup(title: String, artist: String, duration: f64) -> Result<Value, String> {
    let ids = open_song_ids();
    let mut matched = None;
    if !ids.is_empty() {
        if let Ok(details) = netease_get("song/detail", &[("ids", json!(ids).to_string())]) {
            matched = matching_song(&details["songs"], &title, &artist, duration);
        }
    }
    let id = match matched {
        Some(id) => id,
        None => {
            let primary_artist = artist.split(" / ").next().unwrap_or("");
            let result = netease_get("search/get", &[
                ("s", format!("{title} {primary_artist}")),
                ("type", "1".into()),
                ("limit", "20".into()),
            ])?;
            let Some(id) = matching_song(&result["result"]["songs"], &title, &artist, duration)
                else { return Ok(json!({})) };
            id
        }
    };
    let lyrics = netease_get("song/lyric", &[
        ("id", id.to_string()),
        ("lv", "-1".into()),
        ("yv", "-1".into()),
    ])?;
    Ok(json!({
        "songId": id,
        "lrc": lyrics["lrc"]["lyric"],
        "yrc": lyrics["yrc"]["lyric"],
        "instrumental": lyrics["nolyric"] == true,
    }))
}

#[tauri::command]
pub async fn netease_lyrics(title: String, artist: String, duration: f64) -> Result<Value, String> {
    #[cfg(target_os = "macos")]
    return tauri::async_runtime::spawn_blocking(move || lookup(title, artist, duration)).await.map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "macos"))]
    Ok(json!({}))
}

#[cfg(target_os = "macos")]
fn read_character(song_id: i64) -> Result<Value, String> {
    let page = netease_get("song/play/about/block/page", &[("songId", song_id.to_string())])?;
    let mut tags = Vec::new();
    let mut bpm = None;
    for block in page["data"]["blocks"].as_array().into_iter().flatten() {
        if block["code"] != "SONG_PLAY_ABOUT_SONG_BASIC" { continue; }
        for entry in block["creatives"].as_array().into_iter().flatten() {
            let ui = &entry["uiElement"];
            match ui["mainTitle"]["title"].as_str() {
                Some("BPM") => {
                    bpm = ui["textLinks"][0]["text"].as_str().and_then(|s| s.parse::<f64>().ok())
                        .filter(|v| (35.0..=240.0).contains(v));
                }
                Some("推荐标签" | "曲风" | "情绪") => {
                    for item in entry["resources"].as_array().into_iter().flatten() {
                        if let Some(tag) = item["uiElement"]["mainTitle"]["title"].as_str() {
                            tags.push(tag);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    Ok(json!({ "tags": tags, "bpm": bpm }))
}

#[tauri::command]
pub async fn netease_song_character(song_id: i64) -> Result<Value, String> {
    #[cfg(target_os = "macos")]
    return tauri::async_runtime::spawn_blocking(move || read_character(song_id)).await.map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "macos"))]
    Ok(json!({}))
}
