//! Two-pane GUI File Manager (Local <-> Remote share root over E2E session).
//!
//! All remote I/O is asynchronous via `FileUiAction`: the UI never blocks on
//! network calls. Paths sent to the host are share-root-relative (`""` = root)
//! and validated on the host against path traversal (`Permission::File`).

use eframe::egui;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use tethercraft_proto::DirEntry;

/// Actions emitted by the File Manager window for `ControllerUi` to dispatch.
#[derive(Debug, Clone)]
pub enum FileUiAction {
    ListRemote(String),
    Download {
        remote: String,
        local_dest: PathBuf,
    },
    /// Append only the missing suffix of a partial local file.
    ResumeDownload {
        remote: String,
        local_dest: PathBuf,
    },
    Upload {
        local_src: PathBuf,
        remote: String,
    },
    /// Append only the missing suffix of a partial remote file.
    ResumeUpload {
        local_src: PathBuf,
        remote: String,
        offset: u64,
    },
    /// Cancel the currently running upload or download.
    CancelTransfer,
    Mkdir(String),
    Delete(String),
}

/// One queued file transfer waiting for the active transfer to finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueuedTransfer {
    Download {
        remote: String,
        local_dest: PathBuf,
    },
    ResumeDownload {
        remote: String,
        local_dest: PathBuf,
    },
    Upload {
        local_src: PathBuf,
        remote: String,
    },
    ResumeUpload {
        local_src: PathBuf,
        remote: String,
        offset: u64,
    },
}

impl QueuedTransfer {
    pub fn label(&self) -> String {
        match self {
            Self::Download { remote, .. } => format!("Download {remote}"),
            Self::ResumeDownload { remote, .. } => format!("Resume download {remote}"),
            Self::Upload { remote, .. } => format!("Upload {remote}"),
            Self::ResumeUpload { remote, offset, .. } => {
                format!("Resume upload {remote} (+{})", fmt_bytes(*offset))
            }
        }
    }

    pub fn into_action(self) -> FileUiAction {
        match self {
            Self::Download { remote, local_dest } => FileUiAction::Download { remote, local_dest },
            Self::ResumeDownload { remote, local_dest } => {
                FileUiAction::ResumeDownload { remote, local_dest }
            }
            Self::Upload { local_src, remote } => FileUiAction::Upload { local_src, remote },
            Self::ResumeUpload {
                local_src,
                remote,
                offset,
            } => FileUiAction::ResumeUpload {
                local_src,
                remote,
                offset,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct LocalEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// State for the two-pane local/remote file browser window.
pub struct FileManagerUi {
    pub local_dir: PathBuf,
    pub local_entries: Vec<LocalEntry>,
    pub remote_dir: String,
    pub remote_entries: Vec<DirEntry>,
    pub new_folder: String,
    pub status: Option<String>,
    pub transfer_progress: Option<(String, u64, u64)>,
    pub queue: VecDeque<QueuedTransfer>,
}

impl FileManagerUi {
    pub fn new() -> Self {
        let start = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        let mut s = Self {
            local_dir: start,
            local_entries: Vec::new(),
            remote_dir: String::new(),
            remote_entries: Vec::new(),
            new_folder: String::new(),
            status: None,
            transfer_progress: None,
            queue: VecDeque::new(),
        };
        s.refresh_local();
        s
    }

    /// Start immediately if idle, or enqueue behind the active transfer.
    pub fn enqueue_or_start(&mut self, item: QueuedTransfer) -> Option<FileUiAction> {
        if self.transfer_progress.is_none() {
            self.transfer_progress = Some((item.label(), 0, 0));
            Some(item.into_action())
        } else {
            self.queue.push_back(item);
            None
        }
    }

    /// Pop the next queued transfer when no transfer is active.
    pub fn pop_next_transfer(&mut self) -> Option<FileUiAction> {
        if self.transfer_progress.is_some() {
            return None;
        }
        let next = self.queue.pop_front()?;
        self.transfer_progress = Some((next.label(), 0, 0));
        Some(next.into_action())
    }

    /// Cancel the currently active transfer (queued items remain unless cleared).
    pub fn cancel_active(&mut self) -> FileUiAction {
        self.transfer_progress = None;
        self.status = Some("transfer cancelled".to_string());
        FileUiAction::CancelTransfer
    }

    /// Partial remote file size for `name` if a smaller non-empty file exists
    /// in the currently listed remote directory (eligible for upload resume).
    pub fn partial_remote_offset(&self, name: &str, local_size: u64) -> Option<u64> {
        self.remote_entries
            .iter()
            .find(|r| !r.is_dir && r.name == name && r.size > 0 && r.size < local_size)
            .map(|r| r.size)
    }

    pub fn refresh_local(&mut self) {
        self.local_entries = read_local_dir(&self.local_dir);
    }

    pub fn set_remote_listing(&mut self, dir: String, mut entries: Vec<DirEntry>) {
        entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        self.remote_dir = dir;
        self.remote_entries = entries;
    }

    /// Render the two-pane File Manager inside an `egui::Window`.
    /// Returns any remote actions triggered this frame plus whether to keep open.
    pub fn render(
        &mut self,
        ctx: &egui::Context,
        open: &mut bool,
        loc: crate::i18n::Lang,
    ) -> Vec<FileUiAction> {
        let mut actions = Vec::new();
        egui::Window::new("File Transfer (Local <-> Remote)")
            .open(open)
            .default_size(egui::vec2(760.0, 440.0))
            .resizable(true)
            .show(ctx, |ui| {
                if let Some(msg) = &self.status {
                    ui.small(msg);
                    ui.separator();
                }
                let mut queued_requests: Vec<QueuedTransfer> = Vec::new();
                // Same guard as the board: ui.columns asserts on a negative share.
                ui.set_min_width(2.0 * 160.0);
                ui.columns(2, |cols| {
                    // Left pane: Local machine.
                    cols[0].group(|ui| {
                        ui.horizontal(|ui| {
                            ui.strong("Local");
                            if ui.small_button("Up").clicked() {
                                if let Some(parent) = self.local_dir.parent() {
                                    self.local_dir = parent.to_path_buf();
                                    self.refresh_local();
                                }
                            }
                            if ui.small_button("Refresh").clicked() {
                                self.refresh_local();
                            }
                        });
                        ui.small(self.local_dir.display().to_string());
                        ui.separator();
                        let mut enter_dir: Option<PathBuf> = None;
                        egui::ScrollArea::vertical()
                            .id_salt("local_files_scroll")
                            .max_height(320.0)
                            .show(ui, |ui| {
                                for entry in &self.local_entries {
                                    ui.horizontal(|ui| {
                                        if entry.is_dir {
                                            if ui
                                                .small_button(format!("[DIR] {}", entry.name))
                                                .clicked()
                                            {
                                                enter_dir = Some(self.local_dir.join(&entry.name));
                                            }
                                        } else {
                                            ui.label(format!(
                                                "{} ({})",
                                                entry.name,
                                                fmt_bytes(entry.size)
                                            ));
                                            if ui.small_button(tl!(loc, "Upload ->")).clicked() {
                                                let remote =
                                                    join_remote(&self.remote_dir, &entry.name);
                                                queued_requests.push(QueuedTransfer::Upload {
                                                    local_src: self.local_dir.join(&entry.name),
                                                    remote,
                                                });
                                            }
                                            if let Some(offset) =
                                                self.partial_remote_offset(&entry.name, entry.size)
                                            {
                                                if ui
                                                    .small_button("Resume ->")
                                                    .on_hover_text(format!(
                                                        "Append only the missing bytes after {}",
                                                        fmt_bytes(offset)
                                                    ))
                                                    .clicked()
                                                {
                                                    let remote =
                                                        join_remote(&self.remote_dir, &entry.name);
                                                    queued_requests.push(
                                                        QueuedTransfer::ResumeUpload {
                                                            local_src: self
                                                                .local_dir
                                                                .join(&entry.name),
                                                            remote,
                                                            offset,
                                                        },
                                                    );
                                                }
                                            }
                                        }
                                    });
                                }
                            });
                        if let Some(next) = enter_dir {
                            self.local_dir = next;
                            self.refresh_local();
                        }
                    });

                    // Right pane: Remote host share root.
                    cols[1].group(|ui| {
                        ui.horizontal(|ui| {
                            ui.strong("Remote");
                            if ui.small_button("Up").clicked() {
                                let parent = parent_remote(&self.remote_dir);
                                actions.push(FileUiAction::ListRemote(parent));
                            }
                            if ui.small_button("Refresh").clicked() {
                                actions.push(FileUiAction::ListRemote(self.remote_dir.clone()));
                            }
                        });
                        let shown_remote = if self.remote_dir.is_empty() {
                            "/ (share root)".to_string()
                        } else {
                            format!("/{}", self.remote_dir)
                        };
                        ui.small(shown_remote);
                        ui.horizontal(|ui| {
                            ui.label("New dir:");
                            ui.text_edit_singleline(&mut self.new_folder);
                            if ui.small_button("+").clicked() {
                                let name = self.new_folder.trim().to_string();
                                if !name.is_empty() {
                                    let target = join_remote(&self.remote_dir, &name);
                                    actions.push(FileUiAction::Mkdir(target));
                                    self.new_folder.clear();
                                }
                            }
                        });
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .id_salt("remote_files_scroll")
                            .max_height(290.0)
                            .show(ui, |ui| {
                                if self.remote_entries.is_empty() {
                                    ui.small("(empty or no --share / File permission on host)");
                                }
                                for entry in &self.remote_entries {
                                    let full_remote = join_remote(&self.remote_dir, &entry.name);
                                    ui.horizontal(|ui| {
                                        if entry.is_dir {
                                            if ui
                                                .small_button(format!("[DIR] {}", entry.name))
                                                .clicked()
                                            {
                                                actions.push(FileUiAction::ListRemote(full_remote));
                                            }
                                        } else {
                                            if ui
                                                .small_button(tl!(loc, "<- Get"))
                                                .on_hover_text("Download the whole file, replacing any local copy")
                                                .clicked()
                                            {
                                                queued_requests.push(QueuedTransfer::Download {
                                                    remote: full_remote.clone(),
                                                    local_dest: self.local_dir.join(&entry.name),
                                                });
                                            }
                                            if ui
                                                .small_button("Resume")
                                                .on_hover_text("Keep the local partial file and fetch only the missing bytes")
                                                .clicked()
                                            {
                                                queued_requests.push(
                                                    QueuedTransfer::ResumeDownload {
                                                        remote: full_remote.clone(),
                                                        local_dest: self
                                                            .local_dir
                                                            .join(&entry.name),
                                                    },
                                                );
                                            }
                                            ui.label(format!(
                                                "{} ({})",
                                                entry.name,
                                                fmt_bytes(entry.size)
                                            ));
                                            if ui.small_button("Del").clicked() {
                                                actions.push(FileUiAction::Delete(full_remote));
                                            }
                                        }
                                    });
                                }
                            });
                    });
                });
                for req in queued_requests {
                    if let Some(act) = self.enqueue_or_start(req) {
                        actions.push(act);
                    }
                }
                let mut cancel_clicked = false;
                if let Some((label, done, total)) = &self.transfer_progress {
                    let frac = if *total > 0 {
                        (*done as f32 / *total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.add(egui::ProgressBar::new(frac).desired_width(580.0).text(
                            if *total > 0 {
                                format!("{label}: {} / {}", fmt_bytes(*done), fmt_bytes(*total))
                            } else {
                                format!("{label}...")
                            },
                        ));
                        if ui.small_button("Cancel").clicked() {
                            cancel_clicked = true;
                        }
                    });
                }
                if cancel_clicked {
                    actions.push(self.cancel_active());
                    if let Some(next) = self.pop_next_transfer() {
                        actions.push(next);
                    }
                }
                if !self.queue.is_empty() {
                    ui.separator();
                    let mut remove_idx: Option<usize> = None;
                    let mut clear_all = false;
                    ui.horizontal(|ui| {
                        ui.strong(format!("Queue ({}):", self.queue.len()));
                        if ui.small_button("Clear").clicked() {
                            clear_all = true;
                        }
                    });
                    for (idx, item) in self.queue.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.small(format!("{}. {}", idx + 1, item.label()));
                            if ui.small_button("x").clicked() {
                                remove_idx = Some(idx);
                            }
                        });
                    }
                    if clear_all {
                        self.queue.clear();
                    } else if let Some(i) = remove_idx {
                        let _ = self.queue.remove(i);
                    }
                }
            });
        actions
    }
}

impl Default for FileManagerUi {
    fn default() -> Self {
        Self::new()
    }
}

fn read_local_dir(dir: &Path) -> Vec<LocalEntry> {
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for item in rd.flatten() {
            let name = item.file_name().to_string_lossy().to_string();
            if let Ok(meta) = item.metadata() {
                out.push(LocalEntry {
                    name,
                    is_dir: meta.is_dir(),
                    size: if meta.is_dir() { 0 } else { meta.len() },
                });
            }
        }
    }
    out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    out
}

pub fn join_remote(dir: &str, name: &str) -> String {
    let d = dir.trim_matches('/');
    let n = name.trim_matches('/');
    if d.is_empty() {
        n.to_string()
    } else if n.is_empty() {
        d.to_string()
    } else {
        format!("{d}/{n}")
    }
}

pub fn parent_remote(dir: &str) -> String {
    let d = dir.trim_matches('/');
    match d.rsplit_once('/') {
        Some((p, _)) => p.to_string(),
        None => String::new(),
    }
}

pub fn fmt_bytes(b: u64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    } else if b >= 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_path_helpers_stay_clean() {
        assert!(join_remote("", "hello.txt") == "hello.txt");
        assert!(join_remote("docs", "a.md") == "docs/a.md");
        assert!(join_remote("/docs/", "/a.md/") == "docs/a.md");
        assert!(parent_remote("docs/sub/a.md") == "docs/sub");
        assert!(parent_remote("docs").is_empty());
        assert!(parent_remote("").is_empty());
    }

    #[test]
    fn formats_byte_sizes() {
        assert!(fmt_bytes(512) == "512 B");
        assert!(fmt_bytes(2048) == "2.0 KB");
        assert!(fmt_bytes(2 * 1024 * 1024) == "2.0 MB");
    }

    #[test]
    fn queue_starts_first_and_buffers_subsequent_transfers() {
        let mut fm = FileManagerUi::new();
        let a = fm.enqueue_or_start(QueuedTransfer::Upload {
            local_src: PathBuf::from("a.bin"),
            remote: "a.bin".to_string(),
        });
        assert!(matches!(a, Some(FileUiAction::Upload { .. })));
        assert!(fm.transfer_progress.is_some());

        let b = fm.enqueue_or_start(QueuedTransfer::Download {
            remote: "b.bin".to_string(),
            local_dest: PathBuf::from("b.bin"),
        });
        assert!(b.is_none());
        assert_eq!(fm.queue.len(), 1);

        let act = fm.cancel_active();
        assert!(matches!(act, FileUiAction::CancelTransfer));
        assert!(fm.transfer_progress.is_none());

        let next = fm.pop_next_transfer();
        assert!(matches!(next, Some(FileUiAction::Download { .. })));
        assert!(fm.queue.is_empty());
    }

    #[test]
    fn partial_remote_offset_detects_resumable_upload() {
        let mut fm = FileManagerUi::new();
        fm.set_remote_listing(
            String::new(),
            vec![
                DirEntry {
                    name: "video.mp4".to_string(),
                    is_dir: false,
                    size: 4096,
                    mtime: 0,
                },
                DirEntry {
                    name: "done.mp4".to_string(),
                    is_dir: false,
                    size: 8192,
                    mtime: 0,
                },
            ],
        );
        assert_eq!(fm.partial_remote_offset("video.mp4", 10_000), Some(4096));
        assert_eq!(fm.partial_remote_offset("done.mp4", 8192), None);
        assert_eq!(fm.partial_remote_offset("missing.mp4", 10_000), None);
    }
}
