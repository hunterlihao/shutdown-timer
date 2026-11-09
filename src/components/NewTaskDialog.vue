<script setup lang="ts">
import { reactive, watch } from "vue";
import { ElMessage } from "element-plus";

import type { Action, Kind, Schedule, ScheduleInput } from "../types";

const props = defineProps<{
  modelValue: boolean;
  editing: Schedule | null;
  defaultAction: Action;
  canHibernate: boolean;
}>();

const emit = defineEmits<{
  (e: "update:modelValue", v: boolean): void;
  (e: "submit", input: ScheduleInput, id: number | null): void;
}>();

const ACTIONS: { value: Action; label: string }[] = [
  { value: "shutdown", label: "关机" },
  { value: "restart", label: "重启" },
  { value: "sleep", label: "睡眠" },
  { value: "hibernate", label: "休眠" },
  { value: "logoff", label: "注销" },
  { value: "lock", label: "锁屏（Win+L）" },
];

const WEEKDAYS = [
  { value: 0, label: "周日" },
  { value: 1, label: "周一" },
  { value: 2, label: "周二" },
  { value: 3, label: "周三" },
  { value: 4, label: "周四" },
  { value: 5, label: "周五" },
  { value: 6, label: "周六" },
];

const form = reactive({
  kind: "countdown" as Kind,
  action: "shutdown" as Action,
  days: 0,
  hours: 0,
  minutes: 30,
  seconds: 0,
  atDate: null as Date | null,
  time: null as Date | null,
  weekdays: [0, 1, 2, 3, 4, 5, 6] as number[],
});

function reset() {
  const e = props.editing;
  form.kind = e?.kind ?? "countdown";
  form.action = e?.action ?? props.defaultAction;
  form.days = 0;
  form.hours = 0;
  form.minutes = 30;
  form.seconds = 0;
  form.atDate = null;
  form.time = null;
  form.weekdays = [0, 1, 2, 3, 4, 5, 6];

  if (e) {
    if (e.kind === "countdown" && e.durationSecs) {
      let r = e.durationSecs;
      form.days = Math.floor(r / 86400);
      r %= 86400;
      form.hours = Math.floor(r / 3600);
      r %= 3600;
      form.minutes = Math.floor(r / 60);
      form.seconds = r % 60;
    } else if (e.kind === "at_time" && e.atMs) {
      form.atDate = new Date(e.atMs);
    } else if (e.kind === "daily") {
      const m = e.dailyMinute ?? 0;
      const d = new Date(2000, 0, 1, Math.floor(m / 60), m % 60, 0);
      form.time = d;
      form.weekdays = WEEKDAYS.map((w) => w.value).filter(
        (i) => (e.weekdays & (1 << i)) !== 0,
      );
    }
  }
}

watch(
  () => props.modelValue,
  (open) => {
    if (open) reset();
  },
);

function close() {
  emit("update:modelValue", false);
}

function submit() {
  let input: ScheduleInput;
  if (form.kind === "countdown") {
    const total =
      form.days * 86400 + form.hours * 3600 + form.minutes * 60 + form.seconds;
    if (total <= 0) {
      ElMessage.error("倒计时需要大于 0");
      return;
    }
    input = { kind: "countdown", action: form.action, durationSecs: total };
  } else if (form.kind === "at_time") {
    if (!form.atDate) {
      ElMessage.error("请选择一个具体时间");
      return;
    }
    if (form.atDate.getTime() <= Date.now()) {
      ElMessage.error("时间已经过去了，请选一个未来的时间");
      return;
    }
    input = { kind: "at_time", action: form.action, atMs: form.atDate.getTime() };
  } else {
    if (!form.time) {
      ElMessage.error("请选择一个时刻");
      return;
    }
    if (form.weekdays.length === 0) {
      ElMessage.error("请至少选择一个星期");
      return;
    }
    const mask = form.weekdays.reduce((acc, i) => acc | (1 << i), 0);
    const minute = form.time.getHours() * 60 + form.time.getMinutes();
    input = {
      kind: "daily",
      action: form.action,
      dailyMinute: minute,
      weekdays: mask,
    };
  }
  emit("submit", input, props.editing?.id ?? null);
  close();
}
</script>

<template>
  <el-dialog
    :model-value="modelValue"
    :title="editing ? '编辑任务' : '新建任务'"
    width="520px"
    :close-on-click-modal="false"
    @update:model-value="(v: boolean) => emit('update:modelValue', v)"
  >
    <div class="form">
      <div class="field">
        <span class="field__label">任务类型</span>
        <el-radio-group v-model="form.kind">
          <el-radio-button value="countdown">倒计时</el-radio-button>
          <el-radio-button value="at_time">定点时间</el-radio-button>
          <el-radio-button value="daily">每日/每周</el-radio-button>
        </el-radio-group>
      </div>

      <div v-if="form.kind === 'countdown'" class="field">
        <span class="field__label">多久之后</span>
        <div class="durations">
          <div class="dur">
            <el-input-number v-model="form.days" :min="0" :max="365" :controls="false" size="small" class="dur__input" />
            <span class="dur__unit">天</span>
          </div>
          <div class="dur">
            <el-input-number v-model="form.hours" :min="0" :max="23" :controls="false" size="small" class="dur__input" />
            <span class="dur__unit">时</span>
          </div>
          <div class="dur">
            <el-input-number v-model="form.minutes" :min="0" :max="59" :controls="false" size="small" class="dur__input" />
            <span class="dur__unit">分</span>
          </div>
          <div class="dur">
            <el-input-number v-model="form.seconds" :min="0" :max="59" :controls="false" size="small" class="dur__input" />
            <span class="dur__unit">秒</span>
          </div>
        </div>
      </div>

      <div v-if="form.kind === 'at_time'" class="field">
        <span class="field__label">执行时间</span>
        <el-date-picker
          v-model="form.atDate"
          type="datetime"
          placeholder="选择日期与时间"
          format="YYYY-MM-DD HH:mm"
        />
      </div>

      <div v-if="form.kind === 'daily'" class="field">
        <span class="field__label">重复星期</span>
        <el-checkbox-group v-model="form.weekdays">
          <el-checkbox v-for="w in WEEKDAYS" :key="w.value" :value="w.value">
            {{ w.label }}
          </el-checkbox>
        </el-checkbox-group>
      </div>

      <div v-if="form.kind === 'daily'" class="field">
        <span class="field__label">执行时刻</span>
        <el-time-picker
          v-model="form.time"
          placeholder="选择时刻"
          format="HH:mm"
          :step="60"
        />
      </div>

      <div class="field">
        <span class="field__label">执行动作</span>
        <el-select v-model="form.action" style="width: 180px">
          <el-option
            v-for="a in ACTIONS"
            :key="a.value"
            :label="a.label + (a.value === 'hibernate' && !canHibernate ? '（系统未启用）' : '')"
            :value="a.value"
            :disabled="a.value === 'hibernate' && !canHibernate"
          />
        </el-select>
      </div>
    </div>

    <template #footer>
      <div class="footer">
        <el-button @click="close">取消</el-button>
        <el-button type="primary" @click="submit">
          {{ editing ? "保存" : "创建任务" }}
        </el-button>
      </div>
    </template>
  </el-dialog>
</template>

<style scoped>
.form {
  display: flex;
  flex-direction: column;
  gap: 18px;
  padding: 6px 2px;
}
.field {
  display: flex;
  align-items: center;
  gap: 14px;
}
.field__label {
  width: 74px;
  flex: none;
  font-size: 13px;
  color: var(--ink-2);
}
.durations {
  display: flex;
  gap: 10px;
  flex-wrap: wrap;
}
.dur {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 2px;
}
.dur__input {
  width: 84px;
}
.dur__unit {
  font-size: 11px;
  color: var(--ink-3);
}
.footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
</style>
