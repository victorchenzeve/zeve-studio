import { useCallback, useEffect, useState } from "react";
import { api, GenParams, Job, ModelView, onJob, SettingsView } from "./api";
import CanvasPage from "./pages/Canvas";
import Generate from "./pages/Generate";
import Jobs from "./pages/Jobs";
import Library from "./pages/Library";
import Settings from "./pages/Settings";

type Page = "generate" | "canvas" | "jobs" | "library" | "settings";

const NAV: { id: Page; label: string }[] = [
  { id: "generate", label: "生成" },
  { id: "canvas", label: "画布" },
  { id: "jobs", label: "任务" },
  { id: "library", label: "作品库" },
  { id: "settings", label: "设置" },
];

export interface Draft {
  model: string;
  params: GenParams;
}

export default function App() {
  const [page, setPage] = useState<Page>("generate");
  const [jobs, setJobs] = useState<Job[]>([]);
  const [models, setModels] = useState<ModelView[]>([]);
  const [settings, setSettings] = useState<SettingsView | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);

  const reload = useCallback(async () => {
    const [s, m, j] = await Promise.all([api.getSettings(), api.listModels(), api.listJobs({ limit: 200 })]);
    setSettings(s);
    setModels(m);
    setJobs(j);
  }, []);

  useEffect(() => {
    reload();
    const un = onJob((job) =>
      setJobs((prev) => {
        const i = prev.findIndex((x) => x.id === job.id);
        if (i < 0) return [job, ...prev];
        const next = prev.slice();
        next[i] = job;
        return next;
      }),
    );
    return () => {
      un.then((f) => f());
    };
  }, [reload]);

  const running = jobs.filter((j) => !["succeeded", "failed", "cancelled"].includes(j.status)).length;
  const configured = models.some((m) => m.available);

  const reuse = (job: Job) => {
    setDraft({ model: job.model, params: job.params });
    setPage("generate");
  };

  return (
    <div className="shell">
      <nav className="side">
        <div className="brand">zeve studio</div>
        {NAV.map((n) => (
          <button key={n.id} className={page === n.id ? "nav active" : "nav"} onClick={() => setPage(n.id)}>
            {n.label}
            {n.id === "jobs" && running > 0 && <span className="badge">{running}</span>}
          </button>
        ))}
        <div className="side-foot">
          {settings && (
            <button className="link" onClick={() => api.openSaveDir()} title={settings.save_dir}>
              打开保存文件夹
            </button>
          )}
        </div>
      </nav>
      <main className="main">
        {!configured && page !== "settings" && (
          <div className="banner">
            还没有可用的密钥。<button className="link" onClick={() => setPage("settings")}>去设置</button>
          </div>
        )}
        {page === "generate" && (
          <Generate models={models} jobs={jobs} draft={draft} onDraftUsed={() => setDraft(null)} onReuse={reuse} />
        )}
        {page === "canvas" && <CanvasPage models={models} jobs={jobs} />}
        {page === "jobs" && <Jobs jobs={jobs} onReuse={reuse} onChanged={reload} />}
        {page === "library" && <Library jobs={jobs} onReuse={reuse} />}
        {page === "settings" && settings && <Settings settings={settings} onSaved={reload} />}
      </main>
    </div>
  );
}
