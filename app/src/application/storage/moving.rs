//! Làm việc chuyển theo `MovePlan`. Nhật ký `move-journal.json` ghi ý định trước khi đụng vào đĩa; lần
//! lưu config là điểm chốt: chưa lưu thì trả lại hết, đã lưu thì làm nốt. Các bước trả lại và làm nốt
//! nhìn trạng thái thật trên đĩa nên chạy lại bao nhiêu lần cũng được.

use super::{
    is_real_dir, old_base,
    plan::{aside_for, same_path, scan, staging_for, Action, Entry, LinkChange, Machine, MovePlan},
    refuse, remove_empty_dir,
};
use crate::{
    config::{AppConfig, StorageRoots},
    error::{AppError, AppResult, StorageReason},
    infrastructure::disk,
    window_state::write_whole,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};

const JOURNAL: &str = "move-journal.json";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct MoveReport {
    /// Bản cũ còn sót ở ổ cũ (tệp lạ, hoặc tệp đang bị khóa); người dùng tự xóa.
    pub left: Vec<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    /// Config đã mang giá trị này nghĩa là đã chốt.
    to: StorageRoots,
    moves: Vec<RootMove>,
    links: Vec<LinkChange>,
    /// Thư mục cha phải tạo ở chỗ mới, ngoài trước trong sau.
    made: Vec<PathBuf>,
    /// Thư mục cũ sẽ không còn dùng, xóa nếu rỗng.
    emptied: Vec<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RootMove {
    from: PathBuf,
    to: PathBuf,
    to_was_empty_dir: bool,
    /// Chỉ có khi khác ổ đĩa.
    copy: Option<CopyMove>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CopyMove {
    staging: PathBuf,
    aside: PathBuf,
    entries: Vec<Entry>,
}

impl RootMove {
    /// Nơi bản gốc nằm sau khi đã rời `from`.
    fn original(&self) -> &Path {
        self.copy.as_ref().map_or(&self.to, |c| &c.aside)
    }
}

impl Journal {
    fn new(plan: &MovePlan) -> Self {
        let mut journal = Self {
            to: plan.target(),
            moves: Vec::new(),
            links: plan.links.clone(),
            made: Vec::new(),
            emptied: Vec::new(),
        };
        for root in &plan.roots {
            match root.action {
                Action::Move { copy } => {
                    let mut missing: Vec<PathBuf> = root
                        .to
                        .ancestors()
                        .skip(1)
                        .take_while(|p| !p.exists())
                        .map(Path::to_path_buf)
                        .collect();
                    missing.reverse();
                    missing.retain(|p| !journal.made.contains(p));
                    journal.made.extend(missing);
                    journal.moves.push(RootMove {
                        from: root.from.clone(),
                        to: root.to.clone(),
                        to_was_empty_dir: root.to_exists,
                        copy: copy.then(|| CopyMove {
                            staging: staging_for(&root.to),
                            aside: aside_for(&root.from),
                            entries: root.entries.clone(),
                        }),
                    });
                }
                Action::Empty => journal.emptied.push(root.from.clone()),
                Action::Unchanged | Action::Stay | Action::Logs => continue,
            }
        }
        let bases: Vec<PathBuf> = journal
            .moves
            .iter()
            .map(|m| &m.from)
            .chain(&journal.emptied)
            .filter_map(|from| old_base(from))
            .collect();
        journal.emptied.extend(bases);
        journal
    }

    fn load(path: &Path) -> AppResult<Option<Self>> {
        let text = match fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            text => text.at(path)?,
        };
        Ok(Some(
            serde_json::from_str(&text)
                .map_err(io::Error::from)
                .at(path)?,
        ))
    }

    /// Đưa mọi thư mục và junction vào chỗ mới. Bản gốc của thư mục phải chép vẫn còn nguyên bên cạnh.
    fn place(&self, machine: &dyn Machine, progress: &dyn Fn(f32)) -> AppResult<()> {
        for link in self.links.iter().filter(|l| l.after.is_none()) {
            machine.step("unlink").at(&link.path)?;
            remove_link(link, link.before.as_deref()).at(&link.path)?;
        }
        for dir in &self.made {
            machine.step("make folder").at(dir)?;
            fs::create_dir(dir).at(dir)?;
        }
        self.copy_all(machine, progress)?;
        for m in &self.moves {
            if m.to_was_empty_dir {
                machine.step("clear target").at(&m.to)?;
                fs::remove_dir(&m.to).at(&m.to)?;
            }
            let Some(copy) = &m.copy else {
                machine.step("rename").at(&m.from)?;
                rename(&m.from, &m.to).at(&m.from)?;
                continue;
            };
            machine.step("set aside").at(&m.from)?;
            rename(&m.from, &copy.aside).at(&m.from)?;
            // Đổi tên được nghĩa là không ai còn mở tệp nào trong đó, nên từ đây bản gốc đứng yên.
            machine.step("check source").at(&m.from)?;
            if !same_entries(&scan(&copy.aside)?, &copy.entries, true) {
                return Err(refuse(StorageReason::MoveFailed, &m.from));
            }
            machine.step("put in place").at(&m.to)?;
            rename(&copy.staging, &m.to).at(&m.to)?;
        }
        for link in &self.links {
            if let Some(after) = &link.after {
                machine.step("link").at(&link.path)?;
                disk::set_junction(&link.path, after).at(&link.path)?;
            }
        }
        for m in &self.moves {
            if let Some(copy) = &m.copy {
                machine.step("check copy").at(&m.to)?;
                if !same_entries(&scan(&m.to)?, &copy.entries, false) {
                    return Err(refuse(StorageReason::MoveFailed, &m.to));
                }
            }
        }
        Ok(())
    }

    fn copy_all(&self, machine: &dyn Machine, progress: &dyn Fn(f32)) -> AppResult<()> {
        // Mỗi tệp tính thêm một đơn vị để nhiều tệp rỗng vẫn thấy tiến độ.
        let weight = |e: &Entry| e.size + 1;
        let copies = || {
            self.moves
                .iter()
                .filter_map(|m| m.copy.as_ref().map(|c| (m, c)))
        };
        let total: u64 = copies()
            .flat_map(|(_, c)| c.entries.iter())
            .map(weight)
            .sum();
        let mut done = 0;
        for (m, copy) in copies() {
            machine.step("make staging").at(&copy.staging)?;
            fs::create_dir(&copy.staging).at(&copy.staging)?;
            for entry in &copy.entries {
                let (from, to) = (m.from.join(&entry.rel), copy.staging.join(&entry.rel));
                machine.step("copy").at(&from)?;
                if entry.dir {
                    fs::create_dir(&to).at(&to)?;
                    disk::set_attributes(&to, entry.attributes).at(&to)?;
                } else {
                    copy_file(&from, &to).at(&from)?;
                }
                done += weight(entry);
                progress(done as f32 / total as f32);
            }
        }
        Ok(())
    }

    /// Trả lại như trước khi chuyển. Lỗi nghĩa là còn thư mục hay junction chưa về chỗ cũ.
    fn undo(&self, machine: &dyn Machine) -> AppResult<()> {
        let mut result = Ok(());
        let mut keep = |r: AppResult<()>| {
            if result.is_ok() {
                result = r;
            }
        };
        for link in self.links.iter().filter(|l| l.before.is_none()) {
            machine.step("undo link").at(&link.path)?;
            keep(remove_link(link, link.after.as_deref()).at(&link.path));
        }
        for m in self.moves.iter().rev() {
            machine.step("undo move").at(&m.from)?;
            if has_content(&m.from) && has_content(m.original()) {
                // Có người ghi vào chỗ cũ khi bản gốc còn ở chỗ kia: không đoán bên nào đúng, không xóa gì.
                keep(Err(refuse(StorageReason::NotRestored, m.original())));
                continue;
            }
            if !has_content(&m.from) {
                if !is_real_dir(m.original()) {
                    // Không thấy bản gốc (ổ vắng mặt): không xóa gì cả.
                    keep(Err(refuse(StorageReason::NotRestored, &m.from)));
                    continue;
                }
                remove_empty_dir(&m.from);
                if let Err(e) = rename(m.original(), &m.from).at(&m.from) {
                    keep(Err(e));
                    continue;
                }
            }
            // Bản gốc đã về chỗ. Từ đây chỉ dọn thứ Hub vừa tạo, dọn không hết cũng không sao.
            if let Some(copy) = &m.copy {
                machine.step("drop copy").at(&m.to)?;
                if is_real_dir(&copy.staging) {
                    let _ = fs::remove_dir_all(&copy.staging);
                }
                remove_known(&m.to, &copy.entries, false);
            }
            if m.to_was_empty_dir {
                let _ = fs::create_dir(&m.to);
            }
        }
        for link in &self.links {
            if let Some(before) = &link.before {
                if !points_to(&link.path, before) {
                    machine.step("undo link").at(&link.path)?;
                    keep(disk::set_junction(&link.path, before).at(&link.path));
                }
            }
        }
        for dir in self.made.iter().rev() {
            remove_empty_dir(dir);
        }
        result
    }

    /// Việc sau điểm chốt: junction đủ, rồi mới xóa bản cũ. Trả về các bản cũ còn sót.
    fn finish(&self, machine: &dyn Machine) -> AppResult<Vec<PathBuf>> {
        for link in &self.links {
            if let Some(after) = &link.after {
                // Đã tạo trước khi chốt; chỉ khác đi khi có người đụng vào, nên không giữ cả việc dọn lại.
                if !points_to(&link.path, after) {
                    let _ = disk::set_junction(&link.path, after).at(&link.path);
                }
            }
        }
        let mut left = Vec::new();
        for m in &self.moves {
            let Some(copy) = &m.copy else { continue };
            if !is_real_dir(&copy.aside) {
                continue;
            }
            if !has_content(&m.to) {
                // Ổ mới đang vắng: bản cũ là bản duy nhất còn với tới được.
                return Err(refuse(StorageReason::MoveFailed, &m.to));
            }
            machine.step("delete old").at(&copy.aside)?;
            remove_known(&copy.aside, &copy.entries, true);
            if is_real_dir(&copy.aside) {
                left.push(copy.aside.clone());
            }
        }
        machine.step("tidy").at(&self.to.apps)?;
        for dir in &self.emptied {
            remove_empty_dir(dir);
        }
        Ok(left)
    }
}

/// Chuyển theo `plan`. `commit` lưu config mới (`MovePlan::apply`); nó lỗi thì mọi thứ về như cũ.
pub fn execute(
    config_path: &Path,
    plan: &MovePlan,
    machine: &dyn Machine,
    progress: &dyn Fn(f32),
    commit: impl FnOnce() -> AppResult<()>,
) -> AppResult<MoveReport> {
    let file = config_path.with_file_name(JOURNAL);
    let journal = Journal::new(plan);
    let text = serde_json::to_string(&journal).map_err(io::Error::from);
    text.and_then(|text| write_whole(&file, &text)).at(&file)?;

    let moved = journal
        .place(machine, progress)
        .and_then(|()| machine.step("commit").at(config_path))
        .and_then(|()| commit());
    if let Err(error) = moved {
        tracing::warn!(%error, "moving storage folders failed; undoing");
        if let Err(undo) = journal.undo(machine) {
            tracing::error!(%undo, "undoing the move failed");
            return Err(refuse(StorageReason::NotRestored, item_of(&undo)));
        }
        let _ = fs::remove_file(&file);
        return Err(error);
    }
    // Đã chốt: từ đây không còn lỗi nào làm hỏng việc chuyển, cùng lắm là sót bản cũ.
    let left = match journal.finish(machine) {
        Ok(left) => {
            let _ = fs::remove_file(&file);
            left
        }
        Err(error) => {
            tracing::warn!(%error, "cleaning up after the move failed; retrying at next start");
            let asides = journal.moves.iter().filter_map(|m| m.copy.as_ref());
            asides
                .map(|c| c.aside.clone())
                .filter(|p| is_real_dir(p))
                .collect()
        }
    };
    Ok(MoveReport { left })
}

/// Xử lý lần chuyển bị ngắt giữa chừng (mất điện, Hub bị tắt). Gọi lúc khởi động, trước mọi thứ ghi vào
/// thư mục lưu trữ, và trước mỗi lần chuyển mới.
pub fn recover(
    config_path: &Path,
    config: &AppConfig,
    machine: &dyn Machine,
) -> AppResult<MoveReport> {
    let file = config_path.with_file_name(JOURNAL);
    let not_restored = |e| refuse(StorageReason::NotRestored, item_of(&e));
    let Some(journal) = Journal::load(&file).map_err(not_restored)? else {
        return Ok(MoveReport::default());
    };
    let left = if config.storage == journal.to {
        journal.finish(machine).map_err(not_restored)?
    } else {
        journal.undo(machine).map_err(not_restored)?;
        Vec::new()
    };
    let _ = fs::remove_file(&file);
    Ok(MoveReport { left })
}

fn item_of(error: &AppError) -> String {
    match error {
        AppError::Storage(e) => e.item.clone(),
        other => other.to_string(),
    }
}

/// Lỗi đĩa kèm chỗ xảy ra; người dùng thấy chỗ, log có nguyên nhân.
trait At<T> {
    fn at(self, path: &Path) -> AppResult<T>;
}

impl<T> At<T> for io::Result<T> {
    fn at(self, path: &Path) -> AppResult<T> {
        self.map_err(|error| {
            tracing::warn!(%error, path = %path.display(), "storage move step failed");
            refuse(StorageReason::MoveFailed, path)
        })
    }
}

fn has_content(dir: &Path) -> bool {
    is_real_dir(dir) && fs::read_dir(dir).is_ok_and(|mut items| items.next().is_some())
}

fn points_to(path: &Path, target: &Path) -> bool {
    disk::link_target(path).is_some_and(|t| same_path(&t, target))
}

/// Gỡ junction của Hub đang trỏ tới `target`; thứ khác ở chỗ đó thì để yên. Chỉ mất liên kết, đích còn nguyên.
fn remove_link(link: &LinkChange, target: Option<&Path>) -> io::Result<()> {
    match target {
        Some(target) if points_to(&link.path, target) => fs::remove_dir(&link.path),
        _ => Ok(()),
    }
}

/// Trình diệt virus hay lập chỉ mục có thể giữ tệp trong chốc lát.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    for _ in 0..5 {
        if fs::rename(from, to).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    fs::rename(from, to)
}

/// Chép một tệp, đẩy xuống đĩa và so SHA-256 của hai bên. Giữ thuộc tính và giờ sửa.
pub(super) fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    fs::copy(from, to)?;
    let attributes = to.metadata()?.file_attributes();
    // Phải mở để ghi mới đẩy xuống đĩa được.
    disk::clear_read_only(to)?;
    fs::File::options().write(true).open(to)?.sync_all()?;
    disk::set_attributes(to, attributes)?;
    if sha256(from)? != sha256(to)? {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn sha256(path: &Path) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(hash.finalize().into())
}

/// `times`: so cả giờ sửa. Ổ đích có thể là FAT, giờ bị làm tròn, nên bản chép chỉ so tên và cỡ (nội dung
/// đã so SHA-256 lúc chép).
fn same_entries(a: &[Entry], b: &[Entry], times: bool) -> bool {
    let key = |e: &Entry| (e.rel.clone(), e.dir, e.size, times.then_some(e.modified));
    a.iter().map(key).eq(b.iter().map(key))
}

/// Xóa trong `root` đúng những thứ có trong `entries` và chưa bị sửa, rồi các thư mục đã rỗng. Không bao
/// giờ đi qua liên kết, kể cả khi chính `root` là liên kết.
fn remove_known(root: &Path, entries: &[Entry], times: bool) {
    let known: HashMap<&Path, &Entry> = entries.iter().map(|e| (e.rel.as_path(), e)).collect();
    if is_real_dir(root) {
        remove_known_in(root, Path::new(""), &known, times);
    }
}

fn remove_known_in(dir: &Path, rel: &Path, known: &HashMap<&Path, &Entry>, times: bool) {
    let Ok(items) = fs::read_dir(dir) else { return };
    for item in items.flatten() {
        let (path, rel) = (item.path(), rel.join(item.file_name()));
        let (Some(entry), Ok(meta)) = (known.get(rel.as_path()), path.symlink_metadata()) else {
            continue;
        };
        if meta.is_symlink() || meta.is_dir() != entry.dir {
            continue;
        }
        if entry.dir {
            remove_known_in(&path, &rel, known, times);
        } else if meta.len() == entry.size && (!times || meta.last_write_time() == entry.modified) {
            let _ = disk::clear_read_only(&path);
            let _ = fs::remove_file(&path);
        }
    }
    let _ = disk::clear_read_only(dir);
    let _ = fs::remove_dir(dir);
}
