// 纯 Node 实现的图标源文件生成器 —— 不依赖任何第三方图形库。
// 产出 assets/icon-source.png (1024x1024)，随后由 `pnpm tauri icon` 生成全套平台图标。
//
// 设计：与 docs/design.md 同一套语言 —— light 主题的「月蚀」签名。
// 深墨圆角方块 + 纸白月牙（大圆盘减去一个偏移的阴影圆）——关机即「光被吞没」。

import { deflateSync } from "node:zlib";
import { writeFileSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(__dirname, "..");

/* ------------------------------ PNG 编码 ------------------------------ */

const CRC_TABLE = (() => {
  const t = new Int32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c;
  }
  return t;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const typeBuf = Buffer.from(type, "latin1");
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([len, typeBuf, data, crcBuf]);
}

function encodePNG(width, height, rgba) {
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (stride + 1)] = 0;
    rgba.copy(raw, y * (stride + 1) + 1, y * stride, y * stride + stride);
  }

  return Buffer.concat([
    sig,
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/* ------------------------------ 几何 ------------------------------ */

function insideRoundRect(x, y, left, top, right, bottom, r) {
  if (x < left || x > right || y < top || y > bottom) return false;
  const cx = Math.min(Math.max(x, left + r), right - r);
  const cy = Math.min(Math.max(y, top + r), bottom - r);
  const dx = x - cx;
  const dy = y - cy;
  return dx * dx + dy * dy <= r * r;
}

function insideCircle(x, y, cx, cy, r) {
  const dx = x - cx;
  const dy = y - cy;
  return dx * dx + dy * dy <= r * r;
}

const SIZE = 1024;
const SS = 4;
const PAD = 48;
const RADIUS = 204;

const INK = [0x13, 0x16, 0x19];
const PAPER = [0xf5, 0xf6, 0xf4];

// 月盘与阴影圆：阴影偏右上，留下左下的纸白月牙 = 月蚀
const MOON = { cx: 512, cy: 512, r: 310 };
const SHADOW = { cx: 604, cy: 468, r: 300 };

function sample(x, y) {
  if (!insideRoundRect(x, y, PAD, PAD, SIZE - PAD, SIZE - PAD, RADIUS)) {
    return [0, 0, 0, 0];
  }
  let col = INK;
  if (insideCircle(x, y, MOON.cx, MOON.cy, MOON.r) && !insideCircle(x, y, SHADOW.cx, SHADOW.cy, SHADOW.r)) {
    col = PAPER;
  }
  return [col[0], col[1], col[2], 255];
}

function render() {
  const rgba = Buffer.alloc(SIZE * SIZE * 4);
  const inv = 1 / (SS * SS);
  const step = 1 / SS;
  for (let py = 0; py < SIZE; py++) {
    for (let px = 0; px < SIZE; px++) {
      let r = 0, g = 0, b = 0, a = 0;
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          const c = sample(px + (sx + 0.5) * step, py + (sy + 0.5) * step);
          const w = c[3] / 255;
          r += c[0] * w;
          g += c[1] * w;
          b += c[2] * w;
          a += c[3];
        }
      }
      const alpha = a * inv;
      const off = (py * SIZE + px) * 4;
      if (alpha <= 0.5) {
        rgba[off] = 0; rgba[off + 1] = 0; rgba[off + 2] = 0; rgba[off + 3] = 0;
      } else {
        const wsum = a / 255;
        rgba[off] = Math.round(r / wsum);
        rgba[off + 1] = Math.round(g / wsum);
        rgba[off + 2] = Math.round(b / wsum);
        rgba[off + 3] = Math.round(alpha);
      }
    }
  }
  return rgba;
}

const outDir = resolve(ROOT, "assets");
mkdirSync(outDir, { recursive: true });
const png = encodePNG(SIZE, SIZE, render());
const outFile = resolve(outDir, "icon-source.png");
writeFileSync(outFile, png);
console.log(`已生成 ${outFile}  (${SIZE}x${SIZE}, ${(png.length / 1024).toFixed(1)} KB)`);

// 托盘图标：直接输出 32x32 原始 RGBA，供 Rust 端 include_bytes! 后
// 用 tauri::image::Image::new_owned 构造，避免运行时依赖 PNG 解码器。
function renderRGBA(outSize) {
  const buf = Buffer.alloc(outSize * outSize * 4);
  const step = SIZE / outSize;
  for (let py = 0; py < outSize; py++) {
    for (let px = 0; px < outSize; px++) {
      const c = sample((px + 0.5) * step, (py + 0.5) * step);
      const off = (py * outSize + px) * 4;
      buf[off] = c[0];
      buf[off + 1] = c[1];
      buf[off + 2] = c[2];
      buf[off + 3] = c[3];
    }
  }
  return buf;
}

const iconsDir = resolve(ROOT, "src-tauri", "icons");
mkdirSync(iconsDir, { recursive: true });
const trayFile = resolve(iconsDir, "tray32.rgba");
writeFileSync(trayFile, renderRGBA(32));
console.log(`已生成 ${trayFile}  (32x32 RGBA, ${32 * 32 * 4} bytes)`);
console.log("下一步：pnpm tauri icon assets/icon-source.png");
