<script setup lang="ts">
import { computed } from "vue";

import type { Action, Kind, Schedule } from "../types";

const props = defineProps<{ schedules: readonly Schedule[]; now: number }>();
const emit = defineEmits<{
  (e: "pause", id: number): void;
  (e: "resume", id: number): void;
  (e: "edit", s: Schedule): void;
  (e: "remove", id: number): void;
  (e: "toggle", s: Schedule, enabled: boolean): void;
}>();

const ACTION_LABEL: Record<Action, string> = {
  shutdown: "关机",
  restart: "重启",
  sleep: "睡眠",
  hibernate: "休眠",
  logoff: "注销",
  lock: "锁屏",
};

const KIND_LABEL: Record<Kind, string> = {
  countdown: "倒计时",
  at_time: "定点",
  daily: "每日/每周",
};

const WD = ["日", "一", "二", "三", "四", "五", "六"];

function pad(n: number) {
  return String(n).padStart(2, "0");
}

function timeOfDay(ms: number) {
  const d = new Date(ms);
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function dateTime(ms: number) {
  const d = new Date(ms);
  return `${d.getMonth() + 1}月${d.getDate()}日 ${pad(d.getHours())}:${pad(
    d.getMinutes(),
  )}`;
}

/** 该任务「什么时候」——列表第二列 */
function whenLabel(s: Schedule): string {
  if (s.kind === "daily") {
    const minute = s.dailyMinute ?? 0;
    const hh = pad(Math.floor(minute / 60));
    const mm = pad(minute % 60);
    const days = WD.filter((_, i) => (s.weekdays & (1 << i)) !== 0).join("");
    const dayText =
      s.weekdays === 0b1111111 ? "每天" : days ? `周${days}` : "未选星期";
    return `${dayText} ${hh}:${mm}`;
  }
  if (s.kind === "at_time" && s.atMs) return dateTime(s.atMs);
  if (s.kind === "countdown") {
    if (s.durationSecs) {
      // 类型列已经写明「倒计时」，这里只给时长，避免同一行重复同一个词。
      const h = Math.floor(s.durationSecs / 3600);
      const m = Math.floor((s.durationSecs % 3600) / 60);
      const sec = s.durationSecs % 60;
      const parts: string[] = [];
      if (h > 0) parts.push(`${h} 时`);
      if (m > 0) parts.push(`${m} 分`);
      if (sec > 0) parts.push(`${sec} 秒`);
      return parts.join(" ") || "0 秒";
    }
  }
  return "—";
}

/** 距离触发（本地每秒计算，不依赖后端） */
function remainLabel(s: Schedule): string {
  if (s.paused) {
    const r = s.remainingSecs ?? 0;
    return `已暂停 · 剩 ${Math.floor(r / 60)}:${pad(r % 60)}`;
  }
  if (!s.enabled) return "已停用";
  if (!s.nextFireAt) return "—";
  const ms = s.nextFireAt - props.now;
  if (ms <= 0) return "即将执行";
  const total = Math.floor(ms / 1000);
  const d = Math.floor(total / 86400);
  const h = Math.floor((total % 86400) / 3600);
  const m = Math.floor((total % 3600) / 60);
  const sec = total % 60;
  if (d > 0) return `${d}天 ${h}时${m}分`;
  if (h > 0) return `${h}:${pad(m)}:${pad(sec)}`;
  return `${m}:${pad(sec)}`;
}

const rows = computed(() => props.schedules);
</script>

<template>
  <div class="board">
    <div class="board__head">
      <span class="col-when">触发</span>
      <span class="col-kind">类型</span>
      <span class="col-action">动作</span>
      <span class="col-remain">距离执行</span>
      <span class="col-state">启用</span>
      <span class="col-ops">操作</span>
    </div>

    <div v-if="rows.length === 0" class="board__empty">
      <div class="board__empty-glyph" aria-hidden="true"><i></i></div>
      <p>还没有任务。</p>
      <p class="board__empty-hint">点右上角「新建任务」，设定一个倒计时或定点时间。</p>
    </div>

    <div v-for="s in rows" :key="s.id" class="row" :class="{ 'row--off': !s.enabled }">
      <span class="col-when mono">{{ whenLabel(s) }}</span>
      <span class="col-kind">{{ KIND_LABEL[s.kind] }}</span>
      <span class="col-action">
        <span class="chip">{{ ACTION_LABEL[s.action] }}</span>
      </span>
      <span class="col-remain mono">{{ remainLabel(s) }}</span>
      <span class="col-state">
        <el-switch
          :model-value="s.enabled"
          size="small"
          @update:model-value="(v: boolean) => emit('toggle', s, v)"
        />
      </span>
      <span class="col-ops">
        <el-button
          v-if="s.kind === 'countdown' && !s.paused && s.enabled"
          text
          size="small"
          @click="emit('pause', s.id)"
        >
          暂停
        </el-button>
        <el-button
          v-else-if="s.kind === 'countdown' && s.paused"
          text
          size="small"
          @click="emit('resume', s.id)"
        >
          继续
        </el-button>
        <el-button text size="small" @click="emit('edit', s)">编辑</el-button>
        <el-button text size="small" type="danger" @click="emit('remove', s.id)">
          删除
        </el-button>
      </span>
    </div>
  </div>
</template>

<style scoped>
.board {
  border: 1px solid var(--rule);
  border-radius: var(--radius-object);
  background: var(--surface);
  overflow: hidden;
}

.board__head,
.row {
  display: grid;
  grid-template-columns: 1.5fr 0.9fr 0.8fr 1.2fr 0.7fr 1.2fr;
  align-items: center;
  gap: 8px;
  padding: 0 14px;
}

.board__head {
  height: 38px;
  background: var(--paper);
  border-bottom: 1px solid var(--rule);
  font-size: 10.5px;
  letter-spacing: 0.1em;
  color: var(--ink-3);
  font-weight: 600;
}

/* 表头与内容使用同一套居中规则，避免每列各自对齐造成视觉错位。 */
.board__head > *,
.row > * {
  text-align: center;
}

.row {
  height: 52px;
  border-bottom: 1px solid var(--rule);
  font-size: 13px;
  transition: background var(--dur) var(--ease);
}
.row:hover {
  background: var(--azure-tint);
}
.row:last-child {
  border-bottom: none;
}
.row--off {
  color: var(--ink-3);
}

/* 内容列的颜色只作用于行内，不能渗到表头。 */
.row .col-when {
  color: var(--ink);
  font-size: 13px;
}
.row--off .col-when {
  color: var(--ink-3);
}

.chip {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 46px;
  padding: 2px 9px;
  border: 1px solid transparent;
  border-radius: 999px;
  background: var(--azure-soft);
  font-size: 12px;
  color: var(--azure);
}

.row--off .chip {
  background: var(--well);
  color: var(--ink-3);
}

.row .col-remain {
  color: var(--azure);
  font-weight: 600;
}
.row--off .col-remain {
  color: var(--ink-3);
}

.col-action,
.col-state,
.col-ops {
  display: flex;
  align-items: center;
  justify-content: center;
}

.col-ops {
  gap: 4px;
}

.board__empty {
  padding: 30px 16px 34px;
  text-align: center;
  color: var(--ink-2);
  font-size: 13px;
}
.board__empty p {
  margin: 2px 0;
}
.board__empty-glyph {
  width: 46px;
  height: 46px;
  margin: 0 auto 12px;
  border-radius: 50%;
  background: var(--azure-soft);
  border: 1px solid var(--rule-strong);
  position: relative;
}
.board__empty-glyph i {
  position: absolute;
  right: -3px;
  top: -3px;
  width: 22px;
  height: 22px;
  border-radius: 50%;
  background: var(--surface);
  border: 1px solid var(--azure);
}
.board__empty-hint {
  color: var(--ink-3);
  font-size: 12px;
}

.row .col-kind,
.row .col-action,
.row .col-state {
  color: var(--ink-2);
}
</style>
