<script setup lang="ts">
import { reactive, ref, watch } from "vue";

import * as api from "../api";
import { useAppStore } from "../stores/app";
import type { Action, Settings } from "../types";

const store = useAppStore();
const s = store.state;

const form = reactive<Settings>({
  warnSecs: 60,
  defaultAction: "shutdown",
  startMinimized: false,
  minimizeOnClose: true,
  keepWebview: false,
  sound: true,
  forceClose: false,
});

watch(
  () => s.settings,
  (v) => {
    if (v) Object.assign(form, v);
  },
  { immediate: true },
);

const ACTIONS: { value: Action; label: string }[] = [
  { value: "shutdown", label: "关机" },
  { value: "restart", label: "重启" },
  { value: "sleep", label: "睡眠" },
  { value: "hibernate", label: "休眠" },
  { value: "logoff", label: "注销" },
  { value: "lock", label: "锁屏（Win+L）" },
];

const saving = ref(false);
async function save() {
  saving.value = true;
  try {
    await store.saveSettings({ ...form });
  } finally {
    saving.value = false;
  }
}

async function toggleAutostart(v: boolean) {
  await store.setAutostart(v);
}

async function openDir() {
  try {
    await api.openDataDir();
  } catch (e) {
    console.error(e);
  }
}

async function hideToTray() {
  await api.hideToTray();
}

async function quit() {
  await api.quitApp();
}
</script>

<template>
  <div class="settings">
    <section class="card">
      <h2 class="card__title">提醒</h2>
      <div class="row">
        <span class="row__label">提前提醒</span>
        <div class="row__control">
          <el-input-number v-model="form.warnSecs" :min="0" :max="3600" :step="10" />
          <span class="hint">秒（0 = 不弹提醒，直接到点执行）</span>
        </div>
      </div>
      <div class="row">
        <span class="row__label">提示音</span>
        <el-switch v-model="form.sound" />
      </div>
      <div class="row">
        <span class="row__label">测试提醒</span>
        <el-button @click="store.testWarning()">弹一次提醒（不会关机）</el-button>
      </div>
    </section>

    <section class="card">
      <h2 class="card__title">行为</h2>
      <div class="row">
        <span class="row__label">启动即最小化</span>
        <el-switch v-model="form.startMinimized" />
      </div>
      <div class="row">
        <span class="row__label">关闭窗口时收进托盘</span>
        <el-switch v-model="form.minimizeOnClose" />
      </div>
      <div class="row">
        <span class="row__label">保持窗口常驻</span>
        <div class="row__control">
          <el-switch v-model="form.keepWebview" />
          <span class="hint">开启后秒开，但托盘态多占约 80MB。关闭则托盘态销毁 WebView（省内存）。</span>
        </div>
      </div>
      <div class="row">
        <span class="row__label">开机自启</span>
        <el-switch :model-value="s.autostart" @update:model-value="toggleAutostart" />
      </div>
      <div class="row">
        <span class="row__label">默认动作</span>
        <el-select v-model="form.defaultAction" style="width: 160px">
          <el-option v-for="a in ACTIONS" :key="a.value" :label="a.label" :value="a.value" />
        </el-select>
      </div>
      <div class="row">
        <span class="row__label">关机时强制关闭程序</span>
        <div class="row__control">
          <el-switch v-model="form.forceClose" />
          <span class="hint">对应 shutdown 的 /f，会强制结束未响应程序，可能丢失未保存内容。</span>
        </div>
      </div>
    </section>

    <section class="card">
      <h2 class="card__title">数据</h2>
      <div class="row row--stack">
        <span class="row__label">数据目录</span>
        <div class="path mono selectable">{{ s.dataDir }}</div>
      </div>
      <div class="row row--stack">
        <span class="row__label">数据库</span>
        <div class="path mono selectable">{{ s.dbPath }}</div>
      </div>
      <div class="row">
        <span class="row__label">快照</span>
        <span class="hint">{{ s.portable ? "便携模式（数据在程序同目录）" : "已回退到系统目录" }}</span>
      </div>
      <div class="row">
        <span class="row__label">打开数据目录</span>
        <el-button @click="openDir">打开文件夹</el-button>
      </div>
    </section>

    <section class="card">
      <h2 class="card__title">关于</h2>
      <div class="row">
        <span class="row__label">版本</span>
        <span class="mono">v{{ s.version }}</span>
      </div>
      <div class="row">
        <span class="row__label">运行模式</span>
        <span class="hint">{{ s.dryRun ? "dry-run（不会真正执行电源动作）" : "正常" }}</span>
      </div>
      <div class="row">
        <span class="row__label">退出</span>
        <div class="row__control">
          <el-button @click="hideToTray">收进托盘</el-button>
          <el-button type="danger" plain @click="quit">退出程序</el-button>
        </div>
      </div>
    </section>

    <div class="save-bar">
      <el-button type="primary" :loading="saving" @click="save">保存设置</el-button>
    </div>
  </div>
</template>

<style scoped>
.settings {
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 20px 24px 28px;
  overflow-y: auto;
  min-height: 0;
}

.card {
  border: 1px solid var(--rule);
  border-radius: var(--radius-object);
  background: var(--surface);
  padding: 16px 18px;
}

.card__title {
  font-family: var(--font-display);
  font-size: 14px;
  font-weight: 700;
  color: var(--ink);
  margin-bottom: 12px;
}

.row {
  display: flex;
  align-items: center;
  gap: 16px;
  min-height: 38px;
  border-top: 1px solid var(--rule);
  padding: 7px 0;
}
.card__title + .row {
  border-top: none;
}

.row--stack {
  align-items: flex-start;
  flex-direction: column;
  gap: 4px;
}

.row__label {
  width: 168px;
  flex: none;
  font-size: 13px;
  color: var(--ink-2);
}

.row__control {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.hint {
  font-size: 12px;
  color: var(--ink-3);
}

.path {
  font-size: 12px;
  color: var(--ink);
  word-break: break-all;
}

.save-bar {
  display: flex;
  justify-content: flex-end;
}
</style>
