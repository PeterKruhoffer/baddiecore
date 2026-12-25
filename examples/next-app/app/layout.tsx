import type { ReactNode } from "react";
import Link from "next/link";
import { fetchMenu } from "../lib/cms";
import "../styles.css";

// Render on each request, so the build needs no CMS and a publish shows at once.
export const dynamic = "force-dynamic";

export default async function Layout({ children }: { children: ReactNode }) {
  const menu = await fetchMenu();
  return (
    <html lang="en">
      <body>
        <nav aria-label="Main">
          <Link href="/">Home</Link>
          {menu.map(({ slug, label }) => (
            <Link key={slug} href={slug}>
              {label}
            </Link>
          ))}
        </nav>
        <main>{children}</main>
      </body>
    </html>
  );
}
