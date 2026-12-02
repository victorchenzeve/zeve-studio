import { useState } from "react";
import { api, errText, Job, STATUS_TEXT } from "../api";

interface Props {
  jobs: Job[];
  onReuse: (j: Job) => void;
  onChanged: () => void;
}

export default function Jobs({ jobs, onReuse, onChanged }: Props) {
  const [err, setErr] = useState("");
  const act = (p: Promise<unknown>) => p.then(() => setErr("")).catch((e) => setErr(errText(e)));

  return (
    <div className="page">
      <h2>任务</h2>
      {err && <div className="error">{err}</div>}
      {jobs.length === 0 ? (
        <div className="empty">还没有任务</div>
      ) : (
        <table className="jobs">
          <thead>
            <tr>
              <th>时间</th>
              <th>模型</th>
              <th>提示词</th>
              <th>状态</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {jobs.map((j) => {
              const finished = ["succeeded", "failed", "cancelled"].includes(j.status);
              return (
                <tr key={j.id}>
                  <td className="nowrap">{j.created_at.slice(0, 16).replace("T", " ")}</td>
                  <td className="nowrap">{j.model}</td>
                  <td className="prompt-cell" title={j.params.prompt}>
                    {j.params.prompt}
                  </td>
                  <td>
                    <span className={`status ${j.status}`}>{STATUS_TEXT[j.status]}</span>
                    {j.progress && <div className="muted">{j.progress}</div>}
                    {j.error && <div className="error-text">{j.error}</div>}
                  </td>
                  <td className="nowrap">
                    <div className="actions">
                    {!finished && <button onClick={() => act(api.cancelJob(j.id))}>取消</button>}
                    {(j.status === "failed" || j.status === "cancelled") && (
                      <button onClick={() => act(api.retryJob(j.id))}>{j.task_id ? "继续等待" : "重试"}</button>
                    )}
                    {j.status === "succeeded" && j.files[0] && (
                      <button onClick={() => act(api.revealPath(j.files[0]))}>打开位置</button>
                    )}
                    <button onClick={() => onReuse(j)}>再生成</button>
                    {finished && (
                      <button title="只删除记录，不删除本地文件" onClick={() => act(api.deleteJob(j.id).then(onChanged))}>
                        删记录
                      </button>
                    )}
                    </div>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </div>
  );
}
