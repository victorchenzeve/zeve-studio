// 画布设计的数据结构。设计文件就是这个结构的 JSON，图片只记本地路径，不把图片本体塞进设计文件。

export interface Base {
  id: string;
  x: number;
  y: number;
  rotation: number;
  scaleX: number;
  scaleY: number;
  opacity: number;
  locked?: boolean;
}

export interface ImageEl extends Base {
  type: "image";
  src: string; // 本地文件路径
  width: number;
  height: number;
}

export interface TextEl extends Base {
  type: "text";
  text: string;
  fontSize: number;
  fontFamily: string;
  fontStyle: "normal" | "bold" | "italic" | "bold italic";
  fill: string;
  align: "left" | "center" | "right";
  width: number;
  lineHeight: number;
}

export interface ShapeEl extends Base {
  type: "rect" | "ellipse";
  width: number;
  height: number;
  fill: string;
  stroke: string;
  strokeWidth: number;
  cornerRadius: number;
}

export type El = ImageEl | TextEl | ShapeEl;

export interface Design {
  version: 1;
  name: string;
  width: number;
  height: number;
  background: string;
  elements: El[];
}

export const PRESETS: { label: string; w: number; h: number }[] = [
  { label: "方形 1080×1080", w: 1080, h: 1080 },
  { label: "竖版 3:4 1080×1440", w: 1080, h: 1440 },
  { label: "手机竖屏 9:16 1080×1920", w: 1080, h: 1920 },
  { label: "横版 16:9 1920×1080", w: 1920, h: 1080 },
  { label: "公众号封面 900×383", w: 900, h: 383 },
  { label: "A4 竖版 2480×3508", w: 2480, h: 3508 },
];

export const FONTS = ["Microsoft YaHei", "SimHei", "SimSun", "KaiTi", "PingFang SC", "Arial", "Georgia"];

export const uid = () => Math.random().toString(36).slice(2, 10);

export function newDesign(name = "未命名设计", w = 1080, h = 1080): Design {
  return { version: 1, name, width: w, height: h, background: "#ffffff", elements: [] };
}

const base = (x: number, y: number): Base => ({ id: uid(), x, y, rotation: 0, scaleX: 1, scaleY: 1, opacity: 1 });

export function makeText(d: Design, preset: "title" | "subtitle" | "body"): TextEl {
  const size = { title: Math.round(d.width / 12), subtitle: Math.round(d.width / 20), body: Math.round(d.width / 34) }[preset];
  const text = { title: "添加标题", subtitle: "添加副标题", body: "添加一段正文" }[preset];
  const width = Math.round(d.width * 0.7);
  return {
    ...base((d.width - width) / 2, d.height / 2 - size),
    type: "text",
    text,
    fontSize: size,
    fontFamily: FONTS[0],
    fontStyle: preset === "title" ? "bold" : "normal",
    fill: "#1d2330",
    align: "center",
    width,
    lineHeight: 1.25,
  };
}

export function makeShape(d: Design, type: "rect" | "ellipse", fill = "#2f6fdb", rounded = false): ShapeEl {
  const s = Math.round(Math.min(d.width, d.height) / 3);
  return {
    ...base((d.width - s) / 2, (d.height - s) / 2),
    type,
    width: s,
    height: s,
    fill,
    stroke: "",
    strokeWidth: 0,
    cornerRadius: rounded ? Math.round(s / 8) : 0,
  };
}

/** 把一张图放进画板：按比例缩到画板的 80% 以内并居中。 */
export function makeImage(d: Design, src: string, nw: number, nh: number): ImageEl {
  const k = Math.min(1, (d.width * 0.8) / nw, (d.height * 0.8) / nh);
  const w = Math.round(nw * k);
  const h = Math.round(nh * k);
  return { ...base((d.width - w) / 2, (d.height - h) / 2), type: "image", src, width: w, height: h };
}

/** 读入的设计文件做最基本的校验，避免坏文件把画布弄崩。 */
export function parseDesign(json: string): Design {
  const d = JSON.parse(json);
  if (!d || d.version !== 1 || !Array.isArray(d.elements) || !(d.width > 0) || !(d.height > 0)) {
    throw new Error("不是有效的设计文件");
  }
  return d as Design;
}
