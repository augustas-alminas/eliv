import { pathBaseName } from './markdown-helpers';

interface ReplyImage {
  readonly path: string;
  readonly label: string;
}

const IMAGE = /\.(?:png|jpe?g|gif|webp|avif|bmp|ico|svg)$/iu;
const DRIVE = /^\/?[a-z]:\//iu;
const SCHEME = /^[a-z][a-z0-9+.-]*:/iu;

// Never treat an external host, Windows device path or an arbitrary URI as a local file.
export function replyImage(href: string, alt: string): ReplyImage | null {
  if (href.length > 4096) return null;
  let path = href.trim().replaceAll('\\', '/').split(/[?#]/u)[0] ?? '';
  if (/^file:\/\//iu.test(path)) {
    path = path.slice(7).replace(/^localhost\//iu, '/');
    if (!path.startsWith('/') && !DRIVE.test(path)) return null;
  }
  try {
    path = decodeURIComponent(path).replaceAll('\\', '/');
  } catch {
    // A literal percent sign can be part of a local filename.
  }
  path = path.trim();
  if (DRIVE.test(path)) path = path.replace(/^\//u, '');
  else if (SCHEME.test(path)) return null;
  if (path.startsWith('//') || /\p{Cc}/u.test(path) || !IMAGE.test(path)) return null;
  if (path.replace(/^[a-z]:\//iu, '').includes(':')) return null;
  return { path, label: alt.trim().slice(0, 180) || pathBaseName(path) };
}
