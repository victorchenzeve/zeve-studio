import { useEffect } from "react";
import { api, fileUrl, isVideo, Job } from "../api";

interface Props {
  path: string;
  job: Job;
  onClose: () => void;
  onReuse: (j: Job) => void;
}

export default function Preview({ path, job, onClose, onReuse }: Props) {
  useEffect(() => {
    const k = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", k);
    return () => window.removeEventListener("keydown", k);
  }, [onClose]);

  return (
    <div className="overlay" onClick={onClose}>
      <div className="viewer" onClick={(e) => e.stopPropagation()}>
        {isVideo(path) ? <video src={fileUrl(path)} controls autoPlay /> : <img src={fileUrl(path)} />}
        <div className="viewer-bar">
          <div className="prompt">{job.params.prompt}</div>
          <div className="actions">
            <button onClick={() => api.openPath(path)}>用系统程序打开</button>
            <button onClick={() => api.revealPath(path)}>在文件夹中显示</button>
            <button
              onClick={() => {
                onClose();
                onReuse(job);
              }}
            >
              同参数再生成
            </button>
            <button onClick={onClose}>关闭</button>
          </div>
        </div>
      </div>
    </div>
  );
}
