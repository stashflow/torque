# Written, not built (U-P5-3). Node 22 runs the TypeScript directly with
# type stripping; no build step and no dev dependencies in the image.
FROM node:22-slim
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci --omit=dev
COPY src ./src
COPY sql ./sql
USER node
ENV NODE_ENV=production
EXPOSE 8080
CMD ["node", "--experimental-strip-types", "src/main.ts"]
