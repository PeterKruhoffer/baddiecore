import type { ReactNode } from "react";
import Link from "next/link";
import type { Menu } from "../lib/cms";

/** What every page of the site has around it. */
export function Layout({ menu, children }: { menu: Menu; children: ReactNode }) {
  return (
    <>
      <nav aria-label="Main">
        <Link href="/">Home</Link>
        {menu.map(({ slug, label }) => (
          <Link key={slug} href={slug}>
            {label}
          </Link>
        ))}
      </nav>
      <main>{children}</main>
    </>
  );
}
