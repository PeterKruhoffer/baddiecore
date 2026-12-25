import Link from "next/link";

export default function NotFound() {
  return (
    <main>
      <h1>Page not found</h1>
      <p>
        The page may have moved. <Link href="/">Go to the front page</Link>
      </p>
    </main>
  );
}
