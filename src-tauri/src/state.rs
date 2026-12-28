//! Everything the running app knows: the two sets of tabs, settings and listeners.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use csv_lite_api::Event;
use serde_json::Value;
use tokio::sync::broadcast;

use crate::files::{self, OpenFile};
use crate::prefs::Prefs;

/// The two places tabs are shown: the app's window and the page in your browser.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum View {
    App,
    Browser,
}

impl View {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "app" => Some(Self::App),
            "browser" => Some(Self::Browser),
            _ => None,
        }
    }
}

/// The last seen version of each tab's file.
type Versions = HashMap<(View, PathBuf), files::Version>;

pub struct Inner {
    pub prefs: Prefs,
    app: Vec<OpenFile>,
}

impl Inner {
    pub fn files(&mut self, view: View) -> &mut Vec<OpenFile> {
        match view {
            View::App => &mut self.app,
            View::Browser => &mut self.prefs.data.browser,
        }
    }

    pub fn file(&mut self, view: View, id: &str) -> Option<OpenFile> {
        self.files(view).iter().find(|f| f.id() == id).cloned()
    }
}

pub struct State {
    inner: Mutex<Inner>,
    events: [broadcast::Sender<Event>; 2],
}

impl State {
    pub fn new(prefs: Prefs) -> Self {
        Self {
            inner: Mutex::new(Inner { prefs, app: Vec::new() }),
            events: [broadcast::channel(64).0, broadcast::channel(64).0],
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn subscribe(&self, view: View) -> broadcast::Receiver<Event> {
        self.events[view as usize].subscribe()
    }

    /// Is a page of this view listening?
    pub fn connected(&self, view: View) -> bool {
        self.events[view as usize].receiver_count() > 0
    }

    pub fn emit(&self, view: View, message: Event) {
        let _ = self.events[view as usize].send(message); // no listener is fine
    }

    /// The message describing a view's tabs. "focus" is the tab to bring forward.
    pub fn tabs(&self, view: View, focus: Option<&str>) -> Event {
        let tabs: Vec<_> = self.lock().files(view).iter().map(OpenFile::tab).collect();
        Event::Files { files: tabs, focus: focus.map(String::from) }
    }

    pub fn open(&self, view: View, path: PathBuf, state: Value) {
        // One spelling per file, so it never gets two tabs.
        let path = std::path::absolute(&path).unwrap_or(path);
        let id = {
            let mut inner = self.lock();
            let id = files::put(inner.files(view), OpenFile { path, stamp: files::now(), state });
            if view == View::Browser {
                inner.prefs.save();
            }
            id
        };
        self.emit(view, self.tabs(view, Some(&id)));
    }

    pub fn close(&self, view: View, id: &str) {
        {
            let mut inner = self.lock();
            inner.files(view).retain(|f| f.id() != id);
            if view == View::Browser {
                inner.prefs.save();
            }
        }
        self.emit(view, self.tabs(view, None));
    }

    /// Runs forever: tells a page to reload a tab whose file changed on disk.
    pub fn watch(&self) {
        let mut seen = Versions::new();
        let mut pending = Versions::new();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            for view in [View::App, View::Browser] {
                let open: Vec<(String, PathBuf)> =
                    self.lock().files(view).iter().map(|f| (f.id(), f.path.clone())).collect();
                for (id, path) in open {
                    if self.settled(&mut seen, &mut pending, view, &path) {
                        self.emit(view, Event::Changed { id });
                    }
                }
            }
        }
    }

    /// True once a change has stopped growing, so a half-written file is not read.
    fn settled(&self, seen: &mut Versions, pending: &mut Versions, view: View, path: &Path) -> bool {
        let Some(version) = files::version(path) else { return false };
        let key = (view, path.to_path_buf());
        let old = *seen.entry(key.clone()).or_insert(version);
        if old == version {
            return false;
        }
        if pending.insert(key.clone(), version) != Some(version) {
            return false;
        }
        seen.insert(key, version);
        true
    }
}
