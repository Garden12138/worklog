import React from "react";
import { CheckCircle2, X } from "lucide-react";

type DiffRow = {
  kind: "unchanged" | "removed" | "added";
  oldLineNumber?: number;
  newLineNumber?: number;
  oldText?: string;
  newText?: string;
};

function buildDiff(original: string, optimized: string): DiffRow[] {
  const oldLines = original.split("\n");
  const newLines = optimized.split("\n");
  if (oldLines.length * newLines.length > 250_000) {
    let prefix = 0;
    while (prefix < oldLines.length && prefix < newLines.length && oldLines[prefix] === newLines[prefix]) {
      prefix += 1;
    }
    let suffix = 0;
    while (
      suffix < oldLines.length - prefix &&
      suffix < newLines.length - prefix &&
      oldLines[oldLines.length - suffix - 1] === newLines[newLines.length - suffix - 1]
    ) {
      suffix += 1;
    }
    return [
      ...oldLines.slice(0, prefix).map((text, idx) => ({
        kind: "unchanged" as const,
        oldLineNumber: idx + 1,
        newLineNumber: idx + 1,
        oldText: text,
        newText: text
      })),
      ...oldLines.slice(prefix, oldLines.length - suffix).map((text, idx) => ({
        kind: "removed" as const,
        oldLineNumber: prefix + idx + 1,
        oldText: text
      })),
      ...newLines.slice(prefix, newLines.length - suffix).map((text, idx) => ({
        kind: "added" as const,
        newLineNumber: prefix + idx + 1,
        newText: text
      })),
      ...oldLines.slice(oldLines.length - suffix).map((text, idx) => ({
        kind: "unchanged" as const,
        oldLineNumber: oldLines.length - suffix + idx + 1,
        newLineNumber: newLines.length - suffix + idx + 1,
        oldText: text,
        newText: text
      }))
    ];
  }

  const dp = Array.from({ length: oldLines.length + 1 }, () => new Uint32Array(newLines.length + 1));
  for (let i = 1; i <= oldLines.length; i++) {
    for (let j = 1; j <= newLines.length; j++) {
      dp[i][j] =
        oldLines[i - 1] === newLines[j - 1]
          ? dp[i - 1][j - 1] + 1
          : Math.max(dp[i - 1][j], dp[i][j - 1]);
    }
  }

  const rows: DiffRow[] = [];
  let i = oldLines.length;
  let j = newLines.length;
  while (i > 0 || j > 0) {
    if (i > 0 && j > 0 && oldLines[i - 1] === newLines[j - 1]) {
      rows.push({
        kind: "unchanged",
        oldLineNumber: i,
        newLineNumber: j,
        oldText: oldLines[i - 1],
        newText: newLines[j - 1]
      });
      i -= 1;
      j -= 1;
    } else if (j > 0 && (i === 0 || dp[i][j - 1] >= dp[i - 1][j])) {
      rows.push({ kind: "added", newLineNumber: j, newText: newLines[j - 1] });
      j -= 1;
    } else {
      rows.push({ kind: "removed", oldLineNumber: i, oldText: oldLines[i - 1] });
      i -= 1;
    }
  }
  return rows.reverse();
}

export function OptimizationDiffDialog(props: {
  comparison: { original: string; optimized: string };
  title: string;
  originalLabel: string;
  optimizedLabel: string;
  applyNote: string;
  onDiscard: () => void;
  onApply: () => void;
}) {
  const rows = React.useMemo(
    () => buildDiff(props.comparison.original, props.comparison.optimized),
    [props.comparison]
  );
  const removedCount = rows.filter((r) => r.kind === "removed").length;
  const addedCount = rows.filter((r) => r.kind === "added").length;

  React.useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") props.onDiscard();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [props]);

  return (
    <div className="modal-backdrop" onClick={props.onDiscard}>
      <div
        className="modal-dialog xl"
        role="dialog"
        aria-modal="true"
        aria-labelledby="optimization-diff-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div>
            <h2 id="optimization-diff-title">{props.title}</h2>
            <p>
              红色为原内容中删除的行，绿色为优化版本新增的行 · 删除 {removedCount} 行 / 新增 {addedCount} 行
            </p>
          </div>
          <button type="button" className="btn-icon" aria-label="关闭" onClick={props.onDiscard}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body" style={{ overflow: "hidden", padding: "14px 20px" }}>
          <div className="diff-grid">
            <div className="diff-cols-head">
              <div>{props.originalLabel}</div>
              <div>{props.optimizedLabel}</div>
            </div>
            <div className="diff-rows">
              {rows.map((row, idx) => (
                <div className={`diff-row ${row.kind}`} key={`${row.kind}-${idx}`}>
                  <div className="diff-cell old">
                    <span className="diff-ln">{row.oldLineNumber ?? ""}</span>
                    <pre>{row.oldText ?? " "}</pre>
                  </div>
                  <div className="diff-cell new">
                    <span className="diff-ln">{row.newLineNumber ?? ""}</span>
                    <pre>{row.newText ?? " "}</pre>
                  </div>
                </div>
              ))}
            </div>
          </div>
        </div>

        <div className="modal-footer between">
          <span className="field-hint">{props.applyNote}</span>
          <div style={{ display: "flex", gap: 8 }}>
            <button type="button" className="btn btn-secondary btn-sm" onClick={props.onDiscard}>
              放弃修改
            </button>
            <button type="button" className="btn btn-primary btn-sm" onClick={props.onApply}>
              <CheckCircle2 size={15} />
              应用优化版本
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
