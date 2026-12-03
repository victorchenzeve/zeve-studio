import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useMemo, useState } from "react";
import { api, errText, Job, Kind, ModelView } from "../api";
import type { Draft } from "../App";
import JobCard from "../components/JobCard";

interface Props {
  models: ModelView[];
  jobs: Job[];
  draft: Draft | null;
  onDraftUsed: () => void;
  onReuse: (job: Job) => void;
}

const VIDEO_EXTRA_HINT = '例如 {"duration": 5, "resolution": "720p", "ratio": "16:9"}';

export default function Generate({ models, jobs, draft, onDraftUsed, onReuse }: Props) {
  const [kind, setKind] = useState<Kind>("image");
  const [model, setModel] = useState("");
  const [prompt, setPrompt] = useState("");
  const [size, setSize] = useState("");
  const [n, setN] = useState(1);
  const [seed, setSeed] = useState("");
  const [refs, setRefs] = useState<string[]>([]);
  const [extra, setExtra] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const choices = useMemo(() => models.filter((m) => m.kind === kind), [models, kind]);
  const current = models.find((m) => m.id === model);

  // 切换类型时选第一个可用模型
  useEffect(() => {
    if (!choices.some((m) => m.id === model)) {
      const first = choices.find((m) => m.available) ?? choices[0];
      setModel(first?.id ?? "");
    }
  }, [choices, model]);

  useEffect(() => {
    if (current && current.sizes.length && !current.sizes.includes(size) && size !== "") setSize("");
    if (current && n > current.max_n) setN(current.max_n);
  }, [current]); // eslint-disable-line react-hooks/exhaustive-deps

  // “用同样参数再生成”
  useEffect(() => {
    if (!draft) return;
    const m = models.find((x) => x.id === draft.model);
    if (m) setKind(m.kind);
    setModel(draft.model);
    setPrompt(draft.params.prompt);
    setSize(draft.params.size ?? "");
    setN(draft.params.n || 1);
    setSeed(draft.params.seed != null ? String(draft.params.seed) : "");
    setRefs(draft.params.reference_images ?? []);
    setExtra(Object.keys(draft.params.extra ?? {}).length ? JSON.stringify(draft.params.extra) : "");
    onDraftUsed();
  }, [draft, models, onDraftUsed]);

  const pickRefs = async () => {
    const picked = await open({
      multiple: true,
      filters: [{ name: "图片", extensions: ["png", "jpg", "jpeg", "webp", "bmp"] }],
    });
    if (picked) setRefs((r) => [...r, ...(Array.isArray(picked) ? picked : [picked])].slice(0, 4));
  };

  const submit = async () => {
    setError("");
    let extraObj: Record<string, unknown> = {};
    if (extra.trim()) {
      try {
        extraObj = JSON.parse(extra);
      } catch {
        setError("高级参数不是合法的 JSON");
        return;
      }
    }
    setBusy(true);
    try {
      await api.submitJob(model, {
        prompt,
        n: kind === "image" ? n : 1,
        size: size || null,
        seed: seed.trim() ? Number(seed) : null,
        reference_images: refs,
        extra: extraObj,
      });
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const recent = jobs.slice(0, 12);

  return (
    <div className="gen">
      <section className="panel form">
        <div className="seg">
          <button className={kind === "image" ? "on" : ""} onClick={() => setKind("image")}>
            图片
          </button>
          <button className={kind === "video" ? "on" : ""} onClick={() => setKind("video")}>
            视频
          </button>
        </div>

        <label>模型</label>
        <select value={model} onChange={(e) => setModel(e.target.value)}>
          {choices.map((m) => (
            <option key={m.id} value={m.id} disabled={!m.available}>
              {m.label} · {m.route_label}
              {m.available ? "" : "（未配置密钥）"}
            </option>
          ))}
        </select>
        {current?.note && <p className="hint">{current.note}</p>}

        <label>提示词</label>
        <textarea
          rows={6}
          value={prompt}
          placeholder={kind === "image" ? "描述你想要的画面" : "描述镜头内容和动作"}
          onChange={(e) => setPrompt(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) submit();
          }}
        />

        <div className="row">
          <div>
            <label>尺寸</label>
            {current && current.sizes.length > 0 ? (
              <select value={size} onChange={(e) => setSize(e.target.value)}>
                <option value="">默认</option>
                {current.sizes.map((s) => (
                  <option key={s}>{s}</option>
                ))}
              </select>
            ) : (
              <input value={size} placeholder="默认" onChange={(e) => setSize(e.target.value)} />
            )}
          </div>
          {kind === "image" && (
            <div>
              <label>数量</label>
              <input
                type="number"
                min={1}
                max={current?.max_n ?? 1}
                value={n}
                onChange={(e) => setN(Math.max(1, Math.min(current?.max_n ?? 1, Number(e.target.value) || 1)))}
              />
            </div>
          )}
          <div>
            <label>种子</label>
            <input value={seed} placeholder="随机" onChange={(e) => setSeed(e.target.value.replace(/[^\d-]/g, ""))} />
          </div>
        </div>

        <label>{kind === "image" ? "参考图（可选，用于改图）" : "首帧图（可选）"}</label>
        <div className="refs">
          {refs.map((r) => (
            <span key={r} className="chip" title={r}>
              {r.split(/[\\/]/).pop()}
              <button onClick={() => setRefs(refs.filter((x) => x !== r))}>×</button>
            </span>
          ))}
          <button className="ghost" onClick={pickRefs}>
            + 选择图片
          </button>
        </div>

        <details>
          <summary>高级参数（JSON，原样传给厂商）</summary>
          <textarea
            rows={3}
            value={extra}
            placeholder={kind === "video" ? VIDEO_EXTRA_HINT : '例如 {"watermark": false}'}
            onChange={(e) => setExtra(e.target.value)}
          />
        </details>

        {error && <div className="error">{error}</div>}
        <button className="primary" disabled={busy || !model || !prompt.trim() || !current?.available} onClick={submit}>
          {busy ? "提交中…" : "生成"}
        </button>
        <p className="hint">Ctrl + Enter 快速提交。结果会自动保存到本地文件夹。</p>
      </section>

      <section className="results">
        {recent.length === 0 ? (
          <div className="empty">生成的作品会出现在这里</div>
        ) : (
          <div className="cards">
            {recent.map((j) => (
              <JobCard key={j.id} job={j} onReuse={onReuse} />
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
