//! Trang Cài đặt: theme, thư mục lưu trữ, quyền riêng tư, quyền provider, kiểm manifest.

use super::{run_async, shell};
use crate::{
    config::{self, CloseAction, StorageRoots, ThemeMode},
    domain::provider::{ProviderCapability, ProviderDescriptor, ProviderGrantRequest},
    error::{AppErrorDto, AppResult, CommandResult},
    services,
    state::AppState,
    view_model, AppWindow, GrantRow, SettingsData, Theme,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::path::PathBuf;
use tokio::runtime::Handle;

pub fn wire(window: &AppWindow, rt: &Handle, state: &AppState) {
    let data = window.global::<SettingsData>();

    data.on_set_theme({
        let (weak, rt, state) = (window.as_weak(), rt.clone(), state.clone());
        move |mode| {
            let Some(w) = weak.upgrade() else { return };
            let theme = match mode {
                1 => ThemeMode::Light,
                2 => ThemeMode::Dark,
                _ => ThemeMode::System,
            };
            w.global::<Theme>().set_mode(mode.clamp(0, 2));
            shell::sync_window_theme(&w);
            let state = state.clone();
            run_async(
                &rt,
                weak.clone(),
                async move {
                    let mut config = state.config.write().await;
                    config::save_theme(&state.config_path, &mut config, theme)
                },
                |w, r| {
                    if let Err(e) = r {
                        tracing::warn!(%e, "saving theme failed");
                        set_message(w, "Không lưu được giao diện.");
                    }
                },
            );
        }
    });

    data.on_save_roots({
        let (weak, rt, state) = (window.as_weak(), rt.clone(), state.clone());
        move |paths| {
            let saved: Vec<SharedString> = paths.iter().collect();
            let p: Vec<PathBuf> = saved.iter().map(|s| PathBuf::from(s.as_str())).collect();
            let Ok([apps, downloads, cache, backups, repository, logs]) =
                <[PathBuf; 6]>::try_from(p)
            else {
                return;
            };
            let roots = StorageRoots {
                apps,
                downloads,
                cache,
                backups,
                repository,
                logs,
            };
            let state = state.clone();
            run_async(
                &rt,
                weak.clone(),
                async move { services::storage_set_roots(&state, roots).await },
                move |w, r| apply_saved_roots(w, saved, r),
            );
        }
    });

    data.on_set_tracking({
        let (weak, rt, state) = (window.as_weak(), rt.clone(), state.clone());
        move |on| {
            let state = state.clone();
            run_async(
                &rt,
                weak.clone(),
                async move { services::analytics_set_tracking(&state, on).await },
                move |w, r| match r {
                    Ok(()) => w.global::<SettingsData>().set_tracking(on),
                    Err(e) => set_message(w, &view_model::error_message(&e.code)),
                },
            );
        }
    });

    data.on_set_grant({
        let (weak, rt, state) = (window.as_weak(), rt.clone(), state.clone());
        move |provider_id, capability, allowed| {
            let Some(w) = weak.upgrade() else { return };
            let Some(cap) = ProviderCapability::parse(&capability) else {
                return;
            };
            let name = provider_name(&w, &provider_id);
            let ok = format!(
                "Đã {} {} cho {name}.",
                if allowed { "cấp" } else { "thu hồi" },
                capability_label(cap)
            );
            let fail = format!("Không cập nhật được quyền của {name}.");
            let request = ProviderGrantRequest {
                provider_id: provider_id.into(),
                capability: cap,
                allowed,
            };
            let state = state.clone();
            run_async(
                &rt,
                weak.clone(),
                async move {
                    services::provider_set_grant(&state, request).await?;
                    services::provider_list(&state).await
                },
                move |w, r| apply_grants(w, r, &ok, &fail),
            );
        }
    });

    data.on_revoke({
        let (weak, rt, state) = (window.as_weak(), rt.clone(), state.clone());
        move |provider_id| {
            let Some(w) = weak.upgrade() else { return };
            let name = provider_name(&w, &provider_id);
            let ok = format!("Đã thu hồi mọi quyền của {name}.");
            let fail = format!("Không thu hồi được quyền của {name}.");
            let state = state.clone();
            run_async(
                &rt,
                weak.clone(),
                async move {
                    services::provider_revoke_grants(&state, provider_id.into()).await?;
                    services::provider_list(&state).await
                },
                move |w, r| apply_grants(w, r, &ok, &fail),
            );
        }
    });

    wire_manifest(window, {
        let (weak, rt, state) = (window.as_weak(), rt.clone(), state.clone());
        move |manifest| {
            let state = state.clone();
            run_async(
                &rt,
                weak.clone(),
                async move { services::provider_validate_manifest(&state, manifest).await },
                |w, r| {
                    let data = w.global::<SettingsData>();
                    match r {
                        Ok(()) => {
                            data.set_manifest_state("valid".into());
                            data.set_message("".into());
                        }
                        Err(e) => {
                            data.set_manifest_state("invalid".into());
                            data.set_message(format!("{} — {}", e.code, e.message).into());
                        }
                    }
                },
            );
        }
    });

    load(window, rt, state);
}

/// Gắn `validate-manifest`: JSON hỏng thì báo `E-PROV-003` ngay, JSON hợp lệ thì chuyển cho `validate`.
pub fn wire_manifest(window: &AppWindow, validate: impl Fn(serde_json::Value) + 'static) {
    let weak = window.as_weak();
    window
        .global::<SettingsData>()
        .on_validate_manifest(move |text| {
            let Some(w) = weak.upgrade() else { return };
            match serde_json::from_str(&text) {
                Ok(manifest) => validate(manifest),
                Err(_) => {
                    let data = w.global::<SettingsData>();
                    data.set_manifest_state("invalid".into());
                    data.set_message("E-PROV-003 — Manifest không phải JSON hợp lệ.".into());
                }
            }
        });
}

/// Gắn mục "Khi đóng cửa sổ". `save` chạy ngay trên luồng giao diện: hộp thoại đóng lưu xong là thoát,
/// lưu ở nền thì có thể bị cắt ngang. `close-action` chỉ đổi khi lưu được nên luôn là giá trị trong tệp.
pub fn wire_close_action(
    window: &AppWindow,
    stored: CloseAction,
    save: impl Fn(CloseAction) -> AppResult<()> + 'static,
) {
    let data = window.global::<SettingsData>();
    data.set_close_action(stored as i32);
    let weak = window.as_weak();
    data.on_save_close_action(move |action| {
        let Some(w) = weak.upgrade() else {
            return false;
        };
        let saved = save(close_action(action));
        match &saved {
            Ok(()) => w.global::<SettingsData>().set_close_action(action),
            Err(e) => {
                tracing::warn!(%e, "saving close action failed");
                set_message(&w, "Không lưu được lựa chọn khi đóng cửa sổ.");
            }
        }
        saved.is_ok()
    });
}

/// Số trong giao diện là thứ tự của `CloseAction`.
pub(super) fn close_action(value: i32) -> CloseAction {
    match value {
        1 => CloseAction::Tray,
        2 => CloseAction::Quit,
        _ => CloseAction::Ask,
    }
}

fn load(window: &AppWindow, rt: &Handle, state: &AppState) {
    let state = state.clone();
    run_async(
        rt,
        window.as_weak(),
        async move {
            (
                services::storage_get_roots(&state).await,
                services::analytics_usage_stats(&state).await,
                services::provider_list(&state).await,
            )
        },
        |w, (roots, stats, providers)| {
            let data = w.global::<SettingsData>();
            match roots {
                Ok(r) => {
                    let paths: Vec<SharedString> = [
                        r.apps,
                        r.downloads,
                        r.cache,
                        r.backups,
                        r.repository,
                        r.logs,
                    ]
                    .iter()
                    .map(|p| p.display().to_string().into())
                    .collect();
                    data.set_roots(ModelRc::new(VecModel::from(paths)));
                }
                Err(e) => tracing::warn!(code = %e.code, "storage_get_roots failed"),
            }
            match stats {
                Ok(s) => data.set_tracking(s.tracking_enabled),
                Err(e) => tracing::warn!(code = %e.code, "analytics_usage_stats failed"),
            }
            match providers {
                Ok(list) => data.set_grants(grant_rows(&list)),
                Err(e) => tracing::warn!(code = %e.code, "provider_list failed"),
            }
        },
    );
}

/// Kết quả "Lưu cấu hình". Thành công thì `roots` giữ giá trị vừa lưu, vì trang được dựng lại mỗi lần mở.
pub fn apply_saved_roots(w: &AppWindow, saved: Vec<SharedString>, result: CommandResult<()>) {
    match result {
        Ok(()) => {
            w.global::<SettingsData>()
                .set_roots(ModelRc::new(VecModel::from(saved)));
            set_message(w, "Đã lưu.");
        }
        // Lỗi kiểm đường dẫn có lý do tiếng Việt từ backend: hiện nguyên.
        Err(e) => set_message(w, &format!("{} — {}", e.code, e.message)),
    }
}

fn apply_grants(
    w: &AppWindow,
    result: CommandResult<Vec<ProviderDescriptor>>,
    ok: &str,
    fail: &str,
) {
    match result {
        Ok(list) => {
            w.global::<SettingsData>().set_grants(grant_rows(&list));
            set_message(w, ok);
        }
        Err(AppErrorDto { code, .. }) => {
            tracing::warn!(%code, "provider grant change failed");
            set_message(w, fail);
        }
    }
}

/// Mỗi capability cần consent mà provider khai báo là một dòng; provider không có thì một dòng rỗng.
fn grant_rows(providers: &[ProviderDescriptor]) -> ModelRc<GrantRow> {
    let mut rows = Vec::new();
    for p in providers {
        let row = |capability: &str, label: &str, granted: bool| GrantRow {
            provider_id: p.id.as_str().into(),
            name: p.display_name.as_str().into(),
            trust: p.trust_level.as_str().into(),
            capability: capability.into(),
            label: label.into(),
            granted,
        };
        let caps: Vec<_> = ProviderCapability::ALL
            .into_iter()
            .filter(|&c| c.requires_consent() && p.capabilities.has(c))
            .collect();
        if caps.is_empty() {
            rows.push(row("", "", false));
        }
        for c in caps {
            rows.push(row(
                c.as_str(),
                capability_label(c),
                p.granted_capabilities.contains(&c),
            ));
        }
    }
    ModelRc::new(VecModel::from(rows))
}

/// Nhãn quyền, chép từ giao diện Vue cũ.
fn capability_label(cap: ProviderCapability) -> &'static str {
    match cap {
        ProviderCapability::Search => "Tìm kiếm",
        ProviderCapability::ListInstalled => "Đọc danh sách đã cài",
        ProviderCapability::ResolveVersion => "Đối chiếu version",
        ProviderCapability::ListReleases => "Xem releases",
        ProviderCapability::Download => "Tải xuống",
        ProviderCapability::Install => "Cài đặt",
        ProviderCapability::Update => "Cập nhật",
        ProviderCapability::Uninstall => "Gỡ cài đặt",
        ProviderCapability::VerifySignature => "Xác minh chữ ký",
    }
}

fn provider_name(w: &AppWindow, provider_id: &str) -> String {
    w.global::<SettingsData>()
        .get_grants()
        .iter()
        .find(|r| r.provider_id == provider_id)
        .map_or_else(|| provider_id.to_string(), |r| r.name.into())
}

fn set_message(w: &AppWindow, text: &str) {
    w.global::<SettingsData>().set_message(text.into());
}
