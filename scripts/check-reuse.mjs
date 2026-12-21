// Run with Node.js 20+ from any working directory.
// Report exact repeated blocks for review. This does not detect equivalent algorithms.
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const paths = ['build.rs'];
for (const dir of ['src', 'examples', 'crates']) {
  for (const file of readdirSync(join(root, dir), { recursive: true })) {
    if (file.endsWith('.rs')) paths.push(join(dir, file));
  }
}

const length = 10;
const blocks = new Map();
let repeats = 0;
for (const file of paths.sort()) {
  const lines = readFileSync(join(root, file), 'utf8').split(/\r?\n/)
    .map((text, i) => ({ text: text.trim(), number: i + 1 }))
    .filter(({ text }) => text && !text.startsWith('//'));
  let previous;
  for (let i = 0; i + length <= lines.length; i++) {
    const key = lines.slice(i, i + length).map(line => line.text).join('\n');
    const match = blocks.get(key);
    if (!match) {
      blocks.set(key, { file, index: i, line: lines[i].number });
    } else if (previous?.file !== match.file || previous.index + 1 !== match.index) {
      console.log(`${file}:${lines[i].number} matches ${match.file}:${match.line}`);
      repeats++;
    }
    previous = match;
  }
}
console.log(`${paths.length} Rust files, ${repeats} repeated blocks of ${length}+ lines`);
if (repeats) process.exitCode = 1;
