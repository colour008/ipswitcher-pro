<script setup lang="ts">
import { computed, ref, watchEffect } from 'vue';
import { ElButton, ElColorPickerPanel, ElInput, ElPopover } from 'element-plus';
import 'element-plus/es/components/color-picker-panel/style/css';
import 'element-plus/es/components/popover/style/css';
import { EditPen } from '@element-plus/icons-vue';
import CompactTooltip from './CompactTooltip.vue';

const props = defineProps<{ modelValue: string; presets: string[] }>();
const emit = defineEmits<{ 'update:modelValue': [v: string] }>();

const panelRef = ref<InstanceType<typeof ElColorPickerPanel> | null>(null);
const isCustom = computed(() => !!props.modelValue && !props.presets.some(
	color => color.toLowerCase() === props.modelValue.toLowerCase(),
));

const r = ref(255);
const g = ref(255);
const b = ref(255);
const a = ref(100);
const hex = ref('');

function initialColor() {
	return props.modelValue || getComputedStyle(document.documentElement).getPropertyValue('--accent').trim();
}

function clamp(n: number, max = 255) {
	return Math.max(0, Math.min(max, Math.round(Number(n) || 0)));
}
function toHex2(n: number) {
	return clamp(n).toString(16).padStart(2, '0');
}

function syncFields() {
	const inst = panelRef.value?.color;
	if (!inst) return;
	const rgb = inst.toRgb();
	r.value = Math.round(rgb.r);
	g.value = Math.round(rgb.g);
	b.value = Math.round(rgb.b);
	a.value = Math.round(rgb.a * 100);
	hex.value = `${toHex2(rgb.r)}${toHex2(rgb.g)}${toHex2(rgb.b)}`.toUpperCase();
}

function commitRgb() {
	panelRef.value?.color.fromString(`rgba(${clamp(r.value)},${clamp(g.value)},${clamp(b.value)},${clamp(a.value, 100) / 100})`);
	syncFields();
}
function commitAlpha() {
	panelRef.value?.color.set('alpha', clamp(a.value, 100));
	syncFields();
}
function commitHex() {
	const inst = panelRef.value?.color;
	if (!inst) return;
	const value = hex.value.trim().replace(/^#/, '');
	if (/^(?:[\da-f]{3}|[\da-f]{6})$/i.test(value)) {
		const alpha = inst.get('alpha');
		inst.fromString(`#${value}`);
		inst.set('alpha', alpha);
	}
	syncFields();
}

function confirmColor(hide: () => void) {
	const value = panelRef.value?.color.value;
	if (value) emit('update:modelValue', value.replace(/^(#[\da-f]{6})ff$/i, '$1'));
	hide();
}

watchEffect(syncFields);
</script>

<template>
	<ElPopover
		trigger="click"
		:persistent="false"
		@after-enter="panelRef?.update()"
		placement="bottom-start"
		:show-arrow="false"
		popper-class="custom-color-popover"
		:width="300"
	>
		<template #reference>
			<span class="settings-custom-anchor">
			<CompactTooltip text="自定义颜色" placement="top">
				<button type="button" class="settings-custom-entry" aria-label="自定义光标颜色"
					:aria-pressed="isCustom" :class="{ active: isCustom }"
					:style="isCustom ? { '--custom-cursor-color': modelValue } : undefined">
					<span class="settings-custom-sample" aria-hidden="true"></span>
					<el-icon class="settings-custom-icon"><EditPen /></el-icon>
				</button>
			</CompactTooltip>
			</span>
		</template>
		<template #default="{ hide }">
			<ElColorPickerPanel ref="panelRef" :model-value="initialColor()" color-format="hex" show-alpha :predefine="presets" :border="false">
				<template #footer>
					<div class="custom-color-body">
						<div class="custom-color-fields">
							<label class="custom-color-field">
								<span>R</span>
								<ElInput v-model.number="r" size="small" @change="commitRgb" />
							</label>
							<label class="custom-color-field">
								<span>G</span>
								<ElInput v-model.number="g" size="small" @change="commitRgb" />
							</label>
							<label class="custom-color-field">
								<span>B</span>
								<ElInput v-model.number="b" size="small" @change="commitRgb" />
							</label>
							<label class="custom-color-field">
								<span>A%</span>
								<ElInput v-model.number="a" size="small" @change="commitAlpha" />
							</label>
							<label class="custom-color-field custom-color-field-hex">
								<span>十六进制</span>
								<ElInput v-model="hex" size="small" @change="commitHex" />
							</label>
						</div>
						<div class="custom-color-actions">
							<ElButton size="small" @click="emit('update:modelValue', ''); hide()">清除</ElButton>
							<ElButton size="small" type="primary" @click="confirmColor(hide)">确定</ElButton>
						</div>
					</div>
				</template>
			</ElColorPickerPanel>
		</template>
	</ElPopover>
</template>
