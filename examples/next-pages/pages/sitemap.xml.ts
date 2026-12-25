import type { GetServerSideProps } from "next";
import { fetchPages, sitemap } from "@baddiecore/kit/server";
import { cms, siteUrl } from "../lib/cms";

export const getServerSideProps: GetServerSideProps = async ({ res }) => {
  res.setHeader("Content-Type", "application/xml");
  res.end(sitemap(await fetchPages(cms), siteUrl));
  return { props: {} };
};

export default function Sitemap() {
  return null;
}
