import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
const buf = readFileSync(new URL('../../assets/note_editor.js', import.meta.url));
writeFileSync(new URL('../../assets/note_editor.js.sha256', import.meta.url), createHash('sha256').update(buf).digest('hex') + '\n');
console.log(`note_editor.js ${buf.length} bytes`);
