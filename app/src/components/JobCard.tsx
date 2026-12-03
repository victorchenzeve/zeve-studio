import { useState } from "react";
import { api, errText, fileUrl, isVideo, Job, STATUS_TEXT } from "../api";
import Preview from "./Preview";

export default function JobCard({ job, onReuse }: { job: Job; onReuse: (j: Job) => void }) {
  const [preview, setPreview] = useState<string | null>(null);
  const [err, setErr] = useState("");
  const act = (p: Promise<unknown>) => p.catch((e) => setErr(errText(e)));
  const done = job.status === "succeeded";
  const finished = ["succeeded", "failed", "cancelled"].includes(job.status);

  return (
    <div className={`card ${job.status}`}>
      {done && job.files.length > 0 ? (
        <div className={job.files.length > 1 ? "thumbs multi" : "thumbs"}>
          {job.files.map((f) =>
            isVideo(f) ? (
              <video key={f} src={fileUrl(f)} muted onClick={() => setPreview(f)} />
            ) : (
              <img key={f} src={fileUrl(f)} loading="lazy" onClick={() => setPreview(f)} />
            ),
          )}
        </div>
      ) : (
        <div className="placeholder">
          <span className={`status ${job.status}`}>{STATUS_TEXT[job.status]}</span>
          {job.progress && <span className="muted">{job.progress}</span>}
          {job.error && <span className="error-text">{job.error}</span>}
        </div>
      )}
      <div className="card-body">
        <div className="prompt" title={job.params.prompt}>
          {job.params.prompt}
        </div>
        <div className="meta">
          <span>{job.model}</span>
          <span>{job.created_at.slice(5, 16).replace("T", " ")}</span>
        </div>
        <div className="actions">
          {!finished && <button onClick={() => act(api.cancelJob(job.id))}>取消</button>}
          {(job.status === "failed" || job.status === "cancelled") && (
            <button onClick={() => act(api.retryJob(job.id))}>{job.task_id ? "继续等待" : "重试"}</button>
          )}
          {done && job.files[0] && <button onClick={() => act(api.revealPath(job.files[0]))}>打开位置</button>}
          <button onClick={() => onReuse(job)}>同参数再生成</button>
        </div>
        {err && <div className="error-text">{err}</div>}
      </div>
      {preview && <Preview path={preview} job={job} onClose={() => setPreview(null)} onReuse={onReuse} />}
    </div>
  );
}
