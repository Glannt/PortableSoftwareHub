// Portal (CR-020, ADR-0010): kiểu dữ liệu và hàm thuần cho màn "Ứng dụng".

export interface ProductView {
  id: string;
  displayName: string;
  installedVersion?: string | null;
  latestVersion?: string | null;
  canInstall: boolean;
  canUpdate: boolean;
  canOpen: boolean;
}

export interface PortalView {
  accountId?: string | null;
  displayName?: string | null;
  expiresAt?: string | null;
  products: ProductView[];
}

export type ProductAction = 'install' | 'update' | 'open';

/** Nút hiển thị cho một sản phẩm, theo đúng cờ `can*` backend trả về. */
export function productActions(product: ProductView): ProductAction[] {
  const actions: ProductAction[] = [];
  if (product.canInstall) actions.push('install');
  if (product.canUpdate) actions.push('update');
  if (product.canOpen) actions.push('open');
  return actions;
}

const PORTAL_MESSAGES: Record<string, string> = {
  PORTAL_LOGIN_FAILED: 'Sai tài khoản hoặc mật khẩu.',
  PORTAL_LOGIN_LOCKED: 'Đăng nhập tạm thời bị khóa. Hãy thử lại sau.',
  PORTAL_ACCOUNT_BLOCKED: 'Tài khoản đã bị chặn. Hãy liên hệ quản trị viên.',
  PORTAL_NETWORK_UNAVAILABLE: 'Không kết nối được máy chủ cấp phép. Hãy thử lại sau.',
  PORTAL_DOCUMENT_INVALID: 'Dữ liệu tải về không hợp lệ nên đã bị bỏ qua.',
  PORTAL_SIGNED_OUT: 'Bạn chưa đăng nhập.',
  PORTAL_INSTALL_FAILED: 'Cài đặt không hoàn tất. Hãy thử lại.',
};

/** Câu tiếng Việt trung tính theo mã lỗi; mã khác dùng message backend (đã trung tính). */
export function portalErrorMessage(code: string, fallback: string): string {
  return PORTAL_MESSAGES[code] ?? fallback;
}

export function formatExpiry(iso?: string | null): string {
  if (!iso) return '—';
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return '—';
  return date.toLocaleString('vi-VN', { dateStyle: 'short', timeStyle: 'short' });
}
