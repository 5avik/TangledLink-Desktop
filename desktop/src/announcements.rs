use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

const PERIOD: Duration = Duration::from_secs(30);
const SEEN_FILE: &str = "announcements-seen.json";
const MAX_FEED_BYTES: u64 = 128 * 1024;

#[derive(Deserialize)]
struct Feed {
    announcements: Vec<Announcement>,
}

#[derive(Clone, Deserialize, Serialize)]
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

#[derive(Clone, Serialize)]
struct HistoryItem {
    #[serde(flatten)]
    announcement: Announcement,
    unread: bool,
}

#[derive(Default)]
pub(crate) struct History {
    public: Vec<HistoryItem>,
    personal: Vec<HistoryItem>,
    session: Option<crate::account::Session>,
}

fn remember(items: &mut Vec<HistoryItem>, feed: &Feed, seen: &BTreeMap<String, u64>, now: u64) {
    for announcement in pending(feed, &BTreeMap::new(), now).into_iter().rev() {
        if !items
            .iter()
            .any(|item| item.announcement.id == announcement.id)
        {
            items.insert(
                0,
                HistoryItem {
                    announcement: announcement.clone(),
                    unread: !seen.contains_key(&announcement.id),
                },
            );
        }
    }
    items.truncate(30);
}

#[tauri::command]
pub(crate) fn notification_history(
    shared: tauri::State<'_, crate::Shared>,
    history: tauri::State<'_, Mutex<History>>,
    mark_read: bool,
) -> Result<impl Serialize, String> {
    let client = crate::lock(&shared)?;
    let session = client
        .account
        .as_ref()
        .map(|account| &account.session)
        .filter(|session| !session.expired());
    let mut history = history.lock().map_err(|error| error.to_string())?;
    let History {
        public,
        personal,
        session: owner,
    } = &mut *history;
    if owner.as_ref() != session {
        personal.clear();
        *owner = None;
    }
    let items = personal.iter_mut().chain(public);
    let mut result = Vec::new();
    for item in items {
        if mark_read {
            item.unread = false;
        }
        result.push(item.clone());
    }
    Ok(result)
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
        let personal_url = format!("{url}/personal");
        loop {
            let session = crate::billing_session(&app.state::<crate::Shared>()).ok();
            let public = fetch(&agent, &url, None);
            let personal = session
                .as_ref()
                .and_then(|session| fetch(&agent, &personal_url, Some(session)));
            if let Some(feed) = public {
                cache_feed(&app, &feed, &seen, None);
                show_pending(&app, &path, &mut seen, &feed, None);
            }
            if let (Some(feed), Some(session)) = (personal, session.as_ref()) {
                cache_feed(&app, &feed, &seen, Some(session));
                show_pending(&app, &path, &mut seen, &feed, Some(session));
            }
            std::thread::sleep(PERIOD);
        }
    });
}

fn cache_feed(
    app: &AppHandle,
    feed: &Feed,
    seen: &BTreeMap<String, u64>,
    session: Option<&crate::account::Session>,
) {
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return;
    };
    let shared = app.state::<crate::Shared>();
    let Ok(client) = crate::lock(&shared) else {
        return;
    };
    let state = app.state::<Mutex<History>>();
    let Ok(mut history) = state.lock() else {
        return;
    };
    let items = if let Some(session) = session {
        if !client
            .account
            .as_ref()
            .is_some_and(|account| &account.session == session && !session.expired())
        {
            return;
        }
        if history.session.as_ref() != Some(session) {
            history.personal.clear();
            history.session = Some(session.clone());
        }
        &mut history.personal
    } else {
        &mut history.public
    };
    remember(items, feed, seen, now.as_secs());
}

fn show_pending(
    app: &AppHandle,
    path: &Path,
    seen: &mut BTreeMap<String, u64>,
    feed: &Feed,
    session: Option<&crate::account::Session>,
) {
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return;
    };
    let now = now.as_secs();
    seen.retain(|_, expiry| *expiry > now);
    for item in pending(feed, seen, now) {
        if let Some(session) = session {
            let shared = app.state::<crate::Shared>();
            let Ok(client) = crate::lock(&shared) else {
                return;
            };
            if !client
                .account
                .as_ref()
                .is_some_and(|account| &account.session == session && !session.expired())
            {
                return;
            }
            notify(app, item, path, seen);
        } else {
            notify(app, item, path, seen);
        }
    }
}

fn notify(app: &AppHandle, item: &Announcement, path: &Path, seen: &mut BTreeMap<String, u64>) {
    if !seen.contains_key(&item.id)
        && app
            .notification()
            .builder()
            .title(&item.title)
            .body(&item.body)
            .show()
            .is_ok()
    {
        seen.insert(item.id.clone(), item.expires_at);
        let _ = persist(path, seen);
    }
}

fn fetch(
    agent: &ureq::Agent,
    url: &str,
    session: Option<&crate::account::Session>,
) -> Option<Feed> {
    let mut request = agent.get(url);
    if let Some(session) = session {
        request = request.header("Authorization", format!("Bearer {}", session.token()));
    }
    let report = request.call().ok()?;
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
