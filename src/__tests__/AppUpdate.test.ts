import { flushPromises, mount } from '@vue/test-utils';
import { reactive } from 'vue';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  platform: { os: 'android', arch: 'aarch64' },
  distribution: vi.fn(),
  checkLatestRelease: vi.fn(),
  downloadUpdate: vi.fn(),
  installUpdate: vi.fn(),
  cleanup: vi.fn(),
  available: vi.fn(),
  installError: vi.fn(),
  quitApp: vi.fn(),
  flushSettings: vi.fn(),
  ignoreUpdateVersion: vi.fn(),
  removeUpdateTask: vi.fn(),
  storeTasks: [] as Array<{ id: string; kind: string; versionName: string }>,
  showToast: vi.fn(),
  desktopNotify: vi.fn(),
  push: vi.fn(),
  settings: {
    updateChannel: 'stable', ignoredUpdateVersion: '', ignoreAllUpdates: false,
    checkUpdateOnStartup: false, autoCleanCache: false, desktopNotifications: false,
    notifyDownloadComplete: true, updateSpeedLimitKBps: 0,
    updateDownloadRoute: 'auto', updateDownloadProxy: 'gh-proxy.com', updateDownloadCustomProxy: '',
  },
}));
vi.mock('../utils/platform', () => ({ getPlatformInfo: async () => mocks.platform }));
vi.mock('../utils/updateChecker', async (importOriginal) => ({
  ...await importOriginal<typeof import('../utils/updateChecker')>(),
  checkLatestRelease: mocks.checkLatestRelease,
}));
vi.mock('../api/coolapk', () => ({ CoolapkTauriAPI: {
  getUpdateDistribution: mocks.distribution, downloadUpdate: mocks.downloadUpdate,
  installUpdate: mocks.installUpdate, cleanupUpdatePackages: mocks.cleanup,
  isUpdatePackageAvailable: mocks.available, takeUpdateInstallError: mocks.installError,
  quitApp: mocks.quitApp,
} }));
vi.mock('../stores/auth', () => ({ useAuthStore: () => ({ initAuth: vi.fn() }) }));
vi.mock('../stores/settings', async () => {
  const { reactive } = await import('vue');
  mocks.settings = reactive(mocks.settings);
  return { useSettingsStore: () => ({
  settings: mocks.settings, flushSettings: mocks.flushSettings, refreshAutoZoom: vi.fn(),
  ignoreUpdateVersion: mocks.ignoreUpdateVersion, setIgnoreAllUpdates: vi.fn(),
}) };
});
// 更新器会把自己的下载任务镜像进下载中心；这里给出可操纵的 mock 接口，
// 用 storeTasks 模拟镜像列表，断言渠道/忽略版本时镜像记录被同步清理。
vi.mock('../stores/downloads', () => ({
  isUpdateTask: (task: { kind?: string } | null | undefined) => task?.kind === 'update',
  useDownloadStore: () => ({
    initialize: vi.fn(),
    // 用 getter 而非快照：用例内可替换成 reactive 数组来驱动镜像存在性 watcher。
    get tasks() { return mocks.storeTasks; },
    // 与真实 store 的 appendUpdate 一致：登记镜像时把记录推进任务列表。
    appendUpdate: vi.fn((input: { version: string }) => {
      const task = { id: 'update-task', kind: 'update', versionName: input.version };
      mocks.storeTasks.push(task);
      return task;
    }),
    updateUpdateProgress: vi.fn(),
    markUpdateReady: vi.fn(),
    markUpdateFailed: vi.fn(),
    removeUpdateTask: mocks.removeUpdateTask,
    isUpdateVersionDeleted: vi.fn(() => false),
    clearDeletedUpdateVersion: vi.fn(),
  }),
}));
vi.mock('../stores/pageTabs', () => ({ usePageTabsStore: () => ({ getGeneration: () => 0, syncRoute: vi.fn() }) }));
vi.mock('vue-router', () => ({
  useRoute: () => ({ path: '/home', fullPath: '/home' }),
  useRouter: () => ({ push: mocks.push }),
}));
vi.mock('../utils/toast', () => ({ showToast: mocks.showToast }));
vi.mock('../utils/desktopNotify', () => ({ desktopNotify: mocks.desktopNotify }));
vi.mock('../utils/routeTransition', () => ({
  officialFeedDetailEasing: 'linear(0 0%, 1 100%)',
  resolveRouteTransition: () => '',
  useSidebarTransition: () => ({ isSidebarTransitionActive: false, resetSidebarTransition: vi.fn() }),
}));
vi.mock('../utils/hotkeys', () => ({ registerGlobalHotkeys: () => vi.fn() }));
vi.mock('../utils/selection', () => ({ registerGlobalSelectionClear: () => vi.fn() }));
vi.mock('../utils/anchorClick', () => ({ handleAnchorClick: vi.fn() }));
vi.mock('../utils/diagnosticLogger', () => ({ logDiagnostic: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => vi.fn()) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(), isTauri: () => false }));
import App from '../App.vue';

function mountApp() {
  return mount(App, { global: { stubs: {
    AppShell: { template: '<div><slot /></div>' },
    AppDialog: { props: ['isOpen', 'title'], template: '<section v-if="isOpen"><h2>{{ title }}</h2><slot /></section>' },
    PublishDialog: true, ImageViewer: true, SearchCommand: true, LoginModal: true,
    AppConfirmHost: true, AppContextMenu: true, ShuzilmDeviceGuideModal: true, 'router-view': true,
  } } });
}

const APP_DEBUG_URL = 'https://github.com/Hiyomi-Kuro/coolapk-oc/releases/download/v9.9.9-debug/app-debug.apk';

function debugUpdateInfo(extra: Record<string, unknown> = {}) {
  return {
    hasNew: true,
    latestVersion: 'v9.9.9-debug',
    installerUrl: APP_DEBUG_URL,
    installerName: 'app-debug.apk',
    packageType: 'installer',
    releaseNotes: '更新说明',
    ...extra,
  };
}

describe('桌面自动更新交互', () => {
  let wrapper: ReturnType<typeof mountApp> | undefined;
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.storeTasks.length = 0;
    mocks.settings.updateChannel = 'stable';
    mocks.settings.updateDownloadRoute = 'auto';
    mocks.settings.updateDownloadProxy = 'gh-proxy.com';
    mocks.settings.updateDownloadCustomProxy = '';
    mocks.settings.ignoreAllUpdates = false;
    mocks.settings.ignoredUpdateVersion = '';
    mocks.platform.os = 'android';
    mocks.platform.arch = 'aarch64';
    mocks.distribution.mockResolvedValue('installer');
    mocks.installError.mockResolvedValue(null);
    mocks.cleanup.mockResolvedValue(undefined);
    mocks.available.mockResolvedValue(true);
    mocks.installUpdate.mockResolvedValue('started');
    mocks.flushSettings.mockResolvedValue(undefined);
    mocks.quitApp.mockResolvedValue(undefined);
    mocks.downloadUpdate.mockResolvedValue('/cache/app-debug-1-2.apk');
  });
  afterEach(() => { wrapper?.unmount(); wrapper = undefined; });

  it('恢复 Android app-debug.apk 待安装包并打开安装界面', async () => {
    const path = '/cache/app-debug-1-2.apk';
    localStorage.setItem('coolapk_pending_update', JSON.stringify({
      version: '9.9.9', path, fileName: 'app-debug.apk', packageType: 'installer', releaseNotes: '新版说明',
    }));
    wrapper = mountApp();
    await flushPromises();
    expect(wrapper.text()).toContain('更新包已下载');
    expect(wrapper.text()).toContain('新版说明');
    const install = wrapper.findAll('button').find((button) => button.text() === '打开安装界面')!;
    await install.trigger('click');
    await flushPromises();
    expect(mocks.installUpdate).toHaveBeenCalledWith(path, false);
    expect(mocks.quitApp).not.toHaveBeenCalled();
  });

  it.each([
    ['macos', 'aarch64', 'installer', '/cache/coolapk-desktop_9.9.9_aarch64.dmg', 'coolapk-desktop_9.9.9_aarch64.dmg'],
    ['linux', 'x86_64', 'portable', '/cache/coolapk-desktop_9.9.9_amd64.AppImage', 'coolapk-desktop_9.9.9_amd64.AppImage'],
    ['linux', 'x86_64', 'deb', '/cache/coolapk-desktop_9.9.9_amd64.deb', 'coolapk-desktop_9.9.9_amd64.deb'],
    ['android', 'aarch64', 'installer', '/cache/coolapk-v9.9.9-android-arm64.apk', 'coolapk-v9.9.9-android-arm64.apk'],
  ])('拒绝恢复身份不匹配的 %s %s %s 缓存包', async (os, arch, packageType, path, fileName) => {
    mocks.platform.os = os;
    mocks.platform.arch = arch;
    mocks.distribution.mockResolvedValue(packageType);
    localStorage.setItem('coolapk_pending_update', JSON.stringify({
      version: '9.9.9', path, fileName, packageType, releaseNotes: '上游说明',
    }));
    wrapper = mountApp();
    await flushPromises();
    expect(wrapper.text()).not.toContain('更新包已下载');
    expect(localStorage.getItem('coolapk_pending_update')).toBeNull();
    expect(mocks.installUpdate).not.toHaveBeenCalled();
  });

  it('下载完成但系统桌面通知关闭时，在安装弹窗内提示并可打开通知设置', async () => {
    mocks.checkLatestRelease.mockResolvedValue(debugUpdateInfo());
    mocks.settings.notifyDownloadComplete = true;
    mocks.settings.desktopNotifications = false;
    wrapper = mountApp();
    await flushPromises();
    window.dispatchEvent(new Event('check-for-update'));
    await flushPromises();
    await wrapper.findAll('button').find((button) => button.text().includes('后台下载更新'))!.trigger('click');
    await flushPromises();
    // 系统通知总开关关闭时不再尝试系统气泡，改为应用内提示并保留设置入口。
    expect(mocks.desktopNotify).not.toHaveBeenCalled();
    expect(mocks.showToast).not.toHaveBeenCalled();
    const hint = wrapper.get('.update-notification-hint');
    expect(hint.text()).toContain('系统桌面通知已关闭');
    await hint.get('button').trigger('click');
    expect(mocks.push).toHaveBeenCalledWith('/settings/notifications');
    expect(wrapper.text()).not.toContain('更新包已下载');
    expect(localStorage.getItem('coolapk_pending_update')).not.toBeNull();

    window.dispatchEvent(new Event('check-for-update'));
    await flushPromises();
    expect(wrapper.text()).toContain('更新包已下载');
    expect(wrapper.find('.update-notification-hint').exists()).toBe(false);
  });

  it('系统桌面通知开启时仍走系统气泡，不再额外弹应用内提示', async () => {
    mocks.checkLatestRelease.mockResolvedValue(debugUpdateInfo());
    mocks.settings.notifyDownloadComplete = true;
    mocks.settings.desktopNotifications = true;
    wrapper = mountApp();
    await flushPromises();
    window.dispatchEvent(new Event('check-for-update'));
    await flushPromises();
    await wrapper.findAll('button').find((button) => button.text().includes('后台下载更新'))!.trigger('click');
    await flushPromises();
    expect(mocks.desktopNotify).toHaveBeenCalledOnce();
    expect(mocks.showToast).not.toHaveBeenCalled();
    expect(wrapper.find('.update-notification-hint').exists()).toBe(false);
  });

  it('手动检查 Android 更新后可以下载并记录待安装包', async () => {
    mocks.checkLatestRelease.mockResolvedValue(debugUpdateInfo());
    wrapper = mountApp();
    await flushPromises();
    window.dispatchEvent(new Event('check-for-update'));
    await flushPromises();
    expect(mocks.checkLatestRelease).toHaveBeenCalledWith('stable', undefined, 'installer');
    await wrapper.findAll('button').find((button) => button.text().includes('后台下载更新'))!.trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('更新包已下载');
    expect(JSON.parse(localStorage.getItem('coolapk_pending_update')!)).toMatchObject({ version: '9.9.9-debug', packageType: 'installer' });
  });

  it('下载更新时透传下载线路与加速代理配置', async () => {
    mocks.settings.updateDownloadRoute = 'proxy';
    mocks.settings.updateDownloadProxy = 'custom';
    mocks.settings.updateDownloadCustomProxy = 'https://mirror.example.com/gh/';
    mocks.checkLatestRelease.mockResolvedValue(debugUpdateInfo());
    wrapper = mountApp();
    await flushPromises();
    window.dispatchEvent(new Event('check-for-update'));
    await flushPromises();
    await wrapper.findAll('button').find((button) => button.text().includes('后台下载更新'))!.trigger('click');
    await flushPromises();
    expect(mocks.downloadUpdate).toHaveBeenCalledWith(APP_DEBUG_URL, {
      speedLimitKbps: 0,
      route: 'proxy',
      proxy: 'custom',
      customProxy: 'https://mirror.example.com/gh/',
    });
  });

  it('远端返回上游桌面安装包时只显示手动下载提示，不自动下载或安装', async () => {
    mocks.platform.os = 'macos';
    mocks.platform.arch = 'aarch64';
    mocks.distribution.mockResolvedValue('installer');
    mocks.checkLatestRelease.mockResolvedValue({
      hasNew: true,
      latestVersion: 'v9.9.9',
      installerUrl: 'https://github.com/coolapk-desktop/coolapk-desktop/releases/download/v9.9.9/coolapk-desktop_9.9.9_aarch64.dmg',
      installerName: 'coolapk-desktop_9.9.9_aarch64.dmg',
      packageType: 'installer',
      releaseNotes: '上游更新说明',
      downloadUrl: 'https://github.com/Hiyomi-Kuro/coolapk-oc/releases',
    });
    wrapper = mountApp();
    await flushPromises();
    window.dispatchEvent(new Event('check-for-update'));
    await flushPromises();
    expect(wrapper.text()).toContain('发现新版本');
    expect(wrapper.text()).toContain('暂无通过 Coolapk OC 应用身份校验的自动更新包');
    expect(wrapper.findAll('button').some((button) => button.text().includes('后台下载更新'))).toBe(false);
    expect(mocks.downloadUpdate).not.toHaveBeenCalled();
    expect(mocks.installUpdate).not.toHaveBeenCalled();
  });

  it('安装前再次校验平台身份，不一致时取消安装并清理缓存', async () => {
    const path = '/cache/app-debug-1-2.apk';
    localStorage.setItem('coolapk_pending_update', JSON.stringify({
      version: '9.9.9', path, fileName: 'app-debug.apk', packageType: 'installer',
    }));
    wrapper = mountApp();
    await flushPromises();
    expect(wrapper.text()).toContain('更新包已下载');
    mocks.platform.os = 'macos';
    await wrapper.findAll('button').find((button) => button.text() === '打开安装界面')!.trigger('click');
    await flushPromises();
    expect(mocks.installUpdate).not.toHaveBeenCalled();
    expect(localStorage.getItem('coolapk_pending_update')).toBeNull();
    expect(wrapper.text()).toContain('更新包身份与当前 Coolapk OC 应用不匹配');
    expect(mocks.cleanup).toHaveBeenCalled();
  });

  it('安装授权取消时保留下载记录和当前应用', async () => {
    const path = '/cache/app-debug-1-2.apk';
    mocks.installUpdate.mockRejectedValue('用户取消管理员授权');
    localStorage.setItem('coolapk_pending_update', JSON.stringify({
      version: '9.9.9', path, fileName: 'app-debug.apk', packageType: 'installer',
    }));
    wrapper = mountApp();
    await flushPromises();
    await wrapper.findAll('button').find((button) => button.text() === '打开安装界面')!.trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('用户取消管理员授权');
    expect(mocks.quitApp).not.toHaveBeenCalled();
    expect(localStorage.getItem('coolapk_pending_update')).not.toBeNull();
  });

  it('在重新启动后显示更新助手的失败原因', async () => {
    mocks.platform.os = 'macos';
    mocks.platform.arch = 'aarch64';
    mocks.distribution.mockResolvedValue('installer');
    mocks.installError.mockResolvedValue('新版程序启动失败，已恢复旧版');
    wrapper = mountApp();
    await flushPromises();
    expect(wrapper.text()).toContain('已恢复旧版');
  });

  it('切回稳定版后清除已下载测试包并检查正式版', async () => {
    mocks.settings.updateChannel = 'beta';
    mocks.checkLatestRelease.mockResolvedValue({ hasNew: false, latestVersion: 'v1.30.0' });
    localStorage.setItem('coolapk_pending_update', JSON.stringify({
      version: '9.9.9-beta.1', path: '/cache/app-debug-1-2.apk', fileName: 'app-debug.apk', packageType: 'installer',
    }));
    wrapper = mountApp();
    await flushPromises();
    expect(wrapper.text()).toContain('更新包已下载');
    mocks.settings.updateChannel = 'stable';
    await flushPromises();
    expect(wrapper.text()).not.toContain('更新包已下载');
    expect(localStorage.getItem('coolapk_pending_update')).toBeNull();
    expect(mocks.checkLatestRelease).toHaveBeenCalledWith('stable', undefined, 'installer');
  });

  it('稳定渠道启动时不恢复缓存测试包', async () => {
    localStorage.setItem('coolapk_pending_update', JSON.stringify({
      version: '9.9.9-beta.1', path: '/cache/app-debug-1-2.apk', fileName: 'app-debug.apk', packageType: 'installer',
    }));
    wrapper = mountApp();
    await flushPromises();
    expect(wrapper.text()).not.toContain('更新包已下载');
    expect(localStorage.getItem('coolapk_pending_update')).toBeNull();
  });

  it('切换渠道后同步移除渠道不再允许的更新任务镜像', async () => {
    mocks.settings.updateChannel = 'beta';
    mocks.checkLatestRelease.mockResolvedValue(debugUpdateInfo({
      latestVersion: 'v9.9.9-beta.1',
      releaseNotes: '',
    }));
    wrapper = mountApp();
    await flushPromises();
    // 模拟下载期间下载中心里已建立的镜像记录。
    mocks.storeTasks.push({ id: 'update-task', kind: 'update', versionName: '9.9.9-beta.1' });
    mocks.settings.updateChannel = 'stable';
    await flushPromises();
    // 渠道切换属策略性清理：不写「用户删除」标记，切回原渠道后仍会自动提示。
    expect(mocks.removeUpdateTask).toHaveBeenCalledWith('update-task', false);
  });

  it('忽略该版本后同步移除对应更新任务镜像', async () => {
    // 无安装包时不会走静默后台下载，检查结果会以弹窗形式出现，才能点到「忽略此版本」。
    mocks.checkLatestRelease.mockResolvedValue(debugUpdateInfo({
      latestVersion: 'v9.9.9-debug',
      installerUrl: undefined,
      installerName: 'app-debug.apk',
    }));
    wrapper = mountApp();
    await flushPromises();
    window.dispatchEvent(new Event('check-for-update'));
    await flushPromises();
    mocks.storeTasks.push({ id: 'update-task', kind: 'update', versionName: '9.9.9-debug' });
    const ignoreButton = wrapper.findAll('button').find((button) => button.text() === '忽略此版本');
    expect(ignoreButton).toBeTruthy();
    await ignoreButton!.trigger('click');
    await flushPromises();
    // 渠道切换属策略性清理：不写「用户删除」标记，切回原渠道后仍会自动提示。
    expect(mocks.removeUpdateTask).toHaveBeenCalledWith('update-task', false);
  });

  it('下载期间删除更新镜像记录后，完成时不弹安装窗、不写待安装键并清理包文件', async () => {
    let finishDownload!: (path: string) => void;
    mocks.downloadUpdate.mockImplementation(() => new Promise<string>((resolve) => { finishDownload = resolve; }));
    mocks.checkLatestRelease.mockResolvedValue(debugUpdateInfo());
    wrapper = mountApp();
    await flushPromises();
    window.dispatchEvent(new Event('check-for-update'));
    await flushPromises();
    await wrapper.findAll('button').find((button) => button.text().includes('后台下载更新'))!.trigger('click');
    await flushPromises();
    // 用户在下载期间从下载中心删除了该更新任务的镜像记录。
    const index = mocks.storeTasks.findIndex((task) => task.id === 'update-task');
    if (index >= 0) mocks.storeTasks.splice(index, 1);
    finishDownload('/cache/app-debug-1-2.apk');
    await flushPromises();
    // 验收：不再弹「更新包已下载完成」，也不留下次启动会弹的待安装键；刚下载的包文件被清理。
    expect(wrapper.text()).not.toContain('更新包已下载');
    expect(localStorage.getItem('coolapk_pending_update')).toBeNull();
    expect(mocks.desktopNotify).not.toHaveBeenCalled();
    expect(mocks.showToast).not.toHaveBeenCalled();
    expect(mocks.cleanup).toHaveBeenCalledWith();
  });

  it('删除已就绪更新记录后，安装弹窗撤下且待安装键被清除', async () => {
    mocks.checkLatestRelease.mockResolvedValue(debugUpdateInfo());
    mocks.storeTasks = reactive([]);
    wrapper = mountApp();
    await flushPromises();
    window.dispatchEvent(new Event('check-for-update'));
    await flushPromises();
    await wrapper.findAll('button').find((button) => button.text().includes('后台下载更新'))!.trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('更新包已下载');
    expect(localStorage.getItem('coolapk_pending_update')).not.toBeNull();
    // 用户在下载中心删除这条更新记录 → 更新器同步放弃。
    mocks.storeTasks.splice(0, mocks.storeTasks.length);
    await flushPromises();
    expect(wrapper.text()).not.toContain('更新包已下载');
    expect(localStorage.getItem('coolapk_pending_update')).toBeNull();
  });

  it('重启恢复后删除更新记录，同步清理待安装包', async () => {
    const fileName = 'app-debug.apk';
    const path = '/cache/app-debug-1-2.apk';
    mocks.storeTasks = reactive([{ id: 'restored-update', kind: 'update', versionName: 'v9.9.9-debug' }]);
    localStorage.setItem('coolapk_pending_update', JSON.stringify({ version: '9.9.9-debug', path, fileName, packageType: 'installer' }));
    wrapper = mountApp();
    await flushPromises();
    expect(wrapper.text()).toContain('更新包已下载');
    mocks.cleanup.mockClear();
    mocks.storeTasks.splice(0);
    await flushPromises();
    expect(wrapper.text()).not.toContain('更新包已下载');
    expect(localStorage.getItem('coolapk_pending_update')).toBeNull();
    expect(mocks.cleanup).toHaveBeenCalledWith();
  });

  it('下载途中关闭测试渠道后，不保存测试包并重新检查正式版', async () => {
    let finishDownload!: (path: string) => void;
    mocks.downloadUpdate.mockImplementation(() => new Promise<string>((resolve) => { finishDownload = resolve; }));
    mocks.checkLatestRelease.mockImplementation(async (channel) => channel === 'beta' ? debugUpdateInfo({
      latestVersion: 'v9.9.9-beta.1',
    }) : { hasNew: false, latestVersion: 'v1.30.0' });
    wrapper = mountApp();
    await flushPromises();
    mocks.settings.updateChannel = 'beta';
    await flushPromises();
    expect(mocks.downloadUpdate).toHaveBeenCalledOnce();
    mocks.settings.updateChannel = 'stable';
    await flushPromises();
    finishDownload('/cache/app-debug-1-2.apk');
    await flushPromises();
    expect(localStorage.getItem('coolapk_pending_update')).toBeNull();
    expect(wrapper.text()).not.toContain('更新包已下载');
    expect(mocks.checkLatestRelease).toHaveBeenLastCalledWith('stable', undefined, 'installer');
  });
});
