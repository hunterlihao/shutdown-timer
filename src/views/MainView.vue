<script setup lang="ts">
import { computed, ref } from "vue";
import { ElMessageBox } from "element-plus";

import * as api from "../api";
import EclipseDial from "../components/EclipseDial.vue";
import NewTaskDialog from "../components/NewTaskDialog.vue";
import ScheduleBoard from "../components/ScheduleBoard.vue";
import { useAppStore } from "../stores/app";
import type { Action, Schedule, ScheduleInput } from "../types";

const store = useAppStore();
const s = store.state;

const dialogOpen = ref(false);
const editing = ref<Schedule | null>(null);

const ACTION_LABEL: Record<Action, string> = {
  shutdown: "关机",
  restart: "重启",
  sleep: "睡眠",
  hibernate: "休眠",
  logoff: "注销",
  lock: "锁屏",
};

const active = computed<Schedule | null>(() => {
  const list = s.schedules.filter(
    (x) => x.enabled && !x.paused && x.nextFireAt != null,
  );
  if (list.length === 0) return null;
  return list.reduce((a, b) =>
    (a.nextFireAt ?? Infinity) <= (b.nextFireAt ?? Infinity) ? a : b,
  );
});

const hasTask = computed(() => active.value != null);
const pausedAny = computed(
  () => !active.value && s.schedules.some((x) => x.paused),
);
const remainingMs = computed(() =>
  active.value?.nextFireAt ? active.value.nextFireAt - s.now : 0,
);
const totalMs = computed(() => {
  const a = active.value;
  if (!a) return 0;
  if (a.kind === "countdown" && a.durationSecs) return a.durationSecs * 1000;
  if (a.kind === "daily") return 24 * 3600 * 1000;
  // at_time：用「创建到触发」的跨度近似
  return Math.max(1, (a.nextFireAt ?? s.now) - a.createdAt);
});
const dialAction = computed(
  () => ACTION_LABEL[active.value?.action ?? s.settings?.defaultAction ?? "shutdown"],
);

const nextSummary = computed(() => {
  const a = active.value;
  if (!a) return pausedAny.value ? "任务已暂停" : "暂无待触发任务";
  return `下一次：${ACTION_LABEL[a.action]}`;
});

const nextMeta = computed(() => {
  const a = active.value;
  if (!a) return "";
  const kindText =
    a.kind === "countdown" ? "倒计时" : a.kind === "at_time" ? "定点时间" : "每日/每周";
  return `${ACTION_LABEL[a.action]} · ${kindText}`;
});

function openNew() {
  editing.value = null;
  dialogOpen.value = true;
}

function onEdit(schedule: Schedule) {
  // 克隆一份，弹窗编辑期间不直接改动列表里的原任务。
  editing.value = { ...schedule };
  dialogOpen.value = true;
}

async function onSubmit(input: ScheduleInput, id: number | null) {
  if (id == null) await store.create(input);
  else await store.update(id, input);
}

async function onRemove(id: number) {
  try {
    await ElMessageBox.confirm("确定删除这个任务吗？", "删除任务", {
      confirmButtonText: "删除",
      cancelButtonText: "取消",
      type: "warning",
    });
    await store.remove(id);
  } catch {
    /* 取消 */
  }
}

async function onToggle(sch: Schedule, enabled: boolean) {
  await store.toggleEnabled(sch, enabled);
}

async function onPause(id: number) {
  await store.pause(id);
}
async function onResume(id: number) {
  await store.resume(id);
}

async function doCancelActive() {
  await store.cancelActive();
}

async function executeNow() {
  const action = active.value?.action ?? s.settings?.defaultAction ?? "shutdown";
  try {
    await ElMessageBox.confirm(
      `确定现在立即${ACTION_LABEL[action]}吗？未保存的工作会丢失。`,
      "立即执行",
      {
        confirmButtonText: `立即${ACTION_LABEL[action]}`,
        cancelButtonText: "取消",
        type: "warning",
      },
    );
    await store.executeNow(action);
  } catch {
    /* 取消 */
  }
}

async function testWarning() {
  await store.testWarning();
}
</script>

<template>
  <div class="main">
    <section class="hero">
      <EclipseDial
        :remaining-ms="remainingMs"
        :total-ms="totalMs"
        :paused="pausedAny"
        :has-task="hasTask"
        :action-label="dialAction"
      />

      <div class="hero__side">
        <div class="hero__eyebrow eyebrow">下一次</div>
        <div class="hero__summary">{{ nextSummary }}</div>
        <div v-if="nextMeta" class="hero__meta mono">{{ nextMeta }}</div>
        <div v-if="s.portable === false" class="portable-warn">
          便携模式未生效：数据暂存在系统目录（该 exe 所在位置不可写）。
        </div>
        <div class="hero__ops">
          <el-button type="primary" @click="executeNow">立即执行</el-button>
          <el-button @click="doCancelActive">取消当前提醒</el-button>
          <el-button text @click="testWarning">测试提醒</el-button>
        </div>
      </div>
    </section>

    <section class="board-section">
      <div class="board-section__head">
        <h2 class="board-section__title">
          任务时刻表
          <span class="board-section__count mono">{{ s.schedules.length }}</span>
        </h2>
        <el-button type="primary" plain @click="openNew">＋ 新建任务</el-button>
      </div>

      <ScheduleBoard
        :schedules="s.schedules"
        :now="s.now"
        @pause="onPause"
        @resume="onResume"
        @edit="onEdit"
        @remove="onRemove"
        @toggle="onToggle"
      />
    </section>

    <NewTaskDialog
      v-model="dialogOpen"
      :editing="editing"
      :default-action="s.settings?.defaultAction ?? 'shutdown'"
      :can-hibernate="s.canHibernate"
      @submit="onSubmit"
    />
  </div>
</template>

<style scoped>
.main {
  display: flex;
  flex-direction: column;
  gap: 22px;
  padding: 22px 24px 26px;
  overflow-y: auto;
  min-height: 0;
}

.hero {
  display: flex;
  align-items: center;
  gap: 34px;
  padding: 8px 4px 4px;
}

.hero__side {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}

.hero__summary {
  font-family: var(--font-display);
  font-size: 22px;
  font-weight: 700;
  letter-spacing: -0.01em;
  color: var(--ink);
}

.hero__meta {
  font-size: 12px;
  color: var(--azure);
  letter-spacing: 0.02em;
}

.board-section__count {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 20px;
  height: 18px;
  padding: 0 6px;
  margin-left: 8px;
  border-radius: 999px;
  background: var(--azure-soft);
  color: var(--azure);
  font-size: 11px;
  font-weight: 700;
  vertical-align: 2px;
}

.portable-warn {
  font-size: 12px;
  color: var(--ember);
  border: 1px solid var(--ember);
  border-radius: var(--radius-object);
  padding: 6px 10px;
  max-width: 420px;
}

.hero__ops {
  display: flex;
  gap: 8px;
  margin-top: 4px;
}

.board-section {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.board-section__head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.board-section__title {
  font-family: var(--font-display);
  font-size: 15px;
  font-weight: 700;
  color: var(--ink);
}
</style>
