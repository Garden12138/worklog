import React from "react";
import { CalendarDays, Clock, LoaderCircle, Pencil, Plus, X } from "lucide-react";

import { api } from "../api";
import { formatWeekdayZh, priorityLabels } from "../constants";
import type { WorkLog } from "../types";

export function DayDetailModal(props: {
  date: string | null;
  onClose: () => void;
  onEditLog: (log: WorkLog) => void;
  onCreateForDate: (date: string) => void;
}) {
  const [logs, setLogs] = React.useState<WorkLog[]>([]);
  const [loading, setLoading] = React.useState(false);
  const [error, setError] = React.useState("");

  React.useEffect(() => {
    if (!props.date) return;
    let cancelled = false;
    setLoading(true);
    setError("");
    api
      .listWorkLogsByDate(props.date)
      .then((items) => {
        if (!cancelled) setLogs(items);
      })
      .catch((err) => {
        if (!cancelled) setError(err instanceof Error ? err.message : "加载该日工作记录失败");
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [props.date]);

  React.useEffect(() => {
    if (!props.date) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") props.onClose();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [props]);

  if (!props.date) return null;

  const totalHours = logs.reduce(
    (acc, curr) => acc + (curr.hours ?? (curr.origin === "auto" || (curr.git_commit_count ?? 0) > 0 ? 8 : 0)),
    0
  );

  return (
    <div className="modal-backdrop" onClick={props.onClose}>
      <div
        className="modal-dialog wide"
        role="dialog"
        aria-modal="true"
        aria-labelledby="day-detail-title"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <CalendarDays size={17} style={{ color: "var(--accent)" }} />
              <h2 id="day-detail-title" className="tabular">
                {props.date} · {formatWeekdayZh(props.date)}
              </h2>
            </div>
            <p className="tabular">
              共 {logs.length} 条记录 · 合计工时 {totalHours.toFixed(1)}h
            </p>
          </div>
          <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <button
              type="button"
              className="btn btn-primary btn-sm"
              onClick={() => props.onCreateForDate(props.date!)}
            >
              <Plus size={14} />
              新增该日记录
            </button>
            <button type="button" className="btn-icon" aria-label="关闭" onClick={props.onClose}>
              <X size={16} />
            </button>
          </div>
        </div>

        <div className="modal-body">
          {loading ? (
            <div className="empty-block">
              <LoaderCircle className="spin" size={24} />
              <p>正在加载该日工作记录...</p>
            </div>
          ) : error ? (
            <div className="preview-error-box" style={{ margin: 0 }}>{error}</div>
          ) : logs.length === 0 ? (
            <div className="empty-block">
              <div className="empty-block-icon">
                <CalendarDays size={22} />
              </div>
              <h3>当天暂无工作记录</h3>
              <p>可以立即补记该日事项，方便周报或月报汇总。</p>
              <button
                type="button"
                className="btn btn-primary btn-sm"
                onClick={() => props.onCreateForDate(props.date!)}
              >
                <Plus size={14} />
                补记该日工作
              </button>
            </div>
          ) : (
            logs.map((item) => (
              <article className="surface-card log-card" key={item.id}>
                <div className="log-card-top">
                  <div className="log-card-meta">
                    <span className="badge accent">{item.project}</span>
                    {item.origin === "auto" && <span className="badge purple">自动采集</span>}
                    <span
                      className={`badge ${
                        item.priority === "urgent"
                          ? "danger"
                          : item.priority === "high"
                          ? "warning"
                          : ""
                      }`}
                    >
                      {priorityLabels[item.priority]}
                    </span>
                    {item.hours != null && (
                      <span className="badge tabular">
                        <Clock size={11} />
                        {item.hours}h
                      </span>
                    )}
                  </div>
                  <button
                    type="button"
                    className="btn btn-secondary btn-sm"
                    onClick={() => props.onEditLog(item)}
                  >
                    <Pencil size={13} />
                    编辑
                  </button>
                </div>
                <h4 className="log-card-title">{item.task}</h4>
                <p className="log-card-progress">{item.progress}</p>
                {(item.result || item.blockers || item.notes) && (
                  <div className="log-card-extras">
                    {item.result && (
                      <div className="log-extra-row">
                        <strong>成果：</strong>
                        {item.result}
                      </div>
                    )}
                    {item.blockers && (
                      <div className="log-extra-row warning">
                        <strong>阻塞：</strong>
                        {item.blockers}
                      </div>
                    )}
                    {item.notes && (
                      <div className="log-extra-row">
                        <strong>备注：</strong>
                        {item.notes}
                      </div>
                    )}
                  </div>
                )}
              </article>
            ))
          )}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-secondary btn-sm" onClick={props.onClose}>
            关闭
          </button>
        </div>
      </div>
    </div>
  );
}
