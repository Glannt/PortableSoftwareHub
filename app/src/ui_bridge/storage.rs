//! Mục "Thư mục lưu trữ" của trang Cài đặt: chọn thư mục, xem trước, xác nhận, chuyển.

use super::{apps::OpFuture, run_async, shell};
use crate::{
    application::storage::{Action, MovePreview, MoveReport},
    error::{AppError, AppResult, CommandResult},
    infrastructure::folder_dialog,
    services::{self, StorageChoice},
    state::AppState,
    view_model, Admin, AppWindow, MoveRow, MoveStage, PathParts, Portal, SettingsData, StorageRow,
};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::runtime::Handle;

pub type Progress = Box<dyn Fn(f32) + Send>;

/// Các thao tác mà mục này gọi; bản thật là `services::storage_*`, test thay bằng mock.
pub trait StorageOps: Send + Sync {
    fn roots(&self) -> OpFuture<Vec<(PathBuf, bool)>>;
    /// `owner`: HWND của cửa sổ Hub. `None`: người dùng bấm hủy.
    fn pick(&self, owner: Option<isize>) -> OpFuture<Option<PathBuf>>;
    fn preview(&self, choice: StorageChoice) -> OpFuture<MovePreview>;
    fn run(&self, choice: StorageChoice, progress: Progress) -> OpFuture<MoveReport>;
}

struct Services(AppState);

impl StorageOps for Services {
    fn roots(&self) -> OpFuture<Vec<(PathBuf, bool)>> {
        let state = self.0.clone();
        Box::pin(async move { services::storage_roots(&state).await })
    }
    fn pick(&self, owner: Option<isize>) -> OpFuture<Option<PathBuf>> {
        Box::pin(async move {
            let picked = tokio::task::spawn_blocking(move || folder_dialog::pick(owner)).await;
            let picked = picked.map_err(std::io::Error::other).and_then(|p| {
                // Mã lỗi COM chỉ có ích trong nhật ký.
                p.inspect_err(|error| tracing::warn!(%error, "folder dialog failed"))
                    .map_err(std::io::Error::other)
            });
            Ok(picked.map_err(AppError::from)?)
        })
    }
    fn preview(&self, choice: StorageChoice) -> OpFuture<MovePreview> {
        let state = self.0.clone();
        Box::pin(async move { services::storage_preview(&state, choice).await })
    }
    fn run(&self, choice: StorageChoice, progress: Progress) -> OpFuture<MoveReport> {
        let state = self.0.clone();
        Box::pin(async move { services::storage_move(&state, choice, progress).await })
    }
}

pub fn wire(window: &AppWindow, rt: &Handle, state: &AppState) {
    wire_with(window, rt, Arc::new(Services(state.clone())));
}

/// `wire` với các thao tác `ops`.
pub fn wire_with(window: &AppWindow, rt: &Handle, ops: Arc<dyn StorageOps>) {
    let data = window.global::<SettingsData>();
    load(window, rt, &ops);

    // Lựa chọn đang được hỏi trong hộp thoại xác nhận.
    let asked: Arc<Mutex<Option<StorageChoice>>> = Arc::default();

    data.on_change_root({
        let (weak, rt, ops, asked) = (window.as_weak(), rt.clone(), ops.clone(), asked.clone());
        move |root| {
            let Some(w) = weak.upgrade() else { return };
            let data = w.global::<SettingsData>();
            if data.get_move_stage() != MoveStage::Idle {
                return;
            }
            data.set_move_stage(MoveStage::Choosing);
            let root = usize::try_from(root).ok();
            let owner = shell::native_handle(&w);
            let (ops, asked) = (ops.clone(), asked.clone());
            let choose = async move {
                let Some(picked) = ops.pick(owner).await? else {
                    return Ok(None);
                };
                let choice = StorageChoice { root, picked };
                let preview = ops.preview(choice.clone()).await?;
                Ok(Some((choice, preview)))
            };
            run_async(&rt, weak.clone(), choose, move |w, r| match r {
                Ok(Some((choice, preview))) => {
                    show_preview(w, choice.root, &preview);
                    *asked.lock().unwrap_or_else(|e| e.into_inner()) = Some(choice);
                }
                Ok(None) => w.global::<SettingsData>().set_move_stage(MoveStage::Idle),
                Err(e) => show_result(w, Err(e)),
            });
        }
    });

    data.on_confirm_move({
        let (weak, rt) = (window.as_weak(), rt.clone());
        move || {
            let Some(w) = weak.upgrade() else { return };
            let data = w.global::<SettingsData>();
            let (portal, admin) = (w.global::<Portal>(), w.global::<Admin>());
            // Đang cài app hay cập nhật Hub: chúng ghi vào chính các thư mục này.
            if portal.get_busy() || admin.get_busy() || data.get_move_stage() != MoveStage::Confirm
            {
                return;
            }
            let Some(choice) = asked.lock().unwrap_or_else(|e| e.into_inner()).take() else {
                return;
            };
            // `Portal.busy` cũng là thứ chặn thoát Hub.
            portal.set_busy(true);
            admin.set_busy(true);
            data.set_move_progress(0.0);
            data.set_move_stage(MoveStage::Moving);
            let run = ops.run(choice, progress_to(weak.clone()));
            let (rt, ops) = (rt.clone(), ops.clone());
            run_async(&rt.clone(), weak.clone(), run, move |w, r| {
                w.global::<Portal>().set_busy(false);
                w.global::<Admin>().set_busy(false);
                show_result(w, r);
                load(w, &rt, &ops);
            });
        }
    });
}

/// Báo tiến độ về giao diện, mỗi phần trăm một lần.
fn progress_to(weak: slint::Weak<AppWindow>) -> Progress {
    let shown = Cell::new(0);
    Box::new(move |done| {
        let percent = (done * 100.0) as i32;
        if shown.replace(percent) != percent {
            let _ = weak
                .upgrade_in_event_loop(move |w| w.global::<SettingsData>().set_move_progress(done));
        }
    })
}

fn load(window: &AppWindow, rt: &Handle, ops: &Arc<dyn StorageOps>) {
    run_async(rt, window.as_weak(), ops.roots(), |w, r| match r {
        Ok(roots) => {
            let rows = roots.iter().map(|(path, missing)| StorageRow {
                path: shown(path),
                missing: *missing,
            });
            let rows: Vec<StorageRow> = rows.collect();
            w.global::<SettingsData>()
                .set_roots(ModelRc::new(VecModel::from(rows)));
        }
        Err(e) => tracing::warn!(code = %e.code, "reading storage folders failed"),
    });
}

/// Mở hộp thoại xác nhận. Đổi một mục thì chỉ hiện mục đó; đổi cả sáu thì hiện cả mục không đổi.
pub fn show_preview(w: &AppWindow, root: Option<usize>, preview: &MovePreview) {
    let data = w.global::<SettingsData>();
    let names = data.get_root_names();
    let rows: Vec<MoveRow> = preview
        .roots
        .iter()
        .enumerate()
        .filter(|(i, _)| root.is_none_or(|root| root == *i))
        .map(|(i, r)| MoveRow {
            label: names.row_data(i).unwrap_or_default().label,
            from: shown(&r.from),
            to: if r.action == Action::Unchanged {
                PathParts::default()
            } else {
                shown(&r.to)
            },
            note: view_model::move_note(r).into(),
        })
        .collect();
    data.set_move_rows(ModelRc::new(VecModel::from(rows)));
    data.set_move_summary(view_model::move_summary(preview).into());
    data.set_move_notes(view_model::move_warnings(preview).into());
    data.set_move_stage(MoveStage::Confirm);
}

pub fn show_result(w: &AppWindow, result: CommandResult<MoveReport>) {
    let data = w.global::<SettingsData>();
    data.set_move_failed(result.is_err());
    let text = match result {
        Ok(report) => {
            // Lời dặn trong bản xem trước vẫn đúng sau khi chuyển.
            let mut lines = vec![data.get_move_notes().to_string()];
            lines.extend(view_model::leftovers(&report.left));
            lines.retain(|line| !line.is_empty());
            lines.join("\n\n")
        }
        Err(e) => view_model::storage_error(&e),
    };
    data.set_move_result(text.into());
    data.set_move_stage(MoveStage::Done);
}

/// Kết quả dọn lần chuyển bị ngắt giữa chừng, nếu có gì cần nói với người dùng.
pub fn show_recovery(w: &AppWindow, recovered: AppResult<MoveReport>) {
    let text = match recovered {
        Ok(report) => {
            let Some(text) = view_model::leftovers(&report.left) else {
                return;
            };
            text
        }
        Err(e) => {
            tracing::error!(%e, "an interrupted storage move is not settled");
            view_model::storage_error(&e.into())
        }
    };
    w.global::<SettingsData>().set_message(text.as_str().into());
    w.global::<Portal>().set_error(text.into());
}

fn shown(path: &Path) -> PathParts {
    let (head, tail) = view_model::split_path(path);
    PathParts {
        head: head.into(),
        tail: tail.into(),
    }
}
