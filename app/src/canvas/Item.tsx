import type Konva from "konva";
import { Ellipse, Image as KImage, Rect, Text } from "react-konva";
import { useLocalImage } from "./images";
import type { El, ImageEl } from "./model";

export interface ItemProps {
  el: El;
  onSelect: (id: string) => void;
  onChange: (id: string, patch: Partial<El>) => void;
  onDragMove: (e: Konva.KonvaEventObject<DragEvent>) => void;
  onDragEnd: () => void;
  register: (id: string, node: Konva.Node | null) => void;
}

function ImageItem({ el, common }: { el: ImageEl; common: Record<string, unknown> }) {
  const img = useLocalImage(el.src);
  return <KImage {...common} image={img} width={el.width} height={el.height} />;
}

/** 一个画布元素。位置统一用左上角，旋转也绕左上角，读写时不用区分类型。 */
export default function Item({ el, onSelect, onChange, onDragMove, onDragEnd, register }: ItemProps) {
  const common = {
    id: el.id,
    name: "el",
    x: el.x,
    y: el.y,
    rotation: el.rotation,
    scaleX: el.scaleX,
    scaleY: el.scaleY,
    opacity: el.opacity,
    draggable: !el.locked,
    ref: (n: Konva.Node | null) => register(el.id, n),
    onMouseDown: () => onSelect(el.id),
    onTap: () => onSelect(el.id),
    onDragMove,
    onDragEnd: (e: Konva.KonvaEventObject<DragEvent>) => {
      onChange(el.id, { x: e.target.x(), y: e.target.y() });
      onDragEnd();
    },
    onTransformEnd: (e: Konva.KonvaEventObject<Event>) => {
      const n = e.target;
      onChange(el.id, { x: n.x(), y: n.y(), rotation: n.rotation(), scaleX: n.scaleX(), scaleY: n.scaleY() });
    },
  };

  switch (el.type) {
    case "image":
      return <ImageItem el={el} common={common} />;
    case "text":
      return (
        <Text
          {...common}
          text={el.text}
          fontSize={el.fontSize}
          fontFamily={el.fontFamily}
          fontStyle={el.fontStyle}
          fill={el.fill}
          align={el.align}
          width={el.width}
          lineHeight={el.lineHeight}
        />
      );
    case "rect":
      return (
        <Rect
          {...common}
          width={el.width}
          height={el.height}
          fill={el.fill}
          stroke={el.stroke || undefined}
          strokeWidth={el.strokeWidth}
          cornerRadius={el.cornerRadius}
        />
      );
    case "ellipse":
      return (
        <Ellipse
          {...common}
          radiusX={el.width / 2}
          radiusY={el.height / 2}
          offsetX={-el.width / 2}
          offsetY={-el.height / 2}
          fill={el.fill}
          stroke={el.stroke || undefined}
          strokeWidth={el.strokeWidth}
        />
      );
  }
}
