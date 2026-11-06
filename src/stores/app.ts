/** 应用状态。单一 reactive 实例，组件通过 useAppStore() 取用。 */

import { reactive, readonly } from "vue";
import { ElMessage } from "element-plus";

import * as api from "../api";
import type {
  Action,
  HistoryEntry,
  Schedule,
  ScheduleInput,
  Settings,
  Snapshot,
} from "../types";

export type ViewName = "main" | "settings";

const state = reactive({
  schedules: [] as Schedule[],
  settings: null as Settings | null,
  history: [] as HistoryEntry[],
  nextFireAt: null as number | null,
  portable: true,
  dataDir: "",
  dbPath: "",
  version: "",
  autostart: false,
  canHibernate: true,
  dryRun: false,
  loading: true,
  error: "",
  view: "main" as ViewName,
  /** 每 250ms 刷新，仅用于本地倒计时显示（后端不做每秒 IPC） */
  now: Date.now(),
  busy: false,
});

let unlisteners: Array<() => void> = [];
let initPromise: Promise<void> | null = null;
let tickTimer: number | undefined;

async function refresh() {
  try {
    const s: Snapshot = await api.getSnapshot();
    state.schedules = s.schedules;
    state.settings = s.settings;
    state.history = s.history;
    state.nextFireAt = s.nextFireAt;
    state.portable = s.portable;
    state.dataDir = s.dataDir;
    state.dbPath = s.dbPath;
    state.version = s.version;
    state.autostart = s.autostart;
    state.canHibernate = s.canHibernate;
    state.dryRun = s.dryRun;
    state.error = "";
  } catch (e) {
    state.error = String(e);
  } finally {
    state.loading = false;
  }
}

async function create(input: ScheduleInput) {
  state.busy = true;
  try {
    await api.createSchedule(input);
    await refresh();
    ElMessage({ message: "任务已创建", type: "success" });
  } catch (e) {
    ElMessage.error(String(e));
    throw e;
  } finally {
    state.busy = false;
  }
}

async function update(id: number, input: ScheduleInput) {
  state.busy = true;
  try {
    await api.updateSchedule(id, input);
    await refresh();
    ElMessage({ message: "任务已更新", type: "success" });
  } catch (e) {
    ElMessage.error(String(e));
    throw e;
  } finally {
    state.busy = false;
  }
}

async function toggleEnabled(s: Schedule, enabled: boolean) {
  try {
    await api.setScheduleEnabled(s.id, enabled);
    await refresh();
  } catch (e) {
    ElMessage.error(String(e));
  }
}

async function pause(id: number) {
  try {
    await api.pauseSchedule(id);
    await refresh();
  } catch (e) {
    ElMessage.error(String(e));
  }
}

async function resume(id: number) {
  try {
    await api.resumeSchedule(id);
    await refresh();
  } catch (e) {
    ElMessage.error(String(e));
  }
}

async function remove(id: number) {
  try {
    await api.deleteSchedule(id);
    await refresh();
    ElMessage({ message: "任务已删除", type: "success" });
  } catch (e) {
    ElMessage.error(String(e));
  }
}

async function cancelActive() {
  try {
    await api.cancelActive();
    await refresh();
    ElMessage({ message: "已取消当前提醒", type: "info" });
  } catch (e) {
    ElMessage.error(String(e));
  }
}

async function executeNow(action: Action) {
  try {
    await api.executeNow(action);
    ElMessage({ message: "已发送执行指令", type: "success" });
    await refresh();
  } catch (e) {
    ElMessage.error(String(e));
  }
}

async function saveSettings(patch: Settings) {
  try {
    const s = await api.updateSettings(patch);
    state.settings = s;
    ElMessage({ message: "设置已保存", type: "success" });
  } catch (e) {
    ElMessage.error(String(e));
    throw e;
  }
}

async function setAutostart(enabled: boolean) {
  try {
    const actual = await api.setAutostart(enabled);
    state.autostart = actual;
    if (state.settings) state.settings = { ...state.settings };
    ElMessage({
      message: actual ? "已设置开机自启" : "已取消开机自启",
      type: "success",
    });
  } catch (e) {
    ElMessage.error(String(e));
  }
}

async function testWarning() {
  try {
    await api.testWarning();
    ElMessage({ message: "已弹出测试提醒（不会执行关机）", type: "info" });
  } catch (e) {
    ElMessage.error(String(e));
  }
}

async function init() {
  initPromise ??= (async () => {
    try {
      unlisteners.push(
        await api.onChanged(() => {
          void refresh();
        }),
      );
      unlisteners.push(
        await api.onFired((p) => {
          ElMessage({
            message: p.message || "任务已执行",
            type: p.outcome === "failed" ? "error" : "success",
          });
          void refresh();
        }),
      );
      unlisteners.push(
        await api.onError((msg) => {
          ElMessage.error(msg);
        }),
      );
    } catch (e) {
      state.error = `无法订阅后端事件：${String(e)}`;
    }

    if (tickTimer === undefined) {
      tickTimer = window.setInterval(() => {
        state.now = Date.now();
      }, 250);
    }
    await refresh();
  })();
  return initPromise;
}

function dispose() {
  for (const off of unlisteners) {
    try {
      off();
    } catch {
      /* ignore */
    }
  }
  unlisteners = [];
  initPromise = null;
  if (tickTimer !== undefined) {
    window.clearInterval(tickTimer);
    tickTimer = undefined;
  }
}

export function useAppStore() {
  return {
    state: readonly(state),
    refresh,
    create,
    update,
    toggleEnabled,
    pause,
    resume,
    remove,
    cancelActive,
    executeNow,
    saveSettings,
    setAutostart,
    testWarning,
    init,
    dispose,
    setView: (v: ViewName) => {
      state.view = v;
    },
  };
}
