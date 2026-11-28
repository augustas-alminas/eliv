export function compactAge(timestampMs: number, nowMs: number = Date.now()): string {
  const ts = timestampMs < 1_000_000_000_000 ? timestampMs * 1000 : timestampMs;
  const diffSec = Math.max(0, Math.floor((nowMs - ts) / 1000));
  if (diffSec < 60) return 'now';
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${String(diffMin)}m`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `${String(diffHr)}h`;
  const diffDay = Math.floor(diffHr / 24);
  if (diffDay < 30) return `${String(diffDay)}d`;
  const diffMo = Math.floor(diffDay / 30);
  return `${String(diffMo)}mo`;
}

export function formatTimestamp(timestampMs: number): string {
  const ts = timestampMs < 1_000_000_000_000 ? timestampMs * 1000 : timestampMs;
  const date = new Date(ts);
  const now = new Date();
  const sameDay =
    date.getFullYear() === now.getFullYear() && date.getMonth() === now.getMonth() && date.getDate() === now.getDate();
  if (sameDay) {
    return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  }
  return date.toLocaleString([], { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });
}
