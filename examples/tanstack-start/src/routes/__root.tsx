import { createRootRoute, HeadContent, Link, Outlet, Scripts } from "@tanstack/react-router";
import { createServerFn } from "@tanstack/react-start";
import { fetchMenu } from "../lib/cms.server";
import styles from "../styles.css?url";

const loadMenu = createServerFn({ method: "GET" }).handler(() => fetchMenu());

export const Route = createRootRoute({
  head: () => ({
    meta: [
      { charSet: "utf-8" },
      { name: "viewport", content: "width=device-width, initial-scale=1" },
    ],
    links: [{ rel: "stylesheet", href: styles }],
  }),
  loader: () => loadMenu(),
  component: Root,
  notFoundComponent: NotFound,
});

/** What every page of the site has around it. */
function Root() {
  const menu = Route.useLoaderData();
  return (
    <html lang="en">
      <head>
        <HeadContent />
      </head>
      <body>
        <nav aria-label="Main">
          <Link to="/$" params={{ _splat: "" }}>
            Home
          </Link>
          {menu.map(({ slug, label }) => (
            <Link key={slug} to={slug}>
              {label}
            </Link>
          ))}
        </nav>
        <main>
          <Outlet />
        </main>
        <Scripts />
      </body>
    </html>
  );
}

function NotFound() {
  return (
    <>
      <h1>Page not found</h1>
      <p>
        The page may have moved. <Link to="/$" params={{ _splat: "" }}>Go to the front page</Link>
      </p>
    </>
  );
}
