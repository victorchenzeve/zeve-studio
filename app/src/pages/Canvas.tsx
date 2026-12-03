import { open } from "@tauri-apps/plugin-dialog";
import type Konva from "konva";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Group, Layer, Line, Rect, Stage, Transformer } from "react-konva";
import { api, errText, fileUrl, isVideo, Job, ModelView } from "../api";
import { loadImage } from "../canvas/images";
import Item from "../canvas/Item";
import {
  Design,
  El,
  FONTS,
  makeImage,
  makeShape,
  makeText,
  newDesign,
  parseDesign,
  PRESETS,
  TextEl,
  uid,
} from "../canvas/model";

type Tab = "ai" | "assets" | "text" | "shapes" | "files";
type RefMode = "none" | "selected" | "canvas";

const DRAFT_KEY = "zeve-canvas-draft";
const HISTORY_LIMIT = 60;
const SWATCHES = ["#1d2330", "#ffffff", "#2f6fdb", "#e2574c", "#f2b134", "#2a9d6f", "#8e5bd6", "#f4efe6"];

// 画布发起、还没完成的任务。放在模块里，切到别的页面再回来也不会丢。
let pendingStore: string[] = [];

function loadDraft(): Design {
  try {
    const raw = localStorage.getItem(DRAFT_KEY);
    if (raw) return parseDesign(raw);
  } catch {
    /* 没有草稿或无法读取时用新设计 */
  }
  return newDesign();
}

interface Props {
  models: ModelView[];
  jobs: Job[];
}

export default function CanvasPage({ models, jobs }: Props) {
  const [design, setDesign] = useState<Design>(loadDraft);
  const [past, setPast] = useState<Design[]>([]);
  const [future, setFuture] = useState<Design[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab>("ai");
  const [zoom, setZoom] = useState<number | null>(null); // null = 适应窗口
  const [size, setSize] = useState({ w: 800, h: 600 });
  const [guides, setGuides] = useState<{ v: number[]; h: number[] }>({ v: [], h: [] });
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [pending, setPending] = useState<string[]>(() => pendingStore);
  useEffect(() => {
    pendingStore = pending;
  }, [pending]);

  const wrapRef = useRef<HTMLDivElement>(null);
  const stageRef = useRef<Konva.Stage>(null);
  const trRef = useRef<Konva.Transformer>(null);
  const nodes = useRef(new Map<string, Konva.Node>());

  // ---------- 尺寸与缩放 ----------
  useEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const fit = Math.max(0.02, Math.min((size.w - 80) / design.width, (size.h - 80) / design.height));
  const scale = zoom ?? fit;
  const ox = (size.w - design.width * scale) / 2;
  const oy = (size.h - design.height * scale) / 2;

  // ---------- 修改与撤销 ----------
  const commit = useCallback((next: Design | ((d: Design) => Design)) => {
    setDesign((cur) => {
      const n = typeof next === "function" ? next(cur) : next;
      if (n === cur) return cur;
      setPast((p) => [...p.slice(-HISTORY_LIMIT + 1), cur]);
      setFuture([]);
      return n;
    });
  }, []);
  const undo = () => {
    if (!past.length) return;
    setFuture((f) => [design, ...f]);
    setDesign(past[past.length - 1]);
    setPast(past.slice(0, -1));
  };
  const redo = () => {
    if (!future.length) return;
    setPast((p) => [...p, design]);
    setDesign(future[0]);
    setFuture(future.slice(1));
  };

  useEffect(() => {
    try {
      localStorage.setItem(DRAFT_KEY, JSON.stringify(design));
    } catch {
      /* 存不了草稿不影响使用 */
    }
  }, [design]);

  const patch = useCallback(
    (id: string, p: Partial<El>) =>
      commit((d) => ({ ...d, elements: d.elements.map((e) => (e.id === id ? ({ ...e, ...p } as El) : e)) })),
    [commit],
  );
  const add = useCallback(
    (el: El) => {
      commit((d) => ({ ...d, elements: [...d.elements, el] }));
      setSelected(el.id);
    },
    [commit],
  );
  const sel = design.elements.find((e) => e.id === selected) ?? null;

  const remove = () => {
    if (!sel) return;
    commit((d) => ({ ...d, elements: d.elements.filter((e) => e.id !== sel.id) }));
    setSelected(null);
  };
  const duplicate = () => {
    if (!sel) return;
    add({ ...sel, id: uid(), x: sel.x + 24, y: sel.y + 24 });
  };
  const reorder = (to: "up" | "down" | "top" | "bottom") => {
    if (!sel) return;
    commit((d) => {
      const list = d.elements.filter((e) => e.id !== sel.id);
      const i = d.elements.findIndex((e) => e.id === sel.id);
      const at = { up: Math.min(i + 1, list.length), down: Math.max(i - 1, 0), top: list.length, bottom: 0 }[to];
      list.splice(at, 0, sel);
      return { ...d, elements: list };
    });
  };

  // ---------- 选中框 ----------
  useEffect(() => {
    const tr = trRef.current;
    if (!tr) return;
    const n = selected ? nodes.current.get(selected) : undefined;
    const locked = design.elements.find((e) => e.id === selected)?.locked;
    tr.nodes(n && !locked ? [n] : []);
    tr.getLayer()?.batchDraw();
  }, [selected, design]);

  const register = useCallback((id: string, n: Konva.Node | null) => {
    if (n) nodes.current.set(id, n);
    else nodes.current.delete(id);
  }, []);

  // ---------- 拖动吸附：画板四边和中线 ----------
  const onDragMove = (e: Konva.KonvaEventObject<DragEvent>) => {
    const n = e.target;
    if (n.rotation() % 360 !== 0) return setGuides({ v: [], h: [] });
    const w = n.width() * n.scaleX();
    const h = n.height() * n.scaleY();
    const t = 6 / scale;
    const v: number[] = [];
    const hz: number[] = [];
    for (const [edge, target] of [
      [n.x(), 0],
      [n.x() + w / 2, design.width / 2],
      [n.x() + w, design.width],
    ]) {
      if (Math.abs(edge - target) < t) {
        n.x(n.x() + target - edge);
        v.push(target);
        break;
      }
    }
    for (const [edge, target] of [
      [n.y(), 0],
      [n.y() + h / 2, design.height / 2],
      [n.y() + h, design.height],
    ]) {
      if (Math.abs(edge - target) < t) {
        n.y(n.y() + target - edge);
        hz.push(target);
        break;
      }
    }
    setGuides({ v, h: hz });
  };

  // ---------- 键盘 ----------
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) redo();
        else undo();
      } else if (mod && e.key.toLowerCase() === "y") {
        e.preventDefault();
        redo();
      } else if (mod && e.key.toLowerCase() === "d") {
        e.preventDefault();
        duplicate();
      } else if ((e.key === "Delete" || e.key === "Backspace") && sel) {
        e.preventDefault();
        remove();
      } else if (e.key === "Escape") {
        setSelected(null);
      } else if (sel && !sel.locked && e.key.startsWith("Arrow")) {
        e.preventDefault();
        const step = e.shiftKey ? 10 : 1;
        const dx = e.key === "ArrowLeft" ? -step : e.key === "ArrowRight" ? step : 0;
        const dy = e.key === "ArrowUp" ? -step : e.key === "ArrowDown" ? step : 0;
        patch(sel.id, { x: sel.x + dx, y: sel.y + dy });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  // ---------- 放图片 ----------
  const addImage = useCallback(
    async (path: string, at?: { x: number; y: number }) => {
      try {
        const img = await loadImage(path);
        const el = makeImage(design, path, img.naturalWidth, img.naturalHeight);
        add(at ? { ...el, x: at.x, y: at.y } : el);
      } catch (e) {
        setMsg({ ok: false, text: errText(e) });
      }
    },
    [add, design],
  );
  const pickFiles = async () => {
    const picked = await open({ multiple: true, filters: [{ name: "图片", extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp"] }] });
    for (const p of picked ? (Array.isArray(picked) ? picked : [picked]) : []) await addImage(p);
  };

  // ---------- 导出 ----------
  const renderPng = async (): Promise<string> => {
    const stage = stageRef.current!;
    const keep = selected;
    setSelected(null);
    setGuides({ v: [], h: [] });
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    trRef.current?.nodes([]);
    const url = stage.toDataURL({
      x: ox,
      y: oy,
      width: design.width * scale,
      height: design.height * scale,
      pixelRatio: 1 / scale,
      mimeType: "image/png",
    });
    setSelected(keep);
    return url;
  };
  const exportPng = async () => {
    try {
      const path = await api.canvasExportPng(design.name, await renderPng());
      setMsg({ ok: true, text: "已导出：" + path });
    } catch (e) {
      setMsg({ ok: false, text: "导出失败：" + errText(e) });
    }
  };
  const save = async () => {
    try {
      const path = await api.canvasSaveDesign(design.name, JSON.stringify(design));
      setMsg({ ok: true, text: "已保存：" + path });
    } catch (e) {
      setMsg({ ok: false, text: errText(e) });
    }
  };

  // ---------- AI ----------
  const imageModels = models.filter((m) => m.kind === "image" && m.available);
  const videoModels = models.filter((m) => m.kind === "video" && m.available);
  const [aiModel, setAiModel] = useState("");
  const [aiPrompt, setAiPrompt] = useState("");
  const [aiSize, setAiSize] = useState("");
  const [aiN, setAiN] = useState(1);
  const [refMode, setRefMode] = useState<RefMode>("none");
  const [vidModel, setVidModel] = useState("");
  const [vidPrompt, setVidPrompt] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!imageModels.some((m) => m.id === aiModel)) setAiModel(imageModels[0]?.id ?? "");
    if (!videoModels.some((m) => m.id === vidModel)) setVidModel(videoModels[0]?.id ?? "");
  }, [models]); // eslint-disable-line react-hooks/exhaustive-deps
  const aiCurrent = models.find((m) => m.id === aiModel);
  const selImage = sel && sel.type === "image" ? sel : null;

  const generate = async () => {
    setBusy(true);
    setMsg(null);
    try {
      let refs: string[] = [];
      if (refMode === "selected") {
        if (!selImage) throw "请先在画布上选中一张图片";
        refs = [selImage.src];
      } else if (refMode === "canvas") {
        refs = [await api.canvasExportPng(design.name + "_参考", await renderPng())];
      }
      const job = await api.submitJob(aiModel, {
        prompt: aiPrompt,
        n: aiN,
        size: aiSize || null,
        seed: null,
        reference_images: refs,
        extra: {},
      });
      setPending((p) => [...p, job.id]);
      setMsg({ ok: true, text: "已提交，生成好后会自动放到画布上" });
    } catch (e) {
      setMsg({ ok: false, text: errText(e) });
    } finally {
      setBusy(false);
    }
  };
  const toVideo = async () => {
    setMsg(null);
    try {
      if (!selImage) throw "请先在画布上选中一张图片作为首帧";
      await api.submitJob(vidModel, { prompt: vidPrompt, n: 1, size: null, seed: null, reference_images: [selImage.src], extra: {} });
      setMsg({ ok: true, text: "视频任务已提交，完成后在“作品库”里查看" });
    } catch (e) {
      setMsg({ ok: false, text: errText(e) });
    }
  };

  // 画布发起的任务完成后，把结果放上画布
  useEffect(() => {
    if (!pending.length) return;
    for (const id of pending) {
      const j = jobs.find((x) => x.id === id);
      if (!j || !["succeeded", "failed", "cancelled"].includes(j.status)) continue;
      setPending((p) => p.filter((x) => x !== id));
      if (j.status === "succeeded") {
        j.files.filter((f) => !isVideo(f)).forEach((f, i) => {
          loadImage(f)
            .then((img) => {
              const el = makeImage(design, f, img.naturalWidth, img.naturalHeight);
              add({ ...el, x: el.x + i * 30, y: el.y + i * 30 });
            })
            .catch((e) => setMsg({ ok: false, text: errText(e) }));
        });
      } else {
        setMsg({ ok: false, text: "生成失败：" + (j.error ?? j.status) });
      }
    }
  }, [jobs, pending, design, add]);

  // ---------- 设计文件 ----------
  const [files, setFiles] = useState<{ name: string; modified_ms: number }[]>([]);
  useEffect(() => {
    if (tab === "files") api.canvasListDesigns().then(setFiles).catch(() => setFiles([]));
  }, [tab]);
  const openDesign = async (name: string) => {
    try {
      const d = parseDesign(await api.canvasLoadDesign(name));
      setPast((p) => [...p, design]);
      setFuture([]);
      setDesign(d);
      setSelected(null);
      setZoom(null);
    } catch (e) {
      setMsg({ ok: false, text: errText(e) });
    }
  };
  const startNew = (w: number, h: number) => {
    commit(newDesign("未命名设计", w, h));
    setSelected(null);
    setZoom(null);
  };

  const assets = useMemo(
    () => jobs.filter((j) => j.status === "succeeded").flatMap((j) => j.files.filter((f) => !isVideo(f))).slice(0, 120),
    [jobs],
  );
  const presetValue = PRESETS.findIndex((p) => p.w === design.width && p.h === design.height);

  return (
    <div className="cv">
      <div className="cv-top">
        <input className="cv-name" value={design.name} onChange={(e) => setDesign({ ...design, name: e.target.value })} onBlur={() => commit({ ...design })} />
        <select
          value={presetValue}
          onChange={(e) => {
            const p = PRESETS[Number(e.target.value)];
            if (p) {
              commit({ ...design, width: p.w, height: p.h });
              setZoom(null);
            }
          }}
        >
          {presetValue < 0 && <option value={-1}>{`自定义 ${design.width}×${design.height}`}</option>}
          {PRESETS.map((p, i) => (
            <option key={p.label} value={i}>
              {p.label}
            </option>
          ))}
        </select>
        <label className="cv-color" title="背景色">
          背景
          <input type="color" value={design.background} onChange={(e) => commit({ ...design, background: e.target.value })} />
        </label>
        <span className="cv-sep" />
        <button onClick={undo} disabled={!past.length} title="撤销 Ctrl+Z">
          撤销
        </button>
        <button onClick={redo} disabled={!future.length} title="重做 Ctrl+Y">
          重做
        </button>
        <span className="cv-sep" />
        <button onClick={() => setZoom(Math.max(0.05, scale / 1.25))}>−</button>
        <button onClick={() => setZoom(null)} title="适应窗口">
          {Math.round(scale * 100)}%
        </button>
        <button onClick={() => setZoom(Math.min(4, scale * 1.25))}>+</button>
        <span className="cv-grow" />
        <button onClick={save}>保存设计</button>
        <button className="primary" onClick={exportPng}>
          导出 PNG
        </button>
      </div>

      <div className="cv-body">
        <aside className="cv-left">
          <div className="cv-tabs">
            {(
              [
                ["ai", "AI 生成"],
                ["assets", "素材"],
                ["text", "文字"],
                ["shapes", "形状"],
                ["files", "设计"],
              ] as [Tab, string][]
            ).map(([id, label]) => (
              <button key={id} className={tab === id ? "on" : ""} onClick={() => setTab(id)}>
                {label}
              </button>
            ))}
          </div>
          <div className="cv-panel">
            {tab === "ai" && (
              <>
                <h4>生成图片到画布</h4>
                <select value={aiModel} onChange={(e) => setAiModel(e.target.value)}>
                  {imageModels.length === 0 && <option value="">没有可用模型，请先到设置填密钥</option>}
                  {imageModels.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.label}
                    </option>
                  ))}
                </select>
                <textarea rows={4} placeholder="描述想要的画面" value={aiPrompt} onChange={(e) => setAiPrompt(e.target.value)} />
                <div className="row">
                  <select value={aiSize} onChange={(e) => setAiSize(e.target.value)}>
                    <option value="">默认尺寸</option>
                    {aiCurrent?.sizes.map((s) => (
                      <option key={s}>{s}</option>
                    ))}
                  </select>
                  <select value={aiN} onChange={(e) => setAiN(Number(e.target.value))}>
                    {Array.from({ length: aiCurrent?.max_n ?? 1 }, (_, i) => i + 1).map((n) => (
                      <option key={n} value={n}>
                        {n} 张
                      </option>
                    ))}
                  </select>
                </div>
                <label>参考图</label>
                <div className="cv-radio">
                  {(
                    [
                      ["none", "不用参考"],
                      ["selected", "选中的图片"],
                      ["canvas", "整张画布"],
                    ] as [RefMode, string][]
                  ).map(([v, l]) => (
                    <label key={v}>
                      <input type="radio" checked={refMode === v} onChange={() => setRefMode(v)} /> {l}
                    </label>
                  ))}
                </div>
                <p className="hint">“整张画布”会先把当前设计导出，再让模型按它重新绘制，适合先排版再出图。</p>
                <button className="primary wide" disabled={busy || !aiModel || !aiPrompt.trim()} onClick={generate}>
                  {busy ? "提交中…" : "生成并放到画布"}
                </button>
                {pending.length > 0 && <p className="hint">正在生成 {pending.length} 个任务…</p>}

                <h4>选中图片转视频</h4>
                <select value={vidModel} onChange={(e) => setVidModel(e.target.value)}>
                  {videoModels.length === 0 && <option value="">没有可用的视频模型</option>}
                  {videoModels.map((m) => (
                    <option key={m.id} value={m.id}>
                      {m.label}
                    </option>
                  ))}
                </select>
                <textarea rows={3} placeholder="描述镜头和动作" value={vidPrompt} onChange={(e) => setVidPrompt(e.target.value)} />
                <button className="wide" disabled={!selImage || !vidModel || !vidPrompt.trim()} onClick={toVideo}>
                  {selImage ? "用选中图片作首帧生成视频" : "先在画布上选中一张图片"}
                </button>
              </>
            )}

            {tab === "assets" && (
              <>
                <button className="wide" onClick={pickFiles}>
                  从电脑选择图片
                </button>
                <h4>我的作品</h4>
                {assets.length === 0 ? (
                  <p className="hint">生成的图片会出现在这里</p>
                ) : (
                  <div className="cv-assets">
                    {assets.map((f) => (
                      <img key={f} src={fileUrl(f)} loading="lazy" title="点击放到画布" onClick={() => addImage(f)} />
                    ))}
                  </div>
                )}
              </>
            )}

            {tab === "text" && (
              <>
                <button className="cv-textbtn title" onClick={() => add(makeText(design, "title"))}>
                  添加标题
                </button>
                <button className="cv-textbtn subtitle" onClick={() => add(makeText(design, "subtitle"))}>
                  添加副标题
                </button>
                <button className="cv-textbtn" onClick={() => add(makeText(design, "body"))}>
                  添加一段正文
                </button>
              </>
            )}

            {tab === "shapes" && (
              <div className="cv-shapes">
                <button onClick={() => add(makeShape(design, "rect"))}>
                  <span className="sq" />
                  矩形
                </button>
                <button onClick={() => add(makeShape(design, "rect", "#2f6fdb", true))}>
                  <span className="sq round" />
                  圆角矩形
                </button>
                <button onClick={() => add(makeShape(design, "ellipse"))}>
                  <span className="sq circle" />
                  圆形
                </button>
                <button
                  onClick={() => {
                    const s = makeShape(design, "rect", "#1d2330");
                    add({ ...s, height: Math.max(4, Math.round(design.height / 200)), y: design.height / 2, width: Math.round(design.width * 0.6), x: design.width * 0.2 });
                  }}
                >
                  <span className="sq line" />
                  线条
                </button>
              </div>
            )}

            {tab === "files" && (
              <>
                <h4>新建设计</h4>
                <div className="cv-presets">
                  {PRESETS.map((p) => (
                    <button key={p.label} onClick={() => startNew(p.w, p.h)}>
                      {p.label}
                    </button>
                  ))}
                </div>
                <h4>已保存的设计</h4>
                {files.length === 0 ? (
                  <p className="hint">点上方“保存设计”后会出现在这里</p>
                ) : (
                  files.map((f) => (
                    <button key={f.name} className="cv-file" onClick={() => openDesign(f.name)}>
                      <span>{f.name}</span>
                      <span className="muted">{new Date(f.modified_ms).toLocaleString()}</span>
                    </button>
                  ))
                )}
              </>
            )}
          </div>
        </aside>

        <div className="cv-stage" ref={wrapRef}>
          <Stage
            ref={stageRef}
            width={size.w}
            height={size.h}
            onMouseDown={(e) => {
              if (e.target === e.target.getStage() || e.target.name() === "board") setSelected(null);
            }}
          >
            <Layer>
              <Group x={ox} y={oy} scaleX={scale} scaleY={scale}>
                <Rect name="board" width={design.width} height={design.height} fill={design.background} shadowColor="#000" shadowOpacity={0.18} shadowBlur={16} />
                <Group clipX={0} clipY={0} clipWidth={design.width} clipHeight={design.height}>
                  {design.elements.map((el) => (
                    <Item
                      key={el.id}
                      el={el}
                      onSelect={setSelected}
                      onChange={patch}
                      onDragMove={onDragMove}
                      onDragEnd={() => setGuides({ v: [], h: [] })}
                      register={register}
                    />
                  ))}
                </Group>
                {guides.v.map((x) => (
                  <Line key={"v" + x} points={[x, 0, x, design.height]} stroke="#e2574c" strokeWidth={1 / scale} dash={[4 / scale, 4 / scale]} />
                ))}
                {guides.h.map((y) => (
                  <Line key={"h" + y} points={[0, y, design.width, y]} stroke="#e2574c" strokeWidth={1 / scale} dash={[4 / scale, 4 / scale]} />
                ))}
              </Group>
              <Transformer
                ref={trRef}
                rotationSnaps={[0, 45, 90, 135, 180, 225, 270, 315]}
                keepRatio={sel?.type === "image" || sel?.type === "text"}
                borderStroke="#2f6fdb"
                anchorStroke="#2f6fdb"
                anchorSize={9}
              />
            </Layer>
          </Stage>
          {msg && (
            <div className={msg.ok ? "cv-toast ok" : "cv-toast error"} onClick={() => setMsg(null)}>
              {msg.text}
            </div>
          )}
        </div>

        <aside className="cv-right">
          {sel ? <Inspector el={sel} onPatch={(p) => patch(sel.id, p)} /> : <p className="hint">选中画布上的元素后，可以在这里调整位置、颜色和文字。</p>}
          {sel && (
            <>
              <h4>图层</h4>
              <div className="cv-grid2">
                <button onClick={() => reorder("up")}>上移一层</button>
                <button onClick={() => reorder("down")}>下移一层</button>
                <button onClick={() => reorder("top")}>置顶</button>
                <button onClick={() => reorder("bottom")}>置底</button>
              </div>
              <div className="cv-grid2">
                <button onClick={duplicate}>复制 Ctrl+D</button>
                <button onClick={() => patch(sel.id, { locked: !sel.locked })}>{sel.locked ? "解锁" : "锁定"}</button>
                {sel.type === "image" && <button onClick={() => api.revealPath(sel.src)}>打开图片位置</button>}
                <button className="danger" onClick={remove}>
                  删除
                </button>
              </div>
            </>
          )}
        </aside>
      </div>
    </div>
  );
}

function Num({ label, value, onChange, step = 1 }: { label: string; value: number; onChange: (v: number) => void; step?: number }) {
  return (
    <label className="cv-num">
      <span>{label}</span>
      <input type="number" step={step} value={Math.round(value * 100) / 100} onChange={(e) => onChange(Number(e.target.value) || 0)} />
    </label>
  );
}

function Inspector({ el, onPatch }: { el: El; onPatch: (p: Partial<El>) => void }) {
  const w = "width" in el ? el.width * el.scaleX : 0;
  const h = "height" in el ? el.height * el.scaleY : 0;
  return (
    <div className="cv-inspector">
      <h4>{{ image: "图片", text: "文字", rect: "矩形", ellipse: "圆形" }[el.type]}</h4>
      <div className="cv-grid2">
        <Num label="X" value={el.x} onChange={(x) => onPatch({ x })} />
        <Num label="Y" value={el.y} onChange={(y) => onPatch({ y })} />
        {el.type !== "text" ? (
          <>
            <Num label="宽" value={w} onChange={(v) => onPatch({ width: v / el.scaleX } as Partial<El>)} />
            <Num label="高" value={h} onChange={(v) => onPatch({ height: v / el.scaleY } as Partial<El>)} />
          </>
        ) : (
          <Num label="宽" value={el.width * el.scaleX} onChange={(v) => onPatch({ width: v / el.scaleX } as Partial<El>)} />
        )}
        <Num label="旋转" value={el.rotation} onChange={(rotation) => onPatch({ rotation })} />
      </div>
      <label className="cv-range">
        不透明度 {Math.round(el.opacity * 100)}%
        <input type="range" min={0} max={1} step={0.01} value={el.opacity} onChange={(e) => onPatch({ opacity: Number(e.target.value) })} />
      </label>

      {el.type === "text" && <TextProps el={el} onPatch={onPatch} />}

      {(el.type === "rect" || el.type === "ellipse") && (
        <>
          <ColorRow label="填充" value={el.fill} onChange={(fill) => onPatch({ fill })} />
          <ColorRow label="描边" value={el.stroke || "#000000"} onChange={(stroke) => onPatch({ stroke, strokeWidth: el.strokeWidth || 4 })} />
          <div className="cv-grid2">
            <Num label="描边粗细" value={el.strokeWidth} onChange={(strokeWidth) => onPatch({ strokeWidth })} />
            {el.type === "rect" && <Num label="圆角" value={el.cornerRadius} onChange={(cornerRadius) => onPatch({ cornerRadius })} />}
          </div>
        </>
      )}
    </div>
  );
}

function TextProps({ el, onPatch }: { el: TextEl; onPatch: (p: Partial<El>) => void }) {
  const bold = el.fontStyle.includes("bold");
  const italic = el.fontStyle.includes("italic");
  const style = (b: boolean, i: boolean) => ((b && i ? "bold italic" : b ? "bold" : i ? "italic" : "normal") as TextEl["fontStyle"]);
  return (
    <>
      <textarea rows={3} value={el.text} onChange={(e) => onPatch({ text: e.target.value })} />
      <div className="cv-grid2">
        <select value={el.fontFamily} onChange={(e) => onPatch({ fontFamily: e.target.value })}>
          {FONTS.map((f) => (
            <option key={f}>{f}</option>
          ))}
        </select>
        <Num label="字号" value={el.fontSize} onChange={(fontSize) => onPatch({ fontSize: Math.max(4, fontSize) })} />
      </div>
      <div className="cv-toggles">
        <button className={bold ? "on" : ""} onClick={() => onPatch({ fontStyle: style(!bold, italic) })}>
          <b>B</b>
        </button>
        <button className={italic ? "on" : ""} onClick={() => onPatch({ fontStyle: style(bold, !italic) })}>
          <i>I</i>
        </button>
        {(["left", "center", "right"] as const).map((a) => (
          <button key={a} className={el.align === a ? "on" : ""} onClick={() => onPatch({ align: a })}>
            {{ left: "左", center: "中", right: "右" }[a]}
          </button>
        ))}
      </div>
      <ColorRow label="颜色" value={el.fill} onChange={(fill) => onPatch({ fill })} />
    </>
  );
}

function ColorRow({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <div className="cv-colorrow">
      <span>{label}</span>
      <input type="color" value={value} onChange={(e) => onChange(e.target.value)} />
      {SWATCHES.map((c) => (
        <button key={c} className="sw" style={{ background: c }} title={c} onClick={() => onChange(c)} />
      ))}
    </div>
  );
}
