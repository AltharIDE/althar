# syntax=docker/dockerfile:1
FROM node:22-bookworm-slim AS build
ARG VERSION=1.0.0
ENV NODE_ENV=production \
    PORT=8080
WORKDIR /app
COPY package.json bun.lock ./
RUN apt-get update && apt-get install -y --no-install-recommends curl \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /app/dist /app/dist
EXPOSE 8080/tcp
HEALTHCHECK --interval=30s CMD curl -f http://localhost:$PORT/ || exit 1
USER node
ENTRYPOINT ["node", "dist/main.js"]
CMD ["--port", "8080"]
