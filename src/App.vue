<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onMounted, onUnmounted, ref, watch, type Component } from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';
import appIcon from '../src-tauri/icons/128x128.png';
import { ElMessage, ElMessageBox, ElConfigProvider } from 'element-plus';
import zhCn from 'element-plus/es/locale/lang/zh-cn';
import {
  getConfig,
  saveConfig,
  checkAdmin,
  restartAsAdmin,
  shouldPromptAdmin,
  showWidget,
  hideWidget,
  setWindowTheme,
  onAdaptersChanged,
  onMainVisibilityChanged,
  onTrafficMonitorChanged,
  onWidgetAdapterChanged,
  onConfigChanged,
  getAutostart,
  setAutostart,
  emitConfigChanged,
  openDevTools,
  checkUpdate,
  listSystemFonts,
  setSystemStatusActive,
} from '@/api/ipc';
import type { UpdateInfo } from '@/types';
import {
  appConfig,
  adapters,
  currentName,
  refreshAdapters,
  applyAdapterSnapshot,
  normalizeConfig,
} from '@/composables/useStore';
import { useScopedListeners } from '@/composables/useScopedListeners';
import AdapterList from '@/components/AdapterList.vue';
import TrafficMonitor from '@/components/TrafficMonitor.vue';
import SystemStatus from '@/components/SystemStatus.vue';
import AdapterDetail from '@/components/AdapterDetail.vue';
import CompactTooltip from '@/components/CompactTooltip.vue';
import wechatDonationQr from '@/assets/donation/wechat-qr.png';
import alipayDonationQr from '@/assets/donation/alipay-qr.png';
import catAnimation from '@/assets/cat-animation.svg';
import supportCat from '@/assets/support-cat.svg';

import {
  Setting,
  Sunny,
  Moon,
  Refresh,
  Monitor,
  Timer,
  DataLine,
  Cpu,
  Connection,
  Close,
  Minus,
  FullScreen,
  CopyDocument,
  Download,
  Check,
} from '@element-plus/icons-vue';

const Diagnostics = defineAsyncComponent(() => import('@/components/Diagnostics.vue'));
const CommonDns = defineAsyncComponent(() => import('@/components/CommonDns.vue'));
const NetworkScan = defineAsyncComponent(() => import('@/components/NetworkScan.vue'));
const UpdateDialog = defineAsyncComponent(() => import('@/components/UpdateDialog.vue'));
const CustomColorEntry = defineAsyncComponent(() => import('@/components/CustomColorEntry.vue'));

const admin = ref(false);
const appVersion = __APP_VERSION__;
const settingsVisible = ref(false);
const settingsSaving = ref(false);
const settingsPosition = ref<Record<string, string>>({
  top: '48px',
  right: '12px',
  maxHeight: 'calc(100vh - 60px)',
});
const activeTab = ref('ip');
const defaultAdapter = ref('');

/// 按网卡名取硬件描述，用于默认网卡选中回显。
function adapterDescription(name: string): string {
  return adapters.value.find((a) => a.name === name)?.description ?? '';
}
const closeAction = ref<'exit' | 'tray'>('tray');
const widgetVisible = ref(true);
const trafficMonitorEnabled = ref(true);
const interfaceAnimationsEnabled = ref(false);
const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
const prefersReducedMotion = ref(reducedMotion.matches);

function syncReducedMotion() {
  prefersReducedMotion.value = reducedMotion.matches;
}
const savedTrafficMonitorEnabled = ref<boolean>();
const systemStatusEnabled = ref(true);
const savedSystemStatusEnabled = ref<boolean>();
const autostart = ref(true);
const terminalFont = ref('');
const terminalFontSize = ref(12);
const systemFonts = ref<string[]>([]);
const cursorStyle = ref<'block' | 'bar' | 'underline'>('block');
const cursorStyleOptions = [
  { value: 'block', label: '砖块' },
  { value: 'bar', label: '细线' },
  { value: 'underline', label: '下划线' },
] as const;
const cursorBlink = ref(true);
const cursorColor = ref('');

/// 光标颜色常用预设色块（按设置页色板顺序）。
const CURSOR_COLOR_PRESETS = [
  '#3d3d3d',
  '#5b4038',
  '#c75b5b',
  '#d98c8c',
  '#a3c79e',
  '#6aa868',
  '#8aa63c',
  '#e0a95c',
  '#e8955a',
];
function savedCursorColor(value: string | null | undefined) {
  if (!value) return '';
  const style = document.createElement('span').style;
  style.color = value;
  const saved = style.color;
  return CURSOR_COLOR_PRESETS.find(preset => {
    style.color = preset;
    return style.color === saved;
  }) ?? value;
}
function clearCursorColor() {
  cursorColor.value = '';
}
const updateVisible = ref(false);
const updateInfo = ref<UpdateInfo | null>(null);
const updateAvailable = ref(false);
const checkingUpdate = ref(false);
const supportHovered = ref(false);
const supportPinned = ref(false);
const supportPopoverVisible = computed(() => supportHovered.value || supportPinned.value);
const sidebarWidth = ref(350);
const sidebarCollapsed = ref(false);
const sidebarRef = ref<HTMLElement | null>(null);

type SidebarCardId = 'adapters' | 'system' | 'traffic';
const openCard = ref<SidebarCardId | null>(null);

const sidebarCards: { id: SidebarCardId; label: string; icon: Component }[] = [
  { id: 'adapters', label: '网卡列表', icon: Connection },
  { id: 'system', label: '本机状态', icon: Monitor },
  { id: 'traffic', label: '流量监控', icon: DataLine },
];

/// 未启用的监控卡片，窄栏不展示其入口
const visibleSidebarCards = computed(() =>
  sidebarCards.filter((c) => {
    if (c.id === 'traffic' && savedTrafficMonitorEnabled.value === false) return false;
    if (c.id === 'system' && savedSystemStatusEnabled.value === false) return false;
    return true;
  }),
);

function toggleSidebarCollapse() {
  openCard.value = null;
  sidebarCollapsed.value = !sidebarCollapsed.value;
}

/// 窄栏图标互斥打开：同一点再次点击关闭，同一时间只保留一张浮层
function toggleSidebarCard(id: SidebarCardId) {
  openCard.value = openCard.value === id ? null : id;
}

function closeSidebarCard() {
  openCard.value = null;
}

const theme = ref<'light' | 'dark'>('dark');
const mainWindow = getCurrentWindow();
const windowShown = ref(true);
const windowMinimized = ref(false);
const pageVisible = ref(!document.hidden);
const monitoringActive = computed(() => windowShown.value && pageVisible.value && !windowMinimized.value);
const animationsActive = computed(() => monitoringActive.value
    && appConfig.value.interface_animations_enabled === true && !prefersReducedMotion.value);

const systemStatusVisible = computed(() => monitoringActive.value &&
    (!sidebarCollapsed.value || openCard.value === 'system'));

// 只有本机状态卡片可见时才需要后端采样。
watch(systemStatusVisible, (active) => {
  void setSystemStatusActive(active).catch(() => undefined);
}, { immediate: true });
const windowMaximized = ref(false);
const bodyRef = ref<HTMLElement | null>(null);

/// 调试模式下自绘的极简右键菜单（仅保留「检查元素」）；生产模式不显示任何菜单
const devMenuVisible = ref(false);
const devMenuPos = ref({ x: 0, y: 0 });

/// 版本号展示：后端 tag_name 可能自带 v 前缀，统一为“至多一个 v”
function displayVersion(v?: string | null): string {
  const s = (v ?? '').trim();
  if (!s) return '';
  return /^[vV]/.test(s) ? s : `v${s}`;
}

function closeDevMenu() {
  devMenuVisible.value = false;
}

function onContextMenu(e: MouseEvent) {
  e.preventDefault();
  if (!import.meta.env.DEV) {
    closeDevMenu();
    return;
  }
  const menuW = 116;
  const menuH = 34;
  devMenuPos.value = {
    x: Math.min(e.clientX, window.innerWidth - menuW - 8),
    y: Math.min(e.clientY, window.innerHeight - menuH - 8),
  };
  devMenuVisible.value = true;
}

function handleOpenDevTools() {
  closeDevMenu();
  void openDevTools();
}

function onDocPointerDown(e: MouseEvent) {
  const target = e.target as HTMLElement | null;
  if (supportPopoverVisible.value
      && !target?.closest('.settings-support-trigger')
      && !target?.closest('.support-donation-popover')) {
    closeSupportPopover();
  }
  if (devMenuVisible.value
      && !target?.closest('.dev-context-menu')) closeDevMenu();
  if (openCard.value
      && !target?.closest('.sidebar-pop')
      && !target?.closest('.rail-btn')) {
    closeSidebarCard();
  }
}

function onDocKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    closeDevMenu();
    closeSupportPopover();
    closeSidebarCard();
  }
}

function onSupportVisibilityChange(visible: boolean) {
  supportHovered.value = visible;
}

function toggleSupportPopover() {
  if (supportPinned.value) {
    closeSupportPopover();
  } else {
    supportPinned.value = true;
  }
}

function closeSupportPopover() {
  supportPinned.value = false;
  supportHovered.value = false;
}

function closeSettings() {
  settingsVisible.value = false;
  closeSupportPopover();
}

const DEFAULT_SIDEBAR_WIDTH = 350;
const MIN_WIDTH = 220;
const MAX_WIDTH = 520;
const MIN_MAIN_WIDTH = 320;
const COLLAPSED_SIDEBAR_WIDTH = 36;

let themeApplyId = 0;
type ThemeViewTransition = {
  finished: Promise<void>;
};
type ThemeTransitionHost = {
  startViewTransition?: (callback: () => void) => ThemeViewTransition;
};
let themeRevealLocked = false;

function canUseThemeReveal() {
  const documentHost = document as Document & ThemeTransitionHost;
  return (
      typeof documentHost.startViewTransition === 'function' &&
      !window.matchMedia('(prefers-reduced-motion: reduce)').matches &&
      (navigator.hardwareConcurrency || 0) >= 8
  );
}

function applyTheme(t: 'light' | 'dark', revealFrom?: { x: number; y: number }) {
  const root = document.documentElement;
  const currentApplyId = ++themeApplyId;
  const documentHost = document as Document & ThemeTransitionHost;

  const updateTheme = () => {
    root.classList.add('theme-switching');
    theme.value = t;
    root.classList.toggle('dark', t === 'dark');
    void setWindowTheme(t === 'dark');
  };
  const scheduleTransitionRestore = () => {
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        if (currentApplyId === themeApplyId) {
          root.classList.remove('theme-switching');
        }
      });
    });
  };

  if (revealFrom && canUseThemeReveal() && documentHost.startViewTransition) {
    const originX = revealFrom.x;
    const originY = revealFrom.y;
    const farthestX = Math.max(originX, window.innerWidth - originX);
    const farthestY = Math.max(originY, window.innerHeight - originY);
    root.style.setProperty('--theme-origin-x', `${originX}px`);
    root.style.setProperty('--theme-origin-y', `${originY}px`);
    root.style.setProperty(
        '--theme-reveal-radius',
        `${Math.hypot(farthestX, farthestY) + 24}px`,
    );

    try {
      const transition = documentHost.startViewTransition!(updateTheme);
      themeRevealLocked = true;
      scheduleTransitionRestore();
      void transition.finished
          .catch(() => undefined)
          .finally(async () => {
            root.style.removeProperty('--theme-origin-x');
            root.style.removeProperty('--theme-origin-y');
            root.style.removeProperty('--theme-reveal-radius');
            await new Promise(resolve => window.setTimeout(resolve, 0));
            themeRevealLocked = false;
          });
      return;
    } catch {
      root.style.removeProperty('--theme-origin-x');
      root.style.removeProperty('--theme-origin-y');
      root.style.removeProperty('--theme-reveal-radius');
    }
  }

  updateTheme();
  scheduleTransitionRestore();
}

function toggleTheme(event: MouseEvent) {
  if (themeRevealLocked) return;
  const nextTheme = theme.value === 'dark' ? 'light' : 'dark';
  applyTheme(nextTheme, { x: event.clientX, y: event.clientY });
  appConfig.value.theme = nextTheme;
  void saveConfig(appConfig.value).then(() => emitConfigChanged());
}

async function toggleMaximize() {
  windowMaximized.value = await mainWindow.isMaximized();
  if (windowMaximized.value) {
    await mainWindow.unmaximize();
  } else {
    await mainWindow.maximize();
  }
  windowMaximized.value = await mainWindow.isMaximized();
}

async function syncWindowMaximized() {
  const [maximized, minimized] = await Promise.all([mainWindow.isMaximized(), mainWindow.isMinimized()]);
  windowMaximized.value = maximized;
  windowMinimized.value = minimized;
}

function onTitlebarDoubleClick(event: MouseEvent) {
  if ((event.target as HTMLElement).closest('button, .header-right')) return;
  void toggleMaximize();
}

async function init() {
  appConfig.value = normalizeConfig(await getConfig());
  savedTrafficMonitorEnabled.value ??= appConfig.value.traffic_monitor_enabled ?? true;
  savedSystemStatusEnabled.value ??= appConfig.value.system_status_enabled ?? true;
  sidebarWidth.value = appConfig.value.sidebar_width ?? 350;
  widgetVisible.value = appConfig.value.widget_visible ?? true;
  try {
    autostart.value = await getAutostart();
  } catch {
    autostart.value = appConfig.value.autostart ?? true;
  }
  applyTheme(appConfig.value.theme === 'light' ? 'light' : 'dark');
  admin.value = await checkAdmin();
  await refreshAdapterList(false);
  if (!currentName.value) {
    currentName.value =
        adapters.value.find((a) => a.name === appConfig.value.default_adapter)?.name ??
        adapters.value[0]?.name ?? null;
  }
}

const registerListener = useScopedListeners();
let windowStateSyncTimer: ReturnType<typeof setTimeout> | null = null;

async function refreshAdapterList(force = true) {
  try {
    await refreshAdapters(force);
  } catch (error) {
    ElMessage.error(String(error));
  }
}

function onPageVisibilityChanged() {
  pageVisible.value = !document.hidden;
  if (pageVisible.value) void syncWindowMaximized().catch(() => undefined);
}

async function minimizeMain() {
  windowMinimized.value = true;
  try {
    await mainWindow.minimize();
  } catch (error) {
    windowMinimized.value = false;
    ElMessage.error(String(error));
  }
}

onMounted(async () => {
  reducedMotion.addEventListener('change', syncReducedMotion);
  syncReducedMotion();
  document.addEventListener('visibilitychange', onPageVisibilityChanged);
  document.addEventListener('pointerdown', onDocPointerDown, true);
  document.addEventListener('keydown', onDocKeydown);
  window.addEventListener('resize', updateSettingsPosition);
  await Promise.all([
    registerListener(onAdaptersChanged(applyAdapterSnapshot)),
    registerListener(onMainVisibilityChanged((visible) => {
      windowShown.value = visible;
      if (visible) windowMinimized.value = false;
    })),
    registerListener(onTrafficMonitorChanged((enabled) => {
      const previous = savedTrafficMonitorEnabled.value ?? true;
      savedTrafficMonitorEnabled.value = enabled;
      if (!settingsVisible.value || trafficMonitorEnabled.value === previous) {
        trafficMonitorEnabled.value = enabled;
      }
    })),
    registerListener(onWidgetAdapterChanged((name) => {
      appConfig.value.default_adapter = name;
      appConfig.value.widget_adapter = name;
    })),
    registerListener(onConfigChanged(() => {
      void getConfig()
          .then((cfg) => {
            appConfig.value.theme = cfg.theme;
            appConfig.value.interface_animations_enabled = cfg.interface_animations_enabled;
            applyTheme(cfg.theme === 'light' ? 'light' : 'dark');
          })
          .catch(() => undefined);
    })),
    registerListener(mainWindow.onResized(() => {
      if (windowStateSyncTimer) clearTimeout(windowStateSyncTimer);
      windowStateSyncTimer = setTimeout(() => {
        void syncWindowMaximized().catch(() => undefined);
        windowStateSyncTimer = null;
      }, 100);
    })),
    registerListener(mainWindow.onFocusChanged(({ payload: focused }) => {
      if (focused) windowMinimized.value = false;
    })),
  ]);
  await init();
  await syncWindowMaximized();
  await promptAdminIfNeeded();
  void silentCheckUpdate();
});

const isResizingSidebar = ref(false);
let resizeStartX = 0;
let resizeStartWidth = 0;
let resizeRafId: number | null = null;
let pendingWidth: number | null = null;

function getEffectiveMaxWidth(): number {
  const containerWidth = bodyRef.value?.clientWidth ?? window.innerWidth;
  return Math.max(MIN_WIDTH, Math.min(MAX_WIDTH, containerWidth - MIN_MAIN_WIDTH));
}

function clampSidebarWidth(target: number): number {
  return Math.round(Math.min(getEffectiveMaxWidth(), Math.max(MIN_WIDTH, target)));
}

function commitSidebarWidth() {
  resizeRafId = null;
  if (pendingWidth === null) return;
  sidebarWidth.value = pendingWidth;
  pendingWidth = null;
}

function onSidebarPointerMove(e: PointerEvent) {
  if (!isResizingSidebar.value) return;
  const deltaX = e.clientX - resizeStartX;
  pendingWidth = clampSidebarWidth(resizeStartWidth + deltaX);
  if (resizeRafId === null) {
    resizeRafId = requestAnimationFrame(commitSidebarWidth);
  }
}

function cleanupSidebarResizeListeners() {
  window.removeEventListener('pointermove', onSidebarPointerMove);
  window.removeEventListener('pointerup', stopSidebarResize);
  window.removeEventListener('pointercancel', stopSidebarResize);
  document.body.classList.remove('is-resizing-sidebar');
}

function stopSidebarResize() {
  if (!isResizingSidebar.value) return;
  isResizingSidebar.value = false;
  cleanupSidebarResizeListeners();
  if (resizeRafId !== null) {
    cancelAnimationFrame(resizeRafId);
    resizeRafId = null;
  }
  if (pendingWidth !== null) {
    sidebarWidth.value = pendingWidth;
    pendingWidth = null;
  }
  if (sidebarWidth.value !== resizeStartWidth) {
    appConfig.value.sidebar_width = sidebarWidth.value;
    void saveConfig(appConfig.value);
  }
}

function startSidebarResize(e: PointerEvent) {
  if (sidebarCollapsed.value) return;
  if (e.pointerType === 'mouse' && e.button !== 0) return;
  e.preventDefault();
  isResizingSidebar.value = true;
  resizeStartX = e.clientX;
  resizeStartWidth = sidebarWidth.value;
  document.body.classList.add('is-resizing-sidebar');
  window.addEventListener('pointermove', onSidebarPointerMove);
  window.addEventListener('pointerup', stopSidebarResize);
  window.addEventListener('pointercancel', stopSidebarResize);
}

function resetSidebarWidth() {
  const next = clampSidebarWidth(DEFAULT_SIDEBAR_WIDTH);
  if (sidebarWidth.value === next) return;
  sidebarWidth.value = next;
  appConfig.value.sidebar_width = next;
  void saveConfig(appConfig.value);
}

onUnmounted(() => {
  cleanupSidebarResizeListeners();
  if (resizeRafId !== null) {
    cancelAnimationFrame(resizeRafId);
    resizeRafId = null;
  }
  document.removeEventListener('pointerdown', onDocPointerDown, true);
  document.removeEventListener('keydown', onDocKeydown);
  reducedMotion.removeEventListener('change', syncReducedMotion);
  document.removeEventListener('visibilitychange', onPageVisibilityChanged);
  window.removeEventListener('resize', updateSettingsPosition);
  if (windowStateSyncTimer) clearTimeout(windowStateSyncTimer);
});

async function openSettings() {
  appConfig.value.widget_visible = (await getConfig()).widget_visible;
  defaultAdapter.value = appConfig.value.default_adapter ?? '';
  closeAction.value =
      appConfig.value.close_action === 'exit' ? 'exit' : 'tray';
  widgetVisible.value = appConfig.value.widget_visible ?? true;
  trafficMonitorEnabled.value = savedTrafficMonitorEnabled.value ?? true;
  interfaceAnimationsEnabled.value = appConfig.value.interface_animations_enabled ?? false;
  systemStatusEnabled.value = savedSystemStatusEnabled.value ?? true;
  terminalFont.value = appConfig.value.terminal_font ?? '';
  terminalFontSize.value = Math.min(24, Math.max(10, appConfig.value.terminal_font_size ?? 12));
  const savedStyle = appConfig.value.terminal_cursor_style;
  cursorStyle.value = savedStyle === 'bar' || savedStyle === 'underline' ? savedStyle : 'block';
  cursorBlink.value = appConfig.value.terminal_cursor_blink ?? true;
  cursorColor.value = savedCursorColor(appConfig.value.terminal_cursor_color);
  try {
    autostart.value = await getAutostart();
  } catch {
    autostart.value = appConfig.value.autostart ?? true;
  }
  if (systemFonts.value.length === 0) {
    listSystemFonts()
        .then((fonts) => (systemFonts.value = fonts))
        .catch(() => {});
  }
  settingsVisible.value = true;
  await nextTick();
  updateSettingsPosition();
}

function updateSettingsPosition() {
  if (!settingsVisible.value) return;
  const anchor = document.querySelector<HTMLElement>('.settings-trigger');
  if (!anchor) return;
  const rect = anchor.getBoundingClientRect();
  const dialogWidth = Math.min(440, window.innerWidth - 24);
  const maxRight = Math.max(12, window.innerWidth - dialogWidth - 12);
  const anchorRight = Math.max(12, window.innerWidth - rect.right);
  const right = Math.min(anchorRight, maxRight);
  const top = Math.max(
      8,
      Math.min(rect.bottom + 6, window.innerHeight - 320),
  );
  settingsPosition.value = {
    top: `${top}px`,
    right: `${right}px`,
    width: `${dialogWidth}px`,
    maxHeight: `${window.innerHeight - top - 12}px`,
  };
}

async function saveDefaultAdapter() {
  if (settingsSaving.value) return;
  settingsSaving.value = true;
  const showDesktopWidget = widgetVisible.value;
  const trafficChange = trafficMonitorEnabled.value === (savedTrafficMonitorEnabled.value ?? true)
      ? undefined : trafficMonitorEnabled.value;
  const systemChange = systemStatusEnabled.value === (savedSystemStatusEnabled.value ?? true)
      ? undefined : systemStatusEnabled.value;
  const animationChange = interfaceAnimationsEnabled.value === (appConfig.value.interface_animations_enabled ?? false)
      ? undefined : interfaceAnimationsEnabled.value;
  const changes = {
    default_adapter: defaultAdapter.value || null,
    close_action: closeAction.value,
    autostart: autostart.value,
    terminal_font: terminalFont.value || null,
    terminal_font_size: Math.min(24, Math.max(10, Math.round(terminalFontSize.value || 12))),
    terminal_cursor_style: cursorStyle.value,
    terminal_cursor_blink: cursorBlink.value,
    terminal_cursor_color: cursorColor.value || null,
  };
  try {
    await saveConfig({ ...appConfig.value, ...changes }, trafficChange, systemChange, animationChange);
    if (animationChange !== undefined) appConfig.value.interface_animations_enabled = animationChange;
    Object.assign(appConfig.value, changes);
    if (systemChange !== undefined) {
      savedSystemStatusEnabled.value = systemChange;
      appConfig.value.system_status_enabled = systemChange;
    }
    emitConfigChanged();
    if (showDesktopWidget) await showWidget();
    else await hideWidget();
    appConfig.value.widget_visible = showDesktopWidget;
    await setAutostart(changes.autostart);
    ElMessage.success('设置已保存');
    closeSettings();
  } catch (error) {
    ElMessage.error(String(error));
  } finally {
    settingsSaving.value = false;
  }
}

async function promptAdminIfNeeded() {
  let need = false;
  try {
    need = await shouldPromptAdmin();
  } catch {
    return;
  }
  if (!need) return;
  try {
    await ElMessageBox.confirm(
        '当前为标准权限，修改网卡 IP/DNS、启用或禁用网卡等操作需要管理员权限。是否以管理员身份重启？',
        '权限提示',
        {
          confirmButtonText: '以管理员重启',
          cancelButtonText: '暂不',
          type: 'warning',
          distinguishCancelAndClose: true,
        }
    );
    await restartAsAdmin();
  } catch {
    appConfig.value.admin_prompt_dismissed = true;
    void saveConfig(appConfig.value);
  }
}

async function onRestartAsAdmin() {
  try {
    await restartAsAdmin();
  } catch (e) {
    ElMessage.error(typeof e === 'string' ? e : '提权重启失败');
  }
}

async function silentCheckUpdate() {
  try {
    const info = await checkUpdate();
    updateAvailable.value = info.hasUpdate && !!info.assetUrl;
    if (updateAvailable.value) {
      updateInfo.value = info;
      if (!appConfig.value.update_snoozed) updateVisible.value = true;
    }
  } catch {
    // 静默忽略
  }
}

async function manualCheckUpdate() {
  if (checkingUpdate.value) return;
  checkingUpdate.value = true;
  try {
    const info = await checkUpdate();
    if (!info.hasUpdate) {
      updateAvailable.value = false;
      ElMessage.success('已是最新版本');
      return;
    }
    if (!info.assetUrl) {
      updateAvailable.value = false;
      ElMessage.warning(info.message ?? '暂未匹配到更新包');
      return;
    }
    updateAvailable.value = true;
    updateInfo.value = info;
    updateVisible.value = true;
  } catch (e) {
    ElMessage.error(typeof e === 'string' ? e : '检查更新失败，请稍后重试');
  } finally {
    checkingUpdate.value = false;
  }
}

function openUpdateDialog() {
  updateVisible.value = true;
}

function onUpdateSnoozed(snoozed: boolean) {
  appConfig.value.update_snoozed = snoozed;
  void saveConfig(appConfig.value);
}
</script>

<template>
  <el-config-provider :locale="zhCn">
    <div class="app-shell" @contextmenu="onContextMenu">
      <teleport to="body">
        <div
            v-if="devMenuVisible"
            class="dev-context-menu"
            :style="{ left: devMenuPos.x + 'px', top: devMenuPos.y + 'px' }"
            @contextmenu.stop.prevent>
          <div class="dev-menu-item" @click="handleOpenDevTools">
            检查元素
          </div>
        </div>
      </teleport>
      <header
          class="app-header"
          data-tauri-drag-region
          @dblclick="onTitlebarDoubleClick">
        <div class="brand" data-tauri-drag-region>
          <img class="brand-logo" :src="appIcon" alt="IPSwitcher Pro" />
          <div class="brand-text">
            <div class="brand-title">IPSwitcher Pro</div>
            <div class="brand-sub-row">
              <span class="brand-separator" aria-hidden="true">·</span>
              <span class="muted">网卡 IP 快速切换工具</span>
              <span class="brand-version">v{{ appVersion }}</span>
              <el-tag
                  class="header-admin-tag"
                  :type="admin ? 'success' : 'warning'"
                  size="small">
                {{ admin ? '管理员权限' : '标准权限' }}
              </el-tag>
            </div>
          </div>
        </div>
        <div class="header-right">
          <el-tooltip
              :visible="supportPopoverVisible"
              placement="bottom-end"
              :show-after="120"
              :hide-after="120"
              :enterable="true"
              :show-arrow="false"
              :teleported="true"
              popper-class="support-donation-popover"
              @update:visible="onSupportVisibilityChange">
            <template #content>
              <div class="support-donation-content" role="dialog" aria-label="支持作者">
                <div class="support-donation-heading">
                  <div>
                    <strong>☕ 请作者喝杯咖啡</strong>
                    <span>感谢支持 IPSwitcher 的开发与维护</span>
                  </div>
                  <button type="button" aria-label="关闭收款码" @click.stop="closeSupportPopover">×</button>
                </div>
                <div class="support-donation-options">
                  <div class="support-donation-option">
                    <img :src="wechatDonationQr" alt="微信收款码" />
                    <strong>微信</strong>
                  </div>
                  <div class="support-donation-option">
                    <img :src="alipayDonationQr" alt="支付宝收款码" />
                    <strong>支付宝</strong>
                  </div>
                </div>
              </div>
            </template>
            <el-button
                class="titlebar-action-button settings-support-trigger support-cat-trigger"
                text
                aria-haspopup="dialog"
                :aria-expanded="supportPopoverVisible"
                aria-label="支持作者"
                @click.stop="toggleSupportPopover">
              <img class="support-cat-icon" :src="animationsActive ? catAnimation : supportCat" alt="" aria-hidden="true" />
            </el-button>
          </el-tooltip>
          <el-tooltip
              :content="theme === 'dark' ? '切换到浅色主题' : '切换到深色主题'"
              placement="bottom"
              popper-class="app-tip">
            <el-button
                class="titlebar-action-button theme-toggle-button"
                :icon="theme === 'dark' ? Sunny : Moon"
                @click="toggleTheme" />
          </el-tooltip>
          <el-tooltip
              content="软件设置"
              placement="bottom"
              popper-class="app-tip">
            <el-badge :is-dot="true" :hidden="!updateAvailable" class="settings-badge">
              <el-button
                  class="titlebar-action-button settings-trigger"
                  :icon="Setting"
                  @click="openSettings" />
            </el-badge>
          </el-tooltip>
          <div class="window-controls">
            <el-tooltip content="最小化" placement="bottom" popper-class="app-tip">
              <button
                  class="window-control"
                  aria-label="最小化"
                  @click="minimizeMain">
                <el-icon><Minus /></el-icon>
              </button>
            </el-tooltip>
            <el-tooltip
                :content="windowMaximized ? '还原' : '最大化'"
                placement="bottom"
                popper-class="app-tip">
              <button
                  class="window-control"
                  :aria-label="windowMaximized ? '还原' : '最大化'"
                  @click="toggleMaximize">
                <el-icon>
                  <component :is="windowMaximized ? CopyDocument : FullScreen" />
                </el-icon>
              </button>
            </el-tooltip>
            <el-tooltip content="关闭" placement="bottom" popper-class="app-tip">
              <button
                  class="window-control close-control"
                  aria-label="关闭"
                  @click="mainWindow.close()">
                <el-icon><Close /></el-icon>
              </button>
            </el-tooltip>
          </div>
        </div>
      </header>
      <div class="app-body" ref="bodyRef">
        <aside
            ref="sidebarRef"
            class="sidebar"
            :class="{
					'is-resizing': isResizingSidebar,
					'is-collapsed': sidebarCollapsed,
				}"
            :style="{ width: (sidebarCollapsed ? COLLAPSED_SIDEBAR_WIDTH : sidebarWidth) + 'px' }">
          <AdapterList
              v-if="!sidebarCollapsed"
              class="sidebar-adapter-list"
              :collapsed="false"
              @refresh="refreshAdapterList()"
              @toggle-collapse="toggleSidebarCollapse" />
          <template v-if="!sidebarCollapsed">
            <SystemStatus v-if="savedSystemStatusEnabled" :active="monitoringActive" :animate="animationsActive" />
            <TrafficMonitor v-if="savedTrafficMonitorEnabled" :active="monitoringActive" :animate="animationsActive" />
          </template>

          <!-- 折叠态窄栏：展开按钮 → 分隔线 → 三卡片入口 -->
          <div v-if="sidebarCollapsed" class="sidebar-rail">
            <CompactTooltip placement="right" text="展开侧边栏">
              <button
                  type="button"
                  class="rail-btn rail-expand"
                  aria-label="展开侧边栏"
                  aria-expanded="false"
                  @click="toggleSidebarCollapse">
                <svg viewBox="0 0 16 16" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
                  <rect x="1.5" y="2.5" width="3.6" height="11" />
                </svg>
              </button>
            </CompactTooltip>
            <div class="rail-divider" aria-hidden="true"></div>
            <CompactTooltip
                v-for="card in visibleSidebarCards"
                :key="card.id"
                placement="right"
                :text="card.label">
              <button
                  type="button"
                  class="rail-btn"
                  :class="{ 'is-active': openCard === card.id }"
                  :aria-label="card.label"
                  :aria-pressed="openCard === card.id"
                  @click="toggleSidebarCard(card.id)">
                <el-icon :size="18"><component :is="card.icon" /></el-icon>
              </button>
            </CompactTooltip>
          </div>

          <!-- 折叠态浮层：向右展开，同一时间只打开一张 -->
          <Transition name="sidebar-pop">
            <div v-if="sidebarCollapsed && openCard" class="sidebar-pop">
              <AdapterList
                  v-if="openCard === 'adapters'"
                  class="pop-adapter-list"
                  :collapsed="false"
                  @refresh="refreshAdapterList()"
                  @toggle-collapse="closeSidebarCard" />
              <SystemStatus v-else-if="openCard === 'system' && savedSystemStatusEnabled" :active="monitoringActive" :animate="animationsActive" />
              <TrafficMonitor
                  v-else-if="openCard === 'traffic' && savedTrafficMonitorEnabled"
                  :active="monitoringActive" :animate="animationsActive" />
            </div>
          </Transition>

          <div
              v-if="!sidebarCollapsed"
              class="sidebar-edge-handle"
              role="separator"
              aria-orientation="vertical"
              title="拖动调整宽度，双击恢复默认"
              @pointerdown="startSidebarResize"
              @dblclick.stop="resetSidebarWidth" />
        </aside>
        <section class="main">
          <el-tabs v-model="activeTab" class="main-tabs">
            <el-tab-pane label="IP 配置" name="ip">
              <AdapterDetail />
            </el-tab-pane>
            <el-tab-pane label="主机扫描" name="scan" lazy>
              <NetworkScan :active="activeTab === 'scan' && monitoringActive" />
            </el-tab-pane>
            <el-tab-pane label="网络诊断" name="diag" lazy>
              <Diagnostics :cursor-color="settingsVisible ? cursorColor : appConfig.terminal_cursor_color"
                           :font-size="settingsVisible ? terminalFontSize : appConfig.terminal_font_size" />
            </el-tab-pane>
            <el-tab-pane label="常用 DNS" name="dns" lazy>
              <CommonDns />
            </el-tab-pane>
          </el-tabs>
        </section>
      </div>
      <el-dialog
          v-model="settingsVisible"
          width="440px"
          :style="settingsPosition"
          class="settings-dialog"
          modal-class="settings-overlay"
          :show-close="false"
          destroy-on-close>
        <template #header>
          <div class="settings-header">
            <div class="settings-header-mark"><el-icon><Setting /></el-icon></div>
            <div class="settings-header-copy">
              <div class="settings-title">软件设置</div>
            </div>
            <el-button
                class="settings-close"
                :icon="Close"
                circle
                aria-label="关闭设置"
                @click="closeSettings" />
          </div>
        </template>
        <div class="settings-content">
          <section class="settings-section">
            <div class="settings-section-heading">
              <span class="settings-section-title">默认网卡</span>
            </div>
            <el-select
                v-model="defaultAdapter"
                placeholder="请选择网卡"
                clearable
                :fit-input-width="true"
                popper-class="settings-select-popper"
                class="settings-default-select">
              <template #label>
							<span class="settings-selected-adapter">
								<span class="settings-selected-adapter-name">{{ defaultAdapter }}</span>
								<span v-if="adapterDescription(defaultAdapter)" class="settings-selected-adapter-desc">
									{{ adapterDescription(defaultAdapter) }}
								</span>
							</span>
              </template>
              <el-option
                  v-for="a in adapters"
                  :key="a.name"
                  :label="a.name"
                  :value="a.name">
                <div class="settings-adapter-option">
                  <div class="settings-adapter-option-copy">
                    <span class="settings-adapter-option-name">{{ a.name }}</span>
                    <span class="settings-adapter-option-description">{{ a.description }}</span>
                  </div>
                  <el-icon v-if="a.name === defaultAdapter" class="settings-adapter-check">
                    <Check />
                  </el-icon>
                </div>
              </el-option>
            </el-select>
          </section>

          <section class="settings-section">
            <div class="settings-section-heading">
              <span class="settings-section-title">常规</span>
            </div>
            <div class="settings-toggle-list">
              <div class="settings-row settings-toggle-row">
                <span class="settings-row-icon"><el-icon><Monitor /></el-icon></span>
                <span class="settings-row-text">桌面挂件</span>
                <el-switch v-model="widgetVisible" size="small" class="settings-row-control" />
              </div>
              <div class="settings-row settings-toggle-row">
                <span class="settings-row-icon"><el-icon><DataLine /></el-icon></span>
                <span class="settings-row-text">流量监控</span>
                <el-switch v-model="trafficMonitorEnabled" size="small" aria-label="流量监控" class="settings-row-control" />
              </div>
              <div class="settings-row settings-toggle-row">
                <span class="settings-row-icon"><el-icon><Cpu /></el-icon></span>
                <span class="settings-row-text">本机状态</span>
                <el-switch v-model="systemStatusEnabled" size="small" aria-label="本机状态" class="settings-row-control" />
              </div>
            </div>
            <div class="settings-row settings-animation-row">
              <div>
                <span>界面动画</span>
                <div class="settings-animation-description">
                  开启后显示标题栏猫咪、仪表和流量曲线动效。
                </div>
              </div>
              <el-switch v-model="interfaceAnimationsEnabled" size="small"
                         aria-label="界面动画" />
            </div>
          </section>

          <section class="settings-section settings-terminal-section">
            <div class="settings-section-heading">
              <span class="settings-section-title">终端</span>
            </div>
            <div class="settings-row">
              <span class="settings-row-label">终端字体</span>
              <el-select
                  v-model="terminalFont"
                  filterable
                  clearable
                  placeholder="默认（自动回退）"
                  popper-class="settings-select-popper"
                  class="settings-default-select settings-font-select">
                <el-option v-for="font in systemFonts" :key="font" :label="font" :value="font">
                  <div class="settings-font-option">
                    <span class="settings-font-option-name">{{ font }}</span>
                    <el-icon v-if="font === terminalFont" class="settings-font-check">
                      <Check />
                    </el-icon>
                  </div>
                </el-option>
              </el-select>
              <label class="settings-font-size-label" for="terminal-font-size">字号</label>
              <el-input-number id="terminal-font-size" v-model="terminalFontSize" size="small"
                               :min="10" :max="24" :step="1" :precision="0" controls-position="right"
                               aria-label="终端字体大小" class="settings-font-size" />
              <span class="settings-size-unit">pt</span>
            </div>
            <div class="settings-row">
              <span class="settings-row-label">光标样式</span>
              <div class="settings-inline-group">
                <el-select v-model="cursorStyle" popper-class="settings-select-popper" class="settings-default-select settings-style-select">
                  <template #label="{ label, value }">
                    <span class="settings-cursor-option">{{ label }}<span class="settings-cursor-shape" :class="`is-${value}`" aria-hidden="true"></span></span>
                  </template>
                  <el-option v-for="option in cursorStyleOptions" :key="option.value"
                             :value="option.value" :label="option.label">
                    <span class="settings-cursor-option">{{ option.label }}<span class="settings-cursor-shape" :class="`is-${option.value}`" aria-hidden="true"></span></span>
                  </el-option>
                </el-select>
                <span class="settings-blink-inline">
								<span class="settings-blink-text">光标常闪</span>
								<el-switch v-model="cursorBlink" size="small" />
							</span>
              </div>
            </div>
            <div class="settings-row settings-color-row">
              <span class="settings-row-label">光标颜色</span>
              <div class="settings-color-swatches">
                <CompactTooltip v-for="p in CURSOR_COLOR_PRESETS" :key="p" :text="p.toUpperCase()">
                  <button type="button"
                          class="settings-swatch" :class="{ active: cursorColor.toLowerCase() === p.toLowerCase() }"
                          :style="{ background: p }" :aria-label="`光标颜色 ${p}`"
                          :aria-pressed="cursorColor.toLowerCase() === p.toLowerCase()" @click="cursorColor = p" />
                </CompactTooltip>
                <CustomColorEntry v-model="cursorColor" :presets="CURSOR_COLOR_PRESETS" />
                <el-button size="small" class="settings-reset-btn" :disabled="!cursorColor" @click="clearCursorColor">重置</el-button>
              </div>
            </div>
          </section>

          <section class="settings-section">
            <div class="settings-section-heading">
              <span class="settings-section-title">权限</span>
            </div>
            <div class="settings-permission-list">
              <div class="settings-row settings-permission-row">
                <div class="settings-permission-copy">
                  <strong class="settings-permission-heading">管理员权限</strong>
                  <span class="settings-permission-desc">（修改 IP、DNS 和网卡状态）</span>
                </div>
                <el-tag v-if="admin" type="success" effect="dark" round>已启用</el-tag>
                <el-button
                    v-else
                    class="settings-secondary-button"
                    @click="onRestartAsAdmin">启用</el-button>
              </div>
            </div>
            <div class="settings-row settings-close-row">
              <span class="settings-close-group">
                <span class="settings-row-label">关闭按钮</span>
                <el-radio-group v-model="closeAction" class="settings-close-radios">
                  <el-radio value="tray">最小化到托盘</el-radio>
                  <el-radio value="exit">退出软件</el-radio>
                </el-radio-group>
              </span>
              <span class="settings-autostart-inline">
                <el-icon class="settings-row-icon"><Timer /></el-icon>
                <span class="settings-row-text">开机自启</span>
                <el-switch v-model="autostart" size="small" class="settings-row-control" />
              </span>
            </div>
          </section>
        </div>
        <template #footer>
          <div class="settings-footer-row">
            <div class="settings-update-group">
              <el-button
                  class="settings-update-button"
                  :icon="Refresh"
                  :loading="checkingUpdate"
                  @click="manualCheckUpdate">检查更新</el-button>
              <el-button
                  v-if="updateAvailable"
                  class="settings-update-button has-update"
                  :icon="Download"
                  @click="openUpdateDialog">
                下载 {{ displayVersion(updateInfo?.latestVersion) }}
              </el-button>
            </div>
            <div class="settings-footer-actions">
              <el-button class="settings-cancel-button" @click="closeSettings">取消</el-button>
              <el-button type="primary" class="settings-save-button" :loading="settingsSaving" @click="saveDefaultAdapter">保存设置</el-button>
            </div>
          </div>
        </template>
      </el-dialog>

      <UpdateDialog
          v-if="updateVisible"
          v-model:visible="updateVisible"
          :info="updateInfo"
          :snoozed="!!appConfig.update_snoozed"
          @update:snoozed="onUpdateSnoozed"
      />
    </div>
  </el-config-provider>
</template>

<style scoped>
.app-shell {
  --window-frame-width: 1px;
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--app-bg);
  border: var(--window-frame-width) solid var(--panel-border);
}
.app-header {
  height: 40px;
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0 0 0 12px;
  border-bottom: 1px solid var(--panel-border);
}
.brand {
  display: flex;
  align-items: center;
  gap: 8px;
}
.brand-logo {
  width: 18px;
  height: 18px;
  flex: none;
  object-fit: contain;
}
.brand-text {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 6px;
}
.brand-title {
  font-weight: 600;
  font-size: 13px;
  line-height: 1.2;
  white-space: nowrap;
}
.brand-sub-row {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 10px;
  white-space: nowrap;
}
.brand-separator {
  color: var(--text-secondary);
  opacity: 0.72;
}
.brand-version {
  font-size: 10px;
  line-height: 1.4;
  color: var(--text-secondary);
  background: var(--accent-soft);
  border-radius: var(--radius-sm);
  padding: 2px 8px;
}
.settings-badge :deep(.el-badge__content.is-fixed.is-dot) {
  width: 6px;
  height: 6px;
  border: none;
  background: var(--update-accent);
  box-shadow: 0 0 0 1px var(--panel-border);
  top: 13px;
  right: 13px;
  transform: translate(50%, -50%);
}
.header-right {
  height: 100%;
  display: flex;
  align-items: center;
  gap: 1px;
  -webkit-app-region: no-drag;
}
.header-right :deep(*) {
  -webkit-app-region: no-drag;
}
.brand-sub-row :deep(.header-admin-tag.el-tag) {
  height: 20px;
  padding: 0 6px;
  border-radius: 6px;
  font-size: 10px;
  line-height: 18px;
}
.header-right :deep(.titlebar-action-button.el-button) {
  width: 40px;
  height: 40px;
  flex: none;
  margin: 0;
  padding: 0;
  border: 0 !important;
  border-radius: 0;
  background: transparent !important;
  box-shadow: none !important;
  color: var(--text-secondary);
}
.header-right :deep(.titlebar-action-button.el-button:hover) {
  border: 0 !important;
  background: color-mix(in srgb, var(--text-primary) 9%, transparent) !important;
  color: var(--text-primary);
}
.header-right :deep(.support-cat-trigger.el-button) {
  margin-right: 12px;
}
.header-right :deep(.support-cat-trigger.el-button:hover) {
  background: transparent !important;
}
.settings-animation-row {
  justify-content: space-between;
  gap: 12px;
}
.settings-animation-description {
  margin-top: 3px;
  color: var(--text-secondary);
  font-size: 11px;
}
.support-cat-icon {
  display: block;
  height: 22px;
  width: auto;
  object-fit: contain;
}
.window-controls {
  height: 100%;
  display: flex;
  align-items: stretch;
  margin-left: -1px;
}
.window-control {
  width: 44px;
  height: 40px;
  display: grid;
  place-items: center;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}
.window-control .el-icon {
  font-size: 14px;
}
.window-control:hover {
  background: color-mix(in srgb, var(--text-primary) 9%, transparent);
  color: var(--text-primary);
}
.window-control.close-control {
  width: calc(48px + var(--window-frame-width));
  height: calc(40px + var(--window-frame-width));
  margin-top: calc(-1 * var(--window-frame-width));
  margin-right: calc(-1 * var(--window-frame-width));
  padding-top: var(--window-frame-width);
  padding-right: var(--window-frame-width);
}
.window-control.close-control:hover {
  background: #c42b1c;
  color: #fff;
}
.app-body {
  flex: 1;
  display: flex;
  gap: 10px;
  padding: 10px 10px 10px;
  min-height: 0;
}
.sidebar {
  position: relative;
  flex-shrink: 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  overflow: hidden;
  transition: width 0.2s ease;
}
.sidebar.is-resizing {
  transition: none;
}
.sidebar.is-collapsed {
  gap: 0;
  overflow: visible;
}
.sidebar.is-collapsed::after {
  content: '';
  position: absolute;
  top: -10px;
  bottom: -10px;
  right: 0;
  width: 1px;
  background: var(--panel-border);
}
.sidebar-adapter-list {
  flex: 1;
  min-height: 0;
  height: auto;
  width: 100%;
}
.sidebar-rail {
  flex: none;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  width: 100%;
  padding: 4px 8px 10px 0;
}
.rail-divider {
  width: 18px;
  height: 1px;
  margin: -6px 0 0;
  background: var(--description-border);
}
.rail-btn {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  padding: 0;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  transition: color 0.15s, background-color 0.15s;
}
.rail-btn:hover {
  color: var(--accent);
  background: var(--accent-soft);
}
.rail-btn.is-active {
  color: var(--accent);
  background: var(--accent-soft);
}
.rail-btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}
.sidebar-pop {
  position: absolute;
  top: 0;
  left: calc(100% + 8px);
  width: min(360px, 100vw - 72px);
  max-height: 100%;
  overflow: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 10px;
  background: var(--panel-bg);
  border: 1px solid var(--description-border);
  border-radius: var(--radius);
  box-shadow: 0 10px 30px rgb(0 0 0 / 22%);
  z-index: 6;
  transform-origin: left center;
}
.sidebar-pop-enter-from {
  opacity: 0;
  transform: translateX(-16px) scale(0.96);
}
.sidebar-pop-enter-active {
  transition:
    opacity 0.24s ease,
    transform 0.24s cubic-bezier(0.22, 1, 0.36, 1);
}
.sidebar-pop-leave-to {
  opacity: 0;
  transform: translateX(-10px) scale(0.97);
}
.sidebar-pop-leave-active {
  transition:
    opacity 0.16s ease-in,
    transform 0.16s ease-in;
}
@media (prefers-reduced-motion: reduce) {
  .sidebar-pop-enter-active,
  .sidebar-pop-leave-active {
    transition: none;
  }
}
.pop-adapter-list {
  flex: 1;
  min-height: 0;
}
.sidebar-edge-handle {
  position: absolute;
  top: 0;
  right: -7px;
  width: 8px;
  height: 100%;
  cursor: ew-resize;
  touch-action: none;
  z-index: 5;
}
.main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.main-tabs {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.main-tabs :deep(.el-tabs__header) {
  margin: 0 0 10px;
  border-bottom: 1px solid var(--panel-border);
}
.main-tabs :deep(.el-tabs__nav-wrap)::after {
  background: transparent;
}
.main-tabs :deep(.el-tabs__item) {
  color: var(--text-secondary);
  font-size: 14px;
  height: 38px;
  line-height: 38px;
}
.main-tabs :deep(.el-tabs__item:hover) {
  color: var(--accent);
}
.main-tabs :deep(.el-tabs__item.is-active) {
  color: var(--accent);
  font-weight: 600;
}
.main-tabs :deep(.el-tabs__active-bar) {
  background: var(--accent);
  height: 2px;
  border-radius: 2px;
}
.main-tabs :deep(.el-tabs__content),
.main-tabs :deep(.el-tab-pane) {
  flex: 1;
  height: 100%;
  min-height: 0;
}

.el-button+.el-button {
  margin-left: 0px;
}
</style>