use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Deserialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

const PERIOD: Duration = Duration::from_secs(30);
const SEEN_FILE: &str = "announcements-seen.json";
const MAX_FEED_BYTES: u64 = 128 * 1024;

#[derive(Deserialize)]
struct Feed {
    announcements: Vec<Announcement>,
}

#[derive(Deserialize)]
struct Announcement {
    id: String,
    title: String,
    body: String,
    expires_at: u64,
}

fn pending<'a>(feed: &'a Feed, seen: &BTreeMap<String, u64>, now: u64) -> Vec<&'a Announcement> {
    feed.announcements
        .iter()
        .filter(move |item| {
            item.expires_at > now
                && item.id.len() == 32
                && item.id.bytes().all(|byte| byte.is_ascii_hexdigit())
                && !seen.contains_key(&item.id)
                && !item.title.trim().is_empty()
                && item.title.chars().count() <= 80
                && !item.body.trim().is_empty()
                && item.body.chars().count() <= 600
        })
        .take(30)
        .collect()
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let Ok(dir) = app.path().app_local_data_dir() else {
            return;
        };
        let path = dir.join(SEEN_FILE);
        let mut seen: BTreeMap<String, u64> = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(seen) => seen,
                Err(_) => return,
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(_) => return,
        };
        let agent = crate::account::agent();
        let url = format!("{}/v1/announcements", crate::account::ROOT);
        loop {
            if let Some(feed) = fetch(&agent, &url)
                && let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH)
            {
                let now = now.as_secs();
                seen.retain(|_, expiry| *expiry > now);
                for item in pending(&feed, &seen, now) {
                    if seen.contains_key(&item.id) {
                        continue;
                    }
                    if app
                        .notification()
                        .builder()
                        .title(&item.title)
                        .body(&item.body)
                        .show()
                        .is_ok()
                    {
                        seen.insert(item.id.clone(), item.expires_at);
                        let _ = persist(&path, &seen);
                    }
                }
            }
            std::thread::sleep(PERIOD);
        }
    });
}

fn fetch(agent: &ureq::Agent, url: &str) -> Option<Feed> {
    let report = agent.get(url).call().ok()?;
    if report.status() != 200 {
        return None;
    }
    let body = report
        .into_body()
        .into_with_config()
        .limit(MAX_FEED_BYTES)
        .read_to_string()
        .ok()?;
    serde_json::from_str(&body).ok()
}

fn persist(path: &Path, seen: &BTreeMap<String, u64>) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut temp, seen)?;
    temp.flush()?;
    temp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_valid_unseen_and_unexpired_announcements_are_selected() {
        let make = |id: &str, expires_at| Announcement {
            id: id.repeat(32),
            title: "Заголовок".into(),
            body: "Текст".into(),
            expires_at,
        };
        let feed = Feed {
            announcements: vec![make("a", 30), make("b", 20), make("c", 30), make("x", 30)],
        };
        let seen = BTreeMap::from([("c".repeat(32), 30)]);
        let ids: Vec<_> = pending(&feed, &seen, 20)
            .into_iter()
            .map(|item| &item.id)
            .collect();
        assert_eq!(ids, [&"a".repeat(32)]);
    }
}
