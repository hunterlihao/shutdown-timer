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
    return { background: "var(--well)" };
  }
  return {
    background: `conic-gradient(from -90deg, var(--ink) 0 ${darkPct.value}%, var(--azure-soft) ${darkPct.value}% 100%)`,
  };
});

const totalSeconds = computed(() => Math.floor(Math.max(0, props.remainingMs) / 1000));
const days = computed(() => Math.floor(totalSeconds.value / 86400));

const timeText = computed(() => {
  const total = totalSeconds.value;
  const h = Math.floor((total % 86400) / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(h)}:${pad(m)}:${pad(s)}`;
});

const label = computed(() => {
  if (!props.hasTask) return "等待新任务";
  if (props.paused) return "已暂停";
  return `距离${props.actionLabel}`;
});
</script>

<template>
  <div class="dial-wrap">
    <!-- 60 个刻度对应一分钟，外环本身就是时间单位，而不是装饰线。 -->
    <div class="dial__ticks" aria-hidden="true"></div>
    <div class="dial" :style="dialStyle" aria-hidden="true">
      <div class="dial__hole"></div>
    </div>
    <div class="dial__content">
      <span v-if="hasTask && days > 0" class="dial__days mono">{{ days }} 天</span>
      <div class="dial__time mono">{{ hasTask ? timeText : "--:--:--" }}</div>
      <div class="dial__label">{{ label }}</div>
    </div>
  </div>
</template>

<style scoped>
.dial-wrap {
  position: relative;
  width: 196px;
  height: 196px;
  flex: none;
}

.dial__ticks {
  position: absolute;
  inset: -9px;
  border-radius: 50%;
  background: repeating-conic-gradient(
    from -0.5deg,
    var(--rule-strong) 0deg 1deg,
    transparent 1deg 6deg
  );
  -webkit-mask: radial-gradient(farthest-side, transparent calc(100% - 5px), #000 0);
  mask: radial-gradient(farthest-side, transparent calc(100% - 5px), #000 0);
  opacity: 0.8;
}

.dial {
  position: absolute;
  inset: 0;
  border-radius: 50%;
  box-shadow: 0 0 0 1px var(--ink);
  transition: background var(--dur) var(--ease);
}

/* 中心保持纸白，阴影推进到任何位置时数字都清晰。 */
.dial__hole {
  position: absolute;
  inset: 16%;
  border-radius: 50%;
  background: var(--surface);
  border: 1px solid var(--rule);
}

.dial__content {
  position: absolute;
  inset: 16%;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 5px;
  text-align: center;
}

.dial__days {
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--azure-soft);
  color: var(--azure);
  font-size: 10px;
  font-weight: 700;
}

.dial__time {
  font-size: 26px;
  font-weight: 700;
  letter-spacing: 0.01em;
  color: var(--ink);
}

.dial__label {
  font-size: 11px;
  color: var(--ink-3);
  letter-spacing: 0.06em;
}

@media (prefers-reduced-motion: reduce) {
  .dial {
    transition: none;
  }
}
</style>
