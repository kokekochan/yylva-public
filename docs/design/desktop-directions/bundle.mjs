// Optional standalone viewer. Run with Node and redirect stdout to an HTML file.
import { readFileSync } from 'node:fs';
import { createHash } from 'node:crypto';

function read(file, encoding = 'utf8') {
  return readFileSync(new URL(file, import.meta.url), encoding);
}
const hashes = [];
const html = read('index.html')
  .replace(/<link rel="stylesheet" href="([a-z]+\.css)">/g, (_, file) =>
    `<style>${read(file)}</style>`)
  .replace(/url\((assets\/[a-z-]+\.woff2)\)/g, (_, file) =>
    `url(data:font/woff2;base64,${read(file, 'base64')})`)
  .replace(/<script src="([a-z]+\.js)"><\/script>/g, (_, file) => {
    const content = read(file).replaceAll('\r\n', '\n');
    hashes.push(`'sha256-${createHash('sha256').update(content).digest('base64')}'`);
    return `<script>${content}</script>`;
  })
  .replace("script-src 'self'", 'script-src ' + hashes.join(' '));
if (hashes.length !== 5 || /(?:src|href)="(?!data:)/.test(html)) {
  throw new Error('Expected exactly five scripts and no external resources');
}
const notices = ['jetbrains-mono', 'lucide-static'].map(pkg =>
  pkg + '\n' + read(`assets/${pkg}-LICENSE.txt`)).join('\n');
process.stdout.write(html.replace('</body>', () =>
  `<template id="licenses"><pre>${notices.replaceAll('&', '&amp;').replaceAll('<', '&lt;')}</pre></template>\n</body>`));
