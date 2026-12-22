import { bucket, defineRailway, mysql, project, ref, service } from "railway/iac";

export default defineRailway((ctx) => {
  // The helper defaults to MySQL 9; Baddiecore requires 8.4.
  const db = mysql("MySQL", { image: "mysql:8.4" });
  // Uploaded image bytes. Railway buckets are S3-compatible and use
  // virtual-hosted URLs, so the endpoint includes the bucket name.
  const media = bucket("media");
  const cms = service("baddiecore", {
    // Deploy this checkout with `railway up --service baddiecore`.
    // Railway detects the root Dockerfile. Create the domain first, because
    // BADDIE_ORIGIN is invalid without one and the server then refuses to start.
    healthcheck: "/health",
    healthcheckTimeout: 120,
    replicas: 1,
    env: {
      PORT: "8080",
      DATABASE_URL: db.env.MYSQL_URL,
      BADDIE_ADMIN_PASSWORD: ctx.shared.BADDIE_ADMIN_PASSWORD,
      BADDIE_ORIGIN: "https://${{RAILWAY_PUBLIC_DOMAIN}}",
      BADDIE_SECURE_COOKIE: "true",
      BADDIE_LANG: "da",
      BADDIE_MCP: "true",
      BADDIE_MEDIA_STORE: "s3://${{media.BUCKET}}",
      AWS_ENDPOINT: "https://${{media.BUCKET}}.t3.storageapi.dev",
      AWS_VIRTUAL_HOSTED_STYLE_REQUEST: "true",
      AWS_REGION: ref(media, "REGION"),
      AWS_ACCESS_KEY_ID: ref(media, "ACCESS_KEY_ID"),
      AWS_SECRET_ACCESS_KEY: ref(media, "SECRET_ACCESS_KEY"),
    },
  });

  return project(ctx.projectName, { resources: [db, media, cms] });
});
