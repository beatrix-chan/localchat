// Chat scroll anchoring.
//
// A participant viewing the newest message keeps following new messages.
// A participant who scrolled up keeps the first visible message in place,
// even when old messages are trimmed above it.

// How close to the bottom, in CSS pixels, still counts as following.
export const FOLLOW_THRESHOLD_PX = 24;

// Returns whether a scroll container is showing its newest content.
export function isFollowing(metrics, threshold = FOLLOW_THRESHOLD_PX) {
  return metrics.scrollHeight - metrics.scrollTop - metrics.clientHeight <= threshold;
}

// Records the view before the message list changes.
export function captureViewport(list) {
  if (isFollowing(list)) {
    return { following: true };
  }
  const top = list.getBoundingClientRect().top;
  for (const item of list.children) {
    const rect = item.getBoundingClientRect();
    if (rect.bottom > top) {
      return { following: false, messageId: item.dataset.messageId, offset: rect.top - top };
    }
  }
  return { following: false, messageId: undefined, offset: 0 };
}

// Restores the view recorded by captureViewport after the list changed.
export function restoreViewport(list, anchor) {
  if (anchor.following) {
    list.scrollTop = list.scrollHeight;
    return;
  }
  const item = [...list.children].find((child) => child.dataset.messageId === anchor.messageId);
  if (item) {
    const offset = item.getBoundingClientRect().top - list.getBoundingClientRect().top;
    list.scrollTop += offset - anchor.offset;
  }
}
