<script setup lang="ts">
defineProps<{
	state: 'ready' | 'running' | 'completed' | 'stopped' | 'failed';
	text: string;
}>();
</script>

<template>
	<span class="operation-status" :class="state" role="status">
		<span class="operation-status-dot" aria-hidden="true"></span>
		{{ text }}
	</span>
</template>

<style scoped>
.operation-status {
	display: inline-flex;
	align-items: center;
	gap: 6px;
	color: var(--text-secondary);
	font-size: 11px;
	line-height: 1.4;
	white-space: nowrap;
}
.operation-status-dot {
	width: 6px;
	height: 6px;
	flex: none;
	border-radius: 50%;
	background: var(--text-secondary);
}
.ready .operation-status-dot {
	background: var(--success);
}
.running .operation-status-dot {
	background: var(--update-accent);
}
.completed .operation-status-dot {
	background: var(--accent);
}
.failed .operation-status-dot {
	background: var(--danger);
}
</style>
