import * as stylex from "@stylexjs/stylex";

const paths = {
  brand: "M3 3h10a5 5 0 0 1 0 10H3z M3 13h14a4 4 0 0 1 0 8H3z",
  queue: "M2 14 6 4h12l4 10v6H2z M2 14h6l2 3h4l2-3h6",
  pages: "M7 3h9l5 5v11H7z M16 3v5h5 M3 7v15h13",
  review: "M9 4H5v17h14V4h-4 M9 2h6v5H9z M8 14l3 3 5-6",
  media: "M3 4h18v16H3z M3 17l6-6 5 5 3-3 4 4 M16 8h1v1h-1z",
  file: "M6 2h8l5 5v15H6z M14 2v5h5 M9 13h7 M9 17h7",
  folder: "M3 5h6l2 3h10v11H3z",
  shared: "M4 8h11v12H4z M9 8V4h11v12h-5",
  people:
    "M2 20v-2a6 5 0 0 1 12 0v2 M8 4a3.5 3.5 0 1 0 .1 0 M16 4a3.5 3.5 0 0 1 0 7 M17 14q5 0 5 6",
  hook: "M9 7a4 4 0 1 1 7 0 M5 15l5-9 M2 13a4 4 0 1 0 7 3h10 M15 20a4 4 0 1 0 3-8l-5-8",
  globe: "M12 2a10 10 0 1 0 .1 0 M2 12h20 M12 2q-9 10 0 20 9-10 0-20",
  account: "M12 3a4 4 0 1 0 .1 0 M4 21a8 7 0 0 1 16 0z",
  out: "M11 4H4v16h7 M10 12h12l-5-5 M22 12l-5 5",
  calendar: "M3 5h18v16H3z M7 3v4 M17 3v4 M3 10h18 M7 15h3",
  clock: "M12 2a10 10 0 1 0 .1 0 M12 6v6l4 2",
  refresh: "M20 10a8 8 0 1 0 0 5 M20 4v6h-6",
  arrow: "M4 12h16l-6-6 M20 12l-6 6",
  plus: "M12 4v16 M4 12h16",
  trash: "M4 6h16 M9 6V3h6v3 M6 6l1 15h10l1-15 M10 10v7 M14 10v7",
  lock: "M4 11h16v10H4z M7 11V7a5 5 0 0 1 10 0v4",
  alert: "M12 2 1 21h22z M12 9v5 M12 17v.5",
};

export function Icon(p: {
  name: keyof typeof paths;
  size?: number;
  filled?: boolean;
  style?: stylex.StyleXStyles;
}) {
  return (
    <svg
      {...stylex.attrs(p.style)}
      width={p.size ?? 18}
      height={p.size ?? 18}
      viewBox="0 0 24 24"
      aria-hidden="true"
      fill={p.filled ? "currentColor" : "none"}
      stroke="currentColor"
      stroke-width="1.7"
      stroke-linejoin="round"
      stroke-linecap="round"
    >
      <path d={paths[p.name]} />
    </svg>
  );
}
