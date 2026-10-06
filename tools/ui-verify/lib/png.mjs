// 최소 PNG 디코더 + 허용 오차 diff (신규 의존 금지 — node:zlib만).
// 대상: screencapture 출력(8-bit, RGBA/RGB, non-interlaced).

import { inflateSync } from "node:zlib";

/** PNG 바이트 → { width, height, data: Uint8Array(RGBA) } */
export function decodePng(buf) {
  const sig = [137, 80, 78, 71, 13, 10, 26, 10];
  for (let i = 0; i < 8; i++) if (buf[i] !== sig[i]) throw new Error("PNG 시그니처 아님");
  let off = 8, width = 0, height = 0, bitDepth = 0, colorType = 0, interlace = 0;
  const idat = [];
  while (off < buf.length) {
    const len = buf.readUInt32BE(off);
    const type = buf.toString("ascii", off + 4, off + 8);
    const body = buf.subarray(off + 8, off + 8 + len);
    if (type === "IHDR") {
      width = body.readUInt32BE(0);
      height = body.readUInt32BE(4);
      bitDepth = body[8];
      colorType = body[9];
      interlace = body[12];
    } else if (type === "IDAT") idat.push(body);
    else if (type === "IEND") break;
    off += 12 + len;
  }
  if (bitDepth !== 8 || interlace !== 0 || (colorType !== 6 && colorType !== 2)) {
    throw new Error(`미지원 PNG(bitDepth=${bitDepth} color=${colorType} interlace=${interlace})`);
  }
  const bpp = colorType === 6 ? 4 : 3;
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * bpp;
  const out = new Uint8Array(width * height * 4);
  let prev = new Uint8Array(stride);
  let p = 0;
  for (let y = 0; y < height; y++) {
    const filter = raw[p++];
    const line = new Uint8Array(raw.subarray(p, p + stride));
    p += stride;
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? line[x - bpp] : 0;
      const b = prev[x];
      const c = x >= bpp ? prev[x - bpp] : 0;
      let v = line[x];
      if (filter === 1) v += a;
      else if (filter === 2) v += b;
      else if (filter === 3) v += (a + b) >> 1;
      else if (filter === 4) {
        const pa = Math.abs(b - c), pb = Math.abs(a - c), pc = Math.abs(a + b - 2 * c);
        v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      }
      line[x] = v & 0xff;
    }
    for (let x = 0; x < width; x++) {
      const o = (y * width + x) * 4, i = x * bpp;
      out[o] = line[i]; out[o + 1] = line[i + 1]; out[o + 2] = line[i + 2];
      out[o + 3] = bpp === 4 ? line[i + 3] : 255;
    }
    prev = line;
  }
  return { width, height, data: out };
}

/**
 * 허용 오차 diff — 채널 차이가 `channelTol`를 넘는 픽셀 비율.
 * 안티앨리어싱 흔들림은 channelTol로, 국소 변화는 ratio 임계로 흡수한다.
 */
export function diffPng(aBuf, bBuf, channelTol = 24) {
  const a = decodePng(aBuf), b = decodePng(bBuf);
  if (a.width !== b.width || a.height !== b.height) {
    return { sizeMismatch: true, ratio: 1, a: [a.width, a.height], b: [b.width, b.height] };
  }
  let changed = 0;
  const n = a.width * a.height;
  for (let i = 0; i < n; i++) {
    const o = i * 4;
    if (
      Math.abs(a.data[o] - b.data[o]) > channelTol ||
      Math.abs(a.data[o + 1] - b.data[o + 1]) > channelTol ||
      Math.abs(a.data[o + 2] - b.data[o + 2]) > channelTol
    ) changed++;
  }
  return { sizeMismatch: false, ratio: changed / n, changed };
}
