// The roast preview in the History panel. One button: it opens the full graph.
import { forwardRef, useMemo } from "react";
import type { RoastDetail } from "../ipc/bindings/RoastDetail";
import type { TempUnit } from "../ipc/bindings/TempUnit";
import { HEIGHT, WIDTH, buildPreview, previewRoast, type Item } from "../lib/preview";

function Drawn({ item }: { item: Item }) {
  switch (item.kind) {
    case "rect":
      return <rect x={item.x} y={item.y} width={item.width} height={item.height} fill={item.fill} opacity={item.opacity} />;
    case "line":
      return <line x1={item.x1} x2={item.x2} y1={item.y1} y2={item.y2} stroke={item.stroke} />;
    case "path":
      return <path data-series={item.id} d={item.d} fill="none" stroke={item.stroke} strokeWidth={item.width} strokeLinejoin="round" strokeLinecap="round" opacity={item.opacity} />;
    case "circle":
      return <circle cx={item.cx} cy={item.cy} r={item.r} fill="var(--s2)" stroke={item.stroke} strokeWidth={2} />;
    case "text":
      return (
        <text x={item.x} y={item.y} fontSize={item.size} fontWeight={item.weight} fill={item.fill} textAnchor={item.anchor} data-role={item.role}>
          {item.text}
        </text>
      );
  }
}

interface Props {
  detail: RoastDetail;
  unit: TempUnit;
  onOpen: () => void;
}

export const RoastPreview = forwardRef<HTMLButtonElement, Props>(function RoastPreview({ detail, unit, onOpen }, ref) {
  // Built once per roast, not on hover or on any other render.
  const preview = useMemo(() => buildPreview(previewRoast(detail.roast, detail.phases), unit), [detail, unit]);
  return (
    <button
      ref={ref}
      type="button"
      className="roast-preview"
      aria-label={preview?.label ?? "Open the roast graph"}
      aria-haspopup="dialog"
      onClick={onOpen}
    >
      {preview ? (
        <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} fontFamily="Inter, system-ui, sans-serif" aria-hidden="true">
          {preview.items.map((item, i) => <Drawn key={i} item={item} />)}
        </svg>
      ) : (
        <span className="small muted" style={{ padding: 24, textAlign: "center" }}>No readings to draw. Open the full graph.</span>
      )}
    </button>
  );
});
