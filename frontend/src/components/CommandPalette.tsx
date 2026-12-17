import React from "react";
import { Search } from "lucide-react";

export interface CommandItem {
  id: string;
  group: string;
  label: string;
  description?: string;
  shortcut?: string;
  icon: React.ReactNode;
  action: () => void;
}

export function CommandPalette(props: {
  isOpen: boolean;
  onClose: () => void;
  commands: CommandItem[];
}) {
  const [query, setQuery] = React.useState("");
  const [selectedIndex, setSelectedIndex] = React.useState(0);
  const inputRef = React.useRef<HTMLInputElement>(null);

  React.useEffect(() => {
    if (props.isOpen) {
      setQuery("");
      setSelectedIndex(0);
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [props.isOpen]);

  const filtered = React.useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return props.commands;
    return props.commands.filter(
      (cmd) =>
        cmd.label.toLowerCase().includes(q) ||
        (cmd.description && cmd.description.toLowerCase().includes(q)) ||
        cmd.group.toLowerCase().includes(q)
    );
  }, [props.commands, query]);

  React.useEffect(() => {
    setSelectedIndex(0);
  }, [query]);

  React.useEffect(() => {
    if (!props.isOpen) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") {
        e.preventDefault();
        props.onClose();
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        setSelectedIndex((idx) => (filtered.length ? (idx + 1) % filtered.length : 0));
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setSelectedIndex((idx) => (filtered.length ? (idx - 1 + filtered.length) % filtered.length : 0));
      } else if (e.key === "Enter" && filtered[selectedIndex]) {
        e.preventDefault();
        const cmd = filtered[selectedIndex];
        props.onClose();
        cmd.action();
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [props, filtered, selectedIndex]);

  if (!props.isOpen) return null;

  const grouped = new Map<string, Array<{ cmd: CommandItem; flatIndex: number }>>();
  filtered.forEach((cmd, flatIndex) => {
    const bucket = grouped.get(cmd.group) ?? [];
    bucket.push({ cmd, flatIndex });
    grouped.set(cmd.group, bucket);
  });

  return (
    <div className="cmd-backdrop" onClick={props.onClose}>
      <div
        className="cmd-dialog"
        role="dialog"
        aria-modal="true"
        aria-label="快捷命令面板"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="cmd-input-row">
          <Search size={16} />
          <input
            ref={inputRef}
            className="cmd-input"
            placeholder="输入命令、页面或操作..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          <span className="kbd">ESC</span>
        </div>

        <div className="cmd-list">
          {filtered.length === 0 ? (
            <div className="cmd-empty">没有找到匹配的命令</div>
          ) : (
            Array.from(grouped.entries()).map(([group, entries]) => (
              <div key={group}>
                <div className="cmd-group-title">{group}</div>
                {entries.map(({ cmd, flatIndex }) => (
                  <button
                    key={cmd.id}
                    type="button"
                    className={`cmd-item ${flatIndex === selectedIndex ? "selected" : ""}`}
                    onMouseEnter={() => setSelectedIndex(flatIndex)}
                    onClick={() => {
                      props.onClose();
                      cmd.action();
                    }}
                  >
                    <span className="cmd-item-left">
                      {cmd.icon}
                      <span>{cmd.label}</span>
                      {cmd.description && <span className="cmd-item-desc">{cmd.description}</span>}
                    </span>
                    {cmd.shortcut && <span className="kbd">{cmd.shortcut}</span>}
                  </button>
                ))}
              </div>
            ))
          )}
        </div>

        <div className="cmd-footer">
          <span>↑↓ 选择 · Enter 执行</span>
          <span>萃纪 · Distill</span>
        </div>
      </div>
    </div>
  );
}
