import { copyFileSync, mkdirSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../", import.meta.url));
const output = join(root, "dist");
const files = JSON.parse(readFileSync(join(root, "ui/files.json"), "utf8"));

mkdirSync(output, { recursive: true });
for (const file of files) {
  copyFileSync(join(root, file), join(output, basename(file)));
}
