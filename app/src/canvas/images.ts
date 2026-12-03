import { useEffect, useState } from "react";
import { api } from "../api";

// 本地图片通过后端读成 data URL 再交给画布：导出 PNG 时画布不会被跨域图片“污染”。
const cache = new Map<string, Promise<HTMLImageElement>>();

export function loadImage(path: string): Promise<HTMLImageElement> {
  let p = cache.get(path);
  if (!p) {
    p = api.canvasReadImage(path).then(
      (url) =>
        new Promise<HTMLImageElement>((resolve, reject) => {
          const img = new Image();
          img.onload = () => resolve(img);
          img.onerror = () => reject(new Error("图片无法显示：" + path));
          img.src = url;
        }),
    );
    p.catch(() => cache.delete(path));
    cache.set(path, p);
  }
  return p;
}

export function useLocalImage(path: string): HTMLImageElement | undefined {
  const [img, setImg] = useState<HTMLImageElement>();
  useEffect(() => {
    let alive = true;
    loadImage(path).then((i) => alive && setImg(i)).catch(() => {});
    return () => {
      alive = false;
    };
  }, [path]);
  return img;
}
