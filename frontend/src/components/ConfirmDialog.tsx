import React from "react";
import { AlertTriangle, X } from "lucide-react";

export interface ConfirmRequest {
  title: string;
  description: string;
  confirmLabel?: string;
  cancelLabel?: string;
  tone?: "danger" | "primary";
}

export function ConfirmDialog(props: {
  request: ConfirmRequest | null;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  React.useEffect(() => {
    if (!props.request) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") props.onCancel();
      if (e.key === "Enter") {
        e.preventDefault();
        props.onConfirm();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [props]);

  if (!props.request) return null;
  const isDanger = props.request.tone !== "primary";

  return (
    <div className="modal-backdrop" onClick={props.onCancel}>
      <div
        className="modal-dialog sm"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="confirm-dialog-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: "flex", alignItems: "flex-start", gap: 10 }}>
            {isDanger && (
              <span
                style={{
                  color: "var(--danger)",
                  background: "var(--danger-soft)",
                  padding: 7,
                  borderRadius: "var(--r-sm)",
                  display: "inline-flex"
                }}
              >
                <AlertTriangle size={17} />
              </span>
            )}
            <div>
              <h2 id="confirm-dialog-title">{props.request.title}</h2>
              <p>{props.request.description}</p>
            </div>
          </div>
          <button
            type="button"
            className="btn-icon"
            aria-label="关闭"
            onClick={props.onCancel}
          >
            <X size={16} />
          </button>
        </div>
        <div className="modal-footer">
          <button type="button" className="btn btn-secondary btn-sm" onClick={props.onCancel}>
            {props.request.cancelLabel || "取消"}
          </button>
          <button
            type="button"
            className={`btn btn-sm ${isDanger ? "btn-danger-solid" : "btn-primary"}`}
            onClick={props.onConfirm}
          >
            {props.request.confirmLabel || "确认"}
          </button>
        </div>
      </div>
    </div>
  );
}
