import React from "react";
import { ChevronDown, Search, Users, X } from "lucide-react";
import type { Recipient } from "../types";

export function RecipientMultiSelect(props: {
  recipients: Recipient[];
  selectedIds: number[];
  onChange: (ids: number[]) => void;
  placeholder?: string;
  disabled?: boolean;
}) {
  const [isOpen, setIsOpen] = React.useState(false);
  const [search, setSearch] = React.useState("");
  const containerRef = React.useRef<HTMLDivElement>(null);

  React.useEffect(() => {
    function onOutside(e: MouseEvent) {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setIsOpen(false);
      }
    }
    if (isOpen) {
      document.addEventListener("mousedown", onOutside);
      return () => document.removeEventListener("mousedown", onOutside);
    }
  }, [isOpen]);

  const filtered = props.recipients.filter((r) => {
    if (!search.trim()) return true;
    const q = search.toLowerCase();
    return r.name.toLowerCase().includes(q) || r.email.toLowerCase().includes(q);
  });

  const selected = props.recipients.filter((r) => props.selectedIds.includes(r.id));

  function toggle(id: number) {
    if (props.selectedIds.includes(id)) {
      props.onChange(props.selectedIds.filter((item) => item !== id));
    } else {
      props.onChange([...props.selectedIds, id]);
    }
  }

  return (
    <div className="ms-wrap" ref={containerRef}>
      <button
        type="button"
        className="ms-trigger"
        disabled={props.disabled}
        onClick={() => setIsOpen((v) => !v)}
      >
        <div className="ms-tags">
          <Users size={14} style={{ color: "var(--text-muted)", flexShrink: 0 }} />
          {selected.length === 0 ? (
            <span style={{ color: "var(--text-faint)", fontSize: 12.5 }}>
              {props.placeholder || "请选择收件人..."}
            </span>
          ) : selected.length <= 2 ? (
            selected.map((r) => (
              <span className="ms-tag" key={r.id}>
                {r.name}
                <button
                  type="button"
                  className="ms-tag-rm"
                  aria-label={`移除 ${r.name}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    toggle(r.id);
                  }}
                >
                  <X size={11} />
                </button>
              </span>
            ))
          ) : (
            <span style={{ fontSize: 12.5, color: "var(--text-primary)" }}>
              已选 <strong>{selected.length}</strong> 位（{selected.slice(0, 2).map((r) => r.name).join("、")}等）
            </span>
          )}
        </div>
        <ChevronDown size={14} style={{ color: "var(--text-muted)", flexShrink: 0 }} />
      </button>

      {isOpen && (
        <div className="ms-popover">
          <div style={{ padding: "8px 8px 4px", borderBottom: "1px solid var(--border)" }}>
            <div className="search-input-wrap" style={{ width: "100%" }}>
              <Search size={13} />
              <input
                type="text"
                autoFocus
                className="input sm"
                placeholder="搜索姓名或邮箱..."
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            </div>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                paddingTop: 6,
                fontSize: 11.5,
                color: "var(--text-muted)"
              }}
            >
              <span>已选 {props.selectedIds.length} / {props.recipients.length}</span>
              <div style={{ display: "flex", gap: 8 }}>
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  style={{ height: 22, padding: "0 6px" }}
                  disabled={props.recipients.length === 0}
                  onClick={() => props.onChange(props.recipients.map((r) => r.id))}
                >
                  全选
                </button>
                <button
                  type="button"
                  className="btn btn-ghost btn-sm"
                  style={{ height: 22, padding: "0 6px" }}
                  disabled={props.selectedIds.length === 0}
                  onClick={() => props.onChange([])}
                >
                  清空
                </button>
              </div>
            </div>
          </div>

          <div className="ms-popover-list">
            {filtered.length === 0 ? (
              <div style={{ padding: 14, textAlign: "center", color: "var(--text-muted)", fontSize: 12.5 }}>
                {props.recipients.length === 0 ? "通讯录暂无收件人，请先在邮件服务中添加" : "无匹配结果"}
              </div>
            ) : (
              filtered.map((r) => (
                <label className="ms-option" key={r.id}>
                  <input
                    type="checkbox"
                    checked={props.selectedIds.includes(r.id)}
                    onChange={() => toggle(r.id)}
                    style={{ accentColor: "var(--accent)" }}
                  />
                  <div style={{ display: "flex", flexDirection: "column", minWidth: 0 }}>
                    <span style={{ fontWeight: 550, color: "var(--text-primary)" }}>{r.name}</span>
                    <span style={{ fontSize: 11.5, color: "var(--text-muted)" }}>{r.email}</span>
                  </div>
                </label>
              ))
            )}
          </div>
        </div>
      )}
    </div>
  );
}
