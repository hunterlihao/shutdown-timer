<script setup lang="ts">
import { computed } from "vue";

const props = defineProps<{
  remainingMs: number;
  totalMs: number;
  paused: boolean;
  hasTask: boolean;
  actionLabel: string;
}>();

const ratio = computed(() => {
  if (!props.hasTask || props.totalMs <= 0) return 0;
  return Math.min(1, Math.max(0, props.remainingMs / props.totalMs));
});

/** 已流逝比例 = 阴影覆盖的比例；吞满即执行 */
const darkPct = computed(() => (props.hasTask ? (1 - ratio.value) * 100 : 0));

const dialStyle = computed(() => {
  if (!props.hasTask) {
    return { background: "var(--rule)" };
  }
  return {
    background: `conic-gradient(from -90deg, var(--ink) 0 ${darkPct.value}%, var(--azure-soft) ${darkPct.value}% 100%)`,
  };
});

const timeText = computed(() => {
  const ms = Math.max(0, props.remainingMs);
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(h)}:${pad(m)}:${pad(s)}`;
});

const label = computed(() => {
  if (!props.hasTask) return "没有待触发的任务";
  if (props.paused) return "已暂停";
  return `距离${props.actionLabel}`;
});
</script>

<template>
  <div class="dial-wrap">
    <div class="dial" :style="dialStyle" aria-hidden="true">
      <div class="dial__hole"></div>
    </div>
    <div class="dial__content">
      <div class="dial__time mono">{{ hasTask ? timeText : "--:--:--" }}</div>
      <div class="dial__label">{{ label }}</div>
    </div>
  </div>
</template>

<style scoped>
.dial-wrap {
  position: relative;
  width: 208px;
  height: 208px;
  flex: none;
}

.dial {
  position: absolute;
  inset: 0;
  border-radius: 50%;
  border: 1px solid var(--ink);
  transition: background var(--dur) var(--ease);
}

/* 挖空中心成环，文字落在纸面上（无论阴影转多少都可读） */
.dial__hole {
  position: absolute;
  inset: 17%;
  border-radius: 50%;
  background: var(--paper);
  border: 1px solid var(--rule);
}

.dial__content {
  position: absolute;
  inset: 17%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 4px;
  text-align: center;
}

.dial__time {
  font-size: 27px;
  font-weight: 700;
  letter-spacing: 0.02em;
  color: var(--ink);
}

.dial__label {
  font-size: 11px;
  color: var(--ink-3);
  letter-spacing: 0.06em;
}
</style>
