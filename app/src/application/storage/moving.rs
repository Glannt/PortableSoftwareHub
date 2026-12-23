//! Làm việc chuyển theo `MovePlan`. Nhật ký `move-journal.json` ghi ý định trước khi đụng vào đĩa; lần
//! lưu config là điểm chốt: chưa lưu thì trả lại hết, đã lưu thì làm nốt (mới có thư mục ở chỗ mới, mới có
//! junction). Các bước trả lại và làm nốt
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
    ffi::OsStr,
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Duration,
};

const JOURNAL: &str = "move-journal.json";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct MoveReport {
    /// Thư mục cũ còn tệp mà Hub không xóa (tệp lạ, tệp mới, hoặc đang bị khóa); người dùng tự xem.
    pub left: Vec<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    /// Config đang mang giá trị này: chưa chốt.
    from: StorageRoots,
    /// Config đã mang giá trị này: đã chốt.
    to: StorageRoots,
    moves: Vec<RootMove>,
    links: Vec<LinkChange>,
    /// Thư mục cha phải tạo ở chỗ mới, ngoài trước trong sau.
    made: Vec<PathBuf>,
    /// Thư mục cũ sẽ không còn dùng, xóa nếu rỗng.
    emptied: Vec<PathBuf>,
    /// Bản chép của những lần đã trả lại, chưa dọn được vì ổ của chúng vắng mặt.
    drops: Vec<RootMove>,
    drop_dirs: Vec<PathBuf>,
    /// Không còn gì để trả lại hay làm nốt, chỉ còn `drops`.
    closed: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct RootMove {
    from: PathBuf,
    to: PathBuf,
    /// Nằm cạnh `to`. Trước điểm chốt thư mục mới chỉ ở đây, không app nào biết chỗ này nên không thể có
    /// dữ liệu mới hơn bản gốc.
    staging: PathBuf,
    /// Chỉ có khi khác ổ đĩa.
    copy: Option<CopyMove>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CopyMove {
    aside: PathBuf,
    entries: Vec<Entry>,
}

impl RootMove {
    /// Nơi bản gốc nằm sau khi đã rời `from`.
    fn original(&self) -> &Path {
        self.copy.as_ref().map_or(&self.staging, |c| &c.aside)
    }
}

impl Journal {
    fn new(plan: &MovePlan) -> Self {
        let mut journal = Self {
            from: plan.source(),
            to: plan.target(),
            moves: Vec::new(),
            links: plan.links.clone(),
            made: Vec::new(),
            emptied: Vec::new(),
            drops: Vec::new(),
            drop_dirs: Vec::new(),
            closed: false,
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
                        staging: staging_for(&root.to),
                        copy: copy.then(|| CopyMove {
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

    fn load(path: &Path) -> io::Result<Option<Self>> {
        match fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            text => Ok(Some(serde_json::from_str(&text?)?)),
        }
    }

    fn save(&self, path: &Path) -> AppResult<()> {
        let text = serde_json::to_string(self).map_err(io::Error::from);
        text.and_then(|text| write_whole(path, &text)).at(path)
    }

    /// Đưa mọi thư mục tới ngay cạnh chỗ mới. Chưa đụng vào chỗ mới hay junction nào: hai thứ đó là
    /// đường app đi vào, chỉ đổi sau điểm chốt.
    fn stage(&self, machine: &dyn Machine, progress: &dyn Fn(f32)) -> AppResult<()> {
        for dir in &self.made {
            machine.step("make folder").at(dir)?;
            fs::create_dir(dir).at(dir)?;
        }
        self.copy_all(machine, progress)?;
        for m in &self.moves {
            machine.step("set aside").at(&m.from)?;
            rename(&m.from, m.original()).at(&m.from)?;
            let Some(copy) = &m.copy else { continue };
            // Đổi tên được nghĩa là không ai còn mở tệp nào trong đó, nên từ đây bản gốc đứng yên.
            machine.step("check source").at(&m.from)?;
            if !same_entries(&scan(&copy.aside)?, &copy.entries, true) {
                return Err(refuse(StorageReason::MoveFailed, &m.from));
            }
            machine.step("check copy").at(&m.staging)?;
            if !same_entries(&scan(&m.staging)?, &copy.entries, false) {
                return Err(refuse(StorageReason::MoveFailed, &m.staging));
            }
        }
        for m in &self.moves {
            let own_link = self.links.iter().any(|l| {
                l.after.is_none()
                    && same_path(&l.path, &m.to)
                    && l.before.as_ref().is_some_and(|b| points_to(&l.path, b))
            });
            let empty = is_real_dir(&m.to) && !has_content(&m.to);
            if !own_link && !empty && m.to.symlink_metadata().is_ok() {
                return Err(refuse(StorageReason::NotEmpty, &m.to));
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
            machine.step("make staging").at(&m.staging)?;
            fs::create_dir(&m.staging).at(&m.staging)?;
            copy_dir_streams(&m.from, &m.staging).at(&m.from)?;
            for entry in &copy.entries {
                let (from, to) = (m.from.join(&entry.rel), m.staging.join(&entry.rel));
                machine.step("copy").at(&from)?;
                if entry.dir {
                    fs::create_dir(&to).at(&to)?;
                    copy_dir_streams(&from, &to).at(&from)?;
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

    /// Trả lại như trước khi chuyển. Lỗi nghĩa là còn thư mục chưa về chỗ cũ; bản chép dở được giữ cho tới khi
    /// mọi bản gốc đã về.
    fn undo(&mut self, machine: &dyn Machine) -> AppResult<()> {
        let mut result = Ok(());
        for m in self.moves.iter().rev() {
            result = result.and(self.put_back(m, machine));
        }
        result?;
        self.drops
            .extend(self.moves.drain(..).filter(|m| m.copy.is_some()));
        self.drop_dirs.append(&mut self.made);
        Ok(())
    }

    /// Dọn bản chép dở, rồi bỏ nhật ký. Ổ của bản chép vắng mặt thì nhật ký chờ nó, không cản việc gì.
    fn close(mut self, file: &Path, machine: &dyn Machine) -> AppResult<()> {
        let mut waiting = Vec::new();
        for m in std::mem::take(&mut self.drops) {
            if machine.volume(&m.staging).is_err() {
                waiting.push(m);
            } else if let Some(copy) = &m.copy {
                machine.step("drop copy").at(&m.staging)?;
                remove_known(&m.staging, &copy.entries, false);
            }
        }
        for dir in self.drop_dirs.iter().rev() {
            remove_empty_dir(dir);
        }
        if waiting.is_empty() {
            let _ = fs::remove_file(file);
            return Ok(());
        }
        self.drops = waiting;
        self.closed = true;
        self.save(file)
    }

    fn put_back(&self, m: &RootMove, machine: &dyn Machine) -> AppResult<()> {
        machine.step("undo move").at(&m.from)?;
        if is_real_dir(m.original()) {
            put(m.original(), &m.from)
        } else if is_real_dir(&m.from) {
            Ok(())
        } else {
            // Không thấy bản gốc: bản chép có thể là bản duy nhất, người gọi phải giữ nó.
            Err(refuse(StorageReason::NotRestored, &m.from))
        }
    }

    /// Bản mới nào không `reachable` (ổ mới vắng) thì bản cũ là bản duy nhất còn với tới được: nêu tên hết.
    fn check_new_copies(&self, reachable: impl Fn(&RootMove) -> bool) -> AppResult<()> {
        let keep: Vec<String> = self
            .moves
            .iter()
            .filter(|m| !reachable(m))
            .filter_map(|m| m.copy.as_ref())
            .filter(|c| is_real_dir(&c.aside))
            .map(|c| c.aside.display().to_string())
            .collect();
        if keep.is_empty() {
            return Ok(());
        }
        Err(refuse(StorageReason::KeepOld, keep.join("\n")))
    }

    /// Việc sau điểm chốt: đưa thư mục vào chỗ mới, junction đủ, rồi mới xóa bản cũ. Trả về các thư mục
    /// cũ còn tệp mà Hub không xóa.
    fn finish(&self, machine: &dyn Machine) -> AppResult<Vec<PathBuf>> {
        for link in self.links.iter().filter(|l| l.after.is_none()) {
            if link
                .before
                .as_ref()
                .is_some_and(|b| points_to(&link.path, b))
            {
                machine.step("unlink").at(&link.path)?;
                // Chỉ mất liên kết, đích còn nguyên.
                fs::remove_dir(&link.path).at(&link.path)?;
            }
        }
        let mut placed = Ok(());
        for m in &self.moves {
            if is_real_dir(&m.staging) {
                machine.step("put in place").at(&m.to)?;
                placed = placed.and(put(&m.staging, &m.to));
            }
        }
        for link in &self.links {
            if let Some(after) = &link.after {
                machine.step("link").at(&link.path)?;
                placed = placed.and(lead(link, after));
            }
        }
        self.check_new_copies(|m| has_content(&m.to) || points_to(&m.to, &m.staging))?;
        for m in &self.moves {
            if machine.volume(&m.to).is_err() {
                placed = placed.and(Err(refuse(StorageReason::NotRestored, &m.to)));
            }
        }
        placed?;

        let mut left = Vec::new();
        for m in &self.moves {
            if let Some(copy) = m.copy.as_ref().filter(|c| is_real_dir(&c.aside)) {
                machine.step("delete old").at(&copy.aside)?;
                self.check_new_copies(|m| machine.volume(&m.to).is_ok())?;
                if is_complete(&m.to, &copy.entries) {
                    remove_known(&copy.aside, &copy.entries, true);
                }
                if is_real_dir(&copy.aside) {
                    left.push(copy.aside.clone());
                }
            }
            // Có thứ vừa ghi vào chỗ cũ trong lúc chuyển.
            remove_empty_dir(&m.from);
            if is_real_dir(&m.from) {
                left.push(m.from.clone());
            }
        }
        machine.step("tidy").at(&self.to.apps)?;
        for dir in &self.emptied {
            remove_empty_dir(dir);
        }
        Ok(left)
    }
}

/// Đưa thư mục `src` về đúng chỗ `dest`. Không đổi tên được (có tệp đang mở) thì để junction ở `dest`,
/// để app vẫn chạy theo đường đó; lần sau gỡ junction rồi đổi tên lại.
fn put(src: &Path, dest: &Path) -> AppResult<()> {
    if points_to(dest, src) {
        fs::remove_dir(dest).at(dest)?;
    }
    remove_empty_dir(dest);
    if dest.symlink_metadata().is_ok() {
        // Có người ghi vào đây khi thư mục còn ở chỗ kia: không đoán bên nào đúng, không xóa gì.
        return Err(refuse(StorageReason::Conflict, dest));
    }
    rename(src, dest).at(src).inspect_err(|_| {
        let _ = disk::set_junction(dest, src).at(dest);
    })
}

/// Cho junction trỏ tới `after`. Junction người dùng đã trỏ đi nơi khác thì để yên.
fn lead(link: &LinkChange, after: &Path) -> AppResult<()> {
    match disk::link_target(&link.path) {
        Some(now) if link.before.as_ref().is_none_or(|b| !same_path(&now, b)) => Ok(()),
        None if has_content(&link.path) => Err(refuse(StorageReason::Conflict, &link.path)),
        _ => disk::set_junction(&link.path, after).at(&link.path),
    }
}

/// Chuyển theo `plan`. `commit` lưu config mới (`MovePlan::apply`); nó lỗi thì mọi thứ về như cũ.
/// Lỗi `KeepOld`, `Conflict` hay `NotRestored` nghĩa là chưa xong hẳn: nhật ký còn đó và `recover` làm tiếp.
pub fn execute(
    config_path: &Path,
    plan: &MovePlan,
    machine: &dyn Machine,
    progress: &dyn Fn(f32),
    commit: impl FnOnce() -> AppResult<()>,
) -> AppResult<MoveReport> {
    let file = config_path.with_file_name(JOURNAL);
    let mut journal = Journal::new(plan);
    match Journal::load(&file) {
        Ok(None) => {}
        Ok(Some(old)) if old.closed => {
            journal.drops = old.drops;
            journal.drop_dirs = old.drop_dirs;
        }
        // Người gọi phải `recover` trước; không bao giờ ghi đè nhật ký còn việc.
        _ => return Err(refuse(StorageReason::NotRestored, &file)),
    }
    journal.save(&file)?;

    let moved = journal
        .stage(machine, progress)
        .and_then(|()| machine.step("commit").at(config_path))
        .and_then(|()| commit());
    if let Err(error) = moved {
        tracing::warn!(%error, "moving storage folders failed; undoing");
        settle_undo(journal, &file, machine)?;
        return Err(error);
    }
    settle_finish(journal, &file, machine)
}

/// Xử lý lần chuyển chưa xong (mất điện, Hub bị tắt, tệp đang mở). Gọi lúc khởi động, trước mọi thứ ghi
/// vào thư mục lưu trữ, và trước mỗi lần chuyển hay cài app.
pub fn recover(
    config_path: &Path,
    config: &AppConfig,
    machine: &dyn Machine,
) -> AppResult<MoveReport> {
    let file = config_path.with_file_name(JOURNAL);
    let journal = match Journal::load(&file) {
        Ok(None) => return Ok(MoveReport::default()),
        Ok(Some(j)) if j.closed || [&j.from, &j.to].contains(&&config.storage) => j,
        // Tệp hỏng, hoặc của một cấu hình khác: không đoán.
        other => {
            tracing::error!(error = ?other.err(), "the storage move journal is not usable");
            let mut item = waiting_beside(&config.storage);
            item.push(file.display().to_string());
            return Err(refuse(StorageReason::BadJournal, item.join("\n")));
        }
    };
    if journal.closed {
        journal.close(&file, machine).map_err(unsettled)?;
        Ok(MoveReport::default())
    } else if config.storage == journal.to {
        settle_finish(journal, &file, machine)
    } else {
        settle_undo(journal, &file, machine)?;
        Ok(MoveReport::default())
    }
}

/// Các thư mục chuyển dở nằm cạnh thư mục lưu trữ đang dùng.
fn waiting_beside(roots: &StorageRoots) -> Vec<String> {
    let mut found = Vec::new();
    for root in roots.paths() {
        let (Some(parent), Some(name)) = (root.parent(), root.file_name()) else {
            continue;
        };
        let prefix = format!("{}.psh-", name.to_string_lossy()).to_lowercase();
        for item in fs::read_dir(parent).into_iter().flatten().flatten() {
            let name = item.file_name().to_string_lossy().to_lowercase();
            if name.starts_with(&prefix) && is_real_dir(&item.path()) {
                found.push(item.path().display().to_string());
            }
        }
    }
    found
}

fn settle_undo(mut journal: Journal, file: &Path, machine: &dyn Machine) -> AppResult<()> {
    let undone = journal.undo(machine);
    undone
        .and_then(|()| journal.close(file, machine))
        .map_err(unsettled)
}

fn settle_finish(journal: Journal, file: &Path, machine: &dyn Machine) -> AppResult<MoveReport> {
    let left = journal.finish(machine).map_err(unsettled)?;
    journal.close(file, machine).map_err(unsettled)?;
    Ok(MoveReport { left })
}

/// Lỗi khi dọn: việc chuyển còn dở, khác với `MoveFailed` là đã về như cũ.
fn unsettled(error: AppError) -> AppError {
    tracing::error!(%error, "a storage move is not settled");
    match error {
        AppError::Storage(e)
            if matches!(e.reason, StorageReason::Conflict | StorageReason::KeepOld) =>
        {
            e.into()
        }
        AppError::Storage(e) => refuse(StorageReason::NotRestored, e.item),
        other => refuse(StorageReason::NotRestored, other.to_string()),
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
            let reason = match error.kind() {
                io::ErrorKind::StorageFull => StorageReason::NoSpace,
                _ => StorageReason::MoveFailed,
            };
            refuse(reason, path)
        })
    }
}

fn has_content(dir: &Path) -> bool {
    is_real_dir(dir) && fs::read_dir(dir).is_ok_and(|mut items| items.next().is_some())
}

fn points_to(path: &Path, target: &Path) -> bool {
    disk::link_target(path).is_some_and(|t| same_path(&t, target))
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

/// Chép một tệp cùng các luồng phụ (ADS) của nó, đẩy xuống đĩa và so SHA-256 của hai bên. Giữ thuộc tính
/// và giờ sửa.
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
    check_streams(from, to)
}

/// `create_dir` không mang theo luồng phụ của thư mục như `fs::copy` làm với tệp.
fn copy_dir_streams(from: &Path, to: &Path) -> io::Result<()> {
    for name in disk::streams(from)? {
        let mut stream = fs::File::create(stream_of(to, &name))?;
        io::copy(&mut fs::File::open(stream_of(from, &name))?, &mut stream)?;
        stream.sync_all()?;
    }
    check_streams(from, to)
}

/// Ổ đích không giữ được luồng phụ (FAT) thì Windows lặng lẽ bỏ chúng: coi là lỗi.
fn check_streams(from: &Path, to: &Path) -> io::Result<()> {
    let names = disk::streams(from)?;
    let mut same = names == disk::streams(to)?;
    for name in &names {
        same = same && sha256(&stream_of(from, name))? == sha256(&stream_of(to, name))?;
    }
    if same {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

fn stream_of(path: &Path, name: &OsStr) -> PathBuf {
    let mut full = path.as_os_str().to_owned();
    full.push(name);
    full.into()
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

/// Mọi thứ trong `entries` đều có ở `root`, tệp đúng cỡ.
fn is_complete(root: &Path, entries: &[Entry]) -> bool {
    entries.iter().all(|e| {
        root.join(&e.rel)
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() == e.dir && (e.dir || m.len() == e.size))
    })
}

/// Xóa trong `root` đúng những thứ có trong `entries`, rồi các thư mục đã rỗng. `unchanged`: chỉ xóa tệp
/// chưa bị sửa; bản chép dở thì tệp nào cũng xóa. Không bao giờ đi qua liên kết, kể cả khi chính `root` là
/// liên kết.
fn remove_known(root: &Path, entries: &[Entry], unchanged: bool) {
    let known: HashMap<&Path, &Entry> = entries.iter().map(|e| (e.rel.as_path(), e)).collect();
    if is_real_dir(root) {
        remove_known_in(root, Path::new(""), &known, unchanged);
    }
}

fn remove_known_in(dir: &Path, rel: &Path, known: &HashMap<&Path, &Entry>, unchanged: bool) {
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
            remove_known_in(&path, &rel, known, unchanged);
        } else if !unchanged
            || (meta.len() == entry.size && meta.last_write_time() == entry.modified)
        {
            let _ = disk::clear_read_only(&path);
            let _ = fs::remove_file(&path);
        }
    }
    let _ = disk::clear_read_only(dir);
    let _ = fs::remove_dir(dir);
}
