use super::{send, Result, Sender};
use crate::{
    downloads::{DownloadItem, DownloadState, Downloads as History},
    model,
    settings::Settings,
    storage::Storage,
};
use gtk::gio;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};
use webkit2gtk::{
    Download, DownloadError, DownloadExt, URIRequestExt, URIResponseExt, WebContext, WebContextExt,
};

pub enum Event {
    Started(DownloadItem),
    Progress(String, u64, u64),
    Finished(String, u64, DownloadState, Option<String>),
}

#[derive(Default)]
struct Transfers {
    configured: Option<PathBuf>,
    organize: bool,
    active: HashMap<String, (Download, PathBuf)>,
}

pub struct Downloads {
    storage: Storage,
    history: History,
    transfers: Rc<RefCell<Transfers>>,
}

impl Downloads {
    pub fn new(storage: Storage) -> Result<Self> {
        let history = History::load(storage.load_downloads()?);
        Ok(Self {
            storage,
            history,
            transfers: Rc::default(),
        })
    }

    pub fn apply(&self, settings: &Settings) {
        let mut transfers = self.transfers.borrow_mut();
        transfers.configured = (!settings.download_folder.is_empty())
            .then(|| PathBuf::from(&settings.download_folder));
        transfers.organize = settings.organize_downloads;
    }

    pub fn connect(&self, context: &WebContext, sender: Sender) {
        let transfers = Rc::downgrade(&self.transfers);
        context.connect_download_started(move |_, download| {
            if let Some(transfers) = transfers.upgrade() {
                track(download, &transfers, sender.clone());
            }
        });
    }

    pub fn handle(&mut self, event: Event) -> Result<Option<Vec<DownloadItem>>> {
        match event {
            Event::Started(item) => self.history.insert(item),
            Event::Progress(id, received, total) => {
                self.history.set_progress(&id, received, total);
                return Ok(Some(self.items()));
            }
            Event::Finished(id, received, state, failure) => {
                self.history.set_progress(&id, received, received);
                if !self.history.finish(&id, state, failure) {
                    return Ok(None);
                }
            }
        }
        self.save()?;
        Ok(Some(self.items()))
    }

    pub fn items(&mut self) -> Vec<DownloadItem> {
        self.history.publish_items()
    }

    fn save(&mut self) -> Result<()> {
        self.storage.save_downloads(&self.history.items)?;
        Ok(())
    }

    pub fn clear(&mut self) -> Result<Vec<DownloadItem>> {
        self.history.clear_clearable();
        self.save()?;
        Ok(self.items())
    }

    pub fn action(&mut self, id: Option<&str>, action: &str) -> Result<Option<Vec<DownloadItem>>> {
        if action == "clearFinished" {
            return self.clear().map(Some);
        }
        if action == "openFolder" {
            open_path(&download_folder(
                self.transfers.borrow().configured.as_deref(),
            )?)?;
            return Ok(None);
        }
        let Some(id) = id else { return Ok(None) };
        match action {
            "cancel" => {
                // Cancel can synchronously emit the failed/finished signals.
                let operation = self
                    .transfers
                    .borrow()
                    .active
                    .get(id)
                    .map(|(operation, _)| operation.clone());
                if let Some(operation) = operation {
                    operation.cancel();
                }
            }
            "remove" if self.history.get(id).is_some_and(DownloadItem::is_clearable) => {
                self.history.remove(id);
                self.save()?;
                return Ok(Some(self.items()));
            }
            "open" | "reveal" => {
                if let Some(item) = self
                    .history
                    .get(id)
                    .filter(|item| item.state == DownloadState::Finished)
                {
                    let path = Path::new(&item.path);
                    if !path.is_file() {
                        return Err("文件已被移动或删除".into());
                    }
                    open_path(if action == "reveal" {
                        path.parent().unwrap_or(path)
                    } else {
                        path
                    })?;
                }
            }
            _ => {}
        }
        Ok(None)
    }
}

fn track(download: &Download, transfers: &Rc<RefCell<Transfers>>, sender: Sender) {
    let transfers = Rc::downgrade(transfers);
    let id = model::new_id();
    download.connect_decide_destination({
        let id = id.clone();
        let sender = sender.clone();
        let transfers = transfers.clone();
        move |download, filename| {
            let Some(transfers) = transfers.upgrade() else {
                download.cancel();
                return true;
            };
            let destination = choose_destination(&transfers.borrow(), filename);
            let result = destination.and_then(|path| {
                let uri = url::Url::from_file_path(&path).map_err(|_| "下载路径无效")?;
                Ok((path, uri))
            });
            match result {
                Ok((path, uri)) => {
                    let item = DownloadItem {
                        id: id.clone(),
                        url: download
                            .request()
                            .and_then(|req| req.uri())
                            .map_or_else(String::new, Into::into),
                        filename: path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        path: path.to_string_lossy().into_owned(),
                        received: 0,
                        total: content_length(download),
                        state: DownloadState::InProgress,
                        failure: None,
                        started: model::now_secs(),
                        finished: None,
                        exists: false,
                    };
                    transfers
                        .borrow_mut()
                        .active
                        .insert(id.clone(), (download.clone(), path));
                    send(&sender, super::Event::Download(Event::Started(item)));
                    download.set_allow_overwrite(false);
                    download.set_destination(uri.as_str());
                }
                Err(error) => {
                    send(&sender, super::Event::Error(error.to_string()));
                    download.cancel();
                }
            }
            true
        }
    });
    download.connect_received_data({
        let id = id.clone();
        let sender = sender.clone();
        let published = Cell::new(Instant::now());
        move |download, _| {
            let now = Instant::now();
            if now.duration_since(published.get()) >= Duration::from_millis(120) {
                published.set(now);
                send(
                    &sender,
                    super::Event::Download(Event::Progress(
                        id.clone(),
                        download.received_data_length(),
                        content_length(download),
                    )),
                );
            }
        }
    });
    download.connect_failed({
        let id = id.clone();
        let sender = sender.clone();
        let transfers = transfers.clone();
        move |download, error| {
            if transfers
                .upgrade()
                .is_some_and(|transfers| transfers.borrow_mut().active.remove(&id).is_some())
            {
                let (state, failure) = if error.matches(DownloadError::CancelledByUser) {
                    (DownloadState::Cancelled, None)
                } else {
                    (DownloadState::Failed, Some(error.to_string()))
                };
                send(
                    &sender,
                    super::Event::Download(Event::Finished(
                        id.clone(),
                        download.received_data_length(),
                        state,
                        failure,
                    )),
                );
            }
        }
    });
    download.connect_finished(move |download| {
        if transfers
            .upgrade()
            .is_some_and(|transfers| transfers.borrow_mut().active.remove(&id).is_some())
        {
            send(
                &sender,
                super::Event::Download(Event::Finished(
                    id.clone(),
                    download.received_data_length(),
                    DownloadState::Finished,
                    None,
                )),
            );
        }
    });
}

fn content_length(download: &Download) -> u64 {
    download
        .response()
        .map_or(0, |response| response.content_length())
}

fn choose_destination(transfers: &Transfers, suggested: &str) -> Result<PathBuf> {
    let folder = download_folder(transfers.configured.as_deref())?;
    let filename = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let filename = if matches!(filename, "" | "." | "..") {
        "download"
    } else {
        filename
    };
    let filename = &filename[..filename.floor_char_boundary(200)];
    let suggested = folder.join(filename);
    let destination =
        crate::download_organization::destination(&suggested, Some(&folder), transfers.organize)
            .map_err(|()| "下载文件夹不可用")?
            .unwrap_or(suggested);
    let occupied = |path: &Path| {
        path.symlink_metadata().is_ok()
            || transfers
                .active
                .values()
                .any(|(_, destination)| destination == path)
    };
    if !occupied(&destination) {
        return Ok(destination);
    }
    let filename = destination
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy();
    let ext = destination
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy()))
        .unwrap_or_default();
    for index in 1..=10_000 {
        let candidate = destination.with_file_name(format!("{filename} ({index}){ext}"));
        if !occupied(&candidate) {
            return Ok(candidate);
        }
    }
    Err("下载目录中的同名文件过多".into())
}

fn download_folder(configured: Option<&Path>) -> Result<PathBuf> {
    if let Some(folder) = configured {
        return folder
            .canonicalize()
            .ok()
            .filter(|p| p.is_dir())
            .ok_or_else(|| "下载文件夹不可用".into());
    }
    let dirs = directories::UserDirs::new().ok_or("无法定位下载目录")?;
    let folder = dirs
        .download_dir()
        .map_or_else(|| dirs.home_dir().join("Downloads"), Path::to_owned);
    std::fs::create_dir_all(&folder)?;
    Ok(folder.canonicalize()?)
}

fn open_path(path: &Path) -> Result<()> {
    let uri = url::Url::from_file_path(path).map_err(|_| "文件路径无效")?;
    gio::AppInfo::launch_default_for_uri(uri.as_str(), None::<&gio::AppLaunchContext>)?;
    Ok(())
}
