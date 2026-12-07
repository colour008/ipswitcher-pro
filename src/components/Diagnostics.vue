<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { ElMessage } from 'element-plus';
import { ArrowDown, ArrowUp, Close, Delete, Plus, RefreshLeft, RefreshRight, VideoPause, VideoPlay } from '@element-plus/icons-vue';
import AdapterConnectionBadge from './AdapterConnectionBadge.vue';
import AdapterIdentity from './AdapterIdentity.vue';
import CompactTooltip from './CompactTooltip.vue';
import DiagnosticTerminal from './DiagnosticTerminal.vue';
import { emitConfigChanged, saveConfig } from '@/api/ipc';
import { appConfig, currentAdapter } from '@/composables/useStore';
import { useBubbleIndicator } from '@/composables/useBubbleIndicator';
import type { DiagCommand } from '@/types';

const adapter = computed(currentAdapter);

/// 内置预设命令（不落盘，界面上不允许删除）。
const BUILTIN_COMMANDS: DiagCommand[] = [
  { id: 'ipconfig_all', name: 'ipconfig /all', command: 'ipconfig /all', need_target: false, default_target: null, builtin: true },
  { id: 'ping', name: 'ping', command: 'ping {target}', need_target: true, default_target: 'baidu.com', builtin: true },
  { id: 'tracert', name: 'tracert', command: 'tracert {target}', need_target: true, default_target: 'baidu.com', builtin: true },
  { id: 'arp', name: 'arp -a', command: 'arp -a', need_target: false, default_target: null, builtin: true },
  { id: 'nslookup', name: 'nslookup', command: 'nslookup {target}', need_target: true, default_target: 'baidu.com', builtin: true },
  { id: 'netstat', name: 'netstat', command: 'netstat', need_target: false, default_target: null, builtin: true },
  { id: 'route', name: 'route print', command: 'route print', need_target: false, default_target: null, builtin: true },
  { id: 'flushdns', name: '清空 DNS 缓存', command: 'ipconfig /flushdns', need_target: false, default_target: null, builtin: true },
];

defineProps<{ cursorColor?: string | null; fontSize?: number | null }>();
const customCommands = computed(() => appConfig.value.diag_commands ?? []);
const hiddenBuiltin = computed(() => appConfig.value.hidden_builtin ?? []);
const commands = computed(() => [
  ...BUILTIN_COMMANDS.filter((c) => !hiddenBuiltin.value.includes(c.id)),
  ...customCommands.value,
]);

const selectedId = ref<string | null>(BUILTIN_COMMANDS[0].id);
const target = ref('');
const extraArgs = ref('');
const terminalRef = ref<InstanceType<typeof DiagnosticTerminal> | null>(null);
const restartingTerminal = ref(false);

/// 终端运行状态：已就绪 / 执行中 / 正在终止
type TermStatus = 'ready' | 'running' | 'stopped';
const termStatus = ref<TermStatus>('ready');
const statusLabels: Record<TermStatus, string> = {
  ready: '已就绪',
  running: '执行中',
  stopped: '正在终止',
};
const isRunning = computed(() => termStatus.value === 'running');

/// 管理模式：长按后进入，选项右上角显示删除角标并抖动
const manageMode = ref(false);
/// 当前正在编辑的自定义命令 id；null 表示新增
const editingId = ref<string | null>(null);
let pressTimer: ReturnType<typeof setTimeout> | null = null;
/// 长按刚触发进入管理模式，抑制本次松手点击误触编辑窗
let longPressFired = false;

/// 命令列表收起 / 展开（命令超出一行宽度时可展开全部）
const listRef = ref<HTMLElement | null>(null);
const expanded = ref(false);
const hasOverflow = ref(false);
let listObserver: ResizeObserver | null = null;

function checkOverflow() {
  const el = listRef.value;
  if (!el) return;
  hasOverflow.value = el.scrollWidth > el.clientWidth + 2;
}

function toggleExpand() {
  expanded.value = !expanded.value;
  if (!expanded.value) requestAnimationFrame(checkOverflow);
}

const selectedCommand = computed(() => commands.value.find((c) => c.id === selectedId.value));
const { containerRef: presetGroupRef, indicatorRef: presetIndicatorRef } = useBubbleIndicator({
  direction: 'horizontal',
  activeSelector: '.el-radio-button.is-active',
  config: { maxStretch: 0.025, stretchFactor: 0.00008, damping: 25 },
  watchSources: () => [selectedId.value, commands.value.map((cmd) => cmd.id)],
});

watch(selectedId, (id) => {
  const cmd = commands.value.find((c) => c.id === id);
  target.value = cmd?.default_target ?? '';
  extraArgs.value = cmd?.extra_args ?? '';
});

/// 按命令模板组装完整命令行：含 {target} 占位则替换目标，未写占位则在目标非空时追加末尾；
/// 再追加附加参数输入框中的内容（命令自带预设附加参数已在选中时回填到该框）。
function composeCommand(cmd: DiagCommand): string {
  let line = cmd.command;
  const t = target.value.trim() || cmd.default_target || '';
  if (line.includes('{target}')) {
    line = line.replaceAll('{target}', t);
  } else if (t) {
    line = `${line} ${t}`;
  }
  const args = extraArgs.value.trim();
  if (args) line = `${line} ${args}`;
  return line;
}

function runSelected() {
  const cmd = selectedCommand.value;
  if (!cmd) return;
  terminalRef.value?.runCommand(composeCommand(cmd));
  terminalRef.value?.focus();
}

/// 选中命令 / 目标 / 附加参数变化后，把组装好的命令预填到终端输入行，回车即可执行
function refreshPreview() {
  const cmd = selectedCommand.value;
  terminalRef.value?.previewCommand(cmd ? composeCommand(cmd) : '');
}

watch(
    () => [selectedId.value, target.value, extraArgs.value, commands.value.map((c) => c.id).join(',')],
    refreshPreview,
);

onMounted(refreshPreview);

// —— 命令库新增 / 编辑 / 删除 ——
const dialogVisible = ref(false);
const form = ref({ name: '', command: '', need_target: false, default_target: '', extra_args: '' });
const nameError = ref('');
const commandError = ref('');
const savingCommand = ref(false);
/// 另存为来源的内置命令 id（编辑内置时记录，保存后隐藏该内置）
const sourceBuiltinId = ref<string | null>(null);

const dialogTitle = computed(() => (editingId.value ? '编辑常用命令' : '添加常用命令'));

watch(() => [form.value.name, form.value.command], () => {
  nameError.value = '';
  commandError.value = '';
});

function openDialog(cmd: DiagCommand | null) {
  nameError.value = '';
  commandError.value = '';
  editingId.value = cmd && !cmd.builtin ? cmd.id : null;
  sourceBuiltinId.value = cmd?.builtin ? cmd.id : null;
  form.value = {
    name: cmd?.name ?? '',
    command: cmd?.command ?? '',
    need_target: cmd?.need_target ?? false,
    default_target: cmd?.default_target ?? '',
    extra_args: cmd?.extra_args ?? '',
  };
  dialogVisible.value = true;
}

function closeDialog() {
  dialogVisible.value = false;
  editingId.value = null;
  sourceBuiltinId.value = null;
}

async function saveCommand() {
  if (savingCommand.value) return;
  const name = form.value.name.trim();
  const command = form.value.command.trim();
  nameError.value = !name ? '请输入名称' :
      commands.value.some((item) => item.name.toLowerCase() === name.toLowerCase() && item.id !== editingId.value) ? '该名称已存在' : '';
  commandError.value = !command ? '请输入命令' : '';
  if (nameError.value || commandError.value) return;
  const hasTarget = command.includes('{target}') || !!form.value.default_target.trim();
  const item: DiagCommand = {
    id: editingId.value ?? crypto.randomUUID(),
    name,
    command,
    need_target: hasTarget,
    default_target: form.value.default_target.trim() || null,
    extra_args: form.value.extra_args.trim() || null,
    builtin: false,
  };
  savingCommand.value = true;
  try {
    const nextCommands = editingId.value
        ? (appConfig.value.diag_commands ?? []).map((c) => (c.id === editingId.value ? item : c))
        : [...(appConfig.value.diag_commands ?? []), item];
    const nextHidden = sourceBuiltinId.value
        ? [...new Set([...(appConfig.value.hidden_builtin ?? []), sourceBuiltinId.value])]
        : (appConfig.value.hidden_builtin ?? []);
    await saveConfig({ ...appConfig.value, diag_commands: nextCommands, hidden_builtin: nextHidden });
    appConfig.value.diag_commands = nextCommands;
    appConfig.value.hidden_builtin = nextHidden;
    emitConfigChanged();
    selectedId.value = item.id;
    target.value = item.default_target ?? '';
    extraArgs.value = item.extra_args ?? '';
    closeDialog();
    manageMode.value = false;
    ElMessage.success(editingId.value ? '已保存修改' : '已添加到常用命令');
  } catch (error) {
    ElMessage.error(`保存命令失败：${error}`);
  } finally {
    savingCommand.value = false;
  }
}

async function removeCommand(id: string) {
  const targetCmd = commands.value.find((c) => c.id === id);
  const nextHidden = targetCmd?.builtin
    ? [...new Set([...(appConfig.value.hidden_builtin ?? []), id])]
    : (appConfig.value.hidden_builtin ?? []);
  const nextCommands = targetCmd?.builtin
    ? (appConfig.value.diag_commands ?? [])
    : (appConfig.value.diag_commands ?? []).filter((c) => c.id !== id);
  await saveConfig({ ...appConfig.value, diag_commands: nextCommands, hidden_builtin: nextHidden });
  appConfig.value.diag_commands = nextCommands;
  appConfig.value.hidden_builtin = nextHidden;
  emitConfigChanged();
  if (selectedId.value === id) {
    const rest = commands.value.filter((c) => c.id !== id);
    selectedId.value = rest[0]?.id ?? null;
  }
}

async function restoreBuiltin() {
  const nextHidden: string[] = [];
  await saveConfig({ ...appConfig.value, hidden_builtin: nextHidden });
  appConfig.value.hidden_builtin = nextHidden;
  emitConfigChanged();
}

function startPress() {
  cancelPress();
  pressTimer = setTimeout(() => {
    manageMode.value = true;
    longPressFired = true;
  }, 450);
}

function cancelPress() {
  if (pressTimer) {
    clearTimeout(pressTimer);
    pressTimer = null;
  }
}

/// 点击命令选项、删除角标或按钮之外的任意空白处，退出管理模式
function onWrapClick(event: MouseEvent) {
  if (!manageMode.value) return;
  const el = event.target as HTMLElement;
  if (el.closest('.el-radio-button, .cmd-delete, .el-button')) return;
  manageMode.value = false;
}

/// 普通模式下再次点选时重新预填，管理模式下打开编辑窗。
function onButtonClick(cmd: DiagCommand, event: MouseEvent) {
  if (longPressFired) {
    longPressFired = false;
    event.preventDefault();
    event.stopPropagation();
    return;
  }
  if (manageMode.value) {
    event.preventDefault();
    event.stopPropagation();
    openDialog(cmd);
    return;
  }
  // Element Plus 会拦截原生 radio 的点击冒泡，这里处理外层 label 的点击。
  if (cmd.id === selectedId.value && !(event.target instanceof HTMLInputElement)) {
    refreshPreview();
  }
}

async function restartTerminal() {
  if (restartingTerminal.value) return;
  restartingTerminal.value = true;
  try {
    await terminalRef.value?.restart();
  } finally {
    restartingTerminal.value = false;
  }
}

function clearTerminal() {
  terminalRef.value?.clear();
}

function interruptCommand() {
  terminalRef.value?.interrupt();
}

onMounted(() => {
  target.value = selectedCommand.value?.default_target ?? '';
  requestAnimationFrame(checkOverflow);
  if (listRef.value) {
    listObserver = new ResizeObserver(checkOverflow);
    listObserver.observe(listRef.value);
  }
});

watch(commands, () => requestAnimationFrame(checkOverflow));

onBeforeUnmount(() => {
  cancelPress();
  listObserver?.disconnect();
  listObserver = null;
});
</script>

<template>
  <div class="diag-wrap" @click="onWrapClick">
    <div class="panel diag-toolbar">
      <AdapterIdentity :adapter="adapter">
        <AdapterConnectionBadge :adapter="adapter" />
      </AdapterIdentity>

      <div class="preset-row" :class="{ 'is-managing': manageMode }">
        <div class="cmd-list" :class="{ expanded }" ref="listRef">
          <el-radio-group ref="presetGroupRef" v-model="selectedId" aria-label="常用命令" size="default">
            <span ref="presetIndicatorRef" class="command-selection-indicator" aria-hidden="true"></span>
            <el-radio-button
                v-for="cmd in commands"
                :key="cmd.id"
                :value="cmd.id"
                @mousedown="startPress"
                @mouseup="cancelPress"
                @mouseleave="cancelPress"
                @click="onButtonClick(cmd, $event)"
            >
              <span class="cmd-label">{{ cmd.name }}</span>
              <button
                  v-if="manageMode"
                  type="button"
                  class="cmd-delete"
                  aria-label="删除命令"
                  @click.stop="removeCommand(cmd.id)"
              >
                <el-icon><Close /></el-icon>
              </button>
            </el-radio-button>
          </el-radio-group>
        </div>
        <div class="preset-actions">
          <el-button
              v-if="hasOverflow || expanded"
              size="small"
              class="toggle-cmd-btn"
              :aria-label="expanded ? '收起命令' : '展开全部命令'"
              @click="toggleExpand"
          >
            <el-icon><ArrowUp v-if="expanded" /><ArrowDown v-else /></el-icon>
          </el-button>
          <el-button size="small" class="save-cmd-btn" @click="openDialog(null)">
            <el-icon><Plus /></el-icon>
          </el-button>
          <CompactTooltip v-if="hiddenBuiltin.length" text="恢复内置默认命令，保留自定义命令" placement="top">
            <el-button size="small" class="restore-cmd-btn" aria-label="恢复默认命令" @click="restoreBuiltin">
              <el-icon><RefreshLeft /></el-icon>
            </el-button>
          </CompactTooltip>
        </div>
      </div>

      <div class="command-row">
        <el-input
            v-model="target"
            placeholder="目标地址或域名，如 baidu.com"
            aria-label="目标地址或域名"
            class="target-input"
            clearable>
          <template #prefix><span class="input-prefix">目标</span></template>
        </el-input>
        <el-input
            v-model="extraArgs"
            placeholder="可选，如 -n 10 -l 1000"
            aria-label="附加参数"
            class="extra-args-input"
            clearable>
          <template #prefix><span class="input-prefix">附加参数</span></template>
        </el-input>
        <div class="command-actions">
          <el-button v-if="!isRunning" size="small" type="primary" class="run-btn" :disabled="termStatus !== 'ready' || restartingTerminal" @click="runSelected">
            <el-icon><VideoPlay /></el-icon><span>执行</span>
          </el-button>
          <el-button v-else size="small" class="run-btn stop-btn" @click="interruptCommand">
            <el-icon><VideoPause /></el-icon><span>终止</span>
          </el-button>
        </div>
      </div>
    </div>

    <div class="panel diag-output">
      <div class="term-titlebar">
        <div class="term-title-left">
          <svg class="term-title-icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <rect x="1.2" y="2.6" width="13.6" height="10.8" rx="2.2" fill="#1e293b" stroke="#475569" stroke-width="0.9"/>
            <path d="M3.6 5.6 L5.6 7.6 L3.6 9.6" fill="none" stroke="#4ade80" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/>
            <line x1="7" y1="9.7" x2="10.2" y2="9.7" stroke="#60a5fa" stroke-width="1.4" stroke-linecap="round"/>
          </svg>
          <span class="term-title">终端</span>
          <span class="term-status" :class="`status-${termStatus}`">
            <span class="term-dot" :class="`dot-${termStatus}`"></span>
            <span class="term-status-text">{{ statusLabels[termStatus] }}</span>
          </span>
        </div>
        <div class="term-title-actions">
          <CompactTooltip text="重启终端">
            <el-button size="small" class="icon-action" :loading="restartingTerminal" aria-label="重启终端" @click="restartTerminal">
              <el-icon><RefreshRight /></el-icon>
            </el-button>
          </CompactTooltip>
          <CompactTooltip text="清空输出">
            <el-button size="small" class="icon-action clear-action" :disabled="termStatus !== 'ready' || restartingTerminal" aria-label="清空输出" @click="clearTerminal">
              <el-icon><Delete /></el-icon>
            </el-button>
          </CompactTooltip>
        </div>
      </div>
      <DiagnosticTerminal ref="terminalRef" :cursor-color="cursorColor" :font-size="fontSize" @status-change="termStatus = $event" />
    </div>

    <el-dialog v-model="dialogVisible" class="diag-command-dialog" width="440px" append-to-body
               :title="dialogTitle" :close-on-click-modal="!savingCommand" :close-on-press-escape="!savingCommand">
      <form class="cmd-form" @submit.prevent="saveCommand">
        <div class="cmd-field">
          <label for="cmd-name">名称</label>
          <el-input id="cmd-name" v-model="form.name" placeholder="例如：持续 Ping 网关" maxlength="32" />
          <span v-if="nameError" class="cmd-field-error">{{ nameError }}</span>
        </div>
        <div class="cmd-field">
          <label for="cmd-command">命令</label>
          <el-input id="cmd-command" v-model="form.command" placeholder="例如：ping -t" />
          <span v-if="commandError" class="cmd-field-error">{{ commandError }}</span>
        </div>
        <div class="cmd-field">
          <label for="cmd-default-target">默认目标</label>
          <el-input id="cmd-default-target" v-model="form.default_target" placeholder="例如：baidu.com（可留空）" />
        </div>
        <div class="cmd-field">
          <label for="cmd-extra-args">附加参数</label>
          <el-input id="cmd-extra-args" v-model="form.extra_args" placeholder="可选，如 -n 10 -l 1000" />
        </div>
      </form>
      <template #footer>
        <el-button @click="closeDialog">取消</el-button>
        <el-button type="primary" :loading="savingCommand" @click="saveCommand">{{ editingId ? '保存' : '添加命令' }}</el-button>
      </template>
    </el-dialog>
  </div>
</template>

<style scoped>
.diag-wrap {
  display: flex;
  flex-direction: column;
  gap: 8px;
  height: 100%;
  min-height: 0;
  font-family: inherit;
}
.diag-toolbar {
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.preset-row {
  position: relative;
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  gap: 8px;
  padding-top: 6px;
}
.cmd-list {
  flex: 1 1 0;
  min-width: 0;
  display: flex;
  flex-wrap: nowrap;
  overflow: visible;
}
.cmd-list.expanded {
  flex-wrap: wrap;
  overflow: visible;
}
.cmd-list :deep(.el-radio-group) {
  position: relative;
  display: flex;
  flex-wrap: inherit;
  width: 100%;
  min-width: 0;
  gap: 8px;
}
.command-selection-indicator {
  position: absolute;
  left: 0;
  top: 0;
  z-index: 0;
  box-sizing: border-box;
  opacity: 0;
  pointer-events: none;
  border: 1px solid var(--list-selection-border);
  border-radius: 8px;
  background: linear-gradient(
    180deg,
    color-mix(in srgb, var(--list-selection-bg), var(--panel-bg) 50%),
    var(--list-selection-bg)
  ), var(--panel-bg);
  box-shadow: inset 0 1px var(--panel-border-glass),
    0 2px 5px color-mix(in srgb, var(--accent) 14%, transparent);
  transform-origin: center;
  will-change: transform, width, opacity;
}
.preset-row :deep(.el-radio-button) {
  position: relative;
  z-index: 1;
}
.preset-row :deep(.el-radio-button__inner) {
  position: relative;
  border: 1px solid var(--input-border);
  outline: none;
  display: inline-flex;
  align-items: center;
  line-height: 1.3;
  border-radius: 8px;
  background: var(--panel-bg);
  box-shadow: inset 0 1px var(--panel-border-glass), 0 1px 2px rgb(0 0 0 / 6%);
  padding: 3px 8px;
  color: color-mix(in srgb, var(--text-secondary) 82%, var(--text-primary));
  font-family: inherit;
  font-size: 12px;
  transition: color 160ms ease, background-color 160ms ease,
    border-color 160ms ease, box-shadow 160ms ease;
}
.preset-row :deep(.el-radio-button.is-active .el-radio-button__inner) {
  border-color: transparent;
  background: transparent !important;
  box-shadow: none !important;
  color: color-mix(in srgb, var(--accent) 78%, var(--text-primary));
  font-weight: 600;
}
.preset-row :deep(.el-radio-button:not(.is-active):hover .el-radio-button__inner) {
  background: linear-gradient(var(--list-hover-bg), var(--list-hover-bg)), var(--panel-bg);
  border-color: var(--list-hover-border);
  color: var(--text-primary);
}
.preset-row :deep(.el-radio-button:not(.is-active):active .el-radio-button__inner) {
  box-shadow: inset 0 1px 3px rgb(0 0 0 / 10%);
}
.preset-row :deep(.el-radio-button__original-radio:focus-visible + .el-radio-button__inner) {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}
.cmd-label {
  white-space: nowrap;
  font-family: inherit;
  font-size: 12px;
  font-weight: inherit;
}
.cmd-delete {
  position: absolute;
  top: -6px;
  right: -6px;
  display: inline-grid;
  place-items: center;
  width: 15px;
  height: 15px;
  padding: 0;
  border: 1px solid var(--panel-border);
  border-radius: 50%;
  background: var(--panel-bg);
  color: var(--text-secondary);
  cursor: pointer;
  z-index: 4;
}
.cmd-delete:hover {
  background: #f56c6c;
  border-color: #f56c6c;
  color: #fff;
}
.cmd-delete .el-icon {
  width: 9px;
  height: 9px;
}
.preset-row.is-managing :deep(.el-radio-button) {
  animation: cmd-jiggle 0.32s ease-in-out infinite;
}
.preset-row.is-managing :deep(.el-radio-button:nth-child(even)) {
  animation-direction: reverse;
}
@keyframes cmd-jiggle {
  0%, 100% { transform: rotate(-1.6deg); }
  50% { transform: rotate(1.6deg); }
}
.preset-actions {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 4px;
}
.save-cmd-btn,
.restore-cmd-btn,
.toggle-cmd-btn {
  flex: none;
  width: 28px;
  min-width: 0;
  height: auto;
  margin: 0;
  padding: 3px 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 1px solid var(--input-border);
  border-radius: 7px;
  background: transparent;
  font-family: inherit;
  font-size: 12px;
  font-weight: 500;
  line-height: 1.3;
  transition: border-color 160ms ease, background-color 160ms ease, color 160ms ease;
}
.save-cmd-btn {
  color: var(--accent);
}
.restore-cmd-btn {
  color: var(--success);
}
.toggle-cmd-btn {
  color: color-mix(in srgb, var(--text-secondary) 82%, var(--text-primary));
}
.save-cmd-btn :deep(.el-icon),
.restore-cmd-btn :deep(.el-icon),
.toggle-cmd-btn :deep(.el-icon) {
  font-size: 13px;
}
.save-cmd-btn:hover {
  border-color: var(--accent);
  background: var(--accent-soft);
  color: var(--accent);
}
.restore-cmd-btn:hover {
  border-color: var(--success);
  background: color-mix(in srgb, var(--success) 10%, transparent);
  color: var(--success);
}
.toggle-cmd-btn:hover {
  border-color: var(--list-hover-border);
  background: var(--list-hover-bg);
  color: var(--accent);
}
.command-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.diag-toolbar :deep(.el-input__wrapper) {
  min-height: 32px;
  border-radius: 8px;
  background: var(--input-bg);
  box-shadow: 0 0 0 1px var(--input-border) inset;
  font-family: inherit;
  font-size: 12px;
  transition: box-shadow 160ms ease;
}
.diag-toolbar :deep(.el-input__wrapper:hover) {
  box-shadow: 0 0 0 1px var(--input-hover-border) inset;
}
.diag-toolbar :deep(.el-input__wrapper.is-focus) {
  box-shadow: 0 0 0 1px var(--input-focus-border) inset,
  0 0 0 3px var(--accent-soft);
}
.diag-toolbar :deep(.el-input__inner) {
  font-family: inherit;
  font-size: 12px;
}
.diag-toolbar :deep(.target-input .el-input__inner::placeholder),
.diag-toolbar :deep(.extra-args-input .el-input__inner::placeholder) {
  font-size: 10px;
}
.input-prefix {
  display: inline-flex;
  align-items: center;
  margin-right: 8px;
  padding-right: 8px;
  border-right: 1px solid var(--input-border);
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 600;
  white-space: nowrap;
}
.target-input,
.command-row .extra-args-input {
  flex: 1 1 0;
  min-width: 0;
}
.command-actions {
  display: flex;
  flex: none;
  gap: 6px;
}
.command-actions :deep(.el-button) {
  height: 32px;
  min-width: 32px;
  padding: 0 10px;
  border-radius: 8px;
  font-family: inherit;
  font-size: 12px;
  font-weight: 550;
  transition: background-color 160ms ease, border-color 160ms ease,
  color 160ms ease, box-shadow 160ms ease, transform 160ms ease;
}
.command-actions :deep(.el-button + .el-button) {
  margin-left: 0;
}
.command-actions :deep(.run-btn) {
  min-width: 68px;
  border-color: var(--accent);
  background: var(--accent);
  box-shadow: 0 2px 7px color-mix(in srgb, var(--accent) 18%, transparent);
}
.command-actions :deep(.run-btn:hover) {
  background: color-mix(in srgb, var(--accent) 88%, var(--panel-bg));
  border-color: color-mix(in srgb, var(--accent) 88%, var(--panel-bg));
  box-shadow: 0 3px 10px color-mix(in srgb, var(--accent) 25%, transparent);
  transform: translateY(-1px);
}
.command-actions :deep(.icon-action) {
  width: 32px;
  padding: 0;
  border-color: var(--input-border);
  background: var(--input-bg);
  color: var(--text-secondary);
}
.command-actions :deep(.icon-action:hover) {
  border-color: var(--list-hover-border);
  background: var(--list-hover-bg);
  color: var(--accent);
}
.command-actions :deep(.clear-action:hover) {
  border-color: color-mix(in srgb, var(--danger) 45%, var(--input-border));
  background: color-mix(in srgb, var(--danger) 8%, var(--input-bg));
  color: var(--danger);
}
.command-actions :deep(.stop-btn) {
  min-width: 68px;
  border-color: color-mix(in srgb, var(--danger) 55%, var(--input-border));
  background: color-mix(in srgb, var(--danger) 10%, var(--input-bg));
  color: var(--danger);
  box-shadow: none;
}
.command-actions :deep(.stop-btn:hover) {
  background: color-mix(in srgb, var(--danger) 16%, var(--input-bg));
  border-color: var(--danger);
  color: var(--danger);
  transform: translateY(-1px);
}
.command-actions :deep(.el-button:focus-visible),
.save-cmd-btn:focus-visible,
.restore-cmd-btn:focus-visible,
.toggle-cmd-btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}
.diag-output {
  flex: 1;
  min-height: 0;
  position: relative;
  overflow: hidden;
  display: flex;
  flex-direction: column;
  padding: 2px 0 0;
  gap: 2px;
}

/* 终端标题栏 */
.term-titlebar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  flex: none;
  min-height: 32px;
  padding: 2px 8px 2px 10px;
}
.term-title-left {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.term-title-icon {
  width: 16px;
  height: 16px;
  flex: none;
}
.term-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-primary);
  white-space: nowrap;
}
.term-status {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 9px;
  border-radius: 999px;
  background: var(--list-hover-bg);
}
.term-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: #9aa0a8;
  flex: none;
}
.term-status-text {
  font-size: 11px;
  font-weight: 500;
  line-height: 1;
}
.dot-ready { background: var(--success); }
.dot-running {
  background: var(--accent);
  animation: term-dot-pulse 1.4s ease-out infinite;
}
.dot-stopped { background: var(--danger); }
.status-ready .term-status-text { color: var(--success); }
.status-running .term-status-text { color: var(--accent); }
.status-stopped .term-status-text { color: var(--danger); }

.term-title-actions {
  display: flex;
  align-items: center;
  gap: 2px;
  flex: none;
}
.term-title-actions :deep(.el-button) {
  height: 28px;
  width: 28px;
  padding: 0;
  border: none;
  border-radius: 8px;
  font-family: inherit;
  font-size: 12px;
  background: transparent;
  color: var(--text-secondary);
}
.term-title-actions :deep(.el-button:hover) {
  background: var(--list-hover-bg);
  color: var(--accent);
}
.term-title-actions :deep(.clear-action:not(:disabled):hover) {
  background: color-mix(in srgb, var(--danger) 8%, transparent);
  color: var(--danger);
}

.command-actions :deep(.run-btn:disabled),
.term-title-actions :deep(.clear-action:disabled) {
  background: transparent;
  border-color: transparent;
  box-shadow: none;
  color: var(--text-secondary);
  opacity: 0.65;
  font-size: 11px;
  transform: none;
}

.term-title-actions :deep(.el-button.clear-action:disabled) {
  background: transparent;
  color: color-mix(in srgb, var(--text-secondary) 65%, var(--panel-bg));
  opacity: 1;
  cursor: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='16' height='16' viewBox='0 0 16 16'%3E%3Ccircle cx='8' cy='8' r='5.8' fill='%23f5f6f8' stroke='%23c53030' stroke-width='1.6'/%3E%3Cpath d='M4 4l8 8' stroke='%23c53030' stroke-width='1.6'/%3E%3C/svg%3E") 8 8, not-allowed;
}

:global(html.dark .diag-wrap .term-title-actions .el-button.clear-action:disabled) {
  cursor: url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='16' height='16' viewBox='0 0 16 16'%3E%3Ccircle cx='8' cy='8' r='5.8' fill='%231a1d22' stroke='%23c53030' stroke-width='1.6'/%3E%3Cpath d='M4 4l8 8' stroke='%23c53030' stroke-width='1.6'/%3E%3C/svg%3E") 8 8, not-allowed;
}

@keyframes term-dot-pulse {
  0% { box-shadow: 0 0 0 0 color-mix(in srgb, var(--accent) 40%, transparent); }
  70% { box-shadow: 0 0 0 6px transparent; }
  100% { box-shadow: 0 0 0 0 transparent; }
}
:global(.diag-command-dialog.el-dialog) {
  max-width: calc(100vw - 32px);
  border: 1px solid var(--panel-border);
  border-radius: var(--radius);
  background: var(--panel-bg);
  box-shadow: 0 20px 56px rgb(0 0 0 / 22%);
}
:global(.diag-command-dialog .el-dialog__header) {
  margin: 0;
  padding: 18px 22px 4px;
}
:global(.diag-command-dialog .el-dialog__title) {
  color: var(--text-primary);
  font-size: 16px;
  font-weight: 650;
}
:global(.diag-command-dialog .el-dialog__body) {
  padding: 12px 22px 4px;
}
:global(.diag-command-dialog .el-dialog__footer) {
  padding: 12px 22px 18px;
}
:global(.diag-command-dialog .el-dialog__footer .el-button) {
  min-width: 78px;
  height: 34px;
  border-radius: var(--radius-sm);
  font-size: 12px;
}
.cmd-form {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px 12px;
}
.cmd-field {
  display: grid;
  gap: 5px;
  min-width: 0;
  align-content: start;
}
.cmd-field label {
  color: var(--text-secondary);
  font-size: 11px;
  line-height: 1.3;
}
.cmd-field :deep(.el-input__wrapper) {
  min-height: 34px;
  border-radius: var(--radius-sm);
  background: var(--input-bg);
  box-shadow: 0 0 0 1px var(--input-border) inset;
}
.cmd-field :deep(.el-input__inner) {
  font-size: 12px;
}
.cmd-field :deep(.el-input__inner)::placeholder {
  font-size: 11px;
  color: var(--text-secondary);
}
.cmd-field :deep(.el-input__wrapper:hover) {
  box-shadow: 0 0 0 1px var(--input-hover-border) inset;
}
.cmd-field :deep(.el-input__wrapper.is-focus) {
  box-shadow: 0 0 0 1px var(--input-focus-border) inset,
  0 0 0 3px var(--accent-soft);
}
.cmd-field-error {
  color: var(--danger);
  font-size: 11px;
  line-height: 1.3;
}
@media (max-width: 850px) {
  .command-row { flex-wrap: wrap; }
  .target-input,
  .command-row .extra-args-input { flex: 1 1 0; }
  .command-actions { margin-left: auto; }
}
@media (prefers-reduced-motion: reduce) {
  .preset-row :deep(.el-radio-button__inner),
  .save-cmd-btn,
  .restore-cmd-btn,
  .toggle-cmd-btn,
  .command-actions :deep(.el-button) { transition: none; }
  .command-actions :deep(.run-btn:hover) { transform: none; }
  .dot-running { animation: none; }
}
</style>
