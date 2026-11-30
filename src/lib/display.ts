import type { InstallationDTO, LatestVersionSource } from './types';

type InstallationLike = Pick<
  InstallationDTO,
  'installType' | 'executablePath' | 'installedVersion' | 'versionConfidence'
>;

const INSTALL_TYPE_LABELS: Record<InstallationDTO['installType'], string> = {
  portable: 'Portable',
  installer: 'Installer (EXE/MSI)',
  msix: 'MSIX / AppX',
  package_manager: 'Package manager',
  unknown: 'EXE (chưa phân loại)',
};

/** Nhãn loại cài đặt — luôn kèm căn cứ để user không nhầm EXE với Portable. */
export function installTypeLabel(item: InstallationLike): string {
  const label = INSTALL_TYPE_LABELS[item.installType] ?? 'Không rõ';
  if (item.installType === 'unknown' && !item.executablePath) return 'Không rõ';
  return label;
}

/** Phân biệt rõ version trên máy và version mới nhất lấy từ đâu. */
export function currentVersionLabel(item: InstallationLike): string {
  return item.installedVersion?.trim() || 'Chưa xác định';
}

export function latestVersionLabel(version?: string, source?: LatestVersionSource): string {
  if (!version?.trim()) {
    return source === 'web' ? 'Không lấy được từ web' : 'Chưa có dữ liệu';
  }
  return version;
}

const LATEST_SOURCE_LABELS: Record<LatestVersionSource, string> = {
  none: 'Không có nguồn — chưa đối chiếu được',
  local: 'Release cache trên máy (không gọi web)',
  web: 'Web/provider (đã gọi network)',
};

export function latestSourceLabel(source?: LatestVersionSource): string {
  return LATEST_SOURCE_LABELS[source ?? 'none'] ?? LATEST_SOURCE_LABELS.none;
}

/** Nhãn folder lớn dùng để gom app (IDEs / Tools / Browsers). */
export function categoryLabel(category?: string): string {
  const labels: Record<string, string> = {
    ide: 'IDE',
    browser: 'Browser',
    tool: 'Tool',
    unknown: 'Không rõ nhóm',
  };
  return labels[category ?? 'unknown'] ?? 'Không rõ nhóm';
}

/** Nhãn độ tin cậy của version đọc được từ PE/registry. */
export function versionConfidenceLabel(item: InstallationLike): string {
  const labels = { high: 'Cao', medium: 'Trung bình', low: 'Thấp', unknown: 'Không rõ' };
  return labels[item.versionConfidence] ?? 'Không rõ';
}
