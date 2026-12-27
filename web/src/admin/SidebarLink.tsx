import type { JSX } from "@solidjs/web";
import * as stylex from "@stylexjs/stylex";
import { Icon } from "./Icon";
import { sidebar } from "./sidebar.stylex";

/** A button in the sidebar that opens a screen, or signs out. */
export function SidebarLink(p: {
  icon: Parameters<typeof Icon>[0]["name"];
  current?: boolean;
  onClick: () => void;
  children: JSX.Element;
}) {
  return (
    <button
      {...stylex.attrs(sidebar.link, p.current && sidebar.current)}
      aria-current={p.current ? "page" : undefined}
      onClick={() => p.onClick()}
    >
      <Icon name={p.icon} />
      {p.children}
    </button>
  );
}
