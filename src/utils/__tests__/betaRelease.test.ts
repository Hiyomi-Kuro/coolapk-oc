import { beforeEach, describe, expect, it, vi } from 'vitest';
import { checkLatestRelease, isNewerVersion, isVersionAllowedInChannel, versionFromAssetName } from '../updateChecker';

describe('测试版更新渠道', () => {
  beforeEach(() => vi.restoreAllMocks());
  const stable = { tag_name: 'v1.31.0', prerelease: false };
  const beta = { tag_name: 'v1.31.0-beta.101', prerelease: true };
  function mockReleases(releases: object[], latest = stable) {
    return vi.spyOn(globalThis, 'fetch').mockImplementation(async (url) => ({
      ok: true, json: async () => String(url).endsWith('/latest') ? latest : releases,
    } as Response));
  }
  it('正式版接替测试版，并忽略列表顺序、草稿及非版本标签', async () => {
    mockReleases([beta, { tag_name: 'nightly' }, { tag_name: 'v9.9.9', draft: true }]);
    expect((await checkLatestRelease('beta', { os: 'ios', arch: 'aarch64' })).latestVersion).toBe('v1.31.0');
    expect(isNewerVersion('1.31.0', '1.31.0-beta.101')).toBe(true);
    expect(isNewerVersion('1.31.0-beta.102', '1.31.0-beta.101')).toBe(true);
  });
  it('按版本比较数字 beta 编号，并拒绝未验证的 Android 资产', async () => {
    mockReleases([beta, { tag_name: 'v1.32.0-beta.9', prerelease: true }, {
      tag_name: 'v1.32.0-beta.101', prerelease: true,
      assets: [{ name: 'coolapk-v1.32.0-beta.101-android-arm64.apk', browser_download_url: 'apk-url' }],
    }]);
    const result = await checkLatestRelease('beta', { os: 'android', arch: 'aarch64' });
    expect(result.latestVersion).toBe('v1.32.0-beta.101');
    expect(result.installerUrl).toBeUndefined();
  });
  it('选择本仓库 Android 调试包并校验完整资产地址', async () => {
    const release = {
      tag_name: 'v1.32.0-debug', prerelease: false,
      assets: [{
        name: 'app-debug.apk',
        browser_download_url: 'https://github.com/Hiyomi-Kuro/coolapk-oc/releases/download/v1.32.0-debug/app-debug.apk',
      }],
    };
    mockReleases([release], release);
    const result = await checkLatestRelease('beta', { os: 'android', arch: 'aarch64' });
    expect(result.latestVersion).toBe('v1.32.0-debug');
    expect(result.installerUrl).toBe(release.assets[0].browser_download_url);
  });
  it('稳定渠道从正式版端点检查更新且拒绝预发布响应', async () => {
    const fetch = mockReleases([beta]);
    await checkLatestRelease('stable', { os: 'windows', arch: 'x86_64' });
    expect(fetch.mock.calls[0]?.[0]).toEqual(expect.stringContaining('/latest'));
    mockReleases([beta], beta);
    await expect(checkLatestRelease('stable', { os: 'windows', arch: 'x86_64' })).rejects.toThrow();
  });
  it('关闭测试渠道后拒绝测试版本，保留正式版本与调试版标签', () => {
    expect(isVersionAllowedInChannel('1.31.0-beta.101', 'stable')).toBe(false);
    expect(isVersionAllowedInChannel('1.31.0-debug', 'stable')).toBe(true);
    expect(isVersionAllowedInChannel('1.31.0', 'stable')).toBe(true);
    expect(isVersionAllowedInChannel('1.31.0-beta.101', 'beta')).toBe(true);
    expect(versionFromAssetName('coolapk-v1.31.0-beta.101-android-arm64.apk')).toBe('1.31.0-beta.101');
  });

  it('跳过缺少本仓库调试包的发布，选取可安装版本', async () => {
    mockReleases([{
      tag_name: 'v1.32.0-debug', prerelease: false,
      assets: [{ name: 'coolapk-desktop_1.32.0-debug_arm64-setup.exe', browser_download_url: 'arm64' }],
    }, {
      tag_name: 'v1.31.0-debug', prerelease: false,
      assets: [{
        name: 'app-debug.apk',
        browser_download_url: 'https://github.com/Hiyomi-Kuro/coolapk-oc/releases/download/v1.31.0-debug/app-debug.apk',
      }],
    }]);
    const result = await checkLatestRelease('beta', { os: 'android', arch: 'aarch64' });
    expect(result.latestVersion).toBe('v1.31.0-debug');
    expect(result.installerUrl).toBe('https://github.com/Hiyomi-Kuro/coolapk-oc/releases/download/v1.31.0-debug/app-debug.apk');
  });
});
