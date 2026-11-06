<script setup lang="ts">
import { onMounted, onUnmounted } from "vue";
import zhCn from "element-plus/es/locale/lang/zh-cn";

import * as api from "./api";
import { useAppStore } from "./stores/app";
import MainView from "./views/MainView.vue";
import SettingsView from "./views/SettingsView.vue";

const store = useAppStore();
const s = store.state;

onMounted(async () => {
  // 两级 rAF + 定时器兜底：等第一帧真的画出来再让后端显示窗口，避免白屏一闪。
  const t = window.setTimeout(() => void api.mainReady(), 400);
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      window.clearTimeout(t);
      void api.mainReady();
    });
  });
  await store.init();
});

onUnmounted(() => {
  store.dispose();
});
</script>

<template>
  <!-- Element Plus 全局中文：日期/时间选择器、消息框等的内置文案 -->
  <el-config-provider :locale="zhCn">
    <div class="app">
    <header class="masthead">
      <div class="brand">
        <span class="mark" aria-hidden="true"></span>
        <h1 class="brand__title">定时关机助手</h1>
        <span class="brand__ver mono">v{{ s.version }}</span>
      </div>
      <div class="masthead__right">
        <span class="live"><i class="live__dot"></i>托盘常驻</span>
        <span v-if="s.dryRun" class="tag">dry-run</span>
        <nav class="seg" aria-label="视图">
          <button
            type="button"
            :aria-pressed="s.view === 'main'"
            :class="{ on: s.view === 'main' }"
            @click="store.setView('main')"
          >
            主界面
          </button>
          <button
            type="button"
            :aria-pressed="s.view === 'settings'"
            :class="{ on: s.view === 'settings' }"
            @click="store.setView('settings')"
          >
            设置
          </button>
        </nav>
      </div>
    </header>

    <main class="body">
      <MainView v-if="s.view === 'main'" />
      <SettingsView v-else />
    </main>
  </div>
  </el-config-provider>
</template>

<style scoped>
.app {
  display: flex;
  flex-direction: column;
  height: 100%;
  background:
    radial-gradient(1100px 460px at 78% -12%, var(--azure-tint) 0%, transparent 62%),
    var(--paper);
}

.live {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 11.5px;
  color: var(--ink-3);
}
.live__dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--azure);
  box-shadow: 0 0 0 3px var(--azure-soft);
}

.masthead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  flex: none;
  height: 54px;
  padding: 0 20px;
  border-bottom: 1px solid var(--rule);
  background: transparent;
}

.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
}

/* 签名符号的缩小版：墨色方块 + 一道松绿缺口，呼应月蚀盘 */
.mark {
  position: relative;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: var(--ink);
  flex: none;
}
.mark::after {
  content: "";
  position: absolute;
  right: -2px;
  top: -2px;
  width: 11px;
  height: 11px;
  border-radius: 50%;
  background: var(--paper);
  border: 1px solid var(--azure);
}

.brand__title {
  font-family: var(--font-display);
  font-size: 15px;
  font-weight: 700;
  letter-spacing: -0.01em;
  white-space: nowrap;
}

.brand__ver {
  font-size: 11px;
  color: var(--ink-3);
}

.masthead__right {
  display: flex;
  align-items: center;
  gap: 12px;
}

.tag {
  font-size: 11px;
  font-family: var(--font-data);
  color: var(--ember);
  border: 1px solid var(--ember);
  border-radius: 999px;
  padding: 1px 8px;
}

.seg {
  display: inline-flex;
  border: 1px solid var(--rule-strong);
  border-radius: var(--radius-object);
  overflow: hidden;
}
.seg button {
  border: none;
  background: var(--surface);
  color: var(--ink-2);
  font-size: 12.5px;
  padding: 5px 14px;
  transition: background var(--dur) var(--ease), color var(--dur) var(--ease);
}
.seg button + button {
  border-left: 1px solid var(--rule);
}
.seg button.on {
  background: var(--ink);
  color: var(--paper);
}

.body {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}
</style>
