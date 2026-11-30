import { describe, expect, it } from 'vitest';
import {
  categoryLabel,
  currentVersionLabel,
  installTypeLabel,
  latestSourceLabel,
  latestVersionLabel,
  versionConfidenceLabel,
} from './display';

const base = {
  installType: 'unknown' as const,
  installedVersion: '2026.1.1',
  versionConfidence: 'medium' as const,
};

describe('installTypeLabel', () => {
  it('phân biệt portable và EXE installer', () => {
    expect(installTypeLabel({ ...base, installType: 'portable' })).toBe('Portable');
    expect(installTypeLabel({ ...base, installType: 'installer' })).toBe('Installer (EXE/MSI)');
    expect(installTypeLabel({ ...base, installType: 'msix' })).toBe('MSIX / AppX');
  });

  it('EXE không có portable marker thì hiện là EXE chưa phân loại', () => {
    expect(installTypeLabel({ ...base, executablePath: 'D:\\IDEs\\idea64.exe' })).toBe(
      'EXE (chưa phân loại)',
    );
  });

  it('không có đường dẫn thì không đoán là EXE', () => {
    expect(installTypeLabel(base)).toBe('Không rõ');
  });
});

describe('categoryLabel', () => {
  it('hiện nhóm folder lớn', () => {
    expect(categoryLabel('ide')).toBe('IDE');
    expect(categoryLabel('tool')).toBe('Tool');
    expect(categoryLabel(undefined)).toBe('Không rõ nhóm');
  });
});

describe('version labels', () => {
  it('hiện rõ version hiện tại trên máy', () => {
    expect(currentVersionLabel(base)).toBe('2026.1.1');
    expect(currentVersionLabel({ ...base, installedVersion: undefined })).toBe('Chưa xác định');
  });

  it('hiện rõ nguồn của version mới nhất', () => {
    expect(latestVersionLabel('1.2.0', 'local')).toBe('1.2.0');
    expect(latestVersionLabel(undefined, 'local')).toBe('Chưa có dữ liệu');
    expect(latestVersionLabel(undefined, 'web')).toBe('Không lấy được từ web');
  });

  it('không bao giờ ghi là web khi nguồn là local', () => {
    expect(latestSourceLabel('local')).toBe('Release cache trên máy (không gọi web)');
    expect(latestSourceLabel('web')).toBe('Web/provider (đã gọi network)');
    expect(latestSourceLabel(undefined)).toContain('Không có nguồn');
  });

  it('hiện độ tin cậy của version', () => {
    expect(versionConfidenceLabel(base)).toBe('Trung bình');
    expect(versionConfidenceLabel({ ...base, versionConfidence: 'high' })).toBe('Cao');
  });
});
