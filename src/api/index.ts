/** Tauri 命令与事件的唯一出入口。组件不直接 import @tauri-apps/api。 */

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type {
  Action,
  FiredPayload,
  HistoryEntry,
  Schedule,
  ScheduleInput,
  Settings,
  Snapshot,
} from "../types";

/* ── 命令 ─────────────────────────────────────────────── */

export const getSnapshot = () => invoke<Snapshot>("get_snapshot");

export const createSchedule = (input: ScheduleInput) =>
  invoke<Schedule>("create_schedule", { input });

export const updateSchedule = (id: number, input: ScheduleInput) =>
  invoke<Schedule>("update_schedule", { id, input });

export const setScheduleEnabled = (id: number, enabled: boolean) =>
  invoke<Schedule>("set_schedule_enabled", { id, enabled });

export const pauseSchedule = (id: number) =>
  invoke<Schedule>("pause_schedule", { id });

export const resumeSchedule = (id: number) =>
  invoke<Schedule>("resume_schedule", { id });

export const deleteSchedule = (id: number) =>
  invoke<void>("delete_schedule", { id });

export const cancelActive = () => invoke<void>("cancel_active");

export const executeNow = (action: Action, force = false) =>
  invoke<void>("execute_now", { action, force });

export const getSettings = () => invoke<Settings>("get_settings");

export const updateSettings = (settings: Settings) =>
  invoke<Settings>("update_settings", { settings });

export const setAutostart = (enabled: boolean) =>
  invoke<boolean>("set_autostart", { enabled });

export const testWarning = () => invoke<void>("test_warning");

export const getHistory = (limit = 100) =>
  invoke<HistoryEntry[]>("get_history", { limit });

export const mainReady = () => invoke<void>("main_ready");

export const hideToTray = () => invoke<void>("hide_to_tray");

export const openDataDir = () => invoke<void>("open_data_dir");

export const quitApp = () => invoke<void>("quit_app");

/* ── 事件 ─────────────────────────────────────────────── */

export const onChanged = (fn: () => void): Promise<UnlistenFn> =>
  listen("schedule://changed", () => fn());

export const onFired = (fn: (p: FiredPayload) => void): Promise<UnlistenFn> =>
  listen<FiredPayload>("schedule://fired", (e) => fn(e.payload));

export const onError = (fn: (message: string) => void): Promise<UnlistenFn> =>
  listen<{ message: string }>("app://error", (e) => fn(e.payload.message));

export type { UnlistenFn };
