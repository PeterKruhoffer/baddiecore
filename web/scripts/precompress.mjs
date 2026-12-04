// Writes .br and .gz copies of each built JS and CSS asset. The server's ServeDir
// sends one of them to browsers that accept it, and the original otherwise.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { brotliCompressSync, constants, gzipSync } from "node:zlib";

const dir = new URL("../dist/assets/", import.meta.url);
for (const name of readdirSync(dir)) {
  if (!/\.(js|css)$/.test(name)) continue;
  const path = new URL(name, dir);
  const source = readFileSync(path);
  writeFileSync(
    `${path.pathname}.br`,
    brotliCompressSync(source, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }),
  );
  writeFileSync(`${path.pathname}.gz`, gzipSync(source, { level: 9 }));
}
