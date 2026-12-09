// Wheel deltas come in pixels, lines or pages (`deltaMode`); scrolling is in CSS pixels.

/** The px of a line where the element names no line height (`normal`): the usual default of the browsers. */
const LINE = 16;

/** How far `event` moves `element`, in CSS px: a line is the line height of `element`, a page its visible size. With
 *  `turned` the wheel scrolls `element` sideways, so a page of an up or down turn is its width. */
export function wheelPixels(
  event: { deltaX: number; deltaY: number; deltaMode: number },
  element: HTMLElement,
  turned = false,
): { x: number; y: number } {
  if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) {
    const named = Number.parseFloat(getComputedStyle(element).lineHeight);
    const line = Number.isFinite(named) && named > 0 ? named : LINE;
    return { x: event.deltaX * line, y: event.deltaY * line };
  }
  if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) {
    return { x: event.deltaX * element.clientWidth, y: event.deltaY * (turned ? element.clientWidth : element.clientHeight) };
  }
  return { x: event.deltaX, y: event.deltaY };
}
