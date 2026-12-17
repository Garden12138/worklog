import React from "react";

export function BrandMark({ size = 30 }: { size?: number }) {
  const gradId = React.useId();
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 64 64"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      aria-hidden="true"
      style={{ flexShrink: 0, display: "block" }}
    >
      <defs>
        <linearGradient id={gradId} x1="6" y1="6" x2="58" y2="58" gradientUnits="userSpaceOnUse">
          <stop offset="0%" stopColor="#162968" />
          <stop offset="55%" stopColor="#264CC6" />
          <stop offset="100%" stopColor="#3B6BF0" />
        </linearGradient>
      </defs>
      <rect width="64" height="64" rx="15" fill={`url(#${gradId})`} />
      <rect
        x="0.75"
        y="0.75"
        width="62.5"
        height="62.5"
        rx="14.25"
        stroke="#FFFFFF"
        strokeOpacity="0.22"
        strokeWidth="1.5"
      />
      {/* Left converging traces */}
      <path
        d="M14 21C21.5 21 22 32 30.5 32"
        stroke="#CFE8FF"
        strokeWidth="2.6"
        strokeLinecap="round"
      />
      <path
        d="M12 32H31"
        stroke="#E8F5FF"
        strokeWidth="2.6"
        strokeLinecap="round"
      />
      <path
        d="M14 43C21.5 43 22 32 30.5 32"
        stroke="#CFE8FF"
        strokeWidth="2.6"
        strokeLinecap="round"
      />
      <circle cx="13.5" cy="21" r="2.7" fill="#E8F7FF" />
      <circle cx="11.5" cy="32" r="2.4" fill="#FFFFFF" />
      <circle cx="13.5" cy="43" r="2.7" fill="#E8F7FF" />

      {/* Right sculpted folded page */}
      <path
        d="M34 16H45.2L52 22.8V46C52 47.6569 50.6569 49 49 49H34C32.3431 49 31 47.6569 31 46V19C31 17.3431 32.3431 16 34 16Z"
        fill="#FFFFFF"
      />
      <path
        d="M45.2 16V21C45.2 21.9941 46.0059 22.8 47 22.8H52L45.2 16Z"
        fill="#CBD9FA"
      />
      <rect x="35.5" y="29" width="11.5" height="2.4" rx="1.2" fill="#9BB3EC" />
      <rect x="35.5" y="34.5" width="11.5" height="2.4" rx="1.2" fill="#B5C7F2" />
      <rect x="35.5" y="40" width="7.8" height="2.4" rx="1.2" fill="#C9D7F7" />
    </svg>
  );
}
