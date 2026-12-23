//! Xem trước một lần chuyển: việc sẽ làm với từng thư mục, hoặc lý do từ chối. Không đổi gì trên đĩa,
//! trừ một thư mục thử quyền ghi được xóa ngay.

use super::{is_log_file, refuse, APPS, BASE, FOLDERS, LOGS};
use crate::{
    application::portal::nsis_can_use,
    config::{AppConfig, AppsLink, StorageRoots},
    domain::ids::new_id,
    error::{AppResult, StorageReason},
    infrastructure::disk::{self, Volume},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs, io,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

/// Giới hạn đường dẫn của NSIS và của nhiều app Windows (MAX_PATH, trừ NUL).
const MAX_PATH: usize = 259;
/// Chỗ chừa cho tệp mà app và bộ cài sẽ ghi vào thư mục mới.
const ROOM_FOR_FILES: usize = 100;
/// Bản chép dở nằm cạnh đích với đuôi này.
const STAGING: &str = "psh-new";
/// Bản cũ ở ổ khác, chờ xóa sau khi bản mới đã được dùng.
const ASIDE: &str = "psh-moving";
/// Dư ra ngoài dung lượng cần chép, để không làm đầy ổ đích.
const SPARE_BYTES: u64 = 100 * 1024 * 1024;

/// Máy đang chạy; test thay ổ đĩa, tiến trình, và dừng giữa chừng.
pub trait Machine: Send + Sync {
    /// Lỗi khi không có ổ đĩa đó.
    fn volume(&self, path: &Path) -> io::Result<Volume>;
    fn running_programs(&self) -> Vec<PathBuf>;
    /// Gọi trước mỗi bước đổi đĩa; bản thật không làm gì.
    fn step(&self, _name: &str) -> io::Result<()> {
        Ok(())
    }
}

pub struct ThisPc;

impl Machine for ThisPc {
    fn volume(&self, path: &Path) -> io::Result<Volume> {
        disk::volume_of(path)
    }
    fn running_programs(&self) -> Vec<PathBuf> {
        disk::running_programs()
    }
}

/// Những chỗ không được chuyển đi hay chuyển vào.
pub struct Places {
    /// Thư mục người dùng (hồ sơ, Documents, ...): không đụng chính nó hay thư mục cha của nó,
    /// thư mục con thì được.
    pub user: Vec<PathBuf>,
    /// Khóa phát hành, cấu hình và tệp chạy của Hub, Windows: không đụng cả bên trong.
    pub off_limits: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Unchanged,
    /// Chỉ đổi cài đặt, tệp ở nguyên chỗ cũ: thư mục cũ dùng chung với thứ khác, hoặc ổ của nó đang vắng.
    Stay,
    /// Không có gì để chuyển.
    Empty,
    /// Tệp nhật ký đang mở nên chuyển ở lần mở Hub sau.
    Logs,
    Move {
        /// Khác ổ đĩa: phải chép.
        copy: bool,
    },
}

#[derive(Debug, Clone)]
pub(super) struct RootPlan {
    pub from: PathBuf,
    pub to: PathBuf,
    pub action: Action,
    pub entries: Vec<Entry>,
}

impl RootPlan {
    fn bytes(&self) -> u64 {
        self.entries.iter().map(|e| e.size).sum()
    }
}

/// Phần của `MovePlan` cho người dùng xem.
#[derive(Debug, Clone)]
pub struct MovePreview {
    /// Cùng thứ tự với `StorageRoots::paths`.
    pub roots: Vec<RootPreview>,
    /// Chỗ trống ở ổ đích.
    pub free: u64,
    /// Sẽ có liên kết ở chỗ cũ của thư mục Ứng dụng.
    pub leaves_link: bool,
    /// Nhật ký chỉ dùng chỗ mới từ lần mở Hub sau.
    pub needs_restart: bool,
}

#[derive(Debug, Clone)]
pub struct RootPreview {
    pub from: PathBuf,
    pub to: PathBuf,
    pub action: Action,
    pub files: usize,
    pub bytes: u64,
}

/// Một thứ trong thư mục được chuyển, theo đường dẫn tương đối.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(super) struct Entry {
    pub rel: PathBuf,
    pub dir: bool,
    pub size: u64,
    pub modified: u64,
    pub attributes: u32,
}

/// Junction ở `path` trước và sau khi chuyển; `None`: không có.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct LinkChange {
    pub path: PathBuf,
    pub before: Option<PathBuf>,
    pub after: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct MovePlan {
    /// Cùng thứ tự với `StorageRoots::paths`.
    pub(super) roots: Vec<RootPlan>,
    free: u64,
    pub(super) links: Vec<LinkChange>,
}

impl MovePlan {
    pub fn preview(&self) -> MovePreview {
        let root = |r: &RootPlan| RootPreview {
            from: r.from.clone(),
            to: r.to.clone(),
            action: r.action,
            files: r.entries.iter().filter(|e| !e.dir).count(),
            bytes: r.bytes(),
        };
        MovePreview {
            roots: self.roots.iter().map(root).collect(),
            free: self.free,
            leaves_link: self.links.iter().any(|l| l.after.is_some()),
            needs_restart: self.roots[LOGS].action != Action::Unchanged,
        }
    }

    pub(super) fn source(&self) -> StorageRoots {
        StorageRoots::from_paths(std::array::from_fn(|i| self.roots[i].from.clone()))
    }

    pub(super) fn target(&self) -> StorageRoots {
        StorageRoots::from_paths(std::array::from_fn(|i| self.roots[i].to.clone()))
    }

    /// Ghi kết quả vào config; người gọi lưu config một lần là xong cả việc chuyển.
    pub fn apply(&self, config: &mut AppConfig) {
        config.storage = self.target();
        let moved = &mut config.moved;
        moved.apps_links.retain(|link| {
            !same_path(&link.path, &config.storage.apps)
                && !self.links.iter().any(|c| same_path(&c.path, &link.path))
        });
        moved.apps_links.extend(self.links.iter().filter_map(|c| {
            Some(AppsLink {
                path: c.path.clone(),
                target: c.after.clone()?,
            })
        }));
        let logs = &self.roots[LOGS];
        if logs.action == Action::Logs {
            moved.old_logs.push(logs.from.clone());
        }
        moved.old_logs.retain(|old| !same_path(old, &logs.to));
    }
}

/// Đường dẫn mới khi người dùng chọn `picked` cho mục `root`, hoặc cho cả sáu mục (`None`).
/// Chọn đúng thư mục đã mang tên cần có thì dùng luôn, không lồng thêm một tầng.
pub fn targets(current: &StorageRoots, root: Option<usize>, picked: &Path) -> StorageRoots {
    let named = |name: &str| {
        if picked
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
        {
            picked.to_path_buf()
        } else {
            picked.join(name)
        }
    };
    let mut paths = current.paths().map(PathBuf::clone);
    match root {
        Some(i) => paths[i] = named(FOLDERS[i]),
        None => paths = FOLDERS.map(|folder| named(BASE).join(folder)),
    }
    StorageRoots::from_paths(paths)
}

pub fn plan(
    config: &AppConfig,
    to: &StorageRoots,
    places: &Places,
    machine: &dyn Machine,
) -> AppResult<MovePlan> {
    let from = config.storage.paths().map(PathBuf::clone);
    let mut to = to.paths().map(PathBuf::clone);
    for (from, to) in from.iter().zip(&mut to) {
        if !same_path(from, to) {
            if !nsis_can_use(to) {
                return Err(refuse(StorageReason::BadPath, to));
            }
            *to = std::path::absolute(&*to)?;
        }
    }
    let from_real = from.each_ref().map(|p| location(p));
    let to_real = to.each_ref().map(|p| location(p));
    let changed: Vec<usize> = (0..6).filter(|&i| from_real[i] != to_real[i]).collect();
    let Some(&first) = changed.first() else {
        return Err(refuse(StorageReason::Unchanged, &to[APPS]));
    };
    let user: Vec<PathBuf> = places.user.iter().map(|p| real_path(p)).collect();
    let off_limits: Vec<PathBuf> = places.off_limits.iter().map(|p| real_path(p)).collect();
    let guarded = |path: &Path| {
        path.parent().is_none()
            || user.iter().any(|u| u.starts_with(path))
            || off_limits.iter().any(|o| overlaps(o, path))
    };

    let mut roots = Vec::new();
    for i in 0..6 {
        let shared = || (0..6).any(|j| j != i && from_real[j].starts_with(&from_real[i]));
        let mut root = RootPlan {
            from: from[i].clone(),
            to: from[i].clone(),
            action: Action::Unchanged,
            entries: Vec::new(),
        };
        if changed.contains(&i) {
            root.to = to[i].clone();
            if guarded(&from_real[i]) || shared() || machine.volume(&root.from).is_err() {
                root.action = Action::Stay;
            } else {
                (root.action, root.entries) = contents(i, &root, machine)?;
            }
        }
        roots.push(root);
    }

    let links = link_changes(config, &roots[APPS])?;
    for &i in &changed {
        if !machine.volume(&to[i]).is_ok_and(|v| v.fixed) {
            return Err(refuse(StorageReason::BadDrive, &to[i]));
        }
        if guarded(&to_real[i]) {
            return Err(refuse(StorageReason::Protected, &to[i]));
        }
        check_free(i, &to[i], &links)?;
        for j in 0..6 {
            // Lồng nhau sau khi chuyển, hoặc đích nằm trong (hay chứa) một thư mục đang được chuyển đi.
            let nested = j != i && overlaps(&to_real[i], &to_real[j]);
            let leaving = !matches!(roots[j].action, Action::Unchanged | Action::Stay);
            if nested || (leaving && overlaps(&to_real[i], &from_real[j])) {
                return Err(refuse(StorageReason::Overlap, &to[i]));
            }
        }
        check_lengths(&roots[i])?;
    }
    check_running(&roots, &from_real, machine)?;
    check_space(&roots, machine)?;
    for &i in &changed {
        check_writable(&to[i])?;
    }
    Ok(MovePlan {
        free: machine.volume(&to[first])?.free,
        roots,
        links,
    })
}

/// Việc cần làm với một thư mục nguồn bình thường, và những gì trong đó.
fn contents(i: usize, root: &RootPlan, machine: &dyn Machine) -> AppResult<(Action, Vec<Entry>)> {
    if disk::link_target(&root.from).is_some() {
        return Err(refuse(StorageReason::LinkInside, &root.from));
    }
    if !root.from.exists() {
        return Ok((Action::Empty, Vec::new()));
    }
    if i == LOGS {
        return Ok((Action::Logs, Vec::new()));
    }
    let entries = scan(&root.from)?;
    if entries.is_empty() {
        return Ok((Action::Empty, entries));
    }
    let same = machine
        .volume(&root.from)
        .ok()
        .zip(machine.volume(&root.to).ok())
        .is_some_and(|(from, to)| from.id == to.id);
    Ok((Action::Move { copy: !same }, entries))
}

/// Mọi thứ trong `root`, thư mục đứng trước những gì nằm trong nó. Gặp liên kết thì từ chối: đi theo nó
/// là chép hay xóa nhầm thứ ở nơi khác.
pub(super) fn scan(root: &Path) -> AppResult<Vec<Entry>> {
    let unreadable = |path: &Path, error: io::Error| {
        tracing::warn!(%error, "cannot read a storage folder");
        refuse(StorageReason::MoveFailed, path)
    };
    let mut entries = Vec::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        let path = root.join(&folder);
        for item in fs::read_dir(&path).map_err(|e| unreadable(&path, e))? {
            let item = item.map_err(|e| unreadable(&path, e))?;
            let path = item.path();
            // Không dùng số liệu của read_dir: cỡ trong đó có thể cũ khi tệp vừa được ghi.
            let meta = path.symlink_metadata().map_err(|e| unreadable(&path, e))?;
            if meta.is_symlink() {
                return Err(refuse(StorageReason::LinkInside, &path));
            }
            if disk::is_in_the_cloud(meta.file_attributes()) {
                return Err(refuse(StorageReason::CloudFile, &path));
            }
            let rel = folder.join(item.file_name());
            if meta.is_dir() {
                folders.push(rel.clone());
            }
            entries.push(Entry {
                rel,
                dir: meta.is_dir(),
                size: if meta.is_dir() { 0 } else { meta.len() },
                modified: if meta.is_dir() {
                    0
                } else {
                    meta.last_write_time()
                },
                attributes: meta.file_attributes(),
            });
        }
    }
    entries.sort();
    Ok(entries)
}

/// Junction của Hub cần đổi khi chuyển thư mục Ứng dụng: các junction đang có trỏ thẳng tới chỗ mới
/// (không nối chuỗi), chỗ vừa rời đi có thêm một cái, và chỗ chuyển tới thì phải gỡ.
fn link_changes(config: &AppConfig, apps: &RootPlan) -> AppResult<Vec<LinkChange>> {
    let moving = matches!(apps.action, Action::Move { .. });
    let mut changes = Vec::new();
    for link in &config.moved.apps_links {
        // Người dùng đã xóa hoặc thay nó: không còn là của Hub.
        let Some(target) = disk::link_target(&link.path) else {
            continue;
        };
        if !same_path(&target, &link.target) {
            continue;
        }
        let here = same_path(&link.path, &apps.to);
        let follows = same_path(&link.target, &apps.from);
        if here && (!follows || !(moving || apps.action == Action::Empty)) {
            // Gỡ nó thì app đang nằm ở đích của nó hỏng.
            return Err(refuse(StorageReason::Overlap, &apps.to));
        }
        if follows && (moving || apps.action == Action::Empty) {
            changes.push(LinkChange {
                path: link.path.clone(),
                before: Some(link.target.clone()),
                after: (moving && !here).then(|| apps.to.clone()),
            });
        }
    }
    if moving {
        changes.push(LinkChange {
            path: apps.from.clone(),
            before: None,
            after: Some(apps.to.clone()),
        });
    }
    Ok(changes)
}

/// Chỗ đích chưa có gì, hoặc là thư mục rỗng, hoặc là junction của chính Hub sẽ được gỡ.
fn check_free(i: usize, to: &Path, links: &[LinkChange]) -> AppResult<()> {
    let own_link = i == APPS
        && links
            .iter()
            .any(|l| l.after.is_none() && same_path(&l.path, to));
    if own_link {
        return Ok(());
    }
    if disk::link_target(to).is_some() {
        return Err(refuse(StorageReason::LinkInside, to));
    }
    let Ok(meta) = to.symlink_metadata() else {
        return Ok(());
    };
    // Nhật ký chuyển từng tệp và không ghi đè, nên chuyển về nơi còn nhật ký cũ là an toàn.
    let harmless = |item: io::Result<fs::DirEntry>| {
        i == LOGS && item.is_ok_and(|item| is_log_file(&item.file_name()))
    };
    if !meta.is_dir() || !fs::read_dir(to).is_ok_and(|mut items| items.all(harmless)) {
        return Err(refuse(StorageReason::NotEmpty, to));
    }
    Ok(())
}

fn check_lengths(root: &RootPlan) -> AppResult<()> {
    let length = |path: &Path| path.as_os_str().encode_wide().count();
    if length(&root.to) + ROOM_FOR_FILES > MAX_PATH {
        return Err(refuse(StorageReason::TooLong, &root.to));
    }
    match root
        .entries
        .iter()
        .map(|e| root.to.join(&e.rel))
        .find(|path| length(path) > MAX_PATH)
    {
        Some(path) => Err(refuse(StorageReason::TooLong, path)),
        None => Ok(()),
    }
}

fn check_running(roots: &[RootPlan], real: &[PathBuf], machine: &dyn Machine) -> AppResult<()> {
    let moving: Vec<&PathBuf> = roots
        .iter()
        .zip(real)
        .filter(|(root, _)| matches!(root.action, Action::Move { .. }))
        .map(|(_, real)| real)
        .collect();
    if moving.is_empty() {
        return Ok(());
    }
    // `real_path` đi qua junction, nên app mở từ đường dẫn cũ cũng bị thấy.
    let inside = |program: &PathBuf| {
        let program = real_path(program);
        moving.iter().any(|dir| program.starts_with(dir))
    };
    match machine.running_programs().into_iter().find(inside) {
        Some(program) => Err(refuse(
            StorageReason::AppRunning,
            program.file_name().unwrap_or(program.as_os_str()),
        )),
        None => Ok(()),
    }
}

fn check_space(roots: &[RootPlan], machine: &dyn Machine) -> AppResult<()> {
    let mut needed: HashMap<String, u64> = HashMap::new();
    for root in roots {
        if root.action == (Action::Move { copy: true }) {
            let volume = machine.volume(&root.to)?;
            let total = needed.entry(volume.id).or_default();
            *total += root.bytes();
            if total.saturating_add(*total / 20 + SPARE_BYTES) > volume.free {
                return Err(refuse(StorageReason::NoSpace, &root.to));
            }
        }
    }
    Ok(())
}

/// Thử tạo thư mục ở nơi sẽ chứa `to`; Windows không có cách hỏi quyền nào đúng hơn làm thử.
fn check_writable(to: &Path) -> AppResult<()> {
    let probe = to
        .ancestors()
        .skip(1)
        .find(|p| p.exists())
        .map(|p| p.join(new_id()));
    let written =
        probe.is_some_and(|p| fs::create_dir(&p).and_then(|()| fs::remove_dir(&p)).is_ok());
    if !written {
        return Err(refuse(StorageReason::NotWritable, to));
    }
    Ok(())
}

/// Tên chưa ai dùng cho bản chép dở, cạnh `to`.
pub(super) fn staging_for(to: &Path) -> PathBuf {
    free_sibling(to, STAGING)
}

/// Tên chưa ai dùng cho bản cũ chờ xóa, cạnh `from`.
pub(super) fn aside_for(from: &Path) -> PathBuf {
    free_sibling(from, ASIDE)
}

fn free_sibling(path: &Path, suffix: &str) -> PathBuf {
    let named = |n: u32| {
        let mut name = path.as_os_str().to_owned();
        name.push(format!(".{suffix}"));
        if n > 1 {
            name.push(format!("-{n}"));
        }
        PathBuf::from(name)
    };
    (1..)
        .map(named)
        .find(|p| p.symlink_metadata().is_err())
        .expect("số tên là vô hạn")
}

fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    lower(a) == lower(b)
}

fn lower(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase())
}

/// Đường dẫn để so sánh: phần đang có trên đĩa thì đi qua mọi liên kết và tên ngắn 8.3, phần chưa có thì
/// giữ nguyên; chữ thường.
fn real_path(path: &Path) -> PathBuf {
    let found = path
        .ancestors()
        .find_map(|p| Some((p.canonicalize().ok()?, path.strip_prefix(p).ok()?)));
    match found {
        // `join` với phần rỗng sẽ thêm dấu `\` ở cuối.
        Some((real, rest)) if rest.as_os_str().is_empty() => lower(&real),
        Some((real, rest)) => lower(&real.join(rest)),
        None => lower(path),
    }
}

/// Như `real_path`, nhưng nếu chính `path` là liên kết thì tính chỗ nó nằm, không tính chỗ nó trỏ tới.
fn location(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if disk::link_target(path).is_some() => {
            lower(&real_path(parent).join(name))
        }
        _ => real_path(path),
    }
}
