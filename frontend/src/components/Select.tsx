import React from "react";
import { Check, ChevronDown } from "lucide-react";

export interface SelectOption {
  value: string;
  label: string;
  disabled?: boolean;
}

export interface SelectOptionGroup {
  label: string;
  options: SelectOption[];
}

export function Select(props: {
  value: string;
  onChange: (value: string) => void;
  options?: SelectOption[];
  groups?: SelectOptionGroup[];
  placeholder?: string;
  size?: "sm" | "md";
  disabled?: boolean;
  ariaLabel?: string;
  className?: string;
  style?: React.CSSProperties;
}) {
  const [open, setOpen] = React.useState(false);
  const [openUp, setOpenUp] = React.useState(false);
  const wrapRef = React.useRef<HTMLDivElement>(null);

  const flatOptions = React.useMemo(() => {
    const list: SelectOption[] = [];
    if (props.options) list.push(...props.options);
    if (props.groups) {
      for (const g of props.groups) {
        list.push(...g.options);
      }
    }
    return list;
  }, [props.options, props.groups]);

  const selectedOption = flatOptions.find((o) => o.value === props.value);

  React.useEffect(() => {
    if (!open) return;
    function onOutside(e: MouseEvent) {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    }
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") {
        e.preventDefault();
        setOpen(false);
      }
    }
    document.addEventListener("mousedown", onOutside);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onOutside);
      window.removeEventListener("keydown", onKey);
    };
  }, [open]);

  function toggleOpen() {
    if (props.disabled) return;
    if (!open && wrapRef.current) {
      const rect = wrapRef.current.getBoundingClientRect();
      const spaceBelow = window.innerHeight - rect.bottom;
      setOpenUp(spaceBelow < 240 && rect.top > spaceBelow);
    }
    setOpen((v) => !v);
  }

  function pick(val: string) {
    props.onChange(val);
    setOpen(false);
  }

  const sizeClass = props.size === "sm" ? "sm" : "";

  return (
    <div
      ref={wrapRef}
      className={`cselect-wrap ${props.className ?? ""}`}
      style={props.style}
    >
      <button
        type="button"
        className={`cselect-trigger ${sizeClass} ${open ? "is-open" : ""}`}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={props.ariaLabel}
        disabled={props.disabled}
        onClick={toggleOpen}
      >
        <span className={`cselect-value ${selectedOption ? "" : "is-placeholder"}`}>
          {selectedOption?.label ?? props.placeholder ?? "请选择"}
        </span>
        <ChevronDown size={13} className={`cselect-chevron ${open ? "is-open" : ""}`} />
      </button>

      {open && (
        <div
          className={`cselect-popover ${openUp ? "open-up" : ""}`}
          role="listbox"
          aria-label={props.ariaLabel}
        >
          <div className="cselect-list">
            {props.options?.map((opt) => {
              const active = opt.value === props.value;
              return (
                <button
                  key={opt.value}
                  type="button"
                  role="option"
                  aria-selected={active}
                  disabled={opt.disabled}
                  className={`cselect-option ${active ? "active" : ""}`}
                  onClick={() => pick(opt.value)}
                >
                  <span className="cselect-option-label">{opt.label}</span>
                  {active && <Check size={13} className="cselect-check" />}
                </button>
              );
            })}

            {props.groups?.map((group) => (
              <div key={group.label} className="cselect-group">
                <div className="cselect-group-label">{group.label}</div>
                {group.options.map((opt) => {
                  const active = opt.value === props.value;
                  return (
                    <button
                      key={`${group.label}-${opt.value}`}
                      type="button"
                      role="option"
                      aria-selected={active}
                      disabled={opt.disabled}
                      className={`cselect-option ${active ? "active" : ""}`}
                      onClick={() => pick(opt.value)}
                    >
                      <span className="cselect-option-label">{opt.label}</span>
                      {active && <Check size={13} className="cselect-check" />}
                    </button>
                  );
                })}
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
