export type InstallType = 'portable' | 'installer' | 'msix' | 'package_manager' | 'unknown';
export type ManagementStatus =
  | 'discovered'
  | 'pending_adoption'
  | 'managed'
  | 'external'
  | 'unmanaged';
export type VersionConfidence = 'high' | 'medium' | 'low' | 'unknown';
export type UpdateCapability = 'supported' | 'conditional' | 'unsupported' | 'unknown';

export interface InstallationDTO {
  id: string;
  applicationId: string;
  applicationName: string;
  /** ide | browser | tool | unknown — từ catalog hoặc folder chứa app. */
  category?: string;
  installPath: string;
  executablePath?: string;
  installType: InstallType;
  managementStatus: ManagementStatus;
  installedVersion?: string;
  versionConfidence: VersionConfidence;
  providerId?: string;
  packageId?: string;
  updateCapability: UpdateCapability;
  lastScannedAt?: string;
}

export type ScanMode = 'quick' | 'deep' | 'incremental' | 'targeted' | 'removable';

export interface ScanSessionDTO {
  id: string;
  mode: ScanMode;
  status: 'queued' | 'running' | 'paused' | 'completed' | 'cancelled' | 'failed';
  targetPath?: string;
  startedAt?: number;
  finishedAt?: number;
  filesSeen: number;
  findingsCount: number;
}

export interface FindingDTO {
  id: string;
  sessionId: string;
  source: string;
  rawName: string;
  rawPath?: string;
  confidence: 'high' | 'medium' | 'low' | 'unknown';
  confidenceScore: number;
  status: 'unresolved' | 'linked' | 'rejected' | 'needs_review';
  applicationId?: string;
  installationId?: string;
  version?: string;
  evidence: Record<string, unknown>;
}

export interface ScanProgressDTO {
  sessionId: string;
  stage: 'inventory' | 'deep' | 'enrichment' | 'reconciliation';
  target?: string;
  status: string;
  filesSeen: number;
  findings: number;
}

export interface ScanReportDTO {
  sessionId: string;
  status: string;
  filesSeen: number;
  findings: number;
  errors: Record<string, number>;
  perDrive: Array<{
    volume: string;
    status: string;
    filesSeen: number;
    findings: number;
  }>;
}

export interface StartScanRequestDTO {
  mode: ScanMode;
  targets?: string[];
  maxDepth?: number;
  exclusions?: string[];
}

/// Cấu hình scan từ backend; `quickOnStartup` bật inventory registry/AppX lúc mở app.
export interface ScanConfigDTO {
  quickOnStartup: boolean;
  deepSchedule: string;
  maxConcurrency: number;
  exclusions: string[];
  targets: string[];
}

export interface ScanMappingRequestDTO {
  findingId: string;
  applicationId?: string;
  installationId?: string;
}

export interface StorageProfileDTO {
  appKey: string;
  displayName: string;
  installedPaths: string[];
  portablePaths: string[];
  note: string;
}

export interface MappingSuggestionDTO {
  applicationId?: string;
  installationId?: string;
  displayName: string;
  reason: string;
  source: 'identifier' | 'installation' | 'builtin-catalog' | string;
  score: number;
  storageProfile?: StorageProfileDTO;
}

export interface RepositoryDTO {
  id: string;
  providerId: string;
  name: string;
  url: string;
  kind: 'builtin' | 'custom' | 'catalog';
  trustLevel: 'official' | 'trusted' | 'community' | 'untrusted';
  enabled: boolean;
}

export interface UpdateJobDTO {
  id: string;
  installationId: string;
  state: string;
  fromVersion?: string;
  toVersion?: string;
  errorCode?: string;
  createdAt: number;
  signatureStatus?: string;
  actualSha256?: string;
  stagingPath?: string;
  commandPreview?: string[];
}

export type InstallerKindDTO = 'msi' | 'inno' | 'nsis';

export interface UpdatePreviewDTO {
  installationId: string;
  applicationName: string;
  currentVersion?: string;
  latestVersion?: string;
  downloadUrl?: string;
  expectedSha256?: string;
  installerKind: InstallerKindDTO;
  /// Argv chính xác sẽ chạy — chỉ preview, backend chưa thực thi.
  commandPreview: string[];
  blockers: string[];
  canInstall: boolean;
  providerId?: string;
}

export interface UpdatePrepareRequestDTO {
  installationId: string;
  consent: boolean;
  installerKind: InstallerKindDTO;
  /// Hash do user dán từ nguồn chính thức nếu asset không có.
  expectedSha256?: string;
}

export interface UpdateExecuteRequestDTO {
  jobId: string;
  /// Xác nhận lại ngay trước khi spawn installer.
  consent: boolean;
}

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

export interface CapabilityCheckDTO {
  providerId: string;
  capability: ProviderCapability;
  allowed: boolean;
  reason: string;
}

export interface ProviderStrategyDTO {
  providerId: string;
  providerName: string;
  capability: ProviderCapability;
  score: number;
  reason: string;
  requiresElevation: boolean;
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

export interface ProcessRequestDTO {
  executable: string;
  args?: string[];
  workingDirectory?: string;
  timeoutMs?: number;
  requiresElevation?: boolean;
}

export interface ProcessResultDTO {
  exitCode: number | null;
  stdout: string;
  stderr: string;
  durationMs: number;
}

export interface CliRunDTO {
  operationId: string;
  result: ProcessResultDTO;
}

export interface AdoptionPreviewDTO {
  installationId: string;
  applicationId: string;
  applicationName: string;
  installPath: string;
  identityConfidence: 'high' | 'medium' | 'low';
  providerId?: string;
  packageId?: string;
  detectedUpdater?: string;
  instances: string[];
  userDataPaths: string[];
  grantedCapabilities: ProviderCapability[];
  availableCapabilities: ProviderCapability[];
  requiresElevation: boolean;
  warnings: string[];
}

export interface AdoptRequestDTO {
  installationId: string;
  capabilities: ProviderCapability[];
  consent: boolean;
}

export interface AdoptionRecordDTO {
  id: string;
  installationId: string;
  state: string;
  grantedCapabilities: ProviderCapability[];
  consentedAt?: number | null;
  managementStatus: string;
}

export type VersionCheckState =
  | 'unknown'
  | 'up_to_date'
  | 'update_available'
  | 'unsupported'
  | 'manual';

export type LatestVersionSource = 'none' | 'local' | 'web';

export interface VersionCheckDTO {
  installationId: string;
  state: VersionCheckState;
  currentVersion?: string;
  latestVersion?: string;
  latestSource: LatestVersionSource;
  changelog?: string;
  strategyIds: string[];
  providerId?: string;
  reason: string;
}
