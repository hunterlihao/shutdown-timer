export type Action = "shutdown" | "restart" | "sleep" | "hibernate" | "logoff" | "lock";
export type Kind = "countdown" | "at_time" | "daily";
export type Outcome = "fired" | "cancelled" | "failed";

export interface Schedule {
  id: number;
  kind: Kind;
  action: Action;
  durationSecs: number | null;
  atMs: number | null;
  dailyMinute: number | null;
  weekdays: number;
  enabled: boolean;
  paused: boolean;
  remainingSecs: number | null;
  nextFireAt: number | null;
  lastFiredAt: number | null;
  createdAt: number;
  updatedAt: number;
}

export interface ScheduleInput {
  kind: Kind;
  action: Action;
  durationSecs?: number | null;
  atMs?: number | null;
  dailyMinute?: number | null;
  weekdays?: number;
  enabled?: boolean;
}

export interface Settings {
  warnSecs: number;
  defaultAction: Action;
  startMinimized: boolean;
  minimizeOnClose: boolean;
  keepWebview: boolean;
  sound: boolean;
  forceClose: boolean;
}

export interface HistoryEntry {
  id: number;
  scheduleId: number | null;
  action: Action;
  scheduledAt: number | null;
  firedAt: number | null;
  outcome: Outcome;
  message: string;
  at: number;
}

export interface Snapshot {
  schedules: Schedule[];
  settings: Settings;
  history: HistoryEntry[];
  nextFireAt: number | null;
  portable: boolean;
  dataDir: string;
  dbPath: string;
  version: string;
  autostart: boolean;
  canHibernate: boolean;
  dryRun: boolean;
}

export interface FiredPayload {
  scheduleId: number;
  action: Action;
  outcome: Outcome;
  message: string;
}
