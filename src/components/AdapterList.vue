<script setup lang="ts">
import { computed, ref, watch, onMounted, onUnmounted } from 'vue';
import { ElMessage, ElMessageBox } from 'element-plus';
import {
  adapters,
  currentName,
  appConfig,
  refreshing,
  scheduleDelayedRefresh,
} from '@/composables/useStore';
import { useBubbleIndicator } from '@/composables/useBubbleIndicator';
import {
  saveConfig,
  setAdapterEnabled,
  elevateAction,
  emitConfigChanged,
  openNetworkConnections,
  renameAdapter,
} from '@/api/ipc';
import type { PendingAction, AdapterInfo } from '@/types';
import { Refresh, Search, Connection } from '@element-plus/icons-vue';
import AdapterKindIcon from './AdapterKindIcon.vue';
import CompactTooltip from './CompactTooltip.vue';
import { isVirtualAdapter } from '@/utils/adapterKind';

const props = withDefaults(
    defineProps<{
      collapsed?: boolean;
    }>(),
    {
      collapsed: false,
    },
);

const emit = defineEmits<{
  (e: 'refresh'): void;
  (e: 'toggle-collapse'): void;
}>();

const keyword = ref('');
const toggling = ref<string | null>(null);

/// 是否在列表中显示虚拟/软件适配器；缺省隐藏，变更后持久化到配置
const showVirtual = ref(appConfig.value.show_virtual_adapters ?? false);

watch(showVirtual, async (val) => {
  try {
    await saveConfig({ ...appConfig.value, show_virtual_adapters: val });
    appConfig.value.show_virtual_adapters = val;
  } catch (e) {
    showVirtual.value = !val;
    ElMessage.error(typeof e === 'string' ? e : '保存显示虚拟网卡设置失败');
  }
});

/// 配置从后端加载后回填本地勾选态（与上一条回写比较，避免循环）
watch(
    () => appConfig.value.show_virtual_adapters,
    (val) => {
      const next = val ?? false;
      if (showVirtual.value !== next) showVirtual.value = next;
    },
);

/// 行右键业务菜单（设为默认网卡）
const ctxMenuVisible = ref(false);
const ctxMenuPos = ref({ x: 0, y: 0 });
const ctxRow = ref<{ name: string } | null>(null);

function closeCtxMenu() {
  ctxMenuVisible.value = false;
  ctxRow.value = null;
}

function isDefault(name: string): boolean {
  return appConfig.value.default_adapter === name;
}

function onRowContextMenu(row: { name: string }, e: MouseEvent) {
  e.preventDefault();
  e.stopPropagation();
  currentName.value = row.name;
  ctxRow.value = row;
  const menuW = 132;
  const menuH = 34;
  ctxMenuPos.value = {
    x: Math.min(e.clientX, window.innerWidth - menuW - 8),
    y: Math.min(e.clientY, window.innerHeight - menuH - 8),
  };
  ctxMenuVisible.value = true;
}

async function setAsDefault() {
  const row = ctxRow.value;
  closeCtxMenu();
  if (!row || isDefault(row.name)) return;
  appConfig.value.default_adapter = row.name;
  await saveConfig(appConfig.value);
  emitConfigChanged();
  ElMessage.success(`已将「${row.name}」设为默认网卡`);
}

async function renameRow() {
  const row = ctxRow.value;
  closeCtxMenu();
  if (!row) return;
  let newName: string | undefined;
  try {
    const ret = await ElMessageBox.prompt(
        '请输入新的网卡名称',
        '重命名网卡',
        {
          inputPlaceholder: row.name,
          inputValue: row.name,
          inputValidator: (v) => {
            const t = (v || '').trim();
            if (!t) return '名称不能为空';
            if (t.length > 32) return '名称不能超过 32 个字符';
            if (/[\\/:*?"<>|]/.test(t)) return '名称不能包含 \\ / : * ? " < > | 字符';
            return true;
          },
        },
    );
    newName = ret.value?.trim();
  } catch {
    return;
  }
  if (!newName || newName === row.name) return;

  const conflict = adapters.value.find((a) => a.name === newName);
  if (conflict && conflict.name !== row.name) {
    ElMessage.warning(`名称「${newName}」已被网卡「${conflict.name}」占用，请更换`);
    return;
  }

  const migrateConfig = () => {
    if (appConfig.value.default_adapter === row.name)
      appConfig.value.default_adapter = newName;
    if (appConfig.value.widget_adapter === row.name)
      appConfig.value.widget_adapter = newName;
    if (Array.isArray(appConfig.value.pinned)) {
      appConfig.value.pinned = [...new Set(
          appConfig.value.pinned.map((n) =>
              n === row.name ? (newName as string) : n,
          ),
      )];
    }
  };

  try {
    await renameAdapter(row.name, newName);
    migrateConfig();
    if (currentName.value === row.name) currentName.value = newName;
    await saveConfig(appConfig.value);
    emitConfigChanged();
    ElMessage.success(`已重命名为「${newName}」`);
    emit('refresh');
    scheduleDelayedRefresh();
  } catch (e) {
    const msg = typeof e === 'string' ? e : String(e);
    if (msg === 'ELEVATION_REQUIRED') {
      const action: PendingAction = {
        kind: 'Rename',
        name: row.name,
        new_name: newName,
      };
      await elevateAction(action);
      ElMessage.info('已提交提权执行，请查看弹出的提示框');
      scheduleDelayedRefresh();
    } else if (msg === 'NAME_IN_USE_RESERVED') {
      showRenameInUseGuide();
    } else {
      ElMessage.error(msg || '重命名失败');
    }
  }
}

async function showRenameInUseGuide() {
  const html = `
		<div style="font-size:12px;line-height:1.7">
			<p>该名称已被系统中一条旧的网络连接占用（已隐藏或卸载残留，当前网卡列表里看不到）。可按以下步骤手动清理后再重命名：</p>
			<ol style="margin:6px 0 0 18px;padding:0">
				<li>按 <b>Win + R</b>，输入 <b>devmgmt.msc</b> 回车，打开设备管理器；</li>
				<li>顶部菜单「查看」→ 勾选「显示隐藏的设备」；</li>
				<li>展开「网络适配器」，找到灰色半透明的同名旧适配器；</li>
				<li>右键 →「卸载设备」，完成后回到本工具重新重命名。</li>
			</ol>
			<p style="margin-top:8px;opacity:.7">也可以直接换一个不冲突的名称完成重命名。</p>
		</div>`;
  try {
    await ElMessageBox.alert(html, '名称被残留网络连接占用', {
      dangerouslyUseHTMLString: true,
      confirmButtonText: '知道了',
    });
  } catch {
    /* 用户关闭即可 */
  }
}

function onDocPointerDown(e: MouseEvent) {
  if (!ctxMenuVisible.value) return;
  if ((e.target as HTMLElement).closest('.row-context-menu')) return;
  closeCtxMenu();
}

function onDocKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') closeCtxMenu();
}

onMounted(() => {
  document.addEventListener('pointerdown', onDocPointerDown);
  document.addEventListener('keydown', onDocKeydown);
});

onUnmounted(() => {
  document.removeEventListener('pointerdown', onDocPointerDown);
  document.removeEventListener('keydown', onDocKeydown);
});

function pinnedSet(): string[] {
  return [...new Set(appConfig.value.pinned ?? [])];
}

function isPinned(name: string): boolean {
  return pinnedSet().includes(name);
}

function isDisabled(row: { status: string }): boolean {
  return row.status === 'disabled';
}

/// 置顶网卡排在前面（保持置顶先后顺序），其余按原始顺序排列
const ordered = computed(() => {
  const pinned = pinnedSet().filter((n) =>
      adapters.value.some((a) => a.name === n),
  );
  const rest = adapters.value.filter((a) => !pinned.includes(a.name));
  const byName = new Map(adapters.value.map((a) => [a.name, a]));
  const pinnedRows = pinned
      .map((n) => byName.get(n))
      .filter((x): x is AdapterInfo => !!x);
  const seen = new Set<string>();
  return [...pinnedRows, ...rest].filter((a) => {
    const k = a.if_index != null ? `i${a.if_index}` : `m${a.mac ?? a.name}`;
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
});

const filtered = computed(() => {
  const kw = keyword.value.trim().toLowerCase();
  const visible = ordered.value.filter((a) => showVirtual.value || !isVirtualAdapter(a));
  if (!kw) return visible;
  return visible.filter(
      (a) =>
          a.name.toLowerCase().includes(kw) ||
          a.description.toLowerCase().includes(kw),
  );
});

const hiddenVirtualCount = computed(() =>
    adapters.value.filter((a) => !showVirtual.value && isVirtualAdapter(a)).length,
);

const {
  containerRef: listBodyRef,
  indicatorRef: listIndicatorRef,
} = useBubbleIndicator({
  direction: 'vertical',
  activeSelector: '.adapter-row.is-current',
  watchSources: () => [currentName.value, filtered.value],
});

function togglePin(row: { name: string }) {
  const cur = pinnedSet();
  appConfig.value.pinned = isPinned(row.name)
      ? cur.filter((n) => n !== row.name)
      : [...new Set([...cur, row.name])];
  void saveConfig(appConfig.value);
}

function onRow(row: { name: string }) {
  currentName.value = row.name;
}

async function toggleEnabled(row: { name: string; status: string }) {
  const enable = isDisabled(row);
  toggling.value = row.name;
  try {
    await setAdapterEnabled(row.name, enable);
    ElMessage.success(
        enable ? `已启用「${row.name}」` : `已禁用「${row.name}」`,
    );
    emit('refresh');
    scheduleDelayedRefresh();
  } catch (e) {
    const msg = typeof e === 'string' ? e : String(e);
    if (msg === 'ELEVATION_REQUIRED') {
      const action: PendingAction = {
        kind: 'Toggle',
        names: [row.name],
        enabled: enable,
      };
      await elevateAction(action);
      ElMessage.info('已提交提权执行，请查看弹出的提示框');
      scheduleDelayedRefresh();
    } else {
      ElMessage.error(msg || '操作失败');
    }
  } finally {
    toggling.value = null;
  }
}

function openNetworkPanel() {
  openNetworkConnections().catch((e) => {
    ElMessage.error(typeof e === 'string' ? e : '打开网络连接失败');
  });
}
</script>

<template>
  <div class="list-panel panel" :class="{ 'is-collapsed': props.collapsed }">
    <div class="list-title">
      <span v-show="!props.collapsed" class="list-title-text">网卡列表</span>
      <label v-show="!props.collapsed" class="virtual-toggle">
        <input type="checkbox" v-model="showVirtual" />
        <span>显示虚拟网卡</span>
      </label>
      <CompactTooltip :text="props.collapsed ? '展开侧边栏' : '折叠侧边栏'">
        <button
            type="button"
            class="collapse-btn"
            :class="{ 'is-collapsed': props.collapsed }"
            :aria-label="props.collapsed ? '展开侧边栏' : '折叠侧边栏'"
            :aria-expanded="!props.collapsed"
            @click.stop="emit('toggle-collapse')">
          <svg viewBox="0 0 16 16" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="1.5" y="2.5" width="13" height="11" rx="1.5" />
            <rect
                x="1.5" y="2.5" width="3.6" height="11"
                :fill="props.collapsed ? 'none' : 'currentColor'"
                :stroke="props.collapsed ? 'currentColor' : 'none'" />
          </svg>
        </button>
      </CompactTooltip>
    </div>

    <template v-if="!props.collapsed">
      <div class="list-header">
        <el-input
            v-model="keyword"
            placeholder="搜索网卡名称 / 描述"
            :prefix-icon="Search"
            clearable
            size="small" />
        <CompactTooltip text="刷新网卡列表">
          <el-button
              class="list-refresh"
              aria-label="刷新网卡列表"
              :icon="Refresh"
              :loading="refreshing"
              circle
              @click="emit('refresh')" />
        </CompactTooltip>
      </div>

      <div ref="listBodyRef" class="list-body">
        <div ref="listIndicatorRef" class="list-selection-indicator" aria-hidden="true"></div>
        <div class="list-colhead">
          <span class="col-main">网卡</span>
          <div class="col-side">
            <span class="col-status">状态</span>
            <span class="col-toggle">开关</span>
            <span class="col-action">置顶</span>
          </div>
        </div>
        <div
            v-for="row in filtered"
            :key="row.name"
            class="adapter-row"
            :class="{
						'is-current': currentName === row.name,
						'is-pinned': isPinned(row.name),
					}"
            @click="onRow(row)"
            @contextmenu="onRowContextMenu(row, $event)">
          <CompactTooltip placement="right" :show-after="200">
            <template #content>
              <div class="tip-info">
                <div class="tip-heading">
                  <div class="tip-name">{{ row.name }}</div>
                  <span class="tip-status" :class="`is-${row.status}`">{{ row.status === 'connected' ? '已连接' : row.status === 'disabled' ? '已禁用' : '未连接' }}</span>
                </div>
                <div class="tip-device">{{ row.description || '网络适配器' }}</div>
                <div class="tip-grid">
                  <div class="tip-cell"><span>IP地址</span><strong>{{ row.ipv4.join('、') || '-' }}</strong></div>
                  <div class="tip-cell"><span>速率</span><strong>{{ row.link_speed || '-' }}</strong></div>
                  <div class="tip-cell"><span>掩码</span><strong>{{ row.subnet_mask.join('、') || '-' }}</strong></div>
                  <div class="tip-cell"><span>MAC</span><strong>{{ row.mac || '-' }}</strong></div>
                  <div class="tip-cell"><span>网关</span><strong>{{ row.gateway || '-' }}</strong></div>
                  <div class="tip-cell"><span>DNS</span><strong>{{ row.dns.join('、') || '-' }}</strong></div>
                </div>
              </div>
            </template>
            <div class="adapter-main">
              <div class="adapter-name">
                <AdapterKindIcon :adapter="row" hide-tip />
                <span class="name-text">{{ row.name }}</span>
                <span v-if="isDefault(row.name)" class="adapter-default-badge">默认</span>
              </div>
              <div class="adapter-desc muted">
                {{ row.description }}
              </div>
            </div>
          </CompactTooltip>
          <div class="col-side">
            <div class="col-status">
              <el-tag
                  v-if="row.status === 'connected'"
                  type="success"
                  size="small"
                  class="status-tag">
                已连接
              </el-tag>
              <el-tag
                  v-else-if="row.status === 'disabled'"
                  type="info"
                  size="small"
                  class="status-tag">
                已禁用
              </el-tag>
              <el-tag v-else type="danger" size="small" class="status-tag"
              >未连接</el-tag
              >
            </div>
            <div class="col-toggle">
              <CompactTooltip :text="isDisabled(row) ? '启用网卡' : '禁用网卡'">
                <button
                    type="button" class="switch"
                    :aria-label="isDisabled(row) ? '启用网卡' : '禁用网卡'"
                    :class="{ 'is-on': !isDisabled(row) }"
                    :disabled="toggling === row.name"
                    @click.stop="toggleEnabled(row)">
                  <span class="switch-thumb"></span>
                </button>
              </CompactTooltip>
            </div>
            <div class="col-action">
              <CompactTooltip :text="isPinned(row.name) ? '取消置顶' : '置顶'">
                <button
                    type="button" class="pin-btn"
                    :aria-label="isPinned(row.name) ? '取消置顶' : '置顶'"
                    :class="{ 'is-on': isPinned(row.name) }"
                    @click.stop="togglePin(row)">
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <path
                        d="M16 9V4h1c.55 0 1-.45 1-1s-.45-1-1-1H7c-.55 0-1 .45-1 1s.45 1 1 1h1v5c0 1.66-1.34 3-3 3v2h5.97v7l1 1 1-1v-7H19v-2c-1.66 0-3-1.34-3-3z" />
                  </svg>
                </button>
              </CompactTooltip>
            </div>
          </div>
        </div>
      </div>

      <div class="list-footer">
        <span class="muted">共 {{ filtered.length }} 张网卡<template v-if="!showVirtual && hiddenVirtualCount > 0">（已隐藏 {{ hiddenVirtualCount }} 张虚拟网卡）</template></span>
        <CompactTooltip text="打开 Windows「网络连接」配置">
          <button type="button" class="net-link" @click="openNetworkPanel">
            <el-icon :size="12"><Connection /></el-icon>
            <span>网络连接</span>
          </button>
        </CompactTooltip>
      </div>
    </template>

    <teleport to="body">
      <div
          v-if="ctxMenuVisible"
          class="row-context-menu"
          :style="{ left: ctxMenuPos.x + 'px', top: ctxMenuPos.y + 'px' }"
          @contextmenu.stop.prevent>
        <div class="row-menu-item" @click="renameRow">重命名网卡</div>
        <div class="row-menu-sep"></div>
        <div
            class="row-menu-item"
            :class="{ 'is-disabled': ctxRow && isDefault(ctxRow.name) }"
            @click="setAsDefault">
          {{
            ctxRow && isDefault(ctxRow.name)
                ? '当前为默认网卡'
                : '设为默认网卡'
          }}
        </div>
      </div>
    </teleport>
  </div>
</template>

<style scoped>
.list-panel {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
  min-height: 0;
  width: 100%;
  height: 100%;
  padding: 10px;
  gap: 10px;
  border-radius: var(--radius);
  box-shadow: none;
}
.list-panel.is-collapsed {
  height: auto;
  flex: none;
  align-items: center;
  padding: 8px 6px;
}
.list-header {
  display: flex;
  gap: 8px;
}
.list-header .el-input {
  flex: 1;
}
.list-header :deep(.el-input__wrapper) {
  background-color: var(--input-bg) !important;
}
.list-title {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 2px;
  font-size: 13px;
  font-weight: 650;
  letter-spacing: 0.02em;
}
.list-panel.is-collapsed .list-title {
  justify-content: center;
  padding: 0;
  gap: 0;
}
.list-title-text {
  min-width: 0;
  white-space: nowrap;
}
.virtual-toggle {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-inline-start: 4px;
  font-weight: 400;
  cursor: pointer;
  user-select: none;
}
.virtual-toggle input[type="checkbox"] {
  appearance: none;
  -webkit-appearance: none;
  width: 10px;
  height: 10px;
  margin: 0;
  flex: none;
  border: 1px solid var(--text-secondary);
  border-radius: 3px;
  background: transparent;
  cursor: pointer;
  position: relative;
}
.virtual-toggle input[type="checkbox"]:checked {
  background: var(--accent);
  border-color: var(--accent);
}
.virtual-toggle input[type="checkbox"]:checked::after {
  content: '';
  position: absolute;
  left: 2.5px;
  top: 0.5px;
  width: 2.5px;
  height: 4px;
  border: solid #fff;
  border-width: 0 1.5px 1.5px 0;
  transform: rotate(45deg);
}
.virtual-toggle span {
  font-size: 11px;
  color: var(--text-secondary);
  white-space: nowrap;
}
.collapse-btn {
  flex: none;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  margin-inline-start: auto;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
  transition: color 0.15s, background-color 0.15s, transform 0.18s ease;
}
.collapse-btn:hover {
  color: var(--accent);
  background: var(--accent-soft);
}
.list-header :deep(.list-refresh.el-button) {
  background-color: transparent;
}
.list-body {
  position: relative;
  container-type: inline-size;
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.list-colhead {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 0 10px;
  font-size: 11px;
  color: var(--text-secondary);
}
.col-main {
  flex: 1;
  min-width: 0;
}
.col-side {
  flex: none;
  display: flex;
  align-items: center;
  gap: 4px;
}
.col-status {
  width: 52px;
  flex: none;
  display: flex;
  justify-content: flex-start;
}
.col-toggle {
  width: 28px;
  flex: none;
  display: flex;
  justify-content: center;
}
.col-action {
  width: 28px;
  flex: none;
  display: flex;
  justify-content: flex-end;
}
.adapter-row {
  position: relative;
  z-index: 1;
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 8px 10px;
  border-radius: var(--list-row-radius);
  cursor: pointer;
  background: transparent;
  transition: background-color 0.15s, box-shadow 0.15s;
}
.adapter-row:hover:not(.is-current) {
  background-color: var(--list-hover-bg);
  box-shadow: inset 0 0 0 1px var(--list-hover-border);
}
@media (prefers-reduced-motion: reduce) {
  .adapter-row,
  .collapse-btn {
    transition: none;
  }
}

.adapter-main {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.adapter-name {
  font-weight: 600;
  font-size: 12px;
  display: flex;
  align-items: center;
  gap: 4px;
  min-width: 0;
}
.adapter-default-badge {
  flex: none;
  padding: 1px 4px;
  border: 1px solid color-mix(in srgb, var(--text-primary) 12%, transparent);
  border-radius: 5px;
  background: color-mix(in srgb, var(--text-primary) 4%, transparent);
  color: color-mix(in srgb, var(--text-primary) 72%, var(--text-secondary));
  font-size: 10px;
  font-weight: 500;
  line-height: 1.2;
  white-space: nowrap;
}
.name-text {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.adapter-desc {
  color: var(--list-secondary-text);
  font-size: 11px;
  line-height: 1.3;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

@container (max-width: 255px) {
  .list-colhead .col-side {
    display: none;
  }
  .adapter-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }
  .adapter-row > .col-side {
    justify-self: end;
  }
}

.status-tag {
  white-space: nowrap;
  max-width: none;
  flex: none;
  font-size: 11px;
  padding: 1px 6px;
  height: auto;
  line-height: 1.4;
}

.switch {
  position: relative;
  width: 24px;
  height: 14px;
  padding: 0;
  border: none;
  border-radius: 7px;
  background: var(--text-secondary);
  cursor: pointer;
  transition: background 0.15s;
}
.switch-thumb {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 10px;
  height: 10px;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 1px 2px rgba(0, 0, 0, 0.3);
  transition: left 0.15s;
}
.switch.is-on {
  background: var(--success);
}
.switch.is-on .switch-thumb {
  left: 12px;
}
.switch:hover:not(:disabled) {
  filter: brightness(1.1);
}
.switch:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.pin-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  padding: 0;
  border: none;
  background: transparent;
  border-radius: 6px;
  color: var(--text-secondary);
  cursor: pointer;
  transition:
      color 0.15s,
      background 0.15s;
}
.pin-btn svg {
  width: 15px;
  height: 15px;
  fill: currentColor;
}
.pin-btn:hover {
  color: var(--accent);
  background: var(--accent-soft);
}
.pin-btn.is-on {
  color: var(--accent);
}

.list-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: 11px;
  padding-top: 6px;
}
.net-link {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 6px;
  border: none;
  background: transparent;
  border-radius: 6px;
  font-size: 11px;
  color: var(--text-secondary);
  cursor: pointer;
  transition:
      color 0.15s,
      background 0.15s;
}
.net-link:hover {
  color: var(--accent);
  background: var(--accent-soft);
}

.tip-info {
  width: min(224px, calc(100vw - 64px));
}
.tip-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 4px;
}
.tip-name {
  min-width: 0;
  overflow-wrap: anywhere;
  font-weight: 650;
}
.tip-status {
  flex: none;
  padding: 2px 6px;
  border-radius: 999px;
  font-size: 9px;
  line-height: 1;
  color: var(--success);
  background: color-mix(in srgb, var(--success) 12%, transparent);
}
.tip-status.is-disabled {
  color: var(--text-secondary);
  background: color-mix(in srgb, var(--text-secondary) 12%, transparent);
}
.tip-status.is-disconnected {
  color: var(--danger);
  background: color-mix(in srgb, var(--danger) 12%, transparent);
}
.tip-device {
  margin-top: 2px;
  padding-bottom: 5px;
  border-bottom: 1px solid var(--panel-border);
  color: var(--text-secondary);
  overflow-wrap: anywhere;
}
.tip-grid {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 4px 8px;
  padding-top: 4px;
}
.tip-cell {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}
.tip-cell span {
  color: var(--text-secondary);
}
.tip-cell strong {
  min-width: 0;
  color: var(--text-primary);
  font-weight: 550;
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
}
</style>