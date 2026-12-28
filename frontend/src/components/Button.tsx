import React from "react";
import { LoaderCircle } from "lucide-react";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger" | "danger-solid";
export type ButtonSize = "sm" | "md";

export interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: ButtonVariant;
  size?: ButtonSize;
  loading?: boolean;
  loadingText?: React.ReactNode;
  icon?: React.ReactNode;
  spinnerSize?: number;
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  {
    variant = "secondary",
    size = "sm",
    loading = false,
    loadingText,
    icon,
    spinnerSize,
    className = "",
    disabled,
    type = "button",
    children,
    ...rest
  },
  ref
) {
  const classes = [
    "btn",
    `btn-${variant}`,
    size === "sm" ? "btn-sm" : "",
    loading ? "is-loading" : "",
    className
  ]
    .filter(Boolean)
    .join(" ");

  const resolvedSpinnerSize = spinnerSize ?? (size === "sm" ? 13 : 14);
  const resolvedLoadingText = loadingText ?? children;

  return (
    <button
      ref={ref}
      type={type}
      className={classes}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      data-loading={loading ? "true" : undefined}
      {...rest}
    >
      <span className="btn-content-grid">
        <span className={`btn-layer ${loading ? "is-hidden" : ""}`} aria-hidden={loading || undefined}>
          {icon}
          {children}
        </span>
        <span className={`btn-layer ${loading ? "" : "is-hidden"}`} aria-hidden={!loading || undefined}>
          <LoaderCircle className="spin" size={resolvedSpinnerSize} />
          {resolvedLoadingText}
        </span>
      </span>
    </button>
  );
});
