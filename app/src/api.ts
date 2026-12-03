import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";

export type Kind = "image" | "video";
export type Mode = "relay" | "direct";
export type JobStatus = "queued" | "submitting" | "polling" | "downloading" | "succeeded" | "failed" | "cancelled";

export interface GenParams {
  prompt: string;
  n: number;
  size?: string | null;
  seed?: number | null;
  reference_images: string[];
  extra: Record<string, unknown>;
}

export interface Job {
  id: string;
  created_at: string;
  updated_at: string;
  model: string;
  kind: Kind;
  route: string;
  params: GenParams;
  status: JobStatus;
  task_id: string | null;
  progress: string | null;
  error: string | null;
  files: string[];
}

export interface ModelView {
  id: string;
  label: string;
  kind: Kind;
  route: string;
  route_label: string;
  sizes: string[];
  max_n: number;
  note: string | null;
  available: boolean;
}

export interface SettingsView {
  mode: Mode;
  relay_base_url: string;
  save_dir: string;
  keys: Record<"relay" | "ark" | "dashscope", boolean>;
  config_dir: string;
}

export const api = {
  getSettings: () => invoke<SettingsView>("get_settings"),
  saveSettings: (mode: Mode, relayBaseUrl: string, saveDir: string) =>
    invoke<void>("save_settings", { mode, relayBaseUrl, saveDir }),
  setKey: (name: string, value: string | null) => invoke<void>("set_key", { name, value }),
  testConnection: () => invoke<string>("test_connection"),
  listModels: () => invoke<ModelView[]>("list_models"),
  submitJob: (model: string, params: GenParams) => invoke<Job>("submit_job", { model, params }),
  listJobs: (opts: { limit?: number; offset?: number; onlySucceeded?: boolean } = {}) =>
    invoke<Job[]>("list_jobs", { limit: opts.limit, offset: opts.offset, onlySucceeded: opts.onlySucceeded }),
  retryJob: (id: string) => invoke<Job>("retry_job", { id }),
  cancelJob: (id: string) => invoke<void>("cancel_job", { id }),
  deleteJob: (id: string) => invoke<void>("delete_job", { id }),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  openSaveDir: () => invoke<void>("open_save_dir"),
  canvasReadImage: (path: string) => invoke<string>("canvas_read_image", { path }),
  canvasExportPng: (name: string, dataUrl: string) => invoke<string>("canvas_export_png", { name, dataUrl }),
  canvasSaveDesign: (name: string, json: string) => invoke<string>("canvas_save_design", { name, json }),
  canvasListDesigns: () => invoke<DesignEntry[]>("canvas_list_designs"),
  canvasLoadDesign: (name: string) => invoke<string>("canvas_load_design", { name }),
};

export interface DesignEntry {
  name: string;
  path: string;
  modified_ms: number;
}

export function onJob(cb: (job: Job) => void): Promise<UnlistenFn> {
  return listen<Job>("job", (e) => cb(e.payload));
}

export const fileUrl = (p: string) => convertFileSrc(p);
export const isVideo = (p: string) => /\.(mp4|webm|mov)$/i.test(p);

export const STATUS_TEXT: Record<JobStatus, string> = {
  queued: "排队中",
  submitting: "已提交",
  polling: "生成中",
  downloading: "保存中",
  succeeded: "已完成",
  failed: "失败",
  cancelled: "已取消",
};

export const errText = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e));
