// The CMS answers under the site's own address. Orb portals only let a page be framed by its
// own origin, and the page editor frames this site. In production the CMS has its own host.
const cms = process.env.CMS_INTERNAL_URL;
const toCms = ["/admin", "/admin/:path*", "/assets/:path*", "/media/:path*", "/api/((?!cms-webhook).*)"];

export default {
  reactStrictMode: true,
  poweredByHeader: false,
  devIndicators: false,
  agentRules: false,
  experimental: { proxyClientMaxBodySize: "11mb" },
  rewrites: async () => ({
    beforeFiles: toCms.map((source) => ({
      source: source.replace("((?!cms-webhook).*)", ":path((?!cms-webhook).*)"),
      destination: `${cms}${source.startsWith("/api") ? "/api/:path" : source}`,
    })),
  }),
};
