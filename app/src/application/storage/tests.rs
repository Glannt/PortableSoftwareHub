use super::*;
use crate::{
    config::{self, load_or_init, AppConfig},
    infrastructure::{database::init_pool, disk, disk::Volume},
};
use std::{
    collections::BTreeMap,
    io,
    os::windows::fs::MetadataExt,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

const HIDDEN: u32 = 2;
const READ_ONLY: u32 = 1;

type Hook = Box<dyn Fn() + Send + Sync>;

/// Máy giả: thư mục `Other` của phòng thử là một ổ khác, `Usb` là ổ rời, `Gone` là ổ vắng mặt.
#[derive(Default)]
struct Fake {
    steps: AtomicUsize,
    /// Bước báo lỗi, rồi bước "mất điện" (panic).
    fail_at: Option<usize>,
    crash_at: Option<usize>,
    names: Mutex<Vec<String>>,
    running: Vec<PathBuf>,
    free: Option<u64>,
    /// Chạy ngay trước bước có tên này.
    before: Option<(&'static str, Hook)>,
    /// Chạy ngay trước bước có số thứ tự này.
    at: Option<(usize, Hook)>,
    /// Hết chỗ sau khi chép ngần này thứ.
    full_after: Option<usize>,
}

impl Machine for Fake {
    fn volume(&self, path: &Path) -> io::Result<Volume> {
        let has = |name: &str| path.components().any(|c| c.as_os_str() == name);
        // `Other` bị đổi tên đi: ổ vừa bị rút.
        let other = path.ancestors().find(|p| p.ends_with("Other"));
        if has("Gone") || other.is_some_and(|p| !p.exists()) {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(Volume {
            id: if has("Other") { "other" } else { "home" }.into(),
            fixed: !has("Usb"),
            free: self.free.unwrap_or(u64::MAX),
        })
    }
    fn running_programs(&self) -> Vec<PathBuf> {
        self.running.clone()
    }
    fn step(&self, name: &str) -> io::Result<()> {
        if let Some((wanted, action)) = &self.before {
            if *wanted == name {
                action();
            }
        }
        self.names.lock().unwrap().push(name.into());
        let n = self.steps.fetch_add(1, Ordering::SeqCst);
        if let Some((_, action)) = self.at.as_ref().filter(|(at, _)| *at == n) {
            action();
        }
        let copied = || {
            self.names
                .lock()
                .unwrap()
                .iter()
                .filter(|n| *n == "copy")
                .count()
        };
        if self.full_after.is_some_and(|full| copied() > full) && name == "copy" {
            return Err(io::ErrorKind::StorageFull.into());
        }
        if Some(n) == self.crash_at {
            panic!("mất điện ở bước {n}");
        }
        if Some(n) == self.fail_at {
            return Err(io::Error::other("lỗi giả"));
        }
        Ok(())
    }
}

/// Một máy nhỏ trong thư mục tạm: hồ sơ người dùng có `PortableHub` với tệp thật và khóa phát hành.
struct Room {
    dir: tempfile::TempDir,
    config: AppConfig,
    places: Places,
}

impl Room {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let base = home.join("PortableHub");
        let config = AppConfig {
            storage: StorageRoots::from_paths(FOLDERS.map(|f| base.join(f))),
            ..Default::default()
        };
        let room = Self {
            places: Places {
                user: vec![home.clone(), home.join("Documents")],
                off_limits: vec![base.join("release-keys"), dir.path().join("config")],
            },
            dir,
            config,
        };
        room.write("home/PortableHub/release-keys/acc-soft.key", "khóa riêng");
        room.write("home/PortableHub/Apps/Sổ Cái/app.exe", "app");
        room.write("home/PortableHub/Apps/Sổ Cái/uninstall.exe", "gỡ");
        room.write("home/PortableHub/Apps/Sổ Cái/data/chỉ đọc.txt", "ro");
        room.write("home/PortableHub/Apps/Sổ Cái/data/ẩn.txt", "hidden");
        room.write("home/PortableHub/Downloads/a.zip", &"zip".repeat(5000));
        room.write("home/PortableHub/Logs/hub.log.2026-12-22", "hôm qua");
        room.make("home/PortableHub/Apps/Sổ Cái/rỗng/trong");
        room.make("home/PortableHub/Cache");
        room.make("home/Documents");
        room.make("Other");
        room.make("Usb");
        room.make("config");
        let app = room.at("home/PortableHub/Apps/Sổ Cái");
        disk::set_attributes(&app.join("data/chỉ đọc.txt"), READ_ONLY).unwrap();
        disk::set_attributes(&app.join("data/ẩn.txt"), HIDDEN | READ_ONLY).unwrap();
        disk::set_attributes(&app.join("rỗng"), HIDDEN).unwrap();
        config::save(&room.config_path(), &room.config).unwrap();
        room
    }

    fn at(&self, path: &str) -> PathBuf {
        self.dir.path().join(path.replace('/', "\\"))
    }
    fn config_path(&self) -> PathBuf {
        self.at("config/config.toml")
    }
    fn write(&self, path: &str, text: &str) {
        let path = self.at(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn make(&self, path: &str) {
        fs::create_dir_all(self.at(path)).unwrap();
    }
    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.at(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    fn plan(&self, root: Option<usize>, picked: &str, pc: &Fake) -> AppResult<MovePlan> {
        let to = targets(&self.config.storage, root, &self.at(picked));
        plan(&self.config, &to, &self.places, pc)
    }
    fn go(&mut self, root: Option<usize>, picked: &str, pc: &Fake) -> AppResult<MoveReport> {
        let plan = self.plan(root, picked, pc)?;
        let path = self.config_path();
        execute(&path, &plan, pc, &|_| (), || {
            config::update(&path, &mut self.config, |c| plan.apply(c))
        })
    }
    /// Mở lại Hub: đọc config từ đĩa rồi dọn lần chuyển dở.
    fn restart(&mut self, pc: &Fake) -> AppResult<MoveReport> {
        self.config = load_or_init(&self.config_path()).unwrap();
        recover(&self.config_path(), &self.config, pc)
    }

    /// Mọi thứ trên đĩa: loại, thuộc tính, nội dung hoặc đích liên kết.
    fn snapshot(&self) -> BTreeMap<String, String> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, String>) {
            for item in fs::read_dir(dir).unwrap() {
                let path = item.unwrap().path();
                let meta = path.symlink_metadata().unwrap();
                let attributes = meta.file_attributes() & (HIDDEN | READ_ONLY);
                let what = if let Some(target) = disk::link_target(&path) {
                    format!("link {}", target.display())
                } else if meta.is_dir() {
                    walk(root, &path, out);
                    format!("dir {attributes}")
                } else {
                    let text = fs::read(&path).unwrap();
                    format!("file {attributes} {text:?} {}", meta.last_write_time())
                };
                let rel = path.strip_prefix(root).unwrap();
                out.insert(rel.display().to_string(), what);
            }
        }
        let mut out = BTreeMap::new();
        walk(self.dir.path(), self.dir.path(), &mut out);
        out
    }

    /// Phần của `snapshot` nằm trong một thư mục.
    fn tree(&self, dir: &str) -> BTreeMap<String, String> {
        let prefix = format!("{}\\", dir.replace('/', "\\"));
        self.snapshot()
            .into_iter()
            .filter_map(|(path, what)| Some((path.strip_prefix(&prefix)?.to_string(), what)))
            .collect()
    }

    /// Không còn tệp tạm nào của việc chuyển.
    fn assert_tidy(&self) {
        for path in self.snapshot().keys() {
            assert!(
                !path.contains("psh-") && !path.contains("journal"),
                "{path}"
            );
        }
    }
}

fn reason<T: std::fmt::Debug>(result: AppResult<T>) -> StorageReason {
    match result {
        Err(AppError::Storage(e)) => e.reason,
        other => panic!("phải bị từ chối: {other:?}"),
    }
}

#[test]
fn a_picked_folder_gets_the_hub_names_once() {
    let roots = StorageRoots::from_paths(FOLDERS.map(|f| Path::new(r"C:\old").join(f)));
    let all = targets(&roots, None, Path::new(r"D:\"));
    assert_eq!(all.apps, Path::new(r"D:\PortableHub\Apps"));
    assert_eq!(all.logs, Path::new(r"D:\PortableHub\Logs"));
    let named = targets(&roots, None, Path::new(r"D:\x\portablehub"));
    assert_eq!(named.cache, Path::new(r"D:\x\portablehub\Cache"));

    let one = targets(&roots, Some(1), Path::new(r"D:\x"));
    assert_eq!(one.downloads, Path::new(r"D:\x\Downloads"));
    assert_eq!(one.apps, roots.apps);
    let same = targets(&roots, Some(1), Path::new(r"D:\x\downloads"));
    assert_eq!(same.downloads, Path::new(r"D:\x\downloads"));
}

#[test]
fn everything_moves_byte_for_byte_on_the_same_and_on_another_drive() {
    for (place, copies) in [("home/Kho", false), ("Other/Kho", true)] {
        let mut room = Room::new();
        let before = room.tree("home/PortableHub");
        let pc = Fake::default();
        let plan = room.plan(None, place, &pc).unwrap();
        let action = |i: usize| plan.roots[i].action;
        assert_eq!(action(0), Action::Move { copy: copies });
        assert_eq!(action(2), Action::Empty);
        assert_eq!(action(LOGS), Action::Logs);
        let preview = plan.preview();
        assert_eq!((preview.roots[0].files, preview.roots[1].bytes), (4, 15000));
        assert!(preview.leaves_link && preview.needs_restart);

        assert_eq!(room.go(None, place, &pc).unwrap(), MoveReport::default());
        let after = room.tree(&format!("{place}/PortableHub"));
        for (path, what) in &before {
            if path.starts_with("Apps") || path.starts_with("Downloads") {
                assert_eq!(after.get(path), Some(what), "{path}");
            }
        }
        // Chỗ cũ chỉ còn liên kết của Ứng dụng, khóa phát hành, và nhật ký chờ lần mở sau.
        let old = room.tree("home/PortableHub");
        let old: Vec<_> = old.keys().map(String::as_str).collect();
        assert_eq!(
            old,
            [
                "Apps",
                r"Logs",
                r"Logs\hub.log.2026-12-22",
                "release-keys",
                r"release-keys\acc-soft.key"
            ]
        );
        assert_eq!(room.read("home/PortableHub/Apps/Sổ Cái/app.exe"), "app");
        assert_eq!(
            room.read("home/PortableHub/release-keys/acc-soft.key"),
            "khóa riêng"
        );
        room.assert_tidy();

        let saved = load_or_init(&room.config_path()).unwrap();
        assert_eq!(saved, room.config);
        assert_eq!(
            saved.storage.apps,
            room.at(&format!("{place}/PortableHub/Apps"))
        );
        assert_eq!(saved.moved.apps_links.len(), 1);
        assert_eq!(saved.moved.apps_links[0].target, saved.storage.apps);

        // Lần mở sau: nhật ký cũ sang chỗ mới, trùng tên thì giữ cả hai.
        room.write(
            &format!("{place}/PortableHub/Logs/hub.log.2026-12-22"),
            "đã có",
        );
        assert!(bring_old_logs(&room.config_path(), &mut room.config).is_empty());
        let logs = room.tree(&format!("{place}/PortableHub/Logs"));
        assert_eq!(logs.len(), 2);
        assert_eq!(
            room.read(&format!("{place}/PortableHub/Logs/hub.log.2026-12-22-2")),
            "hôm qua"
        );
        assert!(!room.at("home/PortableHub/Logs").exists());
        assert!(load_or_init(&room.config_path())
            .unwrap()
            .moved
            .old_logs
            .is_empty());
    }
}

#[test]
fn the_link_follows_later_moves_and_goes_away_when_moving_back() {
    let mut room = Room::new();
    let original = room.tree("home/PortableHub/Apps");
    let pc = Fake::default();
    room.go(Some(0), "home/Một", &pc).unwrap();
    room.go(Some(0), "Other/Hai", &pc).unwrap();
    let (first, second) = (room.at("home/PortableHub/Apps"), room.at("home/Một/Apps"));
    let newest = room.at("Other/Hai/Apps");
    for link in [&first, &second] {
        assert_eq!(disk::link_target(link).unwrap(), newest, "không nối chuỗi");
    }
    assert_eq!(room.config.moved.apps_links.len(), 2);

    // Về lại chỗ đầu tiên, nơi đang là liên kết của Hub.
    room.go(Some(0), "home/PortableHub", &pc).unwrap();
    assert!(is_real_dir(&first));
    assert_eq!(room.tree("home/PortableHub/Apps"), original);
    for link in [&second, &newest] {
        assert_eq!(disk::link_target(link).unwrap(), first);
    }
    let links = &room.config.moved.apps_links;
    assert_eq!(links.len(), 2);
    assert!(links.iter().all(|l| l.target == first && l.path != first));
    room.assert_tidy();
}

#[test]
fn an_empty_apps_folder_leaves_no_link_and_an_existing_empty_target_is_fine() {
    let mut room = Room::new();
    fs::remove_dir_all(room.at("home/PortableHub/Apps")).unwrap();
    room.make("home/PortableHub/Apps");
    room.make("home/Kho/PortableHub/Downloads");
    room.go(None, "home/Kho", &Fake::default()).unwrap();
    assert!(!room.at("home/PortableHub/Apps").exists());
    assert!(room.config.moved.apps_links.is_empty());
    assert!(room.at("home/Kho/PortableHub/Downloads/a.zip").is_file());
}

#[test]
fn refusals_change_nothing() {
    use StorageReason::*;
    let mut room = Room::new();
    room.write("Other/đầy/Downloads/x.txt", "của người dùng");
    room.write("home/tệp", "x");
    room.make("thật");
    disk::set_junction(&room.at("home/liên kết"), &room.at("thật")).unwrap();
    room.make("home/chứa liên kết");
    disk::set_junction(&room.at("home/chứa liên kết/Downloads"), &room.at("thật")).unwrap();
    let before = room.snapshot();
    let long = format!("Other/{}", "x".repeat(200));
    let app = room.at("home/PortableHub/Apps/Sổ Cái/app.exe");
    let running = Fake {
        running: vec![app],
        ..Default::default()
    };
    let full = Fake {
        free: Some(1000),
        ..Default::default()
    };
    let pc = Fake::default();
    let cases: Vec<(&Fake, Option<usize>, &str, StorageReason)> = vec![
        (&pc, None, "Usb", BadDrive),
        (&pc, None, "Gone", BadDrive),
        (&pc, None, "config", Protected),
        (&pc, Some(1), "home/PortableHub/release-keys", Protected),
        (&pc, Some(1), "home/PortableHub/Apps", Overlap),
        (&pc, Some(1), "home/PortableHub/Downloads/trong", Overlap),
        (&pc, Some(1), "Other/đầy", NotEmpty),
        (&pc, Some(1), "home/tệp", NotWritable),
        (&pc, Some(1), "home/chứa liên kết", LinkInside),
        (&pc, None, &long, TooLong),
        (&pc, None, "home", Unchanged),
        (&running, None, "Other", AppRunning),
        (&running, Some(0), "home/Kho", AppRunning),
        (&full, None, "Other", NoSpace),
    ];
    for (pc, root, picked, wanted) in cases {
        assert_eq!(reason(room.go(root, picked, pc)), wanted, "{picked}");
        assert_eq!(room.snapshot(), before, "{picked}");
    }
    // Đường dẫn không tuyệt đối, hoặc NSIS không hiểu.
    for bad in ["relative/Apps", "", r"\\?\C:\x", "C:\\a\"b"] {
        let mut to = room.config.storage.clone();
        to.apps = bad.into();
        let refused = plan(&room.config, &to, &room.places, &pc);
        assert_eq!(reason(refused), BadPath, "{bad}");
    }
    // App đang chạy nằm ở thư mục không chuyển thì không cản.
    assert!(room.plan(Some(1), "home/Kho", &running).is_ok());
    // Cùng ổ thì không cần chỗ trống.
    assert!(room.plan(None, "home/Kho", &full).is_ok());
    assert_eq!(room.snapshot(), before);
}

#[test]
fn a_link_inside_a_moved_folder_is_named_and_refused() {
    let mut room = Room::new();
    room.write("thật/quan trọng.txt", "x");
    let link = room.at("home/PortableHub/Apps/Sổ Cái/lối tắt");
    disk::set_junction(&link, &room.at("thật")).unwrap();
    let before = room.snapshot();
    match room.go(None, "Other", &Fake::default()) {
        Err(AppError::Storage(e)) => {
            assert_eq!(e.reason, StorageReason::LinkInside);
            assert_eq!(e.item, link.display().to_string());
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(room.snapshot(), before);
}

#[test]
fn shared_or_missing_sources_only_change_the_setting() {
    let mut room = Room::new();
    room.write("home/Documents/thư.txt", "của người dùng");
    let set = |room: &mut Room, i: usize, path: PathBuf| {
        let mut paths = room.config.storage.paths().map(PathBuf::clone);
        paths[i] = path;
        room.config.storage = StorageRoots::from_paths(paths);
    };
    let documents = room.at("home/Documents");
    let base = room.at("home/PortableHub");
    let gone = room.at("Gone/Backups");
    let root = PathBuf::from(room.dir.path().ancestors().last().unwrap());
    set(&mut room, 1, documents); // thư mục của người dùng
    set(&mut room, 2, base); // chứa thư mục khác và release-keys
    set(&mut room, 3, gone); // ổ vắng mặt
    set(&mut room, 4, root); // gốc ổ đĩa
    let pc = Fake::default();
    let plan = room.plan(None, "Other", &pc).unwrap();
    for root in &plan.roots[1..=4] {
        assert_eq!(root.action, Action::Stay, "{:?}", root.from);
    }
    room.go(None, "Other", &pc).unwrap();
    assert_eq!(room.read("home/Documents/thư.txt"), "của người dùng");
    assert!(room
        .at("home/PortableHub/release-keys/acc-soft.key")
        .is_file());
    assert_eq!(
        room.config.storage.cache,
        room.at("Other/PortableHub/Cache")
    );
}

/// Các tình huống chuyển cần thử hỏng ở từng bước: `(chuyển trước, lần chuyển được thử)`.
type Scenario = (
    &'static [(Option<usize>, &'static str)],
    Option<usize>,
    &'static str,
);
const SCENARIOS: [Scenario; 4] = [
    (&[], None, "home/Kho"),
    (&[], None, "Other/Kho"),
    // Trỏ lại liên kết đang có.
    (&[(Some(0), "home/Một")], Some(0), "Other/Hai"),
    // Về đúng chỗ đang là liên kết của Hub, từ ổ khác.
    (&[(Some(0), "Other/Hai")], Some(0), "home/PortableHub"),
];

fn prepared((earlier, _, _): &Scenario) -> Room {
    let mut room = Room::new();
    for (root, picked) in *earlier {
        room.go(*root, picked, &Fake::default()).unwrap();
    }
    // Đích rỗng có sẵn cũng phải được trả lại.
    room.make("home/Kho/PortableHub/Downloads");
    room.make("Other/Kho/PortableHub/Downloads");
    room
}

/// Số bước của một lần chuyển trót lọt, và số thứ tự của bước chốt.
fn step_count(scenario: &Scenario) -> (usize, usize) {
    let mut room = prepared(scenario);
    let pc = Fake::default();
    room.go(scenario.1, scenario.2, &pc).unwrap();
    let names = pc.names.lock().unwrap();
    let commit = names.iter().position(|n| n == "commit").unwrap();
    (names.len(), commit)
}

#[test]
fn a_failure_at_any_step_before_the_commit_restores_everything() {
    for scenario in &SCENARIOS {
        let (total, commit) = step_count(scenario);
        assert!(commit >= 2);
        for fail_at in 0..total {
            let mut room = prepared(scenario);
            let before = room.snapshot();
            let pc = Fake {
                fail_at: Some(fail_at),
                ..Default::default()
            };
            let result = room.go(scenario.1, scenario.2, &pc);
            if fail_at <= commit {
                assert_eq!(reason(result), StorageReason::MoveFailed);
                assert_eq!(room.snapshot(), before, "{scenario:?} bước {fail_at}");
            } else {
                assert_eq!(reason(result), StorageReason::NotRestored);
                room.restart(&Fake::default()).unwrap();
                assert!(room.config.storage.apps.starts_with(room.at(scenario.2)));
                room.assert_tidy();
            }
        }
    }
}

#[test]
fn a_config_that_cannot_be_saved_restores_everything() {
    let room = Room::new();
    let before = room.snapshot();
    let pc = Fake::default();
    let plan = room.plan(None, "Other/Kho", &pc).unwrap();
    let result = execute(&room.config_path(), &plan, &pc, &|_| (), || {
        Err(AppError::Config("đĩa đầy".into()))
    });
    assert_eq!(result.unwrap_err().code(), "E-CFG-001");
    assert_eq!(room.snapshot(), before);
}

/// Mất điện ở từng bước rồi mở lại Hub: hoặc y như trước, hoặc xong hẳn; chỗ config chỉ tới luôn đủ tệp.
#[test]
fn a_crash_at_any_step_is_settled_at_the_next_start() {
    for scenario in &SCENARIOS {
        let (total, commit) = step_count(scenario);
        for crash_at in 0..total {
            let mut room = prepared(scenario);
            let before = room.snapshot();
            let apps = |room: &Room| {
                let path = room.config.storage.apps.clone();
                let rel = path.strip_prefix(room.dir.path()).unwrap();
                room.tree(&rel.display().to_string())
            };
            let files = apps(&room);
            let pc = Fake {
                crash_at: Some(crash_at),
                ..Default::default()
            };
            let crashed = catch_unwind(AssertUnwindSafe(|| {
                let _ = room.go(scenario.1, scenario.2, &pc);
            }));
            assert!(crashed.is_err());
            room.restart(&Fake::default()).unwrap();
            let at = format!("{scenario:?} bước {crash_at}");
            assert_eq!(apps(&room), files, "{at}");
            if crash_at <= commit {
                assert_eq!(room.snapshot(), before, "{at}");
            } else {
                assert!(room.config.storage.apps.starts_with(room.at(scenario.2)));
            }
            for link in &room.config.moved.apps_links {
                assert_eq!(disk::link_target(&link.path).as_ref(), Some(&link.target));
            }
            room.assert_tidy();
        }
    }
}

/// Mất điện ngay trong lúc đang trả lại.
#[test]
fn a_crash_while_undoing_is_settled_at_the_next_start() {
    let scenario = &SCENARIOS[1];
    let (_, commit) = step_count(scenario);
    for crash_at in commit + 1.. {
        let mut room = prepared(scenario);
        let before = room.snapshot();
        let pc = Fake {
            fail_at: Some(commit),
            crash_at: Some(crash_at),
            ..Default::default()
        };
        let crashed = catch_unwind(AssertUnwindSafe(|| {
            let _ = room.go(scenario.1, scenario.2, &pc);
        }));
        room.restart(&Fake::default()).unwrap();
        assert_eq!(room.snapshot(), before, "bước {crash_at}");
        if crashed.is_ok() {
            assert!(crash_at > commit + 3, "phải có vài bước trả lại");
            return;
        }
    }
}

#[test]
fn a_file_that_appears_in_the_old_copy_is_kept_and_reported() {
    let mut room = Room::new();
    let aside = room.at("home/PortableHub/Downloads.psh-moving");
    let new_file = aside.join("mới.txt");
    let changed = aside.join("a.zip");
    let pc = Fake {
        before: Some((
            "delete old",
            Box::new(move || {
                if aside.is_dir() {
                    fs::write(&new_file, "ghi sau khi chép").unwrap();
                    fs::write(&changed, "sửa sau khi chép").unwrap();
                }
            }),
        )),
        ..Default::default()
    };
    let report = room.go(Some(1), "Other", &pc).unwrap();
    let left = room.at("home/PortableHub/Downloads.psh-moving");
    assert_eq!(report.left, std::slice::from_ref(&left));
    assert_eq!(
        room.read("home/PortableHub/Downloads.psh-moving/mới.txt"),
        "ghi sau khi chép"
    );
    assert_eq!(
        room.read("home/PortableHub/Downloads.psh-moving/a.zip"),
        "sửa sau khi chép"
    );
    assert_eq!(room.read("Other/Downloads/a.zip").len(), 15000);
    // Bản sót không cản lần chuyển sau.
    room.go(Some(1), "home/PortableHub", &Fake::default())
        .unwrap();
    room.go(Some(1), "Other", &Fake::default()).unwrap();
    assert!(left.is_dir());
}

/// Tệp bị sửa trong lúc chép: bản chép đã cũ, không được dùng.
#[test]
fn a_source_that_changes_while_copying_stops_the_move() {
    let mut room = Room::new();
    let file = room.at("home/PortableHub/Downloads/a.zip");
    let pc = Fake {
        before: Some((
            "set aside",
            Box::new(move || fs::write(&file, "bản mới").unwrap()),
        )),
        ..Default::default()
    };
    assert_eq!(
        reason(room.go(Some(1), "Other", &pc)),
        StorageReason::MoveFailed
    );
    assert_eq!(room.read("home/PortableHub/Downloads/a.zip"), "bản mới");
    assert!(!room.at("Other/Downloads").exists());
    room.assert_tidy();
}

#[test]
fn an_open_file_stops_the_move_on_both_kinds_of_drive() {
    let mut room = Room::new();
    let before = room.snapshot();
    let open = fs::File::open(room.at("home/PortableHub/Apps/Sổ Cái/app.exe")).unwrap();
    for place in ["home/Kho", "Other"] {
        assert_eq!(
            reason(room.go(Some(0), place, &Fake::default())),
            StorageReason::MoveFailed
        );
        assert_eq!(room.snapshot(), before, "{place}");
    }
    drop(open);
    room.go(Some(0), "Other", &Fake::default()).unwrap();
}

/// Đã chốt nhưng ổ mới vắng mặt lúc mở lại: bản cũ là bản duy nhất, phải giữ.
#[test]
fn the_old_copy_is_kept_while_the_new_drive_is_missing() {
    let mut room = Room::new();
    let (_, commit) = step_count(&(&[], Some(1), "Other"));
    let pc = Fake {
        // Sau "put in place".
        crash_at: Some(commit + 2),
        ..Default::default()
    };
    let _ = catch_unwind(AssertUnwindSafe(|| room.go(Some(1), "Other", &pc)));
    fs::rename(room.at("Other"), room.at("rút ra")).unwrap();
    assert_eq!(
        reason(room.restart(&Fake::default())),
        StorageReason::KeepOld
    );
    assert!(room
        .at("home/PortableHub/Downloads.psh-moving/a.zip")
        .is_file());
    fs::rename(room.at("rút ra"), room.at("Other")).unwrap();
    room.restart(&Fake::default()).unwrap();
    room.assert_tidy();
    assert_eq!(room.read("Other/Downloads/a.zip").len(), 15000);
}

/// Chưa chốt, rồi có người ghi vào chỗ cũ: cả hai bản đều phải còn.
#[test]
fn new_files_at_the_old_place_are_never_mixed_with_the_original() {
    for place in ["home/Kho", "Other"] {
        let scenario: Scenario = (&[], Some(1), place);
        let mut room = prepared(&scenario);
        let (_, commit) = step_count(&scenario);
        let pc = Fake {
            crash_at: Some(commit),
            ..Default::default()
        };
        let _ = catch_unwind(AssertUnwindSafe(|| room.go(Some(1), place, &pc)));
        room.write("home/PortableHub/Downloads/mới.txt", "mới");
        let before = room.snapshot();
        for _ in 0..2 {
            assert_eq!(
                reason(room.restart(&Fake::default())),
                StorageReason::Conflict
            );
            assert_eq!(room.snapshot(), before);
        }
        // Người dùng dời tệp mới đi thì lần mở sau trả lại được.
        fs::remove_file(room.at("home/PortableHub/Downloads/mới.txt")).unwrap();
        room.restart(&Fake::default()).unwrap();
        assert_eq!(room.read("home/PortableHub/Downloads/a.zip").len(), 15000);
        room.assert_tidy();
    }
}

/// Mất điện ở mọi bước trước điểm chốt: đường app dùng không bao giờ dẫn tới một bản chưa chốt, nên app
/// không thể ghi dữ liệu mới vào thứ sẽ bị xóa.
#[test]
fn an_app_can_never_write_into_an_uncommitted_copy() {
    for scenario in &SCENARIOS {
        let (_, commit) = step_count(scenario);
        for crash_at in 0..=commit {
            let mut room = prepared(scenario);
            let pc = Fake {
                crash_at: Some(crash_at),
                ..Default::default()
            };
            let _ = catch_unwind(AssertUnwindSafe(|| room.go(scenario.1, scenario.2, &pc)));
            // App được mở lại trước Hub, theo đường cũ hoặc thẳng ở chỗ mới.
            let new = format!("{}/PortableHub/Apps", scenario.2);
            let mut written = false;
            for apps in ["home/PortableHub/Apps", new.as_str(), "Other/Hai/Apps"] {
                let file = room.at(&format!("{apps}/Sổ Cái/app.exe"));
                if !written && file.is_file() {
                    fs::write(file, "MỚI").unwrap();
                    written = true;
                }
            }
            room.restart(&Fake::default()).unwrap();
            let kept = fs::read_to_string(room.config.storage.apps.join("Sổ Cái/app.exe"));
            let wanted = if written { "MỚI" } else { "app" };
            assert_eq!(kept.unwrap(), wanted, "{scenario:?} bước {crash_at}");
        }
    }
}

/// Lưu config lỗi đúng lúc có tệp đang mở nên không đổi tên lại được: đường cũ vẫn phải dùng được, và lần
/// thử sau trả lại hẳn mà không cần mở lại Hub.
#[test]
fn the_old_path_still_works_when_the_folder_cannot_be_put_back() {
    for (place, held) in [
        ("home/Kho", "home/Kho/Apps.psh-new"),
        ("Other", "home/PortableHub/Apps.psh-moving"),
    ] {
        let scenario: Scenario = (&[], Some(0), place);
        let mut room = prepared(&scenario);
        let before = room.snapshot();
        let open = Arc::new(Mutex::new(None));
        let (slot, file) = (open.clone(), room.at(&format!("{held}/Sổ Cái/app.exe")));
        let (_, commit) = step_count(&scenario);
        let pc = Fake {
            fail_at: Some(commit),
            before: Some((
                "commit",
                Box::new(move || *slot.lock().unwrap() = Some(fs::File::open(&file).unwrap())),
            )),
            ..Default::default()
        };
        assert_eq!(
            reason(room.go(Some(0), place, &pc)),
            StorageReason::NotRestored
        );
        for _ in 0..2 {
            assert_eq!(room.read("home/PortableHub/Apps/Sổ Cái/app.exe"), "app");
            assert_eq!(
                reason(recover(&room.config_path(), &room.config, &Fake::default())),
                StorageReason::NotRestored
            );
        }
        // App ghi qua đường cũ trong lúc chờ: giữ bản mới.
        room.write("home/PortableHub/Apps/Sổ Cái/mới.txt", "mới");
        open.lock().unwrap().take();
        recover(&room.config_path(), &room.config, &Fake::default()).unwrap();
        assert_eq!(room.read("home/PortableHub/Apps/Sổ Cái/mới.txt"), "mới");
        fs::remove_file(room.at("home/PortableHub/Apps/Sổ Cái/mới.txt")).unwrap();
        assert_eq!(room.snapshot(), before, "{place}");
    }
}

/// Nhật ký hỏng, cụt hay của cấu hình khác: không đoán, nêu tên tệp, và đổi tên tệp là dùng tiếp được.
#[test]
fn an_unusable_journal_is_named_and_can_be_put_away() {
    let scenario = &SCENARIOS[1];
    let (_, commit) = step_count(scenario);
    let journal_of = |room: &mut Room| {
        let pc = Fake {
            crash_at: Some(commit),
            ..Default::default()
        };
        let _ = catch_unwind(AssertUnwindSafe(|| room.go(scenario.1, scenario.2, &pc)));
        room.read("config/move-journal.json")
    };
    let foreign = journal_of(&mut prepared(scenario));
    let mut room = prepared(scenario);
    let own = journal_of(&mut room);
    for text in [
        "",
        "{}",
        "không phải json",
        &own[..own.find("\"moves\"").unwrap()],
        &foreign,
    ] {
        room.write("config/move-journal.json", text);
        let before = room.snapshot();
        match room.restart(&Fake::default()) {
            Err(AppError::Storage(e)) => {
                assert_eq!(e.reason, StorageReason::BadJournal);
                assert!(e.item.ends_with("move-journal.json"), "{}", e.item);
                let found = room.at("home/PortableHub/Apps.psh-moving");
                assert!(e.item.contains(&found.display().to_string()), "{}", e.item);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(room.snapshot(), before);
    }
    fs::rename(
        room.at("config/move-journal.json"),
        room.at("config/hỏng.json"),
    )
    .unwrap();
    assert_eq!(
        room.restart(&Fake::default()).unwrap(),
        MoveReport::default()
    );
}

/// Ổ mới biến mất ở từng bước, không mất điện: bản cũ hoặc về chỗ, hoặc được giữ và nói rõ.
#[test]
fn a_drive_lost_at_any_step_never_costs_the_old_copy() {
    for scenario in [&SCENARIOS[1], &SCENARIOS[2]] {
        let (total, commit) = step_count(scenario);
        for lost_at in 0..total {
            let mut room = prepared(scenario);
            let old_apps = room.config.storage.apps.clone();
            let (from, to) = (room.at("Other"), room.at("rút ra"));
            let pc = Fake {
                at: Some((lost_at, Box::new(move || fs::rename(&from, &to).unwrap()))),
                ..Default::default()
            };
            let result = room.go(scenario.1, scenario.2, &pc);
            let at = format!("{scenario:?} bước {lost_at}: {result:?}");
            let journal = room.at("config/move-journal.json");
            if lost_at <= commit && room.config.storage.apps == old_apps {
                assert_eq!(reason(result), StorageReason::MoveFailed, "{at}");
                assert_eq!(
                    fs::read_to_string(old_apps.join("Sổ Cái/app.exe")).unwrap(),
                    "app",
                    "{at}"
                );
                assert!(journal.is_file(), "bản chép dở chưa dọn: {at}");
            } else if let Err(e) = result {
                assert_eq!(e.code(), "E-STO-018", "{at}");
                assert!(journal.is_file());
            }
            fs::rename(room.at("rút ra"), room.at("Other")).unwrap();
            room.restart(&Fake::default()).unwrap();
            assert_eq!(
                fs::read_to_string(room.config.storage.apps.join("Sổ Cái/app.exe")).unwrap(),
                "app",
                "{at}"
            );
            room.assert_tidy();
        }
    }
}

/// Đã trả lại nhưng ổ mới không quay lại: người dùng vẫn chuyển sang chỗ khác được.
#[test]
fn a_restored_move_with_a_missing_drive_does_not_block_the_next_one() {
    let mut room = Room::new();
    let (from, to) = (room.at("Other"), room.at("rút ra"));
    let pc = Fake {
        before: Some((
            "check copy",
            Box::new(move || fs::rename(&from, &to).unwrap()),
        )),
        ..Default::default()
    };
    assert_eq!(
        reason(room.go(Some(0), "Other", &pc)),
        StorageReason::MoveFailed
    );
    for _ in 0..2 {
        room.restart(&Fake::default()).unwrap();
    }
    room.go(Some(0), "home/Kho", &Fake::default()).unwrap();
    assert_eq!(room.read("home/PortableHub/Apps/Sổ Cái/app.exe"), "app");
    // Lần chuyển mới không làm Hub quên bản chép dở ở ổ kia.
    fs::rename(room.at("rút ra"), room.at("Other")).unwrap();
    assert!(room.at("Other/Apps.psh-new").is_dir());
    room.restart(&Fake::default()).unwrap();
    room.assert_tidy();
    assert_eq!(room.read("home/Kho/Apps/Sổ Cái/app.exe"), "app");
}

/// Chưa chốt mà bản gốc biến mất dù ổ đĩa vẫn trả lời: bản chép có thể là bản duy nhất, phải giữ.
#[test]
fn a_missing_original_is_never_counted_as_restored() {
    let scenario: Scenario = (&[], Some(0), "Other");
    let mut room = prepared(&scenario);
    let before = room.snapshot();
    let (_, commit) = step_count(&scenario);
    let pc = Fake {
        crash_at: Some(commit),
        ..Default::default()
    };
    let _ = catch_unwind(AssertUnwindSafe(|| room.go(Some(0), "Other", &pc)));
    let aside = room.at("home/PortableHub/Apps.psh-moving");
    fs::rename(&aside, room.at("home/mất")).unwrap();
    for _ in 0..2 {
        assert_eq!(
            reason(room.restart(&Fake::default())),
            StorageReason::NotRestored
        );
        assert_eq!(room.read("Other/Apps.psh-new/Sổ Cái/app.exe"), "app");
        assert!(room.at("config/move-journal.json").is_file());
    }
    fs::rename(room.at("home/mất"), &aside).unwrap();
    room.restart(&Fake::default()).unwrap();
    assert_eq!(room.snapshot(), before);
}

/// Bản mới thiếu tệp hay sai cỡ thì không xóa gì ở bản cũ.
#[test]
fn the_old_copy_is_kept_when_the_new_one_is_not_complete() {
    for broken in ["gone", "short"] {
        let mut room = Room::new();
        let file = room.at("Other/Apps/Sổ Cái/uninstall.exe");
        let pc = Fake {
            before: Some((
                "delete old",
                Box::new(move || match broken {
                    "gone" => fs::remove_file(&file).unwrap(),
                    _ => fs::write(&file, "").unwrap(),
                }),
            )),
            ..Default::default()
        };
        let report = room.go(Some(0), "Other", &pc).unwrap();
        assert_eq!(report.left, [room.at("home/PortableHub/Apps.psh-moving")]);
        let old = room.tree("home/PortableHub/Apps.psh-moving");
        assert_eq!(old.values().filter(|v| v.starts_with("file")).count(), 4);
    }
}

/// Mất điện trước khi xóa bản cũ, rồi người dùng dọn trống chỗ mới: ổ đĩa vẫn có mặt nên không được chặn.
#[test]
fn an_emptied_new_folder_settles_and_the_old_copy_is_reported() {
    let scenario: Scenario = (&[], Some(1), "Other");
    let mut room = prepared(&scenario);
    let (_, commit) = step_count(&scenario);
    let pc = Fake {
        // Đúng bước "delete old": Tải về không có junction.
        crash_at: Some(commit + 2),
        ..Default::default()
    };
    let _ = catch_unwind(AssertUnwindSafe(|| room.go(Some(1), "Other", &pc)));
    assert_eq!(pc.names.lock().unwrap().last().unwrap(), "delete old");
    fs::remove_file(room.at("Other/Downloads/a.zip")).unwrap();
    let old = room.at("home/PortableHub/Downloads.psh-moving");
    let report = room.restart(&Fake::default()).unwrap();
    assert_eq!(report.left, std::slice::from_ref(&old));
    assert!(old.join("a.zip").is_file());
    assert_eq!(
        room.restart(&Fake::default()).unwrap(),
        MoveReport::default()
    );
}

#[test]
fn every_old_folder_to_keep_is_named() {
    let scenario: Scenario = (&[], None, "Other");
    let mut room = prepared(&scenario);
    let (_, commit) = step_count(&scenario);
    let pc = Fake {
        // Sau khi cả hai thư mục đã vào chỗ mới.
        crash_at: Some(commit + 3),
        ..Default::default()
    };
    let _ = catch_unwind(AssertUnwindSafe(|| room.go(None, "Other", &pc)));
    let (from, to) = (room.at("Other"), room.at("rút ra"));
    fs::rename(from, to).unwrap();
    match room.restart(&Fake::default()) {
        Err(AppError::Storage(e)) => {
            assert_eq!(e.reason, StorageReason::KeepOld);
            for name in ["Apps", "Downloads"] {
                let old = room.at(&format!("home/PortableHub/{name}.psh-moving"));
                assert!(e.item.contains(&old.display().to_string()), "{}", e.item);
            }
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_full_disk_while_copying_is_named_and_undone() {
    let mut room = Room::new();
    let before = room.snapshot();
    let pc = Fake {
        full_after: Some(4),
        ..Default::default()
    };
    assert_eq!(
        reason(room.go(None, "Other/Kho", &pc)),
        StorageReason::NoSpace
    );
    assert_eq!(room.snapshot(), before);
}

#[test]
fn a_file_written_to_the_old_place_during_the_move_is_reported() {
    for place in ["home/Kho", "Other"] {
        let mut room = Room::new();
        let old = room.at("home/PortableHub/Downloads");
        let hook = old.clone();
        let pc = Fake {
            before: Some((
                "put in place",
                Box::new(move || {
                    fs::create_dir(&hook).unwrap();
                    fs::write(hook.join("mới.txt"), "mới").unwrap();
                }),
            )),
            ..Default::default()
        };
        let report = room.go(Some(1), place, &pc).unwrap();
        assert_eq!(report.left, [old]);
        assert_eq!(room.read("home/PortableHub/Downloads/mới.txt"), "mới");
        assert_eq!(room.read(&format!("{place}/Downloads/a.zip")).len(), 15000);
    }
}

/// Sau khi chốt mà Hub tắt, app được cài lại vào chỗ cũ: không trộn, không xóa bên nào.
#[test]
fn an_app_reinstalled_at_the_old_place_is_not_mixed() {
    let mut room = Room::new();
    let (_, commit) = step_count(&(&[], Some(0), "Other"));
    let pc = Fake {
        crash_at: Some(commit + 1),
        ..Default::default()
    };
    let _ = catch_unwind(AssertUnwindSafe(|| room.go(Some(0), "Other", &pc)));
    room.write("home/PortableHub/Apps/Sổ Cái/app.exe", "cài lại");
    assert_eq!(
        reason(room.restart(&Fake::default())),
        StorageReason::Conflict
    );
    assert_eq!(room.read("home/PortableHub/Apps/Sổ Cái/app.exe"), "cài lại");
    assert_eq!(room.read("Other/Apps/Sổ Cái/app.exe"), "app");
    fs::rename(room.at("home/PortableHub/Apps"), room.at("home/để riêng")).unwrap();
    room.restart(&Fake::default()).unwrap();
    assert_eq!(room.read("home/PortableHub/Apps/Sổ Cái/app.exe"), "app");
    room.assert_tidy();
}

/// Người dùng trỏ lại junction trong lúc việc chuyển còn dở.
#[test]
fn recovery_keeps_a_link_the_user_re_pointed() {
    let scenario = &SCENARIOS[2];
    let (total, _) = step_count(scenario);
    for crash_at in 0..total {
        let mut room = prepared(scenario);
        let link = room.at("home/PortableHub/Apps");
        let mine = room.at("của tôi");
        room.make("của tôi");
        let pc = Fake {
            crash_at: Some(crash_at),
            ..Default::default()
        };
        let _ = catch_unwind(AssertUnwindSafe(|| room.go(scenario.1, scenario.2, &pc)));
        disk::set_junction(&link, &mine).unwrap();
        room.restart(&Fake::default()).unwrap();
        assert_eq!(disk::link_target(&link).unwrap(), mine, "bước {crash_at}");
    }
}

#[test]
fn logs_moved_twice_before_a_restart_all_arrive() {
    let mut room = Room::new();
    room.go(Some(5), "home/Một", &Fake::default()).unwrap();
    room.go(Some(5), "Other/Hai", &Fake::default()).unwrap();
    assert!(bring_old_logs(&room.config_path(), &mut room.config).is_empty());
    assert_eq!(room.read("Other/Hai/Logs/hub.log.2026-12-22"), "hôm qua");
    assert!(!room.at("home/PortableHub/Logs").exists());
}

#[test]
fn hard_links_and_alternate_streams_survive_another_drive() {
    let mut room = Room::new();
    let app = room.at("home/PortableHub/Apps/Sổ Cái");
    room.write("ngoài/chung.txt", "chung");
    fs::hard_link(room.at("ngoài/chung.txt"), app.join("chung.txt")).unwrap();
    fs::hard_link(app.join("app.exe"), app.join("app 2.exe")).unwrap();
    let streams = [
        ("app.exe:Zone.Identifier", "ZoneId=3"),
        ("rỗng:ghi chú", "của thư mục"),
        ("data/chỉ đọc.txt", "ro"),
    ];
    for (name, text) in &streams[..2] {
        fs::write(app.join(name), text).unwrap();
    }
    fs::write(room.at("home/PortableHub/Apps:gốc"), "của gốc").unwrap();
    room.go(Some(0), "Other", &Fake::default()).unwrap();
    for (name, text) in streams {
        assert_eq!(room.read(&format!("Other/Apps/Sổ Cái/{name}")), text);
    }
    assert_eq!(room.read("Other/Apps:gốc"), "của gốc");
    for name in ["app.exe", "app 2.exe"] {
        assert_eq!(room.read(&format!("Other/Apps/Sổ Cái/{name}")), "app");
    }
    assert_eq!(room.read("Other/Apps/Sổ Cái/chung.txt"), "chung");
    assert_eq!(room.read("ngoài/chung.txt"), "chung");
    room.assert_tidy();
}

#[test]
fn a_file_that_is_only_in_the_cloud_is_named_and_refused() {
    const OFFLINE: u32 = 0x1000;
    let mut room = Room::new();
    let file = room.at("home/PortableHub/Downloads/a.zip");
    disk::set_attributes(&file, OFFLINE).unwrap();
    let before = room.snapshot();
    match room.go(None, "Other", &Fake::default()) {
        Err(AppError::Storage(e)) => {
            assert_eq!(e.reason, StorageReason::CloudFile);
            assert_eq!(e.item, file.display().to_string());
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(room.snapshot(), before);
}

/// Junction do người dùng tạo hoặc sửa lại thì Hub không nhận là của mình.
#[test]
fn a_link_the_user_replaced_is_left_alone() {
    let mut room = Room::new();
    room.go(Some(0), "home/Một", &Fake::default()).unwrap();
    let link = room.at("home/PortableHub/Apps");
    room.write("thật/riêng.txt", "x");
    disk::set_junction(&link, &room.at("thật")).unwrap();
    assert_eq!(
        reason(room.go(Some(0), "home/PortableHub", &Fake::default())),
        StorageReason::LinkInside
    );
    room.go(Some(0), "Other", &Fake::default()).unwrap();
    assert_eq!(disk::link_target(&link).unwrap(), room.at("thật"));
}

/// Hai thư mục tạm trên máy thật: `target` của dự án và %TEMP% thường ở hai ổ khác nhau.
#[test]
fn a_real_move_between_the_temp_folder_and_the_build_folder() {
    let mut room = Room::new();
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&here).unwrap();
    let other = tempfile::tempdir_in(here).unwrap();
    let before = room.tree("home/PortableHub/Apps");
    let to = targets(&room.config.storage, Some(0), other.path());
    let plan = plan(&room.config, &to, &room.places, &ThisPc).unwrap();
    let path = room.config_path();
    let report = execute(&path, &plan, &ThisPc, &|_| (), || {
        config::update(&path, &mut room.config, |c| plan.apply(c))
    });
    assert_eq!(report.unwrap(), MoveReport::default());
    // Đọc qua junction ở chỗ cũ.
    fs::rename(&to.apps, other.path().join("Xem")).unwrap();
    assert!(!room.at("home/PortableHub/Apps/Sổ Cái").exists());
    fs::rename(other.path().join("Xem"), &to.apps).unwrap();
    assert_eq!(room.read("home/PortableHub/Apps/Sổ Cái/app.exe"), "app");
    for (path, what) in before {
        if what.starts_with("file") {
            let copied = to.apps.join(&path);
            let meta = copied.metadata().unwrap();
            assert!(what.ends_with(&meta.last_write_time().to_string()));
            assert!(what.contains(&format!("{:?}", fs::read(&copied).unwrap())));
        }
    }
    // Để thư mục tạm xóa được.
    let _ = disk::clear_read_only(&to.apps.join("Sổ Cái/data/chỉ đọc.txt"));
    let _ = disk::clear_read_only(&to.apps.join("Sổ Cái/data/ẩn.txt"));
}

#[tokio::test]
async fn roots_are_copied_to_the_database_and_updated() {
    let dir = tempfile::tempdir().unwrap();
    let pool = init_pool(&dir.path().join("hub.sqlite3")).await.unwrap();
    for base in [r"C:\Một", r"D:\Hai"] {
        let roots = StorageRoots::from_paths(FOLDERS.map(|f| Path::new(base).join(f)));
        ensure_roots(&pool, &roots).await.unwrap();
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT key, path FROM storage_locations ORDER BY key")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0], ("apps".into(), format!(r"{base}\Apps")));
        assert_eq!(rows[4], ("logs".into(), format!(r"{base}\Logs")));
    }
}
