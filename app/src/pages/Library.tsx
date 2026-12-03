import { useMemo, useState } from "react";
import { fileUrl, isVideo, Job } from "../api";
import Preview from "../components/Preview";

type Filter = "all" | "image" | "video";

export default function Library({ jobs, onReuse }: { jobs: Job[]; onReuse: (j: Job) => void }) {
  const [filter, setFilter] = useState<Filter>("all");
  const [open, setOpen] = useState<{ path: string; job: Job } | null>(null);

  const items = useMemo(
    () =>
      jobs
        .filter((j) => j.status === "succeeded")
        .flatMap((j) => j.files.map((path) => ({ path, job: j })))
        .filter((x) => filter === "all" || (filter === "video") === isVideo(x.path)),
    [jobs, filter],
  );

  return (
    <div className="page">
      <div className="page-head">
        <h2>作品库</h2>
        <div className="seg small">
          {(["all", "image", "video"] as Filter[]).map((f) => (
            <button key={f} className={filter === f ? "on" : ""} onClick={() => setFilter(f)}>
              {{ all: "全部", image: "图片", video: "视频" }[f]}
            </button>
          ))}
        </div>
      </div>
      {items.length === 0 ? (
        <div className="empty">还没有作品</div>
      ) : (
        <div className="grid">
          {items.map((x) => (
            <figure key={x.path} onClick={() => setOpen(x)} title={x.job.params.prompt}>
              {isVideo(x.path) ? <video src={fileUrl(x.path)} muted preload="metadata" /> : <img src={fileUrl(x.path)} loading="lazy" />}
              {isVideo(x.path) && <span className="tag">视频</span>}
            </figure>
          ))}
        </div>
      )}
      {open && <Preview path={open.path} job={open.job} onClose={() => setOpen(null)} onReuse={onReuse} />}
    </div>
  );
}
