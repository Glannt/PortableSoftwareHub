

export interface StorageRootsDTO {
  apps: string;
  downloads: string;
  cache: string;
  backups: string;
  repository: string;
  logs: string;
}

export interface HealthDTO {
  ok: boolean;
  version: string;
  database: string;
  configPath: string;
  migrations: number;
}

export interface UsageStatsDTO {
  trackingEnabled: boolean;
  launches30d: number;
  activeMinutes30d: number;
  topApplications: Array<{ applicationId: string; launches: number; score: number }>;
}

// ---------------------------------------------------------------------------
// M3 — Provider framework, adoption & local version check
// ---------------------------------------------------------------------------

export type ProviderCapability =
  | 'search'
  | 'listInstalled'
  | 'resolveVersion'
  | 'listReleases'
  | 'download'
  | 'install'
  | 'update'
  | 'uninstall'
  | 'verifySignature';

export const CONSENT_CAPABILITIES: ProviderCapability[] = [
  'download',
  'install',
  'update',
  'uninstall',
];

export const CAPABILITY_LABELS: Record<ProviderCapability, string> = {
  search: 'Tìm kiếm',
  listInstalled: 'Đọc danh sách đã cài',
  resolveVersion: 'Đối chiếu version',
  listReleases: 'Xem releases',
  download: 'Tải xuống',
  install: 'Cài đặt',
  update: 'Cập nhật',
  uninstall: 'Gỡ cài đặt',
  verifySignature: 'Xác minh chữ ký',
};

export type TrustLevel = 'untrusted' | 'community' | 'trusted' | 'official';

export interface ProviderCapabilitiesDTO {
  search: boolean;
  listInstalled: boolean;
  resolveVersion: boolean;
  listReleases: boolean;
  download: boolean;
  install: boolean;
  update: boolean;
  uninstall: boolean;
  verifySignature: boolean;
}

export interface ProviderDescriptorDTO {
  id: string;
  code: string;
  displayName: string;
  kind: string;
  trustLevel: TrustLevel;
  enabled: boolean;
  capabilities: ProviderCapabilitiesDTO;
  grantedCapabilities: ProviderCapability[];
  adapterVersion: string;
  homepageUrl?: string;
}

export interface ProviderGrantRequestDTO {
  providerId: string;
  capability: ProviderCapability;
  allowed: boolean;
}

export interface WebUrlMappingDTO {
  appName: string;
  url: string;
}

export interface ProviderConfigDTO {
  allowlist: string[];
  allowFileUrlManifest: boolean;
  defaultTimeoutMs: number;
  webUrls: WebUrlMappingDTO[];
}

