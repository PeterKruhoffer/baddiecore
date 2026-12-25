# Runs this example as a site of its own. It needs the kit too, so build from the repository root:
#   docker build -f examples/next-app/Dockerfile --build-arg CMS_URL=https://cms.example .
FROM node:26.15.1-bookworm-slim
WORKDIR /site
COPY --chown=node:node kit/ kit/
COPY --chown=node:node examples/next-app/ examples/next-app/
WORKDIR /site/examples/next-app
USER node
# next.config.mjs reads CMS_URL during the build. BADDIE_CONTENT_API_KEY is only needed to run it.
ARG CMS_URL
ENV CMS_URL=$CMS_URL NEXT_TELEMETRY_DISABLED=1
RUN npm ci --no-audit --no-fund && npm run build
# Without SITE_URL, use the address Railway gives the service.
CMD ["sh", "-c", "SITE_URL=${SITE_URL:-${RAILWAY_PUBLIC_DOMAIN:+https://$RAILWAY_PUBLIC_DOMAIN}} exec npm start"]
