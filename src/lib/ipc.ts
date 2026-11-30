import { invoke } from '@tauri-apps/api/core';

export interface AppErrorDto {
  code: string;
  message: string;
  retryable: boolean;
  details?: Record<string, unknown>;
}

export type Result<T> = { ok: true; data: T } | { ok: false; error: AppErrorDto };

function isAppErrorDto(value: unknown): value is AppErrorDto {
  if (typeof value !== 'object' || value === null) return false;
  const candidate = value as Partial<AppErrorDto>;
  return (
    typeof candidate.code === 'string' &&
    typeof candidate.message === 'string' &&
    typeof candidate.retryable === 'boolean'
  );
}

export function normalizeError(error: unknown): AppErrorDto {
  if (isAppErrorDto(error)) return error;
  if (error instanceof Error) {
    return { code: 'E-UI-000', message: error.message, retryable: false };
  }
  return { code: 'E-UI-000', message: 'Lỗi không xác định từ backend.', retryable: false };
}

function tauriReady(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function call<T>(command: string, args: Record<string, unknown> = {}): Promise<Result<T>> {
  // Tránh TypeError khó hiểu khi mở frontend bằng trình duyệt thường thay vì Tauri WebView.
  if (!tauriReady()) {
    return {
      ok: false,
      error: {
        code: 'E-UI-000',
        message: 'IPC chưa sẵn sàng: hãy mở app bằng `npm run tauri -- dev`, không phải trình duyệt.',
        retryable: false,
      },
    };
  }
  try {
    const data = await invoke<T>(command, args);
    return { ok: true, data };
  } catch (error) {
    return { ok: false, error: normalizeError(error) };
  }
}
